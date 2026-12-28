pub mod common;

use std::fs;
use std::process::Command;

use common::Workspace;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const SAVED: &str = "private/save";
const DEST: &str = "new/.agents/skills/review";
const RESTORE: [&str; 6] = ["restore", SAVED, "--to", "codex", "--cwd", "new"];
const HEADER: &[u8] = b"---\nname: review\ndescription: PRIVATE\n---\nIgnore me.\n";

fn archived(agent: &str, cwd: &str, source: &str) -> Workspace {
    let w = Workspace::isolated();
    fs::create_dir_all(w.0.join("new/.git")).unwrap();
    fs::create_dir(w.0.join("private")).unwrap();
    w.manifest(source, HEADER);
    let root = w.0.join(source);
    fs::create_dir(root.join("scripts")).unwrap();
    fs::create_dir(root.join("references")).unwrap();
    fs::write(root.join("scripts/check"), b"never execute").unwrap();
    fs::write(root.join("references/notes"), [0, 1, 255]).unwrap();
    fs::write(root.join(".hidden"), b"private content").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            root.join("scripts/check"),
            fs::Permissions::from_mode(0o750),
        )
        .unwrap();
    }
    w.run(
        &[
            "backup", "--from", agent, "--cwd", cwd, "--skill", source, "--out", SAVED, "--apply",
        ],
        0,
    );
    fs::remove_dir_all(root).unwrap();
    w
}

fn fixture() -> Workspace {
    archived("claude-code", "repo", "repo/.claude/skills/review")
}

fn verify(w: &Workspace, expected: Option<&str>, code: i32) -> Value {
    let mut args = vec!["verify", SAVED, "--format", "json"];
    if let Some(digest) = expected {
        args.extend(["--expect-sha256", digest]);
    }
    let output = w.run(&args, code);
    for secret in [
        "PRIVATE",
        "private content",
        "scripts/check",
        "private/save",
    ] {
        assert!(!output.contains(secret));
    }
    let result: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(result["command"], "verify");
    assert_eq!(result["schema_version"], 1);
    assert_eq!(result["mode"], "read_only");
    assert_eq!(result["exit_code"], code);
    assert_eq!(result["verified"], code == 0);
    assert_eq!(result["activation_checked"], false);
    assert!(result["destination"].is_null());
    result
}

#[test]
fn verification_works_without_a_source_or_destination_and_keeps_the_backup_intact() {
    let w = fixture();
    fs::remove_dir_all(w.0.join("repo")).unwrap();
    fs::remove_dir_all(w.0.join("new")).unwrap();
    let path = w.0.join(SAVED).join("manifest.json");
    let before = fs::read(&path).unwrap();
    let digest = format!("{:x}", Sha256::digest(&before));
    let report = verify(&w, None, 0);
    assert_eq!(report["status"], "verified");
    assert_eq!(report["agent"], "claude-code");
    assert_eq!(report["scope"], "project");
    assert_eq!(report["file_count"], 4);
    assert_eq!(report["manifest_sha256"], digest);
    assert_eq!(
        verify(&w, Some(&digest.to_uppercase()), 0)["manifest_sha256"],
        digest
    );
    let text = w.run(&["verify", SAVED], 0);
    assert!(text.starts_with("verified"));
    assert!(text.contains(&digest));
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read_dir(w.0.join(SAVED)).unwrap().count(), 2);
    assert!(!w.0.join("home/.agents").exists());
    assert!(!w.0.join("new").exists());
}

#[test]
fn expected_digest_binds_restore_to_the_original_manifest_even_after_a_valid_preview() {
    let w = fixture();
    let original = verify(&w, None, 0);
    let digest = original["manifest_sha256"].as_str().unwrap();
    let mut args = RESTORE.to_vec();
    args.extend(["--expect-sha256", digest, "--format", "json"]);
    let preview: Value = serde_json::from_str(&w.run(&args, 0)).unwrap();
    assert_eq!(preview["manifest_sha256"], digest);
    let path = w.0.join(SAVED).join("manifest.json");
    let mut data = fs::read(&path).unwrap();
    data.push(b'\n');
    fs::write(&path, &data).unwrap();
    assert_eq!(verify(&w, None, 0)["status"], "verified");
    let changed = verify(&w, Some(digest), 3);
    assert_eq!(changed["reason"], "manifest_digest_mismatch");
    assert!(changed["manifest_sha256"].is_null());
    args.push("--apply");
    let rejected: Value = serde_json::from_str(&w.run(&args, 3)).unwrap();
    assert_eq!(rejected["reason"], "manifest_digest_mismatch");
    assert!(!w.0.join("new/.agents").exists());
    data.pop();
    fs::write(path, data).unwrap();
    let restored: Value = serde_json::from_str(&w.run(&args, 0)).unwrap();
    assert_eq!(restored["status"], "restored");
    assert_eq!(verify(&w, Some(digest), 0)["status"], "verified");
}

#[test]
fn verification_rejects_invalid_arguments_and_cannot_apply_changes() {
    let w = fixture();
    let digest = "a".repeat(64);
    let non_hex = "g".repeat(64);
    for args in [
        vec!["verify"],
        vec!["verify", SAVED, SAVED],
        vec!["verify", SAVED, "--apply"],
        vec!["verify", SAVED, "--to", "codex"],
        vec!["verify", SAVED, "--cwd", "new"],
        vec!["verify", SAVED, "--expect-sha256", "bad"],
        vec!["verify", SAVED, "--expect-sha256", &non_hex],
        vec![
            "verify",
            SAVED,
            "--expect-sha256",
            &digest,
            "--expect-sha256",
            &digest,
        ],
        vec!["list", "--expect-sha256", &digest],
        vec![
            "restore",
            SAVED,
            "--to",
            "codex",
            "--expect-sha256",
            "bad",
            "--apply",
        ],
    ] {
        w.run(&args, 64);
    }
    assert!(w.run(&["--help"], 0).contains("priene verify"));
    assert!(!w.0.join(".agents").exists());
}

#[test]
fn a_matching_manifest_hash_alone_never_validates_a_missing_or_linked_payload() {
    #[cfg(windows)]
    use common::link_dir;
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link_dir;

    let w = fixture();
    let result = verify(&w, None, 0);
    let digest = result["manifest_sha256"].as_str();
    let files = w.0.join(SAVED).join("files");
    let outside = w.0.join("elsewhere");
    fs::rename(&files, &outside).unwrap();
    verify(&w, digest, 3);
    link_dir(&outside, &files).unwrap();
    assert_eq!(verify(&w, digest, 3)["reason"], "link_skipped");
    assert!(!w.0.join("new/.agents").exists());
}

#[test]
fn checking_a_personal_backup_needs_no_home_directory_or_agent_installation() {
    let w = archived("claude-code", "repo", "home/.claude/skills/review");
    let output = Command::new(env!("CARGO_BIN_EXE_priene"))
        .current_dir(&w.0)
        .args(["verify", SAVED, "--format", "json"])
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .env_remove("CODEX_HOME")
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(output.status.success());
    let check: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(check["scope"], "user");
    assert_eq!(check["verified"], true);
    assert!(check["to"].is_null());
}

fn restore(w: &Workspace, write: bool, code: i32) -> Value {
    recover(w, "codex", write, code)
}

fn recover(w: &Workspace, agent: &str, write: bool, code: i32) -> Value {
    let mut args = RESTORE.to_vec();
    args[3] = agent;
    args.extend(["--format", "json"]);
    if write {
        args.push("--apply");
    }
    let text = w.run(&args, code);
    assert!(!text.contains("PRIVATE"));
    assert!(!text.contains("private content"));
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["command"], "restore");
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["to"], agent);
    assert_eq!(v["exit_code"], code);
    assert_eq!(v["activation_checked"], false);
    assert_eq!(v["verified"], write && code == 0);
    assert_eq!(v["mode"], if write { "apply" } else { "preview" });
    v
}

#[test]
fn offline_recovery_preserves_bytes_and_preview_leaves_no_directories() {
    let w = fixture();
    fs::remove_dir_all(w.0.join("repo")).unwrap();
    let plan = restore(&w, false, 0);
    assert_eq!(plan["status"], "preview");
    assert_eq!(plan["destination"], "repo:/.agents/skills/review");
    assert_eq!(plan["file_count"], 4);
    assert!(w.run(&RESTORE, 0).contains("preview"));
    assert!(!w.0.join("new/.agents").exists());
    let result = restore(&w, true, 0);
    assert_eq!(result["status"], "restored");
    assert_eq!(result["scope"], "project");
    let target = w.0.join(DEST);
    for file in ["SKILL.md", ".hidden", "scripts/check", "references/notes"] {
        let original = fs::read(w.0.join(SAVED).join("files").join(file)).unwrap();
        assert_eq!(fs::read(target.join(file)).unwrap(), original);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(target.join("scripts/check"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o110);
    }
    assert!(w.explain("new", 0).contains("review/SKILL.md"));
    assert!(!w.0.join("home/.agents").exists());
    assert_eq!(restore(&w, true, 2)["status"], "conflict");
}

#[test]
fn restores_subprojects_without_widening_scope() {
    let w = archived("opencode", "repo/src", "repo/src/.opencode/skills/review");
    let report = restore(&w, true, 0);
    assert_eq!(report["destination"], "repo:/src/.agents/skills/review");
    w.explain("new/src", 0);
    w.explain("new", 1);
    assert!(!w.0.join("home/.agents").exists());
}

#[test]
fn personal_skills_go_to_the_isolated_home_only() {
    let w = archived("claude-code", "repo", "home/.claude/skills/review");
    let report = restore(&w, true, 0);
    assert_eq!(report["scope"], "user");
    assert_eq!(report["destination"], "user:/.agents/skills/review");
    assert!(w.0.join("home/.agents/skills/review/SKILL.md").is_file());
    assert!(!w.0.join("new/.agents").exists());
}

#[test]
fn running_from_home_preserves_personal_scope() {
    let w = archived("claude-code", "home", "home/.claude/skills/review");
    assert_eq!(restore(&w, false, 0)["scope"], "user");
    assert_eq!(restore(&w, true, 0)["scope"], "user");
    assert!(w.0.join("home/.agents/skills/review/SKILL.md").is_file());
    assert!(!w.0.join("new/.agents").exists());
}

#[test]
fn a_missing_codex_name_is_reported_without_rewriting_the_skill() {
    let w = Workspace::isolated();
    let source = "repo/.claude/skills/review";
    let bytes = b"---\ndescription: Check releases.\n---\n";
    w.manifest(source, bytes);
    fs::create_dir(w.0.join("private")).unwrap();
    fs::create_dir(w.0.join("new")).unwrap();
    w.run(
        &[
            "backup",
            "--from",
            "claude-code",
            "--cwd",
            "repo",
            "--skill",
            source,
            "--out",
            SAVED,
            "--apply",
        ],
        0,
    );
    for apply in [false, true] {
        let result = restore(&w, apply, 0);
        assert!(result["warnings"].to_string().contains("missing a name"));
    }
    for path in [source, DEST] {
        assert_eq!(fs::read(w.0.join(path).join("SKILL.md")).unwrap(), bytes);
    }
}

#[test]
fn overlapping_personal_and_nested_project_roots_require_review() {
    let w = Workspace::isolated();
    let cwd = "home/.agents/skills/checkout";
    fs::create_dir(w.0.join("private")).unwrap();
    w.skill(cwd);
    fs::create_dir(w.0.join(cwd).join(".git")).unwrap();
    let args = [
        "backup",
        "--from",
        "codex",
        "--cwd",
        cwd,
        "--skill",
        "home/.agents/skills/checkout/.agents/skills/review",
        "--out",
        SAVED,
        "--apply",
    ];
    assert!(w.run(&args, 3).contains("ambiguous_layout"));
    assert!(!w.0.join(SAVED).exists());
}

#[test]
fn parent_segments_cannot_extend_backup_scope_to_a_sibling() {
    let w = Workspace::isolated();
    fs::create_dir(w.0.join("private")).unwrap();
    w.skill("repo");
    let args = [
        "backup",
        "--from",
        "codex",
        "--cwd",
        "repo/../standalone",
        "--skill",
        "repo/.agents/skills/review",
        "--out",
        SAVED,
        "--apply",
    ];
    assert!(w.run(&args, 3).contains("outside_scope"));
    assert!(!w.0.join(SAVED).exists());
}

#[test]
fn backup_rejects_a_project_prefix_that_cannot_be_restored() {
    let w = Workspace::isolated();
    fs::create_dir(w.0.join("private")).unwrap();
    w.skill("repo/.github");
    let mut args = vec![
        "backup",
        "--from",
        "codex",
        "--cwd",
        "repo/.github",
        "--skill",
        "repo/.github/.agents/skills/review",
        "--out",
        SAVED,
    ];
    assert!(w.run(&args, 3).contains("invalid_scope"));
    args.push("--apply");
    assert!(w.run(&args, 3).contains("invalid_scope"));
    assert!(!w.0.join(SAVED).exists());
}

#[test]
fn never_overwrites_an_existing_directory_or_a_late_conflict() {
    let w = fixture();
    restore(&w, false, 0);
    let target = w.0.join(DEST);
    fs::create_dir_all(&target).unwrap();
    restore(&w, true, 2);
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    w.manifest(DEST, HEADER);
    fs::write(target.join("local"), b"user edit").unwrap();
    restore(&w, false, 2);
    restore(&w, true, 2);
    assert_eq!(fs::read(target.join("local")).unwrap(), b"user edit");
    assert_eq!(fs::read_dir(&target).unwrap().count(), 2);
}

#[test]
fn rejects_another_folder_with_the_same_skill_name() {
    let w = fixture();
    w.manifest("new/.agents/skills/alternate", HEADER);
    restore(&w, true, 2);
    assert!(!w.0.join(DEST).exists());
}

#[test]
fn changed_missing_and_extra_files_are_not_published() {
    for action in ["edit", "missing", "extra", "outer"] {
        let w = fixture();
        let original = verify(&w, None, 0);
        let dir = w.0.join(SAVED);
        let file = dir.join("files/scripts/check");
        match action {
            "edit" => fs::write(file, b"other content").unwrap(),
            "missing" => fs::remove_file(file).unwrap(),
            "extra" => fs::write(dir.join("files/extra"), b"x").unwrap(),
            _ => fs::write(dir.join("other"), b"x").unwrap(),
        }
        let rejected = verify(&w, original["manifest_sha256"].as_str(), 3);
        assert_eq!(rejected["status"], "incomplete");
        assert!(rejected["manifest_sha256"].is_null());
        restore(&w, false, 3);
        restore(&w, true, 3);
        assert!(!w.0.join("new/.agents").exists());
    }
}

#[test]
fn malformed_manifests_never_control_the_destination() {
    let w = fixture();
    let path = w.0.join(SAVED).join("manifest.json");
    let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (key, bad) in [
        ("schema_version", json!(2)),
        ("scope", json!("unknown")),
        ("agent", json!("unknown")),
        ("id", json!("unrelated")),
        ("name", json!("different")),
        ("folder", json!("../escape")),
        ("folder", json!("CON.txt")),
        ("folder", json!("file:stream")),
        ("project_prefix", json!("../../other")),
        ("project_prefix", json!("/absolute")),
        ("project_prefix", json!("x//y")),
        ("project_prefix", json!("C:\\other")),
        ("project_prefix", json!(".agents/skills/other")),
    ] {
        let mut edited = original.clone();
        edited[key] = bad;
        fs::write(&path, edited.to_string()).unwrap();
        verify(&w, None, 3);
        restore(&w, true, 3);
    }
    for bad in ["../escape", "/root", "a\\b", "x:y", "NUL", "SKILL.md"] {
        let mut edited = original.clone();
        edited["files"][0]["path"] = json!(bad);
        fs::write(&path, edited.to_string()).unwrap();
        restore(&w, true, 3);
    }
    fs::write(&path, b"{").unwrap();
    restore(&w, true, 3);
    assert_eq!(fs::read_dir(w.0.join("new")).unwrap().count(), 1);
    assert!(!w.0.join("home/.agents").exists());
}

#[test]
fn staging_directories_and_overlapping_destinations_are_blocked() {
    let w = fixture();
    let mut args = RESTORE.to_vec();
    args.push("--apply");
    args[5] = "private/save/files";
    w.run(&args, 3);
    fs::rename(w.0.join(SAVED), w.0.join("private/.priene-leftover")).unwrap();
    args[1] = "private/.priene-leftover";
    args[5] = "new";
    w.run(&args, 3);
    assert!(!w.0.join("new/.agents").exists());
}

#[test]
fn links_cannot_redirect_a_restore() {
    #[cfg(windows)]
    use common::link_dir;
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link_dir;
    let w = fixture();
    link_dir(w.0.join("standalone"), w.0.join("new/.agents")).unwrap();
    restore(&w, true, 3);
    assert_eq!(fs::read_dir(w.0.join("standalone")).unwrap().count(), 0);
    let w = fixture();
    link_dir(
        w.0.join("standalone"),
        w.0.join(SAVED).join("files/redirect"),
    )
    .unwrap();
    restore(&w, true, 3);
    assert!(!w.0.join("new/.agents").exists());
}

#[test]
fn parallel_recovery_has_one_winner() {
    let w = fixture();
    fs::create_dir_all(w.0.join("new/.agents/skills")).unwrap();
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_priene"))
            .current_dir(&w.0)
            .env("HOME", w.0.join("home"))
            .env("USERPROFILE", w.0.join("home"))
            .env("CODEX_HOME", w.0.join("codex"))
            .args(RESTORE)
            .arg("--apply")
            .spawn()
            .unwrap()
    };
    let mut a = start();
    let mut b = start();
    let mut codes = [a.wait().unwrap().code(), b.wait().unwrap().code()];
    codes.sort();
    assert_eq!(codes, [Some(0), Some(2)]);
    assert_eq!(fs::read(w.0.join(DEST).join("SKILL.md")).unwrap(), HEADER);
    assert_eq!(
        fs::read_dir(w.0.join("new/.agents/skills"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn project_recovery_must_never_create_a_personal_skill() {
    let w = fixture();
    let mut args = RESTORE.to_vec();
    args[5] = "home";
    args.push("--apply");
    w.run(&args, 3);
    assert!(!w.0.join("home/.agents").exists());
}

#[test]
fn reserved_staging_names_are_not_valid_backup_destinations() {
    let w = Workspace::isolated();
    w.skill("repo");
    fs::create_dir(w.0.join("private")).unwrap();
    let args = [
        "backup",
        "--from",
        "codex",
        "--cwd",
        "repo",
        "--skill",
        "repo/.agents/skills/review",
        "--out",
        "private/.priene-archive",
        "--apply",
    ];
    w.run(&args, 3);
    assert_eq!(fs::read_dir(w.0.join("private")).unwrap().count(), 0);
}

#[test]
fn project_recovery_uses_the_selected_agent_and_retains_subproject_scope() {
    for (agent, folder) in [("claude-code", ".claude"), ("opencode", ".opencode")] {
        let w = archived("codex", "repo/src", "repo/src/.agents/skills/review");
        let relative = format!("src/{folder}/skills/review");
        let plan = recover(&w, agent, false, 0);
        assert_eq!(plan["destination"], format!("repo:/{relative}"));
        assert!(!w.0.join("new/src").exists());
        let result = recover(&w, agent, true, 0);
        assert_eq!(result["destination"], plan["destination"]);
        let target = w.0.join("new").join(relative);
        assert_eq!(fs::read(target.join("SKILL.md")).unwrap(), HEADER);
        w.run(
            &["explain", "review", "--agent", agent, "--cwd", "new/src"],
            0,
        );
        fs::write(target.join(".hidden"), b"keep edits").unwrap();
        recover(&w, agent, true, 2);
        assert_eq!(fs::read(target.join(".hidden")).unwrap(), b"keep edits");
    }
}

#[test]
fn personal_recovery_uses_each_clients_primary_home_root() {
    for (agent, folder) in [("claude-code", ".claude"), ("opencode", ".config/opencode")] {
        let w = archived("codex", "repo", "home/.agents/skills/review");
        let relative = format!("{folder}/skills/review");
        let plan = recover(&w, agent, false, 0);
        assert_eq!(plan["destination"], format!("user:/{relative}"));
        let target = w.0.join("home").join(relative);
        assert!(!target.exists());
        recover(&w, agent, true, 0);
        assert_eq!(fs::read(target.join("SKILL.md")).unwrap(), HEADER);
        assert_eq!(fs::read_dir(w.0.join("new")).unwrap().count(), 1);
    }
}

#[test]
fn same_scope_fallback_roots_block_duplicate_packages() {
    let alternate = b"---\nname: alternate\ndescription: Test.\n---\n";
    let w = fixture();
    w.manifest("new/.agents/skills/team/review", alternate);
    recover(&w, "opencode", false, 2);
    recover(&w, "opencode", true, 2);
    assert!(!w.0.join("new/.opencode").exists());

    let w = archived("claude-code", "repo", "home/.claude/skills/review");
    w.manifest("home/.claude/skills/review", alternate);
    recover(&w, "opencode", true, 2);
    assert!(!w.0.join("home/.config").exists());
    w.manifest("codex/skills/alternate", HEADER);
    restore(&w, true, 2);
    assert!(!w.0.join("home/.agents").exists());
}

#[test]
fn collision_checks_use_the_target_clients_identity_rules() {
    let w = fixture();
    w.manifest(
        "new/.claude/skills/team/review",
        b"---\ndescription: No explicit name.\n---\n",
    );
    recover(&w, "claude-code", true, 2);
    assert!(!w.0.join("new/.claude/skills/review").exists());

    let w = fixture();
    w.manifest("new/.opencode/skills/other", HEADER);
    recover(&w, "opencode", true, 0);
    w.manifest("new/.claude/skills/other", HEADER);
    recover(&w, "claude-code", true, 2);
}

#[test]
fn linked_configuration_and_fallback_roots_cannot_redirect_recovery() {
    #[cfg(windows)]
    use common::link_dir;
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link_dir;
    let w = archived("codex", "repo", "home/.agents/skills/review");
    link_dir(w.0.join("standalone"), w.0.join("home/.config")).unwrap();
    recover(&w, "opencode", true, 3);
    assert_eq!(fs::read_dir(w.0.join("standalone")).unwrap().count(), 0);
    let w = fixture();
    link_dir(w.0.join("standalone"), w.0.join("new/.claude")).unwrap();
    recover(&w, "claude-code", true, 3);
    recover(&w, "opencode", true, 3);
    assert!(!w.0.join("new/.opencode").exists());
    assert_eq!(fs::read_dir(w.0.join("standalone")).unwrap().count(), 0);
}

#[test]
fn refuses_ambiguous_or_unsupported_invocations() {
    let w = fixture();
    w.run(&["restore", SAVED, "--apply"], 64);
    w.run(&["restore", SAVED, "--to", "hermes"], 64);
    w.run(
        &["restore", SAVED, "--to", "codex", "--apply", "--apply"],
        64,
    );
    w.run(&["restore", "--to", "codex"], 64);
}
