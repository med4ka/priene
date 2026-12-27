//! Each command runs outside the developer's home and uses disposable skill roots.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "priene test {} {}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        for dir in ["home", "repo/.git", "repo/src", "standalone"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        Self(root)
    }

    fn manifest(&self, folder: &str, bytes: &[u8]) {
        let path = self.0.join(folder);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("SKILL.md"), bytes).unwrap();
    }

    fn skill(&self, root: &str) {
        self.manifest(
            &format!("{root}/.agents/skills/review"),
            b"---\nname: review\ndescription: Check releases.\n---\n",
        );
    }

    fn run(&self, args: &[&str], code: i32) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_priene"))
            .current_dir(&self.0)
            .args(args)
            .env("HOME", self.0.join("home"))
            .env("USERPROFILE", self.0.join("home"))
            .env("CODEX_HOME", self.0.join("codex"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(!text.contains(self.0.to_string_lossy().as_ref()));
        if code == 64 {
            assert!(text.is_empty());
            assert!(!output.stderr.is_empty());
        }
        text
    }

    fn explain(&self, cwd: &str, code: i32) -> String {
        self.run(&["explain", "review", "--cwd", cwd], code)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn a_subdirectory_inherits_skills_up_to_the_nearest_repository() {
    let w = Workspace::new();
    w.skill(".");
    w.skill("repo");
    let text = w.explain("repo/src", 0);
    assert!(text.contains("found"));
    assert!(text.contains("repo:/.agents/skills/review/SKILL.md"));
}

#[test]
fn a_worktree_file_stops_the_search_even_inside_another_repository() {
    let w = Workspace::new();
    w.skill("repo");
    fs::write(w.0.join("repo/src/.git"), "gitdir: ../.git/worktrees/x").unwrap();
    assert!(w.explain("repo/src", 1).contains("not_found"));
}

#[test]
fn a_parent_never_searches_child_projects() {
    let w = Workspace::new();
    w.skill("repo");
    let text = w.run(&["explain", "review"], 1);
    assert!(text.contains("cwd_only"));
    assert!(!text.contains("repo/"));
}

#[test]
fn standalone_folders_do_not_inherit_unrelated_ancestors() {
    let w = Workspace::new();
    w.skill(".");
    w.explain("standalone", 1);
    w.skill("standalone");
    assert!(w.explain("standalone", 0).contains("cwd:/"));
}

#[test]
fn user_skills_are_visible_from_a_project_without_creating_local_state() {
    let w = Workspace::new();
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
    let w = Workspace::new();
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
    let w = Workspace::new();
    w.skill("home");
    let text = w.explain("home", 0);
    assert_eq!(text.matches("review/SKILL.md").count(), 1);
}

#[test]
fn handles_spaces_unicode_bom_and_multiline_yaml() {
    let w = Workspace::new();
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
    let w = Workspace::new();
    w.manifest(
        "repo/.agents/skills/other",
        b"---\nname: other\ndescription: review\n---\nname: review\n",
    );
    w.explain("repo", 1);
    w.run(&["explain", "Other", "--cwd", "repo"], 1);
}

#[test]
fn invalid_search_root_cannot_hide_a_visible_match() {
    let w = Workspace::new();
    w.skill("home");
    fs::write(w.0.join("repo/.agents"), "not a directory").unwrap();
    let report = w.explain("repo", 3);
    assert!(report.contains("incomplete"));
    assert!(report.contains("user:/.agents/skills/review/SKILL.md"));
}

#[test]
fn invalid_and_oversized_headers_are_incomplete() {
    let w = Workspace::new();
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
    let w = Workspace::new();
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
    let w = Workspace::new();
    w.skill("foreign");
    link_dir(&w.0.join("foreign/.agents"), &w.0.join("repo/.agents"));
    let text = w.explain("repo", 3);
    assert!(text.contains("link_skipped"));
    assert!(!text.contains("review/SKILL.md"));
}

#[test]
fn option_values_and_empty_locations_are_validated() {
    let w = Workspace::new();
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
    w.run(&["explain", "review", "--format", "json"], 64);
    w.run(&["explain", "bad\nname"], 64);
}

#[test]
fn a_query_is_not_a_path_and_cannot_disclose_the_home_directory() {
    let w = Workspace::new();
    let name = w.0.join("home").to_string_lossy().into_owned();
    w.run(&["explain", &name], 64);
}

#[test]
fn reports_the_depth_limit_instead_of_declaring_absence() {
    let w = Workspace::new();
    w.manifest(
        "repo/.agents/skills/a/b/c/d/e/f/g/h/i",
        b"---\nname: review\ndescription: Test.\n---\n",
    );
    assert!(w.explain("repo", 3).contains("limit_reached"));
}

#[test]
fn warnings_do_not_discard_a_readable_name() {
    let w = Workspace::new();
    w.manifest("repo/.agents/skills/alias", b"---\nname: review\n---\n");
    let report = w.explain("repo", 0);
    assert!(report.contains("directory_mismatch"));
    assert!(report.contains("invalid_description"));
}

#[test]
fn an_incomplete_nested_match_is_reported_separately() {
    let w = Workspace::new();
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
    let w = Workspace::new();
    fs::create_dir(w.0.join("repo/bad\nname")).unwrap();
    w.explain("repo/bad\nname", 64);
}

#[cfg(unix)]
#[test]
fn a_manifest_symlink_does_not_load_external_metadata() {
    let w = Workspace::new();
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
