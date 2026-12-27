use std::env;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;

use priene::report::Document;
use priene::{Agent, Context};

const USAGE: &str = "Usage:
  priene explain NAME [--agent AGENT | --skills-dir DIR] [--candidate DIR]
  priene compare (--from AGENT | --from-dir DIR) (--to AGENT | --to-dir DIR)
  priene backup --from AGENT --skill DIR --out NEW_DIR [--apply]
  priene restore BACKUP_DIR --to codex [--apply]
  Options: --cwd DIR, --format text|json
  Agents: codex, claude-code, opencode, antigravity, gemini-cli, github-copilot, hermes, orca";

#[derive(Default)]
struct Options {
    cwd: Option<PathBuf>,
    from: Option<Agent>,
    to: Option<Agent>,
    candidate: Option<PathBuf>,
    json: Option<bool>,
    skill: Option<PathBuf>,
    out: Option<PathBuf>,
    apply: bool,
}

fn profile(value: &OsStr) -> Result<Agent, &'static str> {
    value
        .to_str()
        .and_then(Agent::named)
        .ok_or("Unknown agent. Supply an explicit skills directory instead.")
}

fn options(args: impl Iterator<Item = OsString>, command: &str) -> Result<Options, &'static str> {
    let compare = command == "compare";
    let backup = command == "backup";
    let restore = command == "restore";
    let mut parsed = Options::default();
    let mut args = args;
    while let Some(flag) = args.next() {
        if (backup || restore) && flag == "--apply" && !parsed.apply {
            parsed.apply = true;
            continue;
        }
        let value = args
            .next()
            .filter(|v| !v.is_empty())
            .filter(|v| !(backup || restore) || !v.as_encoded_bytes().starts_with(b"--"))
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
            "--candidate" if command == "explain" && parsed.candidate.is_none() => {
                parsed.candidate = Some(value.into());
            }
            "--agent" if command == "explain" && parsed.from.is_none() => {
                parsed.from = Some(profile(&value)?)
            }
            "--skills-dir" if command == "explain" && parsed.from.is_none() => {
                parsed.from = Some(Agent::Custom(value.into()));
            }
            "--from" if (compare || backup) && parsed.from.is_none() => {
                parsed.from = Some(profile(&value)?)
            }
            "--skill" if backup && parsed.skill.is_none() => parsed.skill = Some(value.into()),
            "--out" if backup && parsed.out.is_none() => parsed.out = Some(value.into()),
            "--from-dir" if compare && parsed.from.is_none() => {
                parsed.from = Some(Agent::Custom(value.into()));
            }
            "--to" if (compare || restore) && parsed.to.is_none() => {
                parsed.to = Some(profile(&value)?)
            }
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
    let command = command
        .as_deref()
        .and_then(|v| v.to_str())
        .ok_or("Missing command.")?;
    let mut archive = None;
    let name = match command {
        "--help" | "-h" => {
            println!("{USAGE}");
            return Ok(0);
        }
        "explain" => {
            let name = args.next().ok_or("Missing skill name.")?;
            Some(name.into_string().map_err(|_| "Invalid skill name.")?)
        }
        "compare" | "backup" => None,
        "restore" => {
            let path = args
                .next()
                .filter(|p| !p.is_empty() && !p.as_encoded_bytes().starts_with(b"--"))
                .ok_or("Missing backup directory.")?;
            archive = Some(PathBuf::from(path));
            None
        }
        _ => return Err("Expected explain, compare, backup or restore."),
    };
    let opts = options(args, command)?;
    let cwd = opts.cwd.unwrap_or_else(|| PathBuf::from("."));
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = env::var_os(home_key).map(PathBuf::from);
    let codex_home = env::var_os("CODEX_HOME").map(PathBuf::from);
    let context = Context {
        cwd: &cwd,
        home: home.as_deref(),
        codex_home: codex_home.as_deref(),
    };
    let stdout = std::io::stdout().lock();
    let json = opts.json.unwrap_or(false);
    let written = if let Some(path) = archive {
        if opts.to != Some(Agent::Codex) {
            return Err("Restore requires --to codex.");
        }
        priene::restore::restore(&context, &path, opts.apply).write(stdout, json)
    } else if command == "backup" {
        let from = opts.from.ok_or("Missing source profile.")?;
        let skill = opts.skill.ok_or("Missing skill directory.")?;
        let out = opts.out.ok_or("Missing backup destination.")?;
        priene::backup::backup(&from, &context, &skill, &out, opts.apply).write(stdout, json)
    } else if let Some(name) = name {
        if name.starts_with('-') {
            return Err("Expected a skill name before options.");
        }
        let agent = opts.from.unwrap_or(Agent::Codex);
        let candidate = opts.candidate.as_deref();
        let report = priene::explain_for(&name, &agent, &context, candidate)?;
        Document::explain(&agent, name, &cwd, candidate, report).write(stdout, json)
    } else {
        let from = opts.from.ok_or("Missing source profile.")?;
        let to = opts.to.ok_or("Missing target profile.")?;
        let result = priene::compare(&from, &to, &context)?;
        Document::compare(&from, &to, result).write(stdout, json)
    };
    match written {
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
