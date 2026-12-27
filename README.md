# Priene

Find missing skills and check what to keep when switching from Claude Code or OpenCode to Codex.

The **Agent Skill** guides a read-only review of project and personal skill folders. The optional **Rust CLI** checks one name on disk without running an agent, loading skill instructions, or modifying the project.

## Check a skill from the terminal

From a checkout of this repository with Rust 1.85 or newer, build the CLI and inspect a project.

```sh
cargo build --release --locked
cargo run --release --locked -- explain release-notes --cwd "../my project"
```

Run `target/release/priene` directly after building (`priene.exe` on Windows). If you omit `--cwd`, Priene starts in the current directory. It checks `.agents/skills` up to the nearest Git root, the user's `.agents/skills`, and `CODEX_HOME/skills` when configured. Outside Git it checks only the starting directory and personal roots.

| Exit | Result | What to do |
| --- | --- | --- |
| 0 | `found` | Confirm the listed file appears in the client's picker. |
| 1 | `not_found` | Check the exact frontmatter name and the starting folder. |
| 2 | `multiple` | Compare the listed copies before editing either one. |
| 3 | `incomplete` | Review warnings before drawing conclusions, even if a match appears. |
| 64 | Invalid input | Run `priene --help` for syntax. |

Search is case-sensitive. Links, unreadable locations and scan limits can make a result incomplete. The CLI reports filesystem evidence only. It cannot confirm plugin availability, enablement or successful execution.

## Use it in Codex

Copy the entire [`skills/priene`](skills/priene) directory into one of these locations.

| Scope | Expected file |
| --- | --- |
| One repository | `.agents/skills/priene/SKILL.md` at the repository root |
| All projects | `~/.agents/skills/priene/SKILL.md` in your home directory |

Choose one location to avoid duplicate entries. If it already contains a copy, compare the folders before replacing anything. Open the project in Codex and look for `$priene` in the skill picker.

```text
$priene I'm moving this project from Claude Code to Codex.
Which skills should I save before I remove the old setup?
```

You can also ask about a single skill.

```text
$priene Why does release-notes appear twice in this project?
```

## What to expect

Suppose two copies of `release-notes` have identical instructions, but each has a different `scripts/render.py`. Priene flags the conflict so you can preserve the local edits. After a move, it distinguishes files present on disk, skills listed by the client, and skills you have actually run.

Priene does not install, back up, restore, or delete packages. Keep the original folder until you have verified the destination.

## Reproduce the discovery checks

Run `cargo test --test discovery --locked` for the CLI integration tests. The separate client checks below exercise real clients and reference file operations.

Run `python -B tests/baseline.py` from this repository with Python 3.10 or later. The tests use temporary directories and synthetic skills.

- Codex checks require `codex` on your PATH.
- Vercel Skills checks require Node.js and `PRIENE_SKILLS_CLI` set to the absolute path of the installed package's `bin/cli.mjs`.

Missing clients produce skipped tests. The filesystem tests use Python's copy operations to illustrate what a complete transfer must preserve.
