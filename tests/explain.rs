pub mod common;

use common::Workspace;

fn check(w: &Workspace, agent: &str, code: i32) -> String {
    w.run(
        &["explain", "review", "--cwd", "repo", "--agent", agent],
        code,
    )
}

#[test]
fn supports_agent_specific_folders() {
    for (agent, root) in [
        ("claude-code", "repo/.claude/skills"),
        ("opencode", "home/.config/opencode/skills"),
        ("antigravity", "home/.gemini/config/skills"),
        ("antigravity", "repo/.agent/skills"),
        ("gemini-cli", "repo/.gemini/skills"),
        ("github-copilot", "repo/.github/skills"),
        ("hermes", "home/.hermes/skills"),
    ] {
        let w = Workspace::isolated();
        w.manifest(
            &format!("{root}/review"),
            b"---\nname: review\ndescription: Test.\n---\n",
        );
        assert!(check(&w, agent, 0).contains("review/SKILL.md"));
        check(&w, "codex", 1);
    }
}

#[test]
fn opencode_uses_the_directory_id_over_the_display_name() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.opencode/skills/review",
        b"---\nname: Display label\ndescription: Test.\n---\n",
    );
    check(&w, "opencode", 0);
}

#[test]
fn a_candidate_is_evidence_without_becoming_a_search_root() {
    let w = Workspace::isolated();
    w.skill("repo");
    let args = [
        "explain",
        "review",
        "--candidate",
        "repo/.agents/skills/review",
    ];
    assert!(w.run(&args, 1).contains("outside_scope"));
    let mut inside = args.to_vec();
    inside.extend(["--cwd", "repo"]);
    let text = w.run(&inside, 0);
    assert!(text.contains("in_scope"));
    assert_eq!(text.matches("match repo:/").count(), 1);
}

#[test]
fn candidate_status_is_separate_from_the_search() {
    let w = Workspace::isolated();
    w.skill("home");
    let args = ["explain", "review", "--candidate", "standalone"];
    assert!(w.run(&args, 0).contains("missing"));
    w.manifest(
        "standalone",
        b"---\nname: other\ndescription: review\n---\n",
    );
    assert!(w.run(&args, 0).contains("name_mismatch"));
    w.manifest("standalone", b"not a manifest");
    assert!(w.run(&args, 0).contains("invalid_header"));
}

#[test]
fn explicit_skill_roots_do_not_pull_in_personal_skills() {
    let w = Workspace::isolated();
    w.skill("home");
    let args = ["explain", "review", "--skills-dir", "standalone"];
    w.run(&args, 1);
    w.manifest(
        "standalone/review",
        b"---\nname: review\ndescription: Test.\n---\n",
    );
    assert!(w.run(&args, 0).contains("custom:/review/SKILL.md"));
}

#[test]
fn antigravity_does_not_infer_activation_of_nested_groups() {
    let w = Workspace::isolated();
    w.manifest(
        "repo/.agents/skills/group/review",
        b"---\nname: review\ndescription: Test.\n---\n",
    );
    assert!(check(&w, "antigravity", 3).contains("nested_layout"));
}

#[test]
fn the_portable_priene_manifest_is_discoverable_without_codex_metadata() {
    let manifest = include_bytes!("../skills/priene/SKILL.md");
    for (agent, folder) in [
        ("claude-code", ".claude"),
        ("codex", ".agents"),
        ("opencode", ".agents"),
        ("antigravity", ".agents"),
        ("gemini-cli", ".agents"),
        ("github-copilot", ".agents"),
        ("orca", ".agents"),
        ("hermes", ".agents"),
    ] {
        let w = Workspace::isolated();
        w.manifest(&format!("repo/{folder}/skills/priene"), manifest);
        let args = ["explain", "priene", "--cwd", "repo", "--agent", agent];
        let report = w.run(&args, 0);
        assert!(report.contains("priene/SKILL.md"));
    }
}

#[cfg(unix)]
#[test]
fn a_linked_candidate_cannot_extend_scope() {
    let w = Workspace::isolated();
    w.skill("foreign");
    let link = w.0.join("linked");
    std::os::unix::fs::symlink(w.0.join("foreign/.agents/skills/review"), link).unwrap();
    let text = w.run(&["explain", "review", "--candidate", "linked"], 1);
    assert!(text.contains("candidate link_skipped"));
}
