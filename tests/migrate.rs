pub mod common;

use common::Workspace;
use serde_json::{Value, json};
use std::fs;

const PREVIEW: &[&str] = &[
    "migrate",
    "--from",
    "claude-code",
    "--to",
    "codex",
    "--cwd",
    "repo",
    "--preview",
];

fn report(w: &Workspace, args: &[&str], code: i32) -> Value {
    let mut args = args.to_vec();
    args.extend(["--format", "json"]);
    let raw = w.run(&args, code);
    assert_eq!(raw, w.run(&args, code));
    let doc: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(doc["command"], "migrate");
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["mode"], "read_only");
    assert_eq!(doc["activation_checked"], false);
    assert_eq!(doc["exit_code"], code);
    doc
}

#[test]
fn preview_counts_packages_and_preserves_every_copy() {
    let w = Workspace::isolated();
    for id in ["deploy", "review", "writer"] {
        let contents = format!("---\nname: {id}\ndescription: Test.\n---\n");
        w.manifest(&format!("repo/.claude/skills/{id}"), contents.as_bytes());
        if id != "writer" {
            w.manifest(&format!("repo/.agents/skills/{id}"), contents.as_bytes());
        }
    }
    let helper = w.0.join("repo/.claude/skills/deploy/.secret");
    fs::write(&helper, "never print this").unwrap();
    let doc = report(&w, PREVIEW, 2);
    assert_eq!(doc["status"], "conflict");
    assert_eq!(
        doc["summary"],
        json!({"total":3, "available":1, "source_only":1, "conflicts":1, "incomplete":0, "review":0})
    );
    assert_eq!(doc["rows"][0]["reasons"][0], "content_mismatch");
    assert!(!doc.to_string().contains(".secret"));
    let mut args = PREVIEW.to_vec();
    args.push("--files");
    let detailed = report(&w, &args, 2);
    assert_eq!(detailed["rows"][0]["files"][0]["path"], ".secret");
    assert!(!detailed.to_string().contains("never print this"));
    let text = w.run(PREVIEW, 2);
    assert!(text.contains("Migration preview") && text.contains("No files changed."));
    assert!(text.contains("1 available") && text.contains("1 source only"));
    assert_eq!(fs::read_to_string(helper).unwrap(), "never print this");
    assert!(!w.0.join("repo/.agents/skills/writer").exists());
    assert!(!w.0.join("repo/.agents/skills/deploy/.secret").exists());
}

#[test]
fn review_flags_are_advisory_and_never_disclose_or_execute_instructions() {
    let w = Workspace::isolated();
    w.manifest("repo/.claude/skills/private", b"---\ndescription: Private instructions.\ncompatibility: private runtime\nallowed-tools: sensitive-tool\n---\n${CLAUDE_SKILL_DIR} $CLAUDE_PLUGIN_ROOT\n!echo secret > touched\n");
    let doc = report(&w, PREVIEW, 0);
    assert_eq!(doc["status"], "complete");
    assert_eq!(doc["summary"]["review"], 1);
    assert_eq!(doc["summary"]["source_only"], 1);
    assert_eq!(doc["next_step"]["action"], "review_compatibility");
    let hints = doc["rows"][0]["review"].as_array().unwrap();
    for code in [
        "target_id_missing",
        "compatibility_declared",
        "tools_declared",
        "claude_skill_dir",
        "claude_plugin_root",
    ] {
        assert!(hints.contains(&json!(code)), "{hints:?}");
    }
    let text = w.run(PREVIEW, 0);
    assert!(text.contains("1 needs review"));
    assert!(text.contains("1 source package\n"));
    for output in [text, doc.to_string()] {
        for private in [
            "private runtime",
            "sensitive-tool",
            "Private instructions",
            "secret",
            "touched",
        ] {
            assert!(!output.contains(private));
        }
    }
    assert!(!w.0.join("touched").exists());
    assert!(!w.0.join("repo/.agents").exists());
}

#[test]
fn an_incomplete_target_never_yields_a_missing_package_or_green_light() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.claude/skills/local",
        b"---\nname: local\ndescription: Test.\n---\n",
    );
    fs::write(w.0.join("repo/.agents"), "blocked").unwrap();
    let doc = report(&w, PREVIEW, 3);
    assert_eq!(doc["status"], "incomplete");
    assert_eq!(doc["summary"]["incomplete"], 1);
    assert_eq!(doc["summary"]["source_only"], 0);
    assert_eq!(doc["next_step"]["action"], "review_warnings");
    assert_eq!(doc["warnings"][0]["side"], "target");
}

#[test]
fn directory_and_json_profiles_predict_changes_in_identity_and_scope() {
    let w = Workspace::isolated();
    w.skill("repo");
    w.manifest(
        "repo/.agents/skills/alias",
        b"---\nname: real\ndescription: Test.\n---\n$CODEX_HOME",
    );
    fs::write(
        w.0.join("profile.json"),
        r#"{"schema_version":1,"name":"local","user":[".local/skills"],"identity":"folder"}"#,
    )
    .unwrap();
    let doc = report(
        &w,
        &[
            "migrate",
            "--preview",
            "--from",
            "codex",
            "--to-profile",
            "profile.json",
            "--cwd",
            "repo",
        ],
        0,
    );
    assert_eq!(doc["summary"]["review"], 2);
    let row = &doc["rows"][0];
    for code in ["target_id_change", "target_scope_unavailable", "codex_home"] {
        assert!(row["review"].as_array().unwrap().contains(&json!(code)));
    }
    let custom = report(
        &w,
        &[
            "migrate",
            "--preview",
            "--from-dir",
            "repo/.agents/skills",
            "--to-dir",
            "standalone",
        ],
        0,
    );
    assert_eq!(custom["summary"]["source_only"], 2);
    assert_eq!(custom["rows"][1]["review"], json!(["scope_unverified"]));
}

#[test]
fn shared_packages_count_once_and_native_variables_are_not_flagged() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.agents/skills/review",
        b"---\nname: review\ndescription: Test.\n---\n$CODEX_HOME $CLAUDE_SKILL_DIRECTORY",
    );
    let doc = report(
        &w,
        &[
            "migrate",
            "--from",
            "opencode",
            "--to",
            "codex",
            "--cwd",
            "repo",
            "--preview",
        ],
        0,
    );
    assert_eq!(doc["summary"]["available"], 1);
    assert_eq!(doc["summary"]["review"], 0);
    assert_eq!(doc["rows"][0]["status"], "shared");
}

#[test]
fn a_projected_id_collision_cannot_be_reported_as_a_simple_copy() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.opencode/skills/alias",
        b"---\nname: review\ndescription: Original.\n---\n",
    );
    w.manifest(
        "standalone/different",
        b"---\nname: review\ndescription: Other.\n---\n",
    );
    let doc = report(
        &w,
        &[
            "migrate",
            "--preview",
            "--from",
            "opencode",
            "--to-dir",
            "standalone",
            "--cwd",
            "repo",
        ],
        2,
    );
    assert_eq!(doc["summary"]["conflicts"], 1);
    assert_eq!(doc["rows"][0]["reasons"], json!(["id_mismatch"]));
    assert_eq!(doc["rows"][0]["targets"][0], "custom:/different");
}

#[test]
fn preview_limits_manifest_reads_even_for_source_only_packages() {
    let w = Workspace::isolated();
    let skill = "repo/.claude/skills/large";
    w.manifest(skill, b"---\nname: large\ndescription: Test.\n---\n");
    fs::OpenOptions::new()
        .write(true)
        .open(w.0.join(skill).join("SKILL.md"))
        .unwrap()
        .set_len(1024 * 1024 + 1)
        .unwrap();
    let doc = report(&w, PREVIEW, 3);
    assert_eq!(doc["summary"]["incomplete"], 1);
    assert_eq!(doc["warnings"][0]["reason"], "limit_reached");
}

#[test]
fn migrate_requires_an_explicit_preview_and_has_no_write_mode() {
    let w = Workspace::isolated();
    assert!(w.run(&["--help"], 0).contains("migrate --preview"));
    w.run(&PREVIEW[..PREVIEW.len() - 1], 64);
    for extra in [
        &["--apply"][..],
        &["--preview"],
        &["--files", "--files"],
        &["--out", "report.json"],
    ] {
        let mut args = PREVIEW.to_vec();
        args.extend(extra);
        w.run(&args, 64);
    }
    w.run(
        &[
            "compare",
            "--from",
            "codex",
            "--to",
            "opencode",
            "--preview",
        ],
        64,
    );
    assert!(!w.0.join("report.json").exists());
}

#[test]
fn two_distinct_source_ids_can_collide_under_the_target_rule() {
    let w = Workspace::isolated();
    for alias in ["a", "b"] {
        w.manifest(
            &format!("repo/.opencode/skills/{alias}"),
            b"---\nname: review\ndescription: Test.\n---\n",
        );
    }
    let doc = report(
        &w,
        &[
            "migrate",
            "--preview",
            "--from",
            "opencode",
            "--to",
            "codex",
            "--cwd",
            "repo",
        ],
        2,
    );
    assert_eq!(doc["summary"]["conflicts"], 2);
    for row in doc["rows"].as_array().unwrap() {
        assert_eq!(row["reasons"][0], "projected_id_collision");
    }
}

#[test]
fn an_empty_collection_is_zero_packages_and_keeps_the_client_caveat() {
    let w = Workspace::isolated();
    let doc = report(
        &w,
        &[
            "migrate",
            "--preview",
            "--from",
            "orca",
            "--to",
            "claude-code",
            "--cwd",
            "repo",
        ],
        0,
    );
    assert_eq!(doc["summary"]["total"], 0);
    assert_eq!(doc["limitations"][0], "orca_shared_only");
    assert_eq!(doc["next_step"]["action"], "verify_location");
}

#[test]
fn malformed_body_is_incomplete_only_when_reviewing_instructions() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.claude/skills/review",
        b"---\nname: review\ndescription: Test.\n---\n\xff",
    );
    let doc = report(&w, PREVIEW, 3);
    assert_eq!(doc["warnings"][0]["reason"], "invalid_utf8");
    assert_eq!(doc["summary"]["source_only"], 0);
    assert!(
        w.run(
            &[
                "compare",
                "--from",
                "claude-code",
                "--to",
                "codex",
                "--cwd",
                "repo"
            ],
            0
        )
        .contains("source_only review")
    );
}

#[test]
fn a_preview_never_follows_a_link_to_an_external_package() {
    let w = Workspace::isolated();
    w.manifest(
        "standalone/secret",
        b"---\nname: hidden-client\ndescription: Test.\n---\n",
    );
    let root = w.0.join("repo/.claude/skills");
    fs::create_dir_all(&root).unwrap();
    #[cfg(windows)]
    common::link_dir(w.0.join("standalone/secret"), root.join("alias")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(w.0.join("standalone/secret"), root.join("alias")).unwrap();
    let doc = report(&w, PREVIEW, 3);
    assert_eq!(doc["warnings"][0]["reason"], "link_skipped");
    assert_eq!(doc["summary"]["total"], 0);
    assert!(!doc.to_string().contains("hidden-client"));
}

#[test]
fn discovery_does_not_enter_git_metadata_under_an_alternate_spelling() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.claude/skills/.GIT/internal",
        b"---\nname: internal\ndescription: Test.\n---\n",
    );
    assert_eq!(report(&w, PREVIEW, 0)["summary"]["total"], 0);
}

#[test]
fn demo_uses_a_disposable_project_instead_of_the_actual_workspace_or_home() {
    let w = Workspace::isolated();
    for path in [
        ".claude/skills/local-only",
        "home/.agents/skills/local-only",
        "codex/skills/local-only",
    ] {
        w.manifest(path, b"---\nname: local-only\ndescription: Hidden.\n---\n");
    }
    let scratch = w.0.join("scratch");
    fs::create_dir(&scratch).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_priene"))
        .current_dir(&w.0)
        .arg("demo")
        .env("HOME", w.0.join("home"))
        .env("USERPROFILE", w.0.join("home"))
        .env("CODEX_HOME", w.0.join("codex"))
        .env("TEMP", &scratch)
        .env("TMP", &scratch)
        .env("TMPDIR", &scratch)
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Sample project"));
    assert!(text.contains("1 available  1 source only  1 conflict  0 incomplete"));
    assert!(text.contains("modified scripts/render.py"));
    assert!(text.contains("claude_skill_dir"));
    assert!(text.contains("No files changed."));
    assert!(!text.contains("local-only"));
    assert!(!text.contains(w.0.to_string_lossy().as_ref()));
    assert_eq!(fs::read_dir(scratch).unwrap().count(), 0);
    assert!(!w.0.join(".agents").exists());
    assert_eq!(fs::read_dir(w.0.join(".claude/skills")).unwrap().count(), 1);
    assert!(w.run(&["--help"], 0).contains("priene demo"));
    for flag in ["--apply", "--cwd", "--from", "--out", "--format"] {
        w.run(&["demo", flag, "repo"], 64);
    }
}
