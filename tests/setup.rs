//! Exercise setup without depending on a user's clients, PATH or skill collection.

pub mod common;

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::Command;

use common::Workspace;
use serde_json::{Value, json};

const EXE: &str = env!("CARGO_BIN_EXE_priene");
const SKILL: &[u8] = include_bytes!("../skills/priene/SKILL.md");

fn setup(w: &Workspace, path: &OsStr, args: &[&str], code: i32) -> Value {
    let result = Command::new(EXE)
        .arg("setup")
        .args(args)
        .args(["--cwd", "repo/src", "--format", "json"])
        .env("HOME", w.0.join("home"))
        .env("USERPROFILE", w.0.join("home"))
        .env("CODEX_HOME", w.0.join("codex"))
        .env("PATH", path)
        .current_dir(&w.0)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(code), "{result:?}");
    assert!(result.stderr.is_empty());
    let text = String::from_utf8(result.stdout).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(!text.contains(w.0.to_string_lossy().as_ref()));
    assert!(!text.contains(EXE));
    let data: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(data["schema_version"], 1);
    assert_eq!(data["command"], "setup");
    assert_eq!(data["mode"], "read_only");
    assert_eq!(data["activation_checked"], false);
    assert_eq!(data["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(data["exit_code"], code);
    assert!(data["next_step"]["message"].is_string());
    data
}

fn bin() -> &'static OsStr {
    Path::new(EXE).parent().unwrap().as_os_str()
}

#[test]
fn setup_distinguishes_a_visible_skill_from_a_portable_cli_outside_path() {
    let w = Workspace::isolated();
    w.manifest("home/.agents/skills/priene", SKILL);
    let data = setup(&w, OsStr::new(""), &[], 2);
    assert_eq!(data["path_status"], "not_found");
    assert_eq!(data["status"], "review");
    assert_eq!(data["profiles"][0]["agent"], "codex");
    assert_eq!(data["profiles"][0]["status"], "found");
    assert_eq!(
        data["profiles"][0]["matches"],
        json!(["user:/.agents/skills/priene/SKILL.md"])
    );
    assert!(!w.0.join("repo/.agents").exists());
    assert_eq!(
        fs::read(w.0.join("home/.agents/skills/priene/SKILL.md")).unwrap(),
        SKILL
    );
}

#[test]
fn setup_checks_the_running_executable_and_multiple_profile_locations() {
    let w = Workspace::isolated();
    w.manifest("repo/.agents/skills/priene", SKILL);
    fs::write(
        w.0.join("agent.json"),
        r#"{"schema_version":1,"name":"new-client","project":[".agents/skills"]}"#,
    )
    .unwrap();
    let args = ["--agent", "opencode", "--profile", "agent.json"];
    let data = setup(&w, bin(), &args, 0);
    assert_eq!(data["path_status"], "current");
    assert_eq!(data["status"], "ready");
    assert_eq!(data["profiles"].as_array().unwrap().len(), 2);
    assert_eq!(data["profiles"][1]["agent"], "new-client");
    assert_eq!(data["profiles"][1]["status"], "found");
    assert_eq!(data["profiles"][1]["checked"][1]["state"], "read");
    assert_eq!(
        setup(&w, bin(), &["--skills-dir", "repo/.agents/skills"], 0)["profiles"][0]["agent"],
        "custom"
    );
    let all = setup(&w, bin(), &["--all"], 2);
    assert_eq!(all["profiles"].as_array().unwrap().len(), 8);
    assert_eq!(all["profiles"][1]["status"], "not_found");
}

#[test]
fn setup_reports_an_earlier_executable_without_running_it_or_printing_path() {
    let w = Workspace::isolated();
    w.manifest("repo/.agents/skills/priene", SKILL);
    let dir = w.0.join("private-bin");
    fs::create_dir(&dir).unwrap();
    let fake = dir.join(Path::new(EXE).file_name().unwrap());
    fs::write(&fake, b"#!/bin/sh\necho executed > marker\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let path = env::join_paths([dir.as_os_str(), bin()]).unwrap();
    let data = setup(&w, &path, &[], 2);
    assert_eq!(data["path_status"], "other");
    assert!(!data.to_string().contains("private-bin"));
    assert!(!w.0.join("marker").exists());
    let path = env::join_paths([bin(), dir.as_os_str()]).unwrap();
    assert_eq!(setup(&w, &path, &[], 0)["path_status"], "current");
}

#[test]
fn uncertain_evidence_takes_priority_over_missing_or_duplicate_skill_reports() {
    let w = Workspace::isolated();
    assert_eq!(
        setup(&w, bin(), &[], 2)["profiles"][0]["status"],
        "not_found"
    );
    w.manifest("repo/.agents/skills/priene", SKILL);
    w.manifest("home/.agents/skills/priene", SKILL);
    assert_eq!(
        setup(&w, bin(), &[], 2)["profiles"][0]["status"],
        "multiple"
    );
    w.manifest("home/.agents/skills/broken", b"missing header");
    let result = setup(&w, OsStr::new(""), &[], 3);
    assert_eq!(result["profiles"][0]["status"], "incomplete");
    assert_eq!(
        result["profiles"][0]["matches"].as_array().unwrap().len(),
        2
    );
    assert_eq!(result["warnings"][0]["side"], "codex");
    assert_eq!(result["status"], "incomplete");
}

#[test]
fn setup_does_not_claim_ready_for_metadata_warnings_or_relative_path_entries() {
    let w = Workspace::isolated();
    w.manifest("repo/.agents/skills/priene", b"---\nname: priene\n---\n");
    let result = setup(&w, bin(), &[], 2);
    assert_eq!(result["warnings"][0]["reason"], "invalid_description");
    assert_eq!(result["status"], "review");
    w.manifest("repo/.agents/skills/priene", SKILL);
    let path = env::join_paths([OsStr::new("."), bin()]).unwrap();
    assert_eq!(setup(&w, &path, &[], 3)["path_status"], "unverified");
}

#[test]
fn setup_is_strictly_read_only_and_prints_actionable_text() {
    let w = Workspace::isolated();
    for args in [
        vec!["setup", "--apply"],
        vec!["setup", "--out", "new"],
        vec!["setup", "--agent", "codex", "--agent", "codex"],
        vec!["setup", "--all", "--profile", "client.json"],
        vec!["setup", "--candidate", "repo"],
    ] {
        w.run(&args, 64);
    }
    let output = Command::new(EXE)
        .arg("setup")
        .arg("--skills-dir")
        .arg("standalone")
        .current_dir(&w.0)
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("PATH") && text.contains("custom") && text.contains("not_found"));
    assert!(!w.0.join("new").exists());
}
