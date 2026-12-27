use std::env;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;

use priene::{Agent, Context};

const USAGE: &str = "Usage:
  priene explain NAME [--agent AGENT | --skills-dir DIR] [--candidate DIR]
  priene compare (--from AGENT | --from-dir DIR) (--to AGENT | --to-dir DIR)
  Options: --cwd DIR, --format text
  Agents: codex, claude-code, opencode, antigravity, gemini-cli, github-copilot, hermes, orca";

#[derive(Default)]
struct Options {
    cwd: Option<PathBuf>,
    from: Option<Agent>,
    to: Option<Agent>,
    candidate: Option<PathBuf>,
    format_set: bool,
}

fn profile(value: &OsStr) -> Result<Agent, &'static str> {
    value
        .to_str()
        .and_then(Agent::named)
        .ok_or("Unknown agent. Supply an explicit skills directory instead.")
}

fn options(args: impl Iterator<Item = OsString>, compare: bool) -> Result<Options, &'static str> {
    let mut parsed = Options::default();
    let mut args = args;
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .filter(|v| !v.is_empty())
            .ok_or("Missing option value.")?;
        let flag = flag.to_str().ok_or("Invalid flag.")?;
        match flag {
            "--cwd" if parsed.cwd.is_none() => parsed.cwd = Some(value.into()),
            "--format" if !parsed.format_set && value == "text" => parsed.format_set = true,
            "--candidate" if !compare && parsed.candidate.is_none() => {
                parsed.candidate = Some(value.into());
            }
            "--agent" if !compare && parsed.from.is_none() => parsed.from = Some(profile(&value)?),
            "--skills-dir" if !compare && parsed.from.is_none() => {
                parsed.from = Some(Agent::Custom(value.into()));
            }
            "--from" if compare && parsed.from.is_none() => parsed.from = Some(profile(&value)?),
            "--from-dir" if compare && parsed.from.is_none() => {
                parsed.from = Some(Agent::Custom(value.into()));
            }
            "--to" if compare && parsed.to.is_none() => parsed.to = Some(profile(&value)?),
            "--to-dir" if compare && parsed.to.is_none() => {
                parsed.to = Some(Agent::Custom(value.into()));
            }
            _ => return Err("Unsupported or repeated option."),
        }
    }
    Ok(parsed)
}

fn run() -> Result<u8, &'static str> {
    let mut args = env::args_os().skip(1);
    let command = args.next();
    let name = match command.as_deref().and_then(|v| v.to_str()) {
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return Ok(0);
        }
        Some("explain") => {
            let name = args.next().ok_or("Missing skill name.")?;
            Some(name.into_string().map_err(|_| "Invalid skill name.")?)
        }
        Some("compare") => None,
        _ => return Err("Expected explain or compare."),
    };
    let opts = options(args, name.is_none())?;
    let cwd = opts.cwd.unwrap_or_else(|| PathBuf::from("."));
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = env::var_os(home_key).map(PathBuf::from);
    let codex_home = env::var_os("CODEX_HOME").map(PathBuf::from);
    let context = Context {
        cwd: &cwd,
        home: home.as_deref(),
        codex_home: codex_home.as_deref(),
    };
    let orca = opts.from == Some(Agent::Orca) || opts.to == Some(Agent::Orca);
    let code = if let Some(name) = name {
        if name.starts_with('-') {
            return Err("Expected a skill name before options.");
        }
        let agent = opts.from.unwrap_or(Agent::Codex);
        let report = priene::explain_for(&name, &agent, &context, opts.candidate.as_deref())?;
        let (status, code) = report.outcome();
        println!("{status}: {name} ({})", report.boundary);
        for root in report.checked {
            println!("  checked {root}");
        }
        for path in report.matches {
            println!("  match {path}");
        }
        for issue in report.warnings {
            println!("  warning {issue}");
        }
        if let Some(reason) = report.candidate {
            println!("  candidate {reason}");
        }
        let next = match (report.candidate, code) {
            (Some("outside_scope"), _) => "Check the project folder that owns the candidate.",
            (Some("name_mismatch"), _) => "Check the candidate's name and client-specific ID.",
            (_, 0) => "Check the skill picker in the same working directory.",
            (_, 1) => "Check the exact name in SKILL.md and the project you opened.",
            (_, 2) => "Compare the listed copies before changing either one.",
            _ => "Resolve the warnings and repeat the search.",
        };
        println!("{next}");
        code
    } else {
        let from = opts.from.ok_or("Missing source profile.")?;
        let to = opts.to.ok_or("Missing target profile.")?;
        let result = priene::compare(&from, &to, &context)?;
        println!("Source packages: {}", result.rows.len());
        for row in result.rows {
            println!("  {row}");
        }
        for issue in result.warnings {
            println!("  warning {issue}");
        }
        println!("Preserve local edits and review conflicts before moving any packages.");
        result.code
    };
    if orca {
        println!("Orca: shared folders only. Check the selected host agent separately.");
    }
    println!("Local files only. Client activation and plugin sources were not checked.");
    Ok(code)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            ExitCode::from(64)
        }
    }
}
