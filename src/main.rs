use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "Usage: priene explain NAME [--cwd DIR] [--agent codex] [--format text]";

fn run() -> Result<u8, &'static str> {
    let mut args = env::args_os().skip(1);
    let command = args.next();
    match command.as_deref().and_then(|v| v.to_str()) {
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return Ok(0);
        }
        Some("explain") => {}
        _ => return Err("Expected the explain command."),
    }
    let name = args.next().ok_or("Missing skill name.")?;
    let name = name.to_str().ok_or("Invalid skill name.")?;
    if name.starts_with('-') {
        return Err("Expected a skill name before options.");
    }
    let mut cwd = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or("Missing option value.")?;
        match flag.to_str() {
            Some("--cwd") if cwd.is_none() => cwd = Some(PathBuf::from(value)),
            Some("--agent") if value == "codex" => {}
            Some("--format") if value == "text" => {}
            _ => return Err("Unsupported option or value."),
        }
    }

    let cwd = cwd.unwrap_or_else(|| PathBuf::from("."));
    let home_key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = env::var_os(home_key).map(PathBuf::from);
    let codex_home = env::var_os("CODEX_HOME").map(PathBuf::from);
    let report = priene::explain(name, &cwd, home.as_deref(), codex_home.as_deref())?;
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
    println!("Local files only. Codex activation and plugin sources were not checked.");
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
