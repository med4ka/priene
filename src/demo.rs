//! Run a real migration preview against a disposable three-package project.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use priene::report::Document;
use priene::{Agent, CompareOptions, Context, compare_packages};

fn populate(project: &Path) -> io::Result<()> {
    fs::create_dir_all(project.join(".git"))?;
    for (agent, script) in [(".claude", "original"), (".agents", "local edit")] {
        let skills = project.join(agent).join("skills");
        for name in ["review", "ship"] {
            let package = skills.join(name);
            fs::create_dir_all(&package)?;
            fs::write(
                package.join("SKILL.md"),
                format!("---\nname: {name}\ndescription: Sample package.\n---\n"),
            )?;
        }
        let scripts = skills.join("ship/scripts");
        fs::create_dir(&scripts)?;
        fs::write(scripts.join("render.py"), format!("# {script}\n"))?;
    }
    let writer = project.join(".claude/skills/write");
    fs::create_dir(&writer)?;
    fs::write(
        writer.join("SKILL.md"),
        "---\nname: write\ndescription: Sample writer.\n---\nRead $CLAUDE_SKILL_DIR/notes.txt.\n",
    )
}

pub(super) fn run(out: &mut impl Write) -> io::Result<()> {
    let temp = tempfile::Builder::new().prefix("priene-demo-").tempdir()?;
    // The system temporary directory on macOS can be reached through /var.
    #[cfg(unix)]
    let root = temp.path().canonicalize()?;
    #[cfg(not(unix))]
    let root = temp.path();
    let project = root.join("project");
    let home = root.join("home");
    fs::create_dir(&home)?;
    populate(&project)?;
    let codex_home = home.join(".codex");
    let context = Context {
        cwd: &project,
        home: Some(&home),
        codex_home: Some(&codex_home),
    };
    let result = compare_packages(
        &Agent::Claude,
        &Agent::Codex,
        &context,
        CompareOptions {
            files: true,
            preview: true,
        },
    )
    .map_err(io::Error::other)?;
    temp.close()?;
    // The example deliberately contains a conflict. A completed demo succeeds.
    if result.code != 2 {
        return Err(io::Error::other("Unexpected sample result"));
    }
    writeln!(out, "Sample project with three skills")?;
    writeln!(
        out,
        "$ priene migrate --preview --from claude-code --to codex --files\n"
    )?;
    Document::compare(&Agent::Claude, &Agent::Codex, result).write(&mut *out, false)?;
    writeln!(
        out,
        "\nKeep both copies of ship. Check the local edit in scripts/render.py."
    )?;
    writeln!(
        out,
        "The sample was removed. Your own skill folders were not scanned."
    )?;
    out.flush()
}
