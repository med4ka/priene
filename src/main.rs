mod demo;
mod menu;

use std::io::IsTerminal;

use std::env;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;

use priene::passport;
use priene::report::Document;
use priene::{Agent, Context};

const USAGE: &str = "Usage:
  priene --version | -V
  priene interactive    Open the menu (default in a terminal without arguments).
  priene quick [--cwd DIR] [--format text|json]    Check all eight local profiles.
  priene demo    Run a sample preview in a temporary project (text only).
  priene setup  [--agent AGENT ... | --profile FILE ... | --all | --skills-dir DIR]
  priene list   [--agent AGENT ... | --profile FILE ... | --all | --skills-dir DIR]
  priene doctor [--agent AGENT ... | --profile FILE ... | --all | --skills-dir DIR]
  priene explain NAME [--agent AGENT | --profile FILE | --skills-dir DIR] [--candidate DIR]
  priene compare (--from AGENT | --from-profile FILE | --from-dir DIR)
                 (--to AGENT | --to-profile FILE | --to-dir DIR) [--files]
  priene migrate --preview (--from AGENT | --from-profile FILE | --from-dir DIR)
                         (--to AGENT | --to-profile FILE | --to-dir DIR) [--files]
  priene backup --from AGENT --skill DIR --out NEW_DIR [--apply]
  priene verify BACKUP_DIR [--expect-sha256 HEX] [--format text|json]
  priene passport export [--agent AGENT | --skills-dir DIR] [--out FILE] [--apply]
  priene passport check [FILE] [--agent AGENT | --skills-dir DIR]
  priene passport diff OLD_FILE NEW_FILE [--format text|json]
  priene restore BACKUP_DIR --to codex|claude-code|opencode [--expect-sha256 HEX] [--apply]
  Options: --cwd DIR, --format text|json
  setup defaults to codex. list and doctor default to codex, claude-code and opencode.
  Combine --agent and --profile to select clients. --all selects built-ins only.
  Read-only JSON profiles are loaded only from files you explicitly select.
  Migration previews never copy files. --files lists changed relative file names.
  Save passports and backups outside Git working trees and skill folders.
  Agents: codex, claude-code, opencode, antigravity, gemini-cli, github-copilot, hermes, orca";

#[derive(Default)]
struct Options {
    profiles: Vec<Agent>,
    cwd: Option<PathBuf>,
    from: Option<Agent>,
    to: Option<Agent>,
    candidate: Option<PathBuf>,
    json: Option<bool>,
    skill: Option<PathBuf>,
    out: Option<PathBuf>,
    expected_sha256: Option<String>,
    apply: bool,
    files: bool,
    preview: bool,
}

fn profile(value: &OsStr) -> Result<Agent, &'static str> {
    value.to_str().and_then(Agent::named).ok_or(
        "Unknown agent. For inspection, supply a profile file or an explicit skills directory.",
    )
}

fn options(args: impl Iterator<Item = OsString>, command: &str) -> Result<Options, &'static str> {
    let inventory = matches!(command, "setup" | "list" | "doctor");
    let compare = matches!(command, "compare" | "migrate");
    let backup = command == "backup";
    let restore = command == "restore";
    let export = command == "export";
    let single = matches!(command, "explain" | "export" | "check");
    let mut parsed = Options::default();
    let mut all = false;
    let mut args = args;
    while let Some(flag) = args.next() {
        if command == "migrate" && flag == "--preview" && !parsed.preview {
            parsed.preview = true;
            continue;
        }
        if compare && flag == "--files" && !parsed.files {
            parsed.files = true;
            continue;
        }
        if inventory && flag == "--all" && parsed.profiles.is_empty() {
            parsed.profiles = Agent::ALL.to_vec();
            all = true;
            continue;
        }
        if (backup || restore || export) && flag == "--apply" && !parsed.apply {
            parsed.apply = true;
            continue;
        }
        let value = args
            .next()
            .filter(|v| !v.is_empty())
            .filter(|v| !v.as_encoded_bytes().starts_with(b"--"))
            .ok_or("Missing option value.")?;
        let flag = flag.to_str().ok_or("Invalid flag.")?;
        match flag {
            "--cwd" if !matches!(command, "diff" | "verify") && parsed.cwd.is_none() => {
                parsed.cwd = Some(value.into())
            }
            "--expect-sha256"
                if (restore || command == "verify") && parsed.expected_sha256.is_none() =>
            {
                let digest = value
                    .to_str()
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or("Expected 64 hexadecimal digits for the manifest SHA-256.")?;
                parsed.expected_sha256 = Some(digest.to_owned());
            }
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
            "--agent" | "--profile" if inventory && !all => {
                let agent = if flag == "--agent" {
                    profile(&value)?
                } else {
                    Agent::from_profile(value.as_ref())?
                };
                parsed.profiles.push(agent);
            }
            "--skills-dir" if inventory && parsed.profiles.is_empty() => {
                parsed.profiles.push(Agent::Custom(value.into()));
            }
            "--agent" if single && parsed.from.is_none() => parsed.from = Some(profile(&value)?),
            "--profile" if command == "explain" && parsed.from.is_none() => {
                parsed.from = Some(Agent::from_profile(value.as_ref())?);
            }
            "--skills-dir" if single && parsed.from.is_none() => {
                parsed.from = Some(Agent::Custom(value.into()));
            }
            "--from" if (compare || backup) && parsed.from.is_none() => {
                parsed.from = Some(profile(&value)?)
            }
            "--skill" if backup && parsed.skill.is_none() => parsed.skill = Some(value.into()),
            "--out" if (backup || export) && parsed.out.is_none() => {
                parsed.out = Some(value.into())
            }
            "--from-dir" if compare && parsed.from.is_none() => {
                parsed.from = Some(Agent::Custom(value.into()));
            }
            "--from-profile" if compare && parsed.from.is_none() => {
                parsed.from = Some(Agent::from_profile(value.as_ref())?);
            }
            "--to" if (compare || restore) && parsed.to.is_none() => {
                parsed.to = Some(profile(&value)?)
            }
            "--to-dir" if compare && parsed.to.is_none() => {
                parsed.to = Some(Agent::Custom(value.into()));
            }
            "--to-profile" if compare && parsed.to.is_none() => {
                parsed.to = Some(Agent::from_profile(value.as_ref())?);
            }
            _ => return Err("Unsupported or repeated option."),
        }
    }
    if command == "migrate" && !parsed.preview {
        return Err("Migration is read-only. Specify --preview.");
    }
    Ok(parsed)
}

fn positional(value: &OsString) -> bool {
    !value.is_empty() && !value.as_encoded_bytes().starts_with(b"--")
}

fn run() -> Result<u8, &'static str> {
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if (args.is_empty() && terminal) || args.first().is_some_and(|a| a == "interactive") {
        if args.len() > 1 {
            return Err("The interactive menu takes no options.");
        }
        match menu::select() {
            Ok(Some(selection)) => args = selection,
            Ok(None) => return Ok(0),
            Err(_) => {
                eprintln!("Could not read or write the terminal menu.");
                return Ok(70);
            }
        }
    }
    let mut args = args.into_iter().peekable();
    let command = args.next();
    let command = command
        .as_deref()
        .and_then(|v| v.to_str())
        .ok_or("Missing command.")?;
    let subcommand;
    let command = match command {
        "passport" => {
            subcommand = args.next();
            match subcommand.as_deref().and_then(OsStr::to_str) {
                Some(action @ ("export" | "check" | "diff")) => action,
                _ => return Err("Expected passport export, check or diff."),
            }
        }
        "export" | "check" | "diff" => return Err("Use priene passport for inventories."),
        other => other,
    };
    let mut files = Vec::new();
    let name = match command {
        "demo" => {
            if args.next().is_some() {
                return Err("The demo uses a temporary project and takes no options.");
            }
            return Ok(match demo::run(&mut std::io::stdout().lock()) {
                Ok(()) => 0,
                Err(_) => {
                    eprintln!("Demo failed. Check temporary storage and output permissions.");
                    70
                }
            });
        }
        "--version" | "-V" => {
            if args.next().is_some() {
                return Err("Version takes no arguments.");
            }
            println!("priene {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        "--help" | "-h" => {
            println!("{USAGE}");
            return Ok(0);
        }
        "explain" => {
            let name = args.next().ok_or("Missing skill name.")?;
            Some(name.into_string().map_err(|_| "Invalid skill name.")?)
        }
        "quick" | "setup" | "list" | "doctor" | "compare" | "migrate" | "backup" | "export" => None,
        "verify" | "restore" | "check" | "diff" => {
            while let Some(file) = args.next_if(positional) {
                files.push(PathBuf::from(file));
            }
            match command {
                "verify" | "restore" if files.len() != 1 => {
                    return Err("Expected a backup directory.");
                }
                "check" if files.len() > 1 => return Err("Expected at most one passport."),
                "diff" if files.len() != 2 => return Err("Expected two passports."),
                _ => {}
            }
            None
        }
        _ => {
            return Err(
                "Expected quick, demo, setup, list, doctor, explain, compare, migrate, passport, backup, verify or restore.",
            );
        }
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
    let written = if command == "quick" {
        Document::quick(&context)?.write(stdout, json)
    } else if matches!(command, "setup" | "list" | "doctor") {
        let agents = if !opts.profiles.is_empty() {
            &opts.profiles
        } else if command == "setup" {
            &[Agent::Codex][..]
        } else {
            &[Agent::Codex, Agent::Claude, Agent::OpenCode][..]
        };
        let report = match command {
            "setup" => Document::setup(
                agents,
                &context,
                env::current_exe().ok().as_deref(),
                env::var_os("PATH").as_deref(),
            )?,
            "doctor" => Document::doctor(agents, &context)?,
            _ => Document::list(agents, &context)?,
        };
        report.write(stdout, json)
    } else if command == "diff" {
        passport::diff(&files[0], &files[1]).write(stdout, json)
    } else if matches!(command, "export" | "check") {
        let agent = opts.from.unwrap_or(Agent::Codex);
        let path = opts
            .out
            .or_else(|| files.pop())
            .unwrap_or_else(|| "priene-passport.json".into());
        let report = if command == "export" {
            passport::export(&agent, &context, &path, opts.apply)
        } else {
            passport::check(&agent, &context, &path)
        };
        report.write(stdout, json)
    } else if command == "verify" {
        priene::restore::verify(&files[0], opts.expected_sha256.as_deref()).write(stdout, json)
    } else if command == "restore" {
        let Some(to @ (Agent::Codex | Agent::Claude | Agent::OpenCode)) = opts.to else {
            return Err("Restore requires --to codex, claude-code or opencode.");
        };
        priene::restore::restore_to_with_digest(
            &context,
            &files[0],
            opts.apply,
            &to,
            opts.expected_sha256.as_deref(),
        )
        .write(stdout, json)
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
        let result = priene::compare_packages(
            &from,
            &to,
            &context,
            priene::CompareOptions {
                files: opts.files,
                preview: opts.preview,
            },
        )?;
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
