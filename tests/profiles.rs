//! A profile describes a client's search locations. It never grants write access.

pub mod common;

use std::fs;
use std::process::Command;

use common::Workspace;
use serde_json::{Value, json};

const VALID: &[u8] = b"---\nname: review\ndescription: Check a release.\n---\n";
const PROFILE: &str = r#"{
    "schema_version":1, "name":"demo-agent",
    "project":[".demo/skills",".agents/skills"], "user":[".config/demo/skills"]
}"#;

fn report(w: &Workspace, args: &[&str], code: i32) -> Value {
    let mut argv = args.to_vec();
    argv.extend(["--format", "json"]);
    let text = w.run(&argv, code);
    assert_eq!(text.lines().count(), 1);
    let result: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(result["schema_version"], 1);
    assert_eq!(result["mode"], "read_only");
    assert_eq!(result["activation_checked"], false);
    assert_eq!(result["exit_code"], code);
    result
}

#[test]
fn profiles_can_share_a_directory_with_a_builtin_without_merging_their_scopes() {
    let w = Workspace::isolated();
    fs::write(w.0.join("client.json"), PROFILE).unwrap();
    w.skill("repo");
    w.manifest("repo/src/.demo/skills/review", VALID);
    w.manifest("home/.config/demo/skills/review", VALID);
    let mut args = [
        "list",
        "--agent",
        "codex",
        "--profile",
        "client.json",
        "--cwd",
        "repo/src",
    ];
    let list = report(&w, &args, 0);
    assert_eq!(list["profiles"][1]["agent"], "demo-agent");
    assert_eq!(
        list["rows"][0]["locations"]["codex"],
        json!(["repo:/.agents/skills/review"])
    );
    let expected = json!([
        "repo:/src/.demo/skills/review",
        "repo:/.agents/skills/review",
        "user:/.config/demo/skills/review"
    ]);
    assert_eq!(list["rows"][0]["locations"]["demo-agent"], expected);
    args[0] = "doctor";
    let doctor = report(&w, &args, 2);
    assert_eq!(
        doctor["duplicates"],
        json!([{"name":"review","agent":"demo-agent","paths":expected}])
    );
    assert!(w.run(&args, 2).contains("duplicate demo-agent"));
}

#[test]
fn profile_identity_and_candidate_hints_follow_the_configured_root_depth() {
    let w = Workspace::isolated();
    let profile = r#"{"schema_version":1,"name":"folder-id","identity":"folder","project":[".demo/local/skills"]}"#;
    fs::write(w.0.join("client.json"), profile).unwrap();
    let package = "repo/.demo/local/skills/publish";
    w.manifest(package, VALID);
    let args = [
        "explain",
        "publish",
        "--profile",
        "client.json",
        "--candidate",
        package,
    ];
    let outside = report(&w, &args, 1);
    assert_eq!(outside["candidate"]["reason"], "outside_scope");
    assert_eq!(outside["next_step"]["path"], "cwd:/repo");
    let inside = report(&w, &[&args[..], &["--cwd", "repo/src"]].concat(), 0);
    assert_eq!(inside["scope"], json!(["project"]));
    assert_eq!(
        inside["matches"],
        json!(["repo:/.demo/local/skills/publish/SKILL.md"])
    );
    assert_eq!(inside["candidate"]["reason"], "in_scope");
    assert_eq!(inside["agent"], "folder-id");
}

#[test]
fn profile_comparison_distinguishes_shared_packages_from_missing_and_conflicting_ones() {
    let w = Workspace::isolated();
    fs::write(w.0.join("source.json"), PROFILE).unwrap();
    fs::write(
        w.0.join("target.json"),
        r#"{"schema_version":1,"name":"target","project":[".agents/skills"]}"#,
    )
    .unwrap();
    w.skill("repo");
    let mut args = [
        "compare",
        "--from-profile",
        "source.json",
        "--to",
        "codex",
        "--cwd",
        "repo",
    ];
    let shared = report(&w, &args, 0);
    assert_eq!(shared["from"], "demo-agent");
    assert_eq!(shared["rows"][0]["status"], "shared");
    args[3] = "--to-profile";
    args[4] = "target.json";
    w.manifest(
        "repo/.demo/skills/other",
        b"---\nname: other\ndescription: Custom.\n---\n",
    );
    let missing = report(&w, &args, 0);
    assert_eq!(missing["to"], "target");
    assert_eq!(missing["rows"][0]["status"], "source_only");
    w.manifest(
        "repo/.agents/skills/other",
        b"---\nname: other\ndescription: Changed.\n---\n",
    );
    assert_eq!(report(&w, &args, 2)["status"], "conflict");
}

#[test]
fn project_only_profiles_work_without_a_home_and_never_search_above_git() {
    let w = Workspace::isolated();
    fs::write(
        w.0.join("client.json"),
        r#"{"schema_version":1,"name":"project-only","project":[".agents/skills"]}"#,
    )
    .unwrap();
    w.skill(".");
    let output = Command::new(env!("CARGO_BIN_EXE_priene"))
        .current_dir(&w.0)
        .args([
            "explain",
            "review",
            "--profile",
            "client.json",
            "--cwd",
            "repo/src",
            "--format",
            "json",
        ])
        .env_remove("HOME")
        .env_remove("USERPROFILE")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["status"], "not_found");
    assert_eq!(data["warnings"], json!([]));
}

#[test]
fn personal_only_profiles_do_not_invent_project_matches_or_spill_absolute_paths() {
    let w = Workspace::isolated();
    fs::write(
        w.0.join("client.json"),
        r#"{"schema_version":1,"name":"personal","user":[".agents/skills"]}"#,
    )
    .unwrap();
    w.skill("repo");
    w.skill("home");
    let args = [
        "explain",
        "review",
        "--profile",
        "client.json",
        "--cwd",
        "repo",
    ];
    let data = report(&w, &args, 0);
    assert_eq!(data["scope"], json!(["user"]));
    assert_eq!(
        data["matches"],
        json!(["user:/.agents/skills/review/SKILL.md"])
    );
    assert_eq!(data["checked"].as_array().unwrap().len(), 1);
}

#[test]
fn profiles_are_opt_in_and_cannot_overwrite_builtin_names_or_enable_writes() {
    let w = Workspace::isolated();
    fs::write(w.0.join("repo/priene.json"), PROFILE).unwrap();
    w.manifest("repo/.demo/skills/review", VALID);
    assert_eq!(
        report(&w, &["list", "--all", "--cwd", "repo"], 0)["rows"],
        json!([])
    );
    let file = "repo/priene.json";
    fs::write(
        w.0.join("other.json"),
        PROFILE.replace(".demo/skills", ".alt/skills"),
    )
    .unwrap();
    for args in [
        vec!["list", "--profile", file, "--profile", "other.json"],
        vec!["doctor", "--skills-dir", "repo", "--profile", file],
        vec!["explain", "review", "--agent", "codex", "--profile", file],
        vec![
            "compare",
            "--from-profile",
            file,
            "--to-profile",
            "other.json",
        ],
        vec![
            "backup",
            "--from-profile",
            file,
            "--skill",
            "repo/.demo/skills/review",
            "--out",
            "save",
            "--apply",
        ],
        vec!["restore", "save", "--to-profile", file, "--apply"],
        vec![
            "passport",
            "export",
            "--profile",
            file,
            "--out",
            "saved.json",
            "--apply",
        ],
    ] {
        w.run(&args, 64);
    }
    assert!(!w.0.join("saved.json").exists());
    assert!(!w.0.join("save").exists());
}

#[test]
fn malformed_or_unbounded_profiles_are_rejected_before_scanning() {
    let w = Workspace::isolated();
    let file = w.0.join("client.json");
    let mut invalid = vec![
        PROFILE.replace("demo-agent", "codex"),
        PROFILE.replace("demo-agent", "custom"),
        PROFILE.replace("demo-agent", "two names"),
        PROFILE.replace("demo-agent", "-option"),
        PROFILE.replace("demo-agent", "private/dir"),
        PROFILE.replace("demo-agent", &"a".repeat(65)),
        PROFILE.replace("\"schema_version\":1", "\"schema_version\":2"),
        PROFILE.replace("\"name\":", "\"run\":\"private-command\",\"name\":"),
        PROFILE.replace("\"name\":", "\"name\":\"duplicate\",\"name\":"),
        PROFILE.replace("\"name\":", "\"identity\":\"shell\",\"name\":"),
        PROFILE.replace(".demo/skills", ".agents/skills"),
        PROFILE.replace(".demo/skills", ".agents/skills/nested"),
        r#"{"name":"empty","schema_version":1}"#.into(),
        json!({"name":"many","schema_version":1,"project":(0..17).map(|i|format!(".x{i}/skills")).collect::<Vec<_>>()}).to_string(),
        format!("{PROFILE}{}", " ".repeat(16_385)),
        "not json".into(),
    ];
    for path in [
        "",
        ".",
        "..",
        "a/../skills",
        "/absolute",
        "//share/skills",
        "C:/skills",
        ".git/skills",
        "x//skills",
        "x/./skills",
        "x/skills/",
        "~/.demo/skills",
        "$HOME/skills",
        "%USERPROFILE%/skills",
        "x/*/skills",
        "x\\skills",
        "x/\n/skills",
        "NUL/skills",
    ] {
        invalid.push(json!({"name":"client","schema_version":1,"user":[path]}).to_string());
    }
    for bad in invalid {
        fs::write(&file, bad).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_priene"))
            .current_dir(&w.0)
            .args(["list", "--profile", "client.json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(64), "{out:?}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.to_lowercase().contains("profile"));
        assert!(!message.contains("private-command") && !message.contains(w.0.to_str().unwrap()));
        assert!(out.stdout.is_empty());
    }
    w.run(&["list", "--profile", "missing.json"], 64);
    w.run(&["list", "--profile", "repo"], 64);
}

#[test]
fn links_never_extend_a_profile_or_redirect_its_source() {
    let w = Workspace::isolated();
    fs::write(w.0.join("standalone/client.json"), PROFILE).unwrap();
    w.manifest("standalone/skills/review", VALID);
    let source = w.0.join("standalone");
    let link = w.0.join("repo/.demo");
    #[cfg(windows)]
    common::link_dir(&source, &link).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&source, &link).unwrap();
    w.run(&["list", "--profile", "repo/.demo/client.json"], 64);
    let data = report(
        &w,
        &[
            "list",
            "--profile",
            "standalone/client.json",
            "--cwd",
            "repo",
        ],
        3,
    );
    assert_eq!(data["warnings"][0]["side"], "demo-agent");
    assert_eq!(data["warnings"][0]["reason"], "link_skipped");
    assert_eq!(data["rows"], json!([]));
}

#[test]
fn profiles_accept_utf8_bom_but_never_positional_arrays() {
    let w = Workspace::isolated();
    let file = w.0.join("client.json");
    fs::write(&file, r#"[1,"demo",[".demo/skills"],[],"name"]"#).unwrap();
    w.run(&["doctor", "--profile", "client.json"], 64);
    fs::write(file, format!("\u{feff}{PROFILE}")).unwrap();
    assert_eq!(
        report(&w, &["doctor", "--profile", "client.json"], 0)["status"],
        "clear"
    );
}

#[test]
fn bundled_profiles_have_unique_names_matching_the_file_stem() {
    let w = Workspace::isolated();
    let mut names = std::collections::BTreeSet::new();
    let profiles = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles");
    for entry in fs::read_dir(profiles).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let file = path.to_str().unwrap();
        let result = report(&w, &["list", "--profile", file, "--cwd", "repo"], 0);
        let name = result["profiles"][0]["agent"].as_str().unwrap();
        assert_eq!(Some(name), path.file_stem().unwrap().to_str());
        assert!(names.insert(name.to_owned()));
        assert!(
            include_str!("../README.md").contains(&format!("(profiles/{name}.json)")),
            "Link profiles/{name}.json from the README"
        );
        assert_eq!(result["rows"], json!([]));
    }
    assert!(names.contains("kiro") && names.contains("cline"));
}

#[test]
fn bundled_profiles_cover_documented_project_and_user_roots() {
    let w = Workspace::isolated();
    // Exercise new profiles automatically, including their behavior outside a project.
    let checkout = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths: Vec<_> = fs::read_dir(checkout.join("profiles"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.push(checkout.join("examples/agent-profile.json"));
    for path in paths {
        // Validate the same in-memory bytes before using any proposed directory
        // in a fixture. An untrusted contribution must stay inside the workspace.
        let info = fs::symlink_metadata(&path).unwrap();
        assert!(info.is_file() && info.len() <= 16 * 1024);
        let data = fs::read_to_string(&path).unwrap();
        let file = w.0.join("candidate.json");
        fs::write(&file, &data).unwrap();
        priene::Agent::from_profile(&file).unwrap();
        let definition: Value = serde_json::from_str(data.trim_start_matches('\u{feff}')).unwrap();
        let query = if definition["identity"] == "folder" {
            "sample"
        } else {
            "review"
        };
        for (key, base, scope) in [("project", "repo", "repo"), ("user", "home", "user")] {
            for root in definition[key].as_array().into_iter().flatten() {
                let root = root.as_str().unwrap();
                assert!(
                    root.split('/')
                        .all(|s| !matches!(s, "" | "." | "..") && !s.contains([':', '\\']))
                );
                let sample = Workspace::isolated();
                sample.manifest(&format!("{base}/{root}/sample"), VALID);
                let expected = json!([format!("{scope}:/{root}/sample/SKILL.md")]);
                for cwd in ["repo", "standalone"] {
                    let visible = key == "user" || cwd == "repo";
                    let result = report(
                        &sample,
                        &[
                            "explain",
                            query,
                            "--profile",
                            file.to_str().unwrap(),
                            "--cwd",
                            cwd,
                        ],
                        i32::from(!visible),
                    );
                    if visible {
                        assert_eq!(result["matches"], expected, "{path:?} {cwd}");
                    } else {
                        assert_eq!(result["matches"], json!([]), "{path:?} {cwd}");
                    }
                }
            }
        }
    }
}

#[test]
fn junie_and_codex_share_only_the_agents_root_in_each_scope() {
    let profile = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles/junie.json");
    for (base, scope) in [("repo", "repo"), ("home", "user")] {
        let w = Workspace::isolated();
        w.skill(base);
        w.manifest(
            &format!("{base}/.junie/skills/publish"),
            b"---\nname: publish\ndescription: Prepare a release.\n---\n",
        );
        let result = report(
            &w,
            &[
                "compare",
                "--from-profile",
                profile.to_str().unwrap(),
                "--to",
                "codex",
                "--cwd",
                "repo",
            ],
            0,
        );
        let rows = result["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for (path, status) in [
            (".agents/skills/review", "shared"),
            (".junie/skills/publish", "source_only"),
        ] {
            let source = format!("{scope}:/{path}");
            assert!(
                rows.iter()
                    .any(|row| row["source"] == source && row["status"] == status)
            );
        }
    }
}

#[test]
fn library_callers_cannot_turn_an_external_profile_into_a_writer() {
    let w = Workspace::isolated();
    let path = w.0.join("profile.json");
    fs::write(&path, PROFILE).unwrap();
    let agent = priene::Agent::from_profile(&path).unwrap();
    let root = w.0.join("repo");
    let home = w.0.join("home");
    let ctx = priene::Context {
        cwd: &root,
        home: Some(&home),
        codex_home: None,
    };
    w.manifest("repo/.demo/skills/review", VALID);
    let save = w.0.join("save");
    let src = root.join(".demo/skills/review");
    let mut buf = Vec::new();
    assert_eq!(
        priene::backup::backup(&agent, &ctx, &src, &save, true)
            .write(&mut buf, true)
            .unwrap(),
        3
    );
    assert!(!save.exists());
    buf.clear();
    assert_eq!(
        priene::passport::export(&agent, &ctx, &save, true)
            .write(&mut buf, true)
            .unwrap(),
        3
    );
    assert!(!save.exists());
    buf.clear();
    assert_eq!(
        priene::restore::restore_to(&ctx, &save, true, &agent)
            .write(&mut buf, true)
            .unwrap(),
        3
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&buf).unwrap()["reason"],
        "unsupported_target"
    );
}
