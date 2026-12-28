pub mod common;

use std::fs;

use common::Workspace;

fn package(w: &Workspace, folder: &str, name: &str) {
    let header = format!("---\nname: {name}\ndescription: Test.\n---\n");
    w.manifest(&format!("{folder}/{name}"), header.as_bytes());
}

fn compare(w: &Workspace, from: &str, to: &str, code: i32) -> String {
    w.run(
        &["compare", "--from", from, "--to", to, "--cwd", "repo"],
        code,
    )
}

#[test]
fn claude_only_skills_are_preserved_and_hidden_script_changes_conflict() {
    let w = Workspace::isolated();
    for root in ["repo/.claude/skills", "repo/.agents/skills"] {
        package(&w, root, "same");
        package(&w, root, "review");
        fs::write(w.0.join(root).join("review/.local"), root).unwrap();
    }
    package(&w, "repo/.claude/skills", "private");
    let text = compare(&w, "claude-code", "codex", 2);
    assert!(text.contains("1 source only"));
    assert!(text.contains("1 identical"));
    assert!(text.contains("1 conflict"));
    assert!(text.contains("source_only private"));
    assert!(text.contains("identical same"));
    assert!(text.contains("conflict review"));
    assert!(text.contains("repo:/.claude/skills/review"));
    assert!(text.contains("repo:/.agents/skills/review"));
    assert!(!w.0.join("repo/.agents/skills/private").exists());
}

#[test]
fn a_shared_folder_and_an_opencode_private_package_have_different_outcomes() {
    let w = Workspace::isolated();
    w.skill("repo");
    package(&w, "repo/.opencode/skills", "local");
    let text = compare(&w, "opencode", "codex", 0);
    assert!(text.contains("shared review"));
    assert!(text.contains("source_only local"));
    assert!(!compare(&w, "codex", "opencode", 0).contains("source_only local"));
}

#[test]
fn a_second_target_copy_is_ambiguous_even_when_one_is_shared() {
    let w = Workspace::isolated();
    w.skill("repo");
    package(&w, "codex/skills", "review");
    assert!(compare(&w, "antigravity", "codex", 2).contains("conflict review"));
}

#[test]
fn missing_or_blocked_target_evidence_does_not_claim_absence() {
    let w = Workspace::isolated();
    package(&w, "repo/.claude/skills", "local");
    fs::write(w.0.join("repo/.agents"), "not a folder").unwrap();
    let text = compare(&w, "claude-code", "codex", 3);
    assert!(text.contains("incomplete local"));
    assert!(!text.contains("source_only"));
}

#[test]
fn a_user_package_cannot_silently_replace_a_project_package() {
    let w = Workspace::isolated();
    package(&w, "repo/.claude/skills", "local");
    package(&w, "home/.agents/skills", "local");
    assert!(compare(&w, "claude-code", "codex", 2).contains("conflict local"));
}

#[test]
fn supports_unregistered_tools_through_explicit_roots() {
    let w = Workspace::isolated();
    package(&w, "custom agent/skills", "migrate");
    fs::create_dir(w.0.join("other")).unwrap();
    let text = w.run(
        &[
            "compare",
            "--from-dir",
            "custom agent/skills",
            "--to-dir",
            "other",
        ],
        0,
    );
    assert!(text.contains("source_only migrate"));
    assert!(!text.contains("custom agent/skills"));
    assert!(!w.0.join("other/migrate").exists());
}

#[test]
fn comparison_rejects_ambiguous_invocations() {
    let w = Workspace::isolated();
    w.run(&["compare", "--from", "unknown", "--to", "codex"], 64);
    w.run(&["compare", "--from", "claude-code"], 64);
    w.run(&["compare", "--from", "codex", "--to", "codex"], 64);
}

#[test]
fn orca_reports_shared_locations_only() {
    let w = Workspace::isolated();
    w.skill("repo");
    package(&w, "repo/.claude/skills", "hidden");
    let text = compare(&w, "orca", "codex", 0);
    assert!(text.contains("shared review"));
    assert!(text.contains("shared folders only"));
    assert!(!text.contains("hidden"));
}

#[test]
fn a_companion_missing_from_one_side_prevents_an_identical_result() {
    let w = Workspace::isolated();
    w.skill("repo");
    let source = w.0.join("repo/.agents/skills/review");
    let target = w.0.join("repo/.claude/skills/review");
    fs::create_dir_all(&target).unwrap();
    fs::copy(source.join("SKILL.md"), target.join("SKILL.md")).unwrap();
    fs::write(source.join("helper.txt"), "private input").unwrap();
    let text = compare(&w, "codex", "claude-code", 2);
    assert!(text.contains("conflict review"));
    assert!(!text.contains("private input"));
}

#[test]
fn invalid_yaml_in_the_destination_does_not_prove_a_source_only_package() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.manifest("repo/.claude/skills/review", b"---\nname: [\n---\n");
    let text = compare(&w, "codex", "claude-code", 3);
    assert!(text.contains("incomplete review"));
    assert!(text.contains("invalid_yaml"));
}

#[test]
fn ambiguous_source_copies_need_review_even_with_an_empty_target() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.skill("home");
    let text = compare(&w, "codex", "claude-code", 2);
    assert_eq!(text.matches("conflict review").count(), 2);
}

#[test]
fn a_copy_at_the_repository_root_has_broader_scope_than_a_subproject() {
    let w = Workspace::isolated();
    package(&w, "repo/src/.claude/skills", "review");
    package(&w, "repo/.agents/skills", "review");
    let args = [
        "compare",
        "--from",
        "claude-code",
        "--to",
        "codex",
        "--cwd",
        "repo/src",
    ];
    assert!(w.run(&args, 2).contains("conflict review"));
}

#[test]
fn claude_can_fall_back_to_the_directory_when_the_name_is_missing() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.claude/skills/review",
        b"---\ndescription: Test.\n---\n",
    );
    assert!(compare(&w, "claude-code", "codex", 0).contains("source_only review"));
}

#[cfg(unix)]
#[test]
fn an_unreadable_manifest_prevents_a_definite_absence_claim() {
    use std::os::unix::fs::PermissionsExt;

    let w = Workspace::isolated();
    package(&w, "repo/.claude/skills", "review");
    w.skill("repo");
    let file = w.0.join("repo/.agents/skills/review/SKILL.md");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&file).is_ok() {
        // Privileged users can bypass mode bits even on an unreadable file.
        return;
    }
    let text = compare(&w, "claude-code", "codex", 3);
    assert!(text.contains("incomplete review"));
    assert!(text.contains("unreadable"));
}

#[cfg(unix)]
#[test]
fn a_linked_helper_blocks_a_byte_for_byte_match() {
    let w = Workspace::isolated();
    package(&w, "repo/.claude/skills", "review");
    package(&w, "repo/.agents/skills", "review");
    let link = w.0.join("repo/.agents/skills/review/helper");
    std::os::unix::fs::symlink(w.0.join("standalone"), link).unwrap();
    let text = compare(&w, "claude-code", "codex", 3);
    assert!(text.contains("incomplete review"));
    assert!(text.contains("link_skipped"));
}
