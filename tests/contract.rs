pub mod common;

use std::fs;

use common::Workspace;
use serde_json::Value;

#[test]
fn version_matches_the_installed_crate_and_takes_no_arguments() {
    let w = Workspace::isolated();
    for flag in ["--version", "-V"] {
        assert_eq!(
            w.run(&[flag], 0),
            concat!("priene ", env!("CARGO_PKG_VERSION"), "\n")
        );
        w.run(&[flag, "--apply"], 64);
    }
    assert!(w.run(&["--help"], 0).contains("--version"));
}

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

#[test]
fn list_groups_by_client_id_and_preserves_every_location() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.skill("home");
    w.manifest(
        "repo/.claude/skills/alpha",
        b"---\nname: publish\ndescription: PRIVATE\n---\nDo not print.",
    );
    let args = ["list", "--cwd", "repo/src"];
    let result = report(&w, &args, 0);
    assert_eq!(result["status"], "complete");
    let profiles = result["profiles"].as_array().unwrap();
    assert_eq!(profiles.len(), 3);
    assert_eq!(profiles[0]["agent"], "codex");
    assert_eq!(profiles[0]["packages"], 2);
    assert_eq!(profiles[1]["agent"], "claude-code");
    assert_eq!(profiles[2]["agent"], "opencode");
    let rows = result["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["name"], "alpha");
    assert_eq!(
        rows[0]["locations"]["opencode"].as_array().unwrap().len(),
        1
    );
    assert_eq!(rows[1]["name"], "publish");
    assert!(rows[1]["locations"]["opencode"].is_null());
    assert_eq!(rows[2]["name"], "review");
    assert_eq!(
        rows[2]["locations"]["codex"],
        serde_json::json!(["repo:/.agents/skills/review", "user:/.agents/skills/review"])
    );
    let text = w.run(&args, 0);
    for item in ["codex", "claude-code", "opencode", "review", "publish"] {
        assert!(text.contains(item));
    }
    assert!(!text.contains("PRIVATE"));
    assert!(!result.to_string().contains("Do not print"));
}

#[test]
fn doctor_distinguishes_shared_roots_from_duplicate_ids_in_one_profile() {
    let w = Workspace::isolated();
    w.skill("repo");
    let args = ["doctor", "--cwd", "repo"];
    let clear = report(&w, &args, 0);
    assert_eq!(clear["status"], "clear");
    assert_eq!(clear["duplicates"], serde_json::json!([]));
    w.skill("home");
    let result = report(&w, &args, 2);
    assert_eq!(result["status"], "review");
    let duplicates = result["duplicates"].as_array().unwrap();
    assert_eq!(duplicates.len(), 2);
    assert_eq!(duplicates[0]["agent"], "codex");
    assert_eq!(duplicates[0]["name"], "review");
    assert_eq!(duplicates[0]["paths"].as_array().unwrap().len(), 2);
    assert_eq!(duplicates[1]["agent"], "opencode");
    let text = w.run(&args, 2);
    assert!(text.contains("repo:/.agents/skills/review"));
    assert!(text.contains("user:/.agents/skills/review"));
    assert!(text.contains("duplicate"));
}

#[test]
fn incomplete_profiles_preserve_known_results_without_claiming_absence() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.skill("home");
    w.manifest("repo/.claude/skills/broken", b"no header");
    for command in ["doctor", "list"] {
        let args = [command, "--cwd", "repo"];
        let result = report(&w, &args, 3);
        assert_eq!(result["status"], "incomplete");
        assert_eq!(result["profiles"][0]["incomplete"], false);
        assert_eq!(result["profiles"][1]["incomplete"], true);
        assert_eq!(result["warnings"][0]["side"], "claude-code");
        assert_eq!(result["warnings"][0]["reason"], "invalid_header");
        assert_eq!(result["next_step"]["action"], "review_warnings");
        let text = w.run(&args, 3);
        assert!(text.contains("incomplete"));
        assert!(text.contains("review"));
        if command == "list" {
            assert!(text.contains('?'));
        } else {
            assert_eq!(result["duplicates"].as_array().unwrap().len(), 2);
        }
    }
}

#[test]
fn doctor_reviews_metadata_without_exposing_custom_roots_or_writing_files() {
    let w = Workspace::isolated();
    let bytes = b"---\nname: renamed\n---\nDo not print.";
    w.manifest("private skills/original", bytes);
    let args = ["doctor", "--skills-dir", "private skills"];
    let result = report(&w, &args, 2);
    assert_eq!(result["status"], "review");
    assert_eq!(result["profiles"][0]["boundary"], "custom");
    assert_eq!(result["warnings"].as_array().unwrap().len(), 2);
    let text = w.run(&args, 2);
    assert!(text.contains("directory_mismatch"));
    assert!(text.contains("invalid_description"));
    for output in [text, result.to_string()] {
        assert!(!output.contains("private skills"));
        assert!(!output.contains("Do not print"));
    }
    let dir = w.0.join("private skills/original");
    assert_eq!(fs::read(dir.join("SKILL.md")).unwrap(), bytes);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
fn empty_profiles_are_valid_and_all_profiles_are_opt_in() {
    let w = Workspace::isolated();
    for command in ["doctor", "list"] {
        let args = [command, "--agent", "orca", "--agent", "hermes"];
        let result = report(&w, &args, 0);
        assert_eq!(result["profiles"][0]["agent"], "orca");
        assert_eq!(result["profiles"][1]["agent"], "hermes");
        assert_eq!(result["profiles"].as_array().unwrap().len(), 2);
        assert_eq!(result["limitations"][0], "orca_shared_only");
        assert!(w.run(&args, 0).contains("No skills"));
        let all = report(&w, &[command, "--all"], 0);
        assert_eq!(all["profiles"].as_array().unwrap().len(), 8);
    }
}

#[test]
fn overlapping_search_roots_do_not_invent_duplicate_skills() {
    let w = Workspace::isolated();
    let cwd = "repo/.agents/skills/vendor";
    w.skill(cwd);
    for command in ["list", "doctor"] {
        let args = [command, "--agent", "codex", "--cwd", cwd];
        let result = report(&w, &args, 3);
        assert_eq!(result["profiles"][0]["packages"], 1);
        assert_eq!(result["warnings"][0]["reason"], "overlapping_roots");
        if command == "doctor" {
            assert_eq!(result["duplicates"], serde_json::json!([]));
        }
    }
}

#[test]
fn inventory_uses_personal_scope_at_home_even_when_it_is_also_the_cwd() {
    let w = Workspace::isolated();
    w.skill("home");
    let value = report(&w, &["list", "--agent", "codex", "--cwd", "home"], 0);
    assert_eq!(
        value["rows"][0]["locations"]["codex"],
        serde_json::json!(["user:/.agents/skills/review"])
    );
}

#[test]
fn partial_counts_and_empty_cells_are_distinct_in_text() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.manifest("repo/.agents/skills/broken", b"no header");
    let text = w.run(&["list", "--cwd", "repo"], 3);
    let row = text.lines().find(|s| s.ends_with("  review")).unwrap();
    let cells: Vec<_> = row.split_whitespace().collect();
    assert_eq!(cells, ["1?", "-", "1?", "review"]);
    let text = w.run(&["doctor", "--cwd", "repo"], 3);
    assert!(text.contains("SKILL.md"));
    assert!(text.contains("frontmatter"));
}

#[test]
fn inventory_options_are_read_only_and_require_unambiguous_profiles() {
    let w = Workspace::isolated();
    for command in ["doctor", "list"] {
        w.run(&[command, "--agent", "codex", "--agent", "codex"], 64);
        w.run(&[command, "--all", "--agent", "codex"], 64);
        w.run(&[command, "--skills-dir", "repo", "--all"], 64);
        w.run(&[command, "--agent", "codex", "--skills-dir", "repo"], 64);
        w.run(&[command, "--apply"], 64);
        w.run(&[command, "--candidate", "repo"], 64);
        w.run(&[command, "--all", "--all"], 64);
    }
    w.run(&["explain", "review", "--candidate", "--format"], 64);
}
