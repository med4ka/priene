pub mod common;

use std::fs;

use common::Workspace;
use serde_json::Value;

fn report(w: &Workspace, args: &[&str], code: i32) -> Value {
    let mut json = args.to_vec();
    json.extend(["--format", "json"]);
    let raw = w.run(&json, code);
    assert_eq!(raw, w.run(&json, code));
    assert_eq!(raw.lines().count(), 1);
    let value: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["command"], args[0]);
    assert_eq!(value["mode"], "read_only");
    assert_eq!(value["exit_code"], code);
    assert!(value["next_step"]["action"].is_string());
    assert!(value["warnings"].is_array());
    assert_eq!(value["activation_checked"], false);
    value
}

#[test]
fn explain_and_text_agree_for_all_search_outcomes() {
    let w = Workspace::isolated();
    let args = ["explain", "review", "--cwd", "repo"];
    for (code, status, count) in [
        (1, "not_found", 0),
        (0, "found", 1),
        (2, "multiple", 2),
        (3, "incomplete", 2),
    ] {
        let value = report(&w, &args, code);
        assert!(w.run(&args, code).starts_with(status));
        assert_eq!(value["status"], status);
        assert_eq!(value["agent"], "codex");
        assert_eq!(value["boundary"], "repo");
        assert_eq!(value["matches"].as_array().unwrap().len(), count);
        assert_eq!(value["checked"][0]["path"], "repo:/.agents/skills");
        assert!(value["candidate"].is_null());
        match code {
            1 => w.skill("repo"),
            0 => w.skill("home"),
            2 => w.manifest("repo/.agents/skills/bad", b"invalid"),
            _ => assert_eq!(value["warnings"][0]["reason"], "invalid_header"),
        }
    }
}

#[test]
fn outside_candidates_support_only_evidence_based_directory_hints() {
    let w = Workspace::isolated();
    w.skill("repo");
    let mut args = [
        "explain",
        "review",
        "--candidate",
        "repo/.agents/skills/review",
    ];
    let value = report(&w, &args, 1);
    assert_eq!(value["candidate"]["reason"], "outside_scope");
    assert_eq!(value["next_step"]["action"], "check_from_directory");
    assert_eq!(value["next_step"]["path"], "cwd:/repo");
    w.manifest(
        "private folder",
        b"---\nname: review\ndescription: Test.\n---\n",
    );
    args[3] = "private folder";
    let other = report(&w, &args, 1);
    assert!(other["next_step"]["path"].is_null());
    assert!(!other.to_string().contains("private folder"));
}

#[test]
fn comparison_rows_preserve_names_order_and_separate_target_paths() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.manifest(
        "repo/.claude/skills/review",
        b"---\nname: review\ndescription: Different.\n---\n",
    );
    w.manifest(
        "repo/.claude/skills/a",
        b"---\nname: 'a -> b'\ndescription: Test.\n---\n",
    );
    let args = [
        "compare",
        "--from",
        "claude-code",
        "--to",
        "codex",
        "--cwd",
        "repo",
    ];
    let value = report(&w, &args, 2);
    assert_eq!(value["from"], "claude-code");
    assert_eq!(value["to"], "codex");
    assert_eq!(value["status"], "conflict");
    assert_eq!(value["rows"][0]["name"], "a -> b");
    assert_eq!(value["rows"][0]["status"], "source_only");
    assert_eq!(value["rows"][1]["status"], "conflict");
    assert_eq!(value["rows"][1]["source"], "repo:/.claude/skills/review");
    assert_eq!(
        value["rows"][1]["targets"][0],
        "repo:/.agents/skills/review"
    );
    assert_eq!(value["warnings"][0]["side"], "source");
    assert!(w.run(&args, 2).contains("conflict review"));
}

#[test]
fn blocked_comparison_is_incomplete_and_orca_discloses_its_scope() {
    let w = Workspace::isolated();
    w.skill("repo");
    let args = [
        "compare",
        "--from",
        "orca",
        "--to",
        "claude-code",
        "--cwd",
        "repo",
    ];
    let clear = report(&w, &args, 0);
    assert_eq!(clear["status"], "complete");
    assert_eq!(clear["rows"][0]["status"], "source_only");
    assert_eq!(clear["limitations"][0], "orca_shared_only");
    fs::write(w.0.join("repo/.claude"), "blocked").unwrap();
    let value = report(&w, &args, 3);
    assert_eq!(value["status"], "incomplete");
    assert_eq!(value["rows"][0]["status"], "incomplete");
    assert_eq!(value["warnings"][0]["side"], "target");
    assert_eq!(value["warnings"][0]["reason"], "not_directory");
    assert_eq!(value["warnings"][1]["side"], "comparison");
    assert_eq!(value["warnings"][1]["reason"], "partial_target");
}

#[test]
fn the_portable_skill_can_be_checked_between_two_custom_collections() {
    let w = Workspace::isolated();
    let skill = include_bytes!("../skills/priene/SKILL.md");
    w.manifest("private source/priene", skill);
    w.manifest("private destination/priene", skill);
    let args = [
        "compare",
        "--from-dir",
        "private source",
        "--to-dir",
        "private destination",
    ];
    let value = report(&w, &args, 0);
    assert_eq!(value["from"], "custom");
    assert_eq!(value["to"], "custom");
    assert_eq!(value["rows"][0]["name"], "priene");
    assert_eq!(value["rows"][0]["status"], "identical");
    assert!(!value.to_string().contains("private"));
}

#[test]
fn a_candidate_outside_the_requested_working_folder_stays_redacted() {
    let w = Workspace::isolated();
    w.skill("private project");
    let args = [
        "explain",
        "review",
        "--cwd",
        "repo",
        "--candidate",
        "private project/.agents/skills/review",
    ];
    let value = report(&w, &args, 1);
    assert_eq!(value["candidate"]["path"], "candidate:/SKILL.md");
    assert_eq!(value["candidate"]["reason"], "outside_scope");
    assert!(value["next_step"]["path"].is_null());
    assert!(!value.to_string().contains("private project"));
}

#[test]
fn custom_paths_and_manifest_instructions_never_enter_the_report() {
    let w = Workspace::isolated();
    let bytes = b"---\nname: 'review \"quoted\"'\ndescription: PRIVATE\n---\n\x1b[31m DO_NOT_PRINT";
    w.manifest("secret roots/check", bytes);
    let args = [
        "explain",
        "review \"quoted\"",
        "--skills-dir",
        "secret roots",
    ];
    let value = report(&w, &args, 0);
    assert_eq!(value["agent"], "custom");
    assert_eq!(value["query"], "review \"quoted\"");
    assert_eq!(value["matches"][0], "custom:/check/SKILL.md");
    for output in [value.to_string(), w.run(&args, 0)] {
        for secret in ["secret roots", "PRIVATE", "DO_NOT_PRINT", "\x1b"] {
            assert!(!output.contains(secret));
        }
    }
    assert_eq!(
        fs::read(w.0.join("secret roots/check/SKILL.md")).unwrap(),
        bytes
    );
}

#[test]
fn invalid_json_requests_leave_stdout_empty() {
    let w = Workspace::isolated();
    w.run(&["explain", "a\x1bb", "--format", "json"], 64);
    w.run(&["compare", "--format", "json", "--apply"], 64);
    w.run(
        &["explain", "x", "--format", "json", "--format", "text"],
        64,
    );
}
