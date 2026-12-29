//! Test portable inventories without consulting installed agents or personal files.

pub mod common;

use std::fs;
use std::process::Command;

use common::Workspace;
use serde_json::{Value, json};

const DEFAULT: &str = "priene-passport.json";
const REVIEW: &str = "repo/.agents/skills/review";

fn run(w: &Workspace, args: &[&str], code: i32) -> Value {
    let mut cli = vec!["passport"];
    cli.extend_from_slice(args);
    cli.extend(["--format", "json"]);
    let text = w.run(&cli, code);
    assert_eq!(text.lines().count(), 1);
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["command"], "passport");
    assert_eq!(v["action"], args[0]);
    assert_eq!(v["exit_code"], code);
    assert_eq!(v["activation_checked"], false);
    v
}

fn save(w: &Workspace) -> Value {
    let report = run(w, &["export", "--cwd", "repo", "--apply"], 0);
    assert_eq!(report["status"], "saved");
    serde_json::from_slice(&fs::read(w.0.join(DEFAULT)).unwrap()).unwrap()
}

#[test]
fn export_rejects_git_destinations_even_when_ignored_or_in_a_linked_worktree() {
    let w = Workspace::isolated();
    w.skill("repo");
    fs::write(w.0.join("repo/.gitignore"), "/private/\n").unwrap();
    fs::create_dir(w.0.join("repo/private")).unwrap();
    fs::write(w.0.join("standalone/.git"), "gitdir: elsewhere\n").unwrap();
    fs::create_dir_all(w.0.join("standalone/sub/private")).unwrap();

    for out in [
        "repo/inventory.json",
        "repo/private/before.json",
        "standalone/sub/private/after.json",
    ] {
        let mut args = vec!["export", "--cwd", "repo", "--out", out];
        for mode in ["preview", "apply"] {
            if mode == "apply" {
                args.push("--apply");
            }
            let response = run(&w, &args, 3);
            assert_eq!(response["mode"], mode);
            assert_eq!(response["reason"], "unsafe_destination");
            assert_eq!(response["packages"], 0);
            assert!(!w.0.join(out).exists());
        }
    }
    for dir in ["repo/private", "standalone/sub/private"] {
        assert_eq!(fs::read_dir(w.0.join(dir)).unwrap().count(), 0);
    }
}

#[test]
fn default_export_checks_the_process_directory_and_explains_how_to_retry() {
    let w = Workspace::isolated();
    fs::create_dir(w.0.join(".git")).unwrap();
    let text = w.run(&["passport", "export", "--cwd", "repo", "--apply"], 3);
    assert!(text.contains("unsafe_destination"));
    assert!(text.contains("--out") && text.contains("outside Git"));
    assert!(!w.0.join(DEFAULT).exists());
}

#[test]
fn old_passports_in_a_checkout_remain_readable_and_never_get_overwritten() {
    let w = Workspace::isolated();
    w.skill("repo");
    save(&w);
    let old = "repo/src/previous.json";
    let original = fs::read(w.0.join(DEFAULT)).unwrap();
    fs::write(w.0.join(old), &original).unwrap();
    run(&w, &["check", old, "--cwd", "repo"], 0);
    run(&w, &["diff", old, DEFAULT], 0);
    let result = run(&w, &["export", "--out", old, "--apply"], 2);
    assert_eq!(result["reason"], "destination_exists");
    assert_eq!(fs::read(w.0.join(old)).unwrap(), original);
}

#[test]
fn preview_is_read_only_and_snapshots_are_private_deterministic_and_exclusive() {
    let w = Workspace::isolated();
    w.skill("repo");
    fs::write(w.0.join(REVIEW).join("private-note"), "SECRET").unwrap();
    let preview = run(&w, &["export", "--cwd", "repo"], 0);
    assert_eq!(preview["status"], "preview");
    assert!(!w.0.join(DEFAULT).exists());
    let doc = save(&w);
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["agent"], "codex");
    assert_eq!(doc["skills"][0]["name"], "review");
    assert_eq!(doc["skills"][0]["scope"], "project");
    assert_eq!(doc["skills"][0]["sha256"].as_str().unwrap().len(), 64);
    let original = fs::read_to_string(w.0.join(DEFAULT)).unwrap();
    for secret in ["SECRET", "private-note", "repo", "SKILL.md", "releases."] {
        assert!(!original.contains(secret));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(w.0.join(DEFAULT))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
    run(
        &w,
        &["export", "--cwd", "repo", "--out", "second", "--apply"],
        0,
    );
    assert_eq!(fs::read_to_string(w.0.join("second")).unwrap(), original);
    run(&w, &["export", "--apply"], 2);
    assert_eq!(fs::read_to_string(w.0.join(DEFAULT)).unwrap(), original);
    assert_eq!(
        run(&w, &["check", "--cwd", "repo"], 0)["status"],
        "unchanged"
    );
}

#[test]
fn compare_saved_and_live_inventories_even_after_the_source_disappears() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.manifest(
        "repo/.agents/skills/old",
        b"---\nname: old\ndescription: Old.\n---\n",
    );
    fs::write(w.0.join(REVIEW).join(".hidden"), b"one").unwrap();
    save(&w);
    fs::remove_dir_all(w.0.join("repo/.agents/skills/old")).unwrap();
    w.manifest(
        "repo/.agents/skills/new",
        b"---\nname: new\ndescription: New.\n---\n",
    );
    fs::write(w.0.join(REVIEW).join(".hidden"), b"two").unwrap();
    let live = run(&w, &["check", DEFAULT, "--cwd", "repo"], 2);
    assert_eq!(live["status"], "changes");
    let rows = &live["rows"];
    assert_eq!(rows[0]["name"], "new");
    assert_eq!(rows[0]["status"], "added");
    assert_eq!(rows[1]["status"], "missing");
    assert_eq!(rows[2]["status"], "modified");
    run(
        &w,
        &["export", "--cwd", "repo", "--out", "next", "--apply"],
        0,
    );
    fs::remove_dir_all(w.0.join("repo")).unwrap();
    let diff = run(&w, &["diff", DEFAULT, "next"], 2);
    assert_eq!(diff["rows"], *rows);
    let text = w.run(&["passport", "diff", DEFAULT, "next"], 2);
    assert!(text.contains("missing") && text.contains("old"));
    assert!(text.contains("modified") && text.contains("review"));
}

#[test]
fn a_move_between_devices_preserves_bytes_but_scope_and_renames_matter() {
    let w = Workspace::isolated();
    w.skill("repo");
    let folder = w.0.join(REVIEW);
    fs::write(folder.join("file"), b"data").unwrap();
    save(&w);
    let target = w.0.join("standalone/.claude/skills");
    fs::create_dir_all(&target).unwrap();
    fs::rename(&folder, target.join("review")).unwrap();
    let args = ["check", "--cwd", "standalone", "--agent", "claude-code"];
    run(&w, &args, 0);
    let moved = target.join("review");
    fs::rename(moved.join("file"), moved.join("renamed")).unwrap();
    let changed = run(&w, &args, 2);
    assert_eq!(changed["rows"][0]["status"], "modified");
    fs::rename(moved.join("renamed"), moved.join("file")).unwrap();
    fs::create_dir_all(w.0.join("home/.claude/skills")).unwrap();
    fs::rename(moved, w.0.join("home/.claude/skills/review")).unwrap();
    let scope = run(&w, &args, 2);
    assert_eq!(scope["rows"][0]["status"], "scope_changed");
}

#[test]
fn a_move_into_a_subproject_changes_visibility_even_when_bytes_match() {
    let w = Workspace::isolated();
    w.skill("repo");
    save(&w);
    let target = w.0.join("repo/src/.agents/skills/review");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::rename(w.0.join(REVIEW), &target).unwrap();
    let args = ["check", "--cwd", "repo/src"];
    let moved = run(&w, &args, 2);
    assert_eq!(moved["rows"][0]["status"], "scope_changed");
    fs::write(target.join("extra"), b"changed").unwrap();
    let edited = run(&w, &args, 2);
    assert_eq!(edited["rows"][0]["status"], "modified");
    assert_eq!(edited["rows"][0]["scope_changed"], true);
}

#[test]
fn duplicate_names_retain_multiplicity_and_disagreement_is_ambiguous() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.skill("home");
    assert_eq!(save(&w)["skills"].as_array().unwrap().len(), 2);
    run(&w, &["check", "--cwd", "repo"], 0);
    fs::remove_dir_all(w.0.join(REVIEW)).unwrap();
    let result = run(&w, &["check", "--cwd", "repo"], 2);
    assert_eq!(result["rows"][0]["status"], "conflict");
    assert_eq!(result["rows"][0]["before"], 2);
    assert_eq!(result["rows"][0]["after"], 1);
}

#[test]
fn partial_evidence_never_produces_a_clean_snapshot_or_a_missing_claim() {
    let w = Workspace::isolated();
    w.skill("repo");
    save(&w);
    w.manifest(REVIEW, b"broken");
    let check = run(&w, &["check", "--cwd", "repo"], 3);
    assert_eq!(check["status"], "incomplete");
    assert_eq!(check["rows"], json!([]));
    run(
        &w,
        &["export", "--cwd", "repo", "--out", "bad", "--apply"],
        3,
    );
    assert!(!w.0.join("bad").exists());
}

#[test]
fn explicit_collections_work_without_leaking_folder_paths() {
    let w = Workspace::isolated();
    w.skill("private");
    let dir = "private/.agents/skills";
    let saved = run(&w, &["export", "--skills-dir", dir, "--apply"], 0);
    assert!(!saved.to_string().contains("private"));
    let doc = fs::read_to_string(w.0.join(DEFAULT)).unwrap();
    assert!(doc.contains("custom"));
    assert!(!doc.contains("private"));
    run(&w, &["check", "--skills-dir", dir], 0);
    for out in ["SKILL.md", "private/.agents/skills/review/accidental.json"] {
        run(
            &w,
            &["export", "--skills-dir", dir, "--out", out, "--apply"],
            3,
        );
        assert!(!w.0.join(out).exists());
    }
}

#[test]
fn malformed_passports_are_data_and_never_choose_what_to_scan() {
    let w = Workspace::isolated();
    w.skill("repo");
    let doc = save(&w);
    let mut invalid = Vec::new();
    for key in ["name", "scope", "sha256"] {
        let mut bad = doc.clone();
        bad["skills"][0][key] = json!("../secret");
        invalid.push(bad);
    }
    for (key, value) in [
        ("schema_version", json!(99)),
        ("agent", json!("unknown")),
        ("path", json!("../secret")),
    ] {
        let mut bad = doc.clone();
        bad[key] = value;
        invalid.push(bad);
    }
    for bad in invalid {
        fs::write(w.0.join("bad"), bad.to_string()).unwrap();
        let result = run(&w, &["diff", DEFAULT, "bad"], 3);
        assert!(!result.to_string().contains("../secret"));
    }
    fs::File::create(w.0.join("huge"))
        .unwrap()
        .set_len(64 * 1024 * 1024)
        .unwrap();
    run(&w, &["check", "huge"], 3);
    run(&w, &["check", "repo"], 3);
}

#[test]
fn competing_writers_publish_only_one_complete_document() {
    let w = Workspace::isolated();
    w.skill("repo");
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_priene"))
            .current_dir(&w.0)
            .env("HOME", w.0.join("home"))
            .env("USERPROFILE", w.0.join("home"))
            .env("CODEX_HOME", w.0.join("codex"))
            .args(["passport", "export", "--cwd", "repo", "--apply"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut first = start();
    let mut second = start();
    let mut codes = [first.wait().unwrap().code(), second.wait().unwrap().code()];
    codes.sort();
    assert_eq!(codes, [Some(0), Some(2)]);
    run(&w, &["check", "--cwd", "repo"], 0);
}

#[cfg(unix)]
#[test]
fn links_never_redirect_reads_or_publication() {
    let w = Workspace::isolated();
    w.skill("repo");
    save(&w);
    std::os::unix::fs::symlink(w.0.join(DEFAULT), w.0.join("link")).unwrap();
    run(&w, &["check", "link"], 3);
    std::os::unix::fs::symlink(w.0.join("home"), w.0.join("redirect")).unwrap();
    run(&w, &["export", "--out", "redirect/pass", "--apply"], 3);
    assert!(!w.0.join("home/pass").exists());
}

#[test]
fn mutually_exclusive_arguments_fail_before_reading_or_writing() {
    let w = Workspace::isolated();
    for tail in [
        vec!["check", "--apply"],
        vec!["export", "--out", "--apply"],
        vec!["diff", "one"],
        vec!["diff", "one", "two", "--agent", "codex"],
        vec!["export", "--all"],
        vec!["export", "--agent", "codex", "--skills-dir", "repo"],
    ] {
        let mut args = vec!["passport"];
        args.extend(tail);
        w.run(&args, 64);
    }
    assert!(!w.0.join(DEFAULT).exists());
}
