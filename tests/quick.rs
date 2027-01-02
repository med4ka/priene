pub mod common;

use common::Workspace;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn quick(w: &Workspace, code: i32) -> Value {
    let text = w.run(&["quick", "--cwd", "repo", "--format", "json"], code);
    let doc: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["command"], "quick");
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["activation_checked"], false);
    assert_eq!(doc["mode"], "read_only");
    assert_eq!(doc["exit_code"], code);
    doc
}

#[test]
fn shared_roots_do_not_imply_installed_clients() {
    let w = Workspace::isolated();
    let empty = quick(&w, 0);
    assert_eq!(empty["status"], "empty");
    assert_eq!(empty["next_step"]["action"], "try_demo");
    w.skill("repo");
    let shared = quick(&w, 0);
    assert_eq!(shared["skill_ids"], 1);
    assert_eq!(shared["shared_roots"], 1);
    assert_eq!(shared["detected"], json!([]));
    assert_eq!(shared["duplicate_groups"], 0);
    let text = w.run(&["quick", "--cwd", "repo"], 0);
    assert!(text.contains("Quick check") && text.contains("Shared"));
    assert!(!text.contains("review"));
}

#[test]
fn native_roots_and_duplicate_ids_are_distinct_signals() {
    let w = Workspace::isolated();
    for folder in ["repo/.claude/skills/ship", "home/.claude/skills/ship"] {
        w.manifest(
            folder,
            b"---\nname: ship\ndescription: Private marker.\n---\n",
        );
    }
    let report = quick(&w, 2);
    assert_eq!(report["detected"], json!(["claude-code"]));
    assert_eq!(report["status"], "review");
    assert_eq!(report["next_step"]["action"], "run_doctor");
    assert!(report["duplicate_groups"].as_u64().unwrap() > 0);
    assert!(!report.to_string().contains("Private marker"));
    w.manifest("repo/.hermes/skills/broken", b"malformed");
    let partial = quick(&w, 3);
    assert_eq!(partial["status"], "incomplete");
    assert_eq!(partial["skill_ids"], 1);
    assert!(!partial["warnings"].as_array().unwrap().is_empty());
}

#[test]
fn invalid_flags_and_unattended_invocations_do_not_prompt() {
    let w = Workspace::isolated();
    w.run(&[], 64);
    w.run(&["quick", "--apply"], 64);
    w.run(&["interactive", "--format", "json"], 64);
}

fn menu(w: &Workspace, input: &str, code: i32) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_priene"))
        .current_dir(w.0.join("repo"))
        .arg("interactive")
        .env("HOME", w.0.join("home"))
        .env("USERPROFILE", w.0.join("home"))
        .env("CODEX_HOME", w.0.join("codex"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn menu_handles_invalid_input_cancellation_and_demo() {
    let w = Workspace::isolated();
    assert!(menu(&w, "bad\n1\n", 0).contains("Quick check"));
    assert!(menu(&w, "2\n", 0).contains("Skill IDs"));
    assert!(menu(&w, "4\n", 0).contains("Sample project"));
    assert!(menu(&w, &"9".repeat(65), 70).is_empty());
    for input in ["", "q\n", "3\n1\n", "3\nq\n"] {
        assert!(!menu(&w, input, 0).contains("Migration preview"));
    }
}

#[test]
fn menu_rejects_same_agent_and_guides_conflicts_without_writing() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.manifest(
        "repo/.claude/skills/review",
        b"---\nname: review\ndescription: Different.\n---\n",
    );
    let private = w.0.join("repo/.agents/skills/review/private.txt");
    std::fs::write(&private, b"local edit").unwrap();
    let text = menu(&w, "3\n2\n2\n1\n", 2);
    assert!(text.contains("Migration preview") && text.contains("--files"));
    assert!(!text.contains("private.txt"));
    assert_eq!(std::fs::read(private).unwrap(), b"local edit");
}
