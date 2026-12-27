use std::env;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;

use priene::report::Document;
use priene::{Agent, Context};

const USAGE: &str = "Usage:
  priene explain NAME [--agent AGENT | --skills-dir DIR] [--candidate DIR]
  priene compare (--from AGENT | --from-dir DIR) (--to AGENT | --to-dir DIR)
  Options: --cwd DIR, --format text|json
  Agents: codex, claude-code, opencode, antigravity, gemini-cli, github-copilot, hermes, orca";

#[derive(Default)]
struct Options {
    cwd: Option<PathBuf>,
    from: Option<Agent>,
    to: Option<Agent>,
    candidate: Option<PathBuf>,
    json: Option<bool>,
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
            "--format" if parsed.json.is_none() => {
                parsed.json = Some(match value.to_str() {
                    Some("json") => true,
                    Some("text") => false,
                    _ => return Err("Expected text or json."),
                });
            }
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
    let document = if let Some(name) = name {
        if name.starts_with('-') {
            return Err("Expected a skill name before options.");
        }
        let agent = opts.from.unwrap_or(Agent::Codex);
        let candidate = opts.candidate.as_deref();
        let report = priene::explain_for(&name, &agent, &context, candidate)?;
        Document::explain(&agent, name, &cwd, candidate, report)
    } else {
        let from = opts.from.ok_or("Missing source profile.")?;
        let to = opts.to.ok_or("Missing target profile.")?;
        let result = priene::compare(&from, &to, &context)?;
        Document::compare(&from, &to, result)
    };
    match document.write(std::io::stdout().lock(), opts.json.unwrap_or(false)) {
        Ok(code) => Ok(code),
        Err(_) => {
            eprintln!("Could not write the complete report.");
            Ok(70)
        }
    }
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
