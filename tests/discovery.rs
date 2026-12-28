pub mod common;

use std::fs;
use std::path::Path;

use common::Workspace;

#[test]
fn a_subdirectory_inherits_skills_up_to_the_nearest_repository() {
    let w = Workspace::isolated();
    w.skill(".");
    w.skill("repo");
    let text = w.explain("repo/src", 0);
    assert!(text.contains("found"));
    assert!(text.contains("repo:/.agents/skills/review/SKILL.md"));
}

#[test]
fn a_worktree_file_stops_the_search_even_inside_another_repository() {
    let w = Workspace::isolated();
    w.skill("repo");
    fs::write(w.0.join("repo/src/.git"), "gitdir: ../.git/worktrees/x").unwrap();
    assert!(w.explain("repo/src", 1).contains("not_found"));
}

#[test]
fn a_parent_never_searches_child_projects() {
    let w = Workspace::isolated();
    w.skill("repo");
    let text = w.run(&["explain", "review"], 1);
    assert!(text.contains("cwd_only"));
    assert!(!text.contains("repo/"));
}

#[test]
fn standalone_folders_do_not_inherit_unrelated_ancestors() {
    let w = Workspace::isolated();
    w.skill(".");
    w.explain("standalone", 1);
    w.skill("standalone");
    assert!(w.explain("standalone", 0).contains("cwd:/"));
}

#[test]
fn parent_segments_do_not_inherit_a_sibling_repository() {
    let w = Workspace::isolated();
    w.skill("repo");
    let report = w.explain("repo/../standalone", 1);
    assert!(report.contains("cwd_only"));
    assert!(!report.contains("repo:/"));
}

#[test]
fn parent_segments_do_not_inherit_skills_from_a_departed_subfolder() {
    let w = Workspace::isolated();
    w.skill("repo/src");
    fs::create_dir(w.0.join("repo/docs")).unwrap();
    w.skill("repo");
    let report = w.explain("repo/src/../docs", 0);
    assert!(report.contains("repo:/docs/.agents/skills"));
    assert!(!report.contains("repo:/src"));
}

#[cfg(unix)]
#[test]
fn parent_segments_do_not_hide_a_linked_ancestor() {
    let w = Workspace::isolated();
    link_dir(&w.0.join("repo"), &w.0.join("redirect"));
    w.explain("redirect/../standalone", 64);
}

#[test]
fn user_skills_are_visible_from_a_project_without_creating_local_state() {
    let w = Workspace::isolated();
    w.skill("home");
    assert!(
        w.explain("repo", 0)
            .contains("user:/.agents/skills/review/SKILL.md")
    );
    assert!(!w.0.join("repo/.agents").exists());
    assert!(!w.0.join("codex").exists());
}

#[test]
fn configured_codex_home_is_a_distinct_source() {
    let w = Workspace::isolated();
    w.manifest(
        "codex/skills/review",
        b"---\nname: review\ndescription: Test.\n---\n",
    );
    assert!(
        w.explain("repo", 0)
            .contains("codex:/skills/review/SKILL.md")
    );
    w.skill("repo");
    assert!(w.explain("repo", 2).contains("multiple"));
}

#[test]
fn overlapping_user_and_project_paths_count_once() {
    let w = Workspace::isolated();
    w.skill("home");
    let text = w.explain("home", 0);
    assert_eq!(text.matches("review/SKILL.md").count(), 1);
}

#[test]
fn handles_spaces_unicode_bom_and_multiline_yaml() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/Üji kode/.agents/skills/group/review",
        b"\xef\xbb\xbf---\r\nname: 'review'\r\ndescription: >\r\n  Read changes.\r\n---\r\n\xff",
    );
    assert!(
        w.explain("repo/Üji kode", 0)
            .contains("group/review/SKILL.md")
    );
}

#[test]
fn descriptions_and_body_text_are_not_identifiers() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.agents/skills/other",
        b"---\nname: other\ndescription: review\n---\nname: review\n",
    );
    w.explain("repo", 1);
    w.run(&["explain", "Other", "--cwd", "repo"], 1);
}

#[test]
fn invalid_search_root_cannot_hide_a_visible_match() {
    let w = Workspace::isolated();
    w.skill("home");
    fs::write(w.0.join("repo/.agents"), "not a directory").unwrap();
    let report = w.explain("repo", 3);
    assert!(report.contains("incomplete"));
    assert!(report.contains("user:/.agents/skills/review/SKILL.md"));
}

#[cfg(unix)]
#[test]
fn a_root_that_cannot_be_listed_is_marked_skipped() {
    use std::os::unix::fs::PermissionsExt;

    let w = Workspace::isolated();
    w.skill("repo");
    let root = w.0.join("repo/.agents/skills");
    let original = fs::metadata(&root).unwrap().permissions();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o111)).unwrap();
    // Privileged users can still list directories without read permission.
    let blocked = fs::read_dir(&root).is_err();
    let report = w.explain("repo", if blocked { 3 } else { 0 });
    fs::set_permissions(&root, original).unwrap();
    if blocked {
        assert!(report.contains("checked repo:/.agents/skills (skipped)"));
        assert!(report.contains("warning unreadable repo:/.agents/skills"));
    } else {
        assert!(report.contains("checked repo:/.agents/skills (read)"));
    }
}

#[test]
fn invalid_and_oversized_headers_are_incomplete() {
    let w = Workspace::isolated();
    let folder = "repo/.agents/skills/review";
    w.manifest(folder, b"---\nname: review\nname: other\n---\n");
    w.explain("repo", 3);
    w.manifest(
        folder,
        format!("---\nname: {}\n---", "x".repeat(65536)).as_bytes(),
    );
    assert!(w.explain("repo", 3).contains("limit_reached"));
}

#[test]
fn invalid_invocations_return_usage_errors() {
    let w = Workspace::isolated();
    w.explain("does-not-exist", 64);
    w.run(&["explain"], 64);
    w.run(&["explain", "review", "--cwd"], 64);
    w.run(&["explain", "review", "--apply"], 64);
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_dir(target, link).unwrap();
}

#[test]
fn linked_skill_roots_are_not_followed() {
    let w = Workspace::isolated();
    w.skill("foreign");
    link_dir(&w.0.join("foreign/.agents"), &w.0.join("repo/.agents"));
    let text = w.explain("repo", 3);
    assert!(text.contains("link_skipped"));
    assert!(!text.contains("review/SKILL.md"));
}

#[test]
fn option_values_and_empty_locations_are_validated() {
    let w = Workspace::isolated();
    w.run(
        &["explain", "review", "--format", "text", "--format", "text"],
        64,
    );
    w.run(
        &["explain", "review", "--agent", "codex", "--agent", "codex"],
        64,
    );
    w.run(&["explain", "review", "--cwd", ""], 64);
    w.run(&["explain", "review", "--agent", "other"], 64);
    w.run(&["explain", "review", "--format", "xml"], 64);
    w.run(&["explain", "bad\nname"], 64);
}

#[test]
fn a_query_is_not_a_path_and_cannot_disclose_the_home_directory() {
    let w = Workspace::isolated();
    let name = w.0.join("home").to_string_lossy().into_owned();
    w.run(&["explain", &name], 64);
}

#[test]
fn reports_the_depth_limit_instead_of_declaring_absence() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.agents/skills/a/b/c/d/e/f/g/h/i",
        b"---\nname: review\ndescription: Test.\n---\n",
    );
    assert!(w.explain("repo", 3).contains("limit_reached"));
}

#[test]
fn warnings_do_not_discard_a_readable_name() {
    let w = Workspace::isolated();
    w.manifest("repo/.agents/skills/alias", b"---\nname: review\n---\n");
    let report = w.explain("repo", 0);
    assert!(report.contains("directory_mismatch"));
    assert!(report.contains("invalid_description"));
}

#[test]
fn an_incomplete_nested_match_is_reported_separately() {
    let w = Workspace::isolated();
    w.manifest("repo/.agents/skills/other", b"---\nname: other\n---\n");
    w.manifest(
        "repo/.agents/skills/other/review",
        b"---\nname: review\n---\n",
    );
    assert!(w.explain("repo", 3).contains("nested_manifest"));
}

#[cfg(unix)]
#[test]
fn a_control_character_in_the_working_path_cannot_reach_the_terminal() {
    let w = Workspace::isolated();
    fs::create_dir(w.0.join("repo/bad\nname")).unwrap();
    w.explain("repo/bad\nname", 64);
}

#[cfg(unix)]
#[test]
fn a_manifest_symlink_does_not_load_external_metadata() {
    let w = Workspace::isolated();
    w.skill("foreign");
    let folder = w.0.join("repo/.agents/skills/test");
    fs::create_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink(
        w.0.join("foreign/.agents/skills/review/SKILL.md"),
        folder.join("SKILL.md"),
    )
    .unwrap();
    assert!(w.explain("repo", 3).contains("link_skipped"));
}
