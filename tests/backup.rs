pub mod common;

use std::fs;
use std::process::Command;

use common::Workspace;
use serde_json::Value;
use sha2::{Digest, Sha256};

const SKILL: &str = "repo/.agents/skills/review";
const OUT: &str = "private/save-01";

fn workspace() -> Workspace {
    let w = Workspace::isolated();
    w.skill("repo");
    fs::create_dir(w.0.join("private")).unwrap();
    w
}

fn args<'a>(skill: &'a str, out: &'a str) -> Vec<&'a str> {
    vec![
        "backup", "--from", "codex", "--cwd", "repo", "--skill", skill, "--out", out,
    ]
}

fn apply(w: &Workspace, skill: &str, out: &str, code: i32) -> Value {
    let mut argv = args(skill, out);
    argv.extend(["--apply", "--format", "json"]);
    let result = w.run(&argv, code);
    let report: Value = serde_json::from_str(&result).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["command"], "backup");
    assert_eq!(report["mode"], "apply");
    assert_eq!(report["exit_code"], code);
    assert_eq!(report["status"] == "saved", code == 0);
    report
}

fn manifest(w: &Workspace) -> Value {
    let bytes = fs::read(w.0.join(OUT).join("manifest.json")).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Check releases"));
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn preview_counts_hidden_files_without_writing_or_disclosing_contents() {
    let w = workspace();
    let source = w.0.join(SKILL);
    let secret = b"PRIVATE CONTENT";
    fs::write(source.join(".env"), secret).unwrap();
    let mut argv = args(SKILL, OUT);
    let text = w.run(&argv, 0);
    assert!(text.contains("preview"));
    assert!(text.contains("unencrypted"));
    argv.extend(["--format", "json"]);
    let raw = w.run(&argv, 0);
    assert!(!raw.contains("PRIVATE CONTENT"));
    assert!(!raw.contains(".env"));
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(report["status"], "preview");
    assert!(report["manifest_sha256"].is_null());
    assert_eq!(report["file_count"], 2);
    let size = fs::metadata(source.join("SKILL.md")).unwrap().len();
    assert_eq!(report["bytes"], size + secret.len() as u64);
    assert_eq!(fs::read_dir(w.0.join("private")).unwrap().count(), 0);
    assert_eq!(fs::read(source.join(".env")).unwrap(), secret);
}

#[test]
fn explicit_backup_preserves_every_file_and_the_manifest_after_source_removal() {
    let w = workspace();
    let source = w.0.join(SKILL);
    let saved = w.0.join(OUT).join("files");
    let original = fs::read(source.join("SKILL.md")).unwrap();
    let big = vec![127u8; 4 * 1024 * 1024 + 129];
    for dir in ["scripts", "references"] {
        fs::create_dir(source.join(dir)).unwrap();
    }
    fs::write(source.join(".hidden"), b"abc").unwrap();
    fs::write(source.join("scripts/tool"), b"do not execute").unwrap();
    fs::write(source.join("references/sample.bin"), &big).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            source.join("scripts/tool"),
            fs::Permissions::from_mode(0o751),
        )
        .unwrap();
    }
    let report = apply(&w, SKILL, OUT, 0);
    let encoded = fs::read(w.0.join(OUT).join("manifest.json")).unwrap();
    let digest = format!("{:x}", Sha256::digest(encoded));
    assert_eq!(report["manifest_sha256"], digest);
    assert!(w.run(&["verify", OUT], 0).contains(&digest));
    assert_eq!(report["file_count"], 4);
    assert!(report["verified"].as_bool().unwrap());
    fs::rename(&source, w.0.join("offline")).unwrap();
    let data = manifest(&w);
    assert_eq!(data["schema_version"], 1);
    assert_eq!(data["agent"], "codex");
    assert_eq!(data["scope"], "project");
    assert_eq!(data["project_prefix"], "");
    assert_eq!(data["folder"], "review");
    assert_eq!(data["name"], "review");
    assert!(data["created_unix"].as_u64().unwrap() > 0);
    assert_eq!(data["files"].as_array().unwrap().len(), 4);
    assert_eq!(data["files"][0]["path"], ".hidden");
    assert_eq!(data["files"][0]["size"], 3);
    assert_eq!(
        data["files"][0]["sha256"],
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(fs::read(saved.join(".hidden")).unwrap(), b"abc");
    assert_eq!(fs::read(saved.join("SKILL.md")).unwrap(), original);
    assert_eq!(
        fs::read(saved.join("scripts/tool")).unwrap(),
        b"do not execute"
    );
    assert_eq!(fs::read(saved.join("references/sample.bin")).unwrap(), big);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(w.0.join(OUT)).unwrap().permissions().mode() & 0o077,
            0
        );
        assert_eq!(
            fs::metadata(saved.join("scripts/tool"))
                .unwrap()
                .permissions()
                .mode()
                & 0o111,
            0o111
        );
        assert_eq!(data["files"][3]["executable"], 0o111);
    }
}

#[test]
fn exact_selection_preserves_project_depth_and_personal_scope() {
    let w = workspace();
    w.skill("repo/src");
    w.skill("home");
    let mut argv = args("repo/src/.agents/skills/review", OUT);
    argv[4] = "repo/src";
    argv.push("--apply");
    assert!(w.run(&argv, 0).contains("saved"));
    assert_eq!(manifest(&w)["project_prefix"], "src");
    let personal = "private/user-copy";
    apply(&w, "home/.agents/skills/review", personal, 0);
    let bytes = fs::read(w.0.join(personal).join("manifest.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["scope"],
        "user"
    );
}

#[test]
fn existing_destinations_and_unrelated_packages_are_untouched() {
    let w = workspace();
    w.skill("foreign");
    apply(&w, "foreign/.agents/skills/review", OUT, 3);
    assert!(!w.0.join(OUT).exists());
    fs::create_dir(w.0.join(OUT)).unwrap();
    apply(&w, SKILL, OUT, 2);
    assert_eq!(fs::read_dir(w.0.join(OUT)).unwrap().count(), 0);
    fs::write(w.0.join(OUT).join("original"), b"keep").unwrap();
    apply(&w, SKILL, OUT, 2);
    assert_eq!(fs::read(w.0.join(OUT).join("original")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(w.0.join("private")).unwrap().count(), 1);
}

#[test]
fn rejects_overlap_repositories_skill_roots_and_nonportable_names() {
    let w = workspace();
    w.skill("home");
    for client in [".kiro", ".cline", ".junie"] {
        let root = format!("home/{client}/skills");
        fs::create_dir_all(w.0.join(&root)).unwrap();
        let result = apply(&w, SKILL, &format!("{root}/save"), 3);
        assert_eq!(result["reason"], "unsafe_destination");
        assert_eq!(fs::read_dir(w.0.join(root)).unwrap().count(), 0);
    }
    for dest in [
        "repo/save",
        "repo/.agents/skills/review/save",
        "home/.agents/skills/save",
        "private/NUL.txt",
        "missing/out",
    ] {
        apply(&w, SKILL, dest, 3);
        assert!(!w.0.join(dest).exists());
    }
    fs::create_dir(w.0.join(SKILL).join(".git")).unwrap();
    apply(&w, SKILL, OUT, 3);
    assert!(!w.0.join(OUT).exists());
}

#[test]
fn concurrent_writers_publish_at_most_one_complete_package() {
    let w = workspace();
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_priene"))
            .current_dir(&w.0)
            .env("HOME", w.0.join("home"))
            .env("USERPROFILE", w.0.join("home"))
            .env("CODEX_HOME", w.0.join("codex"))
            .args(args(SKILL, OUT))
            .arg("--apply")
            .spawn()
            .unwrap()
    };
    let mut first = start();
    let mut second = start();
    let mut codes = [first.wait().unwrap().code(), second.wait().unwrap().code()];
    codes.sort();
    assert_eq!(codes, [Some(0), Some(2)]);
    assert_eq!(manifest(&w)["files"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_dir(w.0.join("private")).unwrap().count(), 1);
}

#[test]
fn requires_a_deliberate_selection_and_rejects_repeated_apply() {
    let w = workspace();
    w.run(&["backup", "--apply"], 64);
    let mut argv = args(SKILL, OUT);
    argv.extend(["--apply", "--apply"]);
    w.run(&argv, 64);
    w.run(&["explain", "review", "--apply"], 64);
    let mut missing_out = args(SKILL, "--apply");
    missing_out.push("--apply");
    w.run(&missing_out, 64);
    assert!(!w.0.join(OUT).exists());
}

#[test]
fn hidden_repository_contents_cannot_be_selected_as_a_skill() {
    let w = workspace();
    let hidden = "repo/.agents/skills/.git/review";
    w.manifest(hidden, b"---\nname: review\ndescription: Test.\n---\n");
    apply(&w, hidden, OUT, 3);
    assert!(!w.0.join(OUT).exists());
}

#[cfg(unix)]
#[test]
fn case_collisions_and_shared_parents_fail_before_staging() {
    use std::os::unix::fs::PermissionsExt;

    let w = workspace();
    let parent = w.0.join("private");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(apply(&w, SKILL, OUT, 3)["reason"], "shared_parent");
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    let source = w.0.join(SKILL);
    fs::write(source.join("readme"), b"a").unwrap();
    if !source.join("README").exists() {
        fs::write(source.join("README"), b"b").unwrap();
        assert_eq!(apply(&w, SKILL, OUT, 3)["reason"], "name_collision");
    }
    assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
}

#[test]
fn refuses_linked_inputs_and_output_parents() {
    let w = workspace();
    let link = w.0.join("alias");
    #[cfg(windows)]
    use common::link_dir;
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link_dir;
    link_dir(w.0.join("private"), &link).unwrap();
    apply(&w, SKILL, "alias/save", 3);
    link_dir(w.0.join("standalone"), w.0.join(SKILL).join("link")).unwrap();
    apply(&w, SKILL, OUT, 3);
    assert_eq!(fs::read_dir(w.0.join("private")).unwrap().count(), 0);
}
