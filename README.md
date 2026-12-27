# Priene

Find missing skills and check what to keep when switching from Claude Code or OpenCode to Codex.

Priene is a **read-only Agent Skill**. It compares project and personal skill folders, points out conflicting copies, and helps you decide which files to preserve. It runs inside your agent without a separate Priene executable.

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

Run `python -B tests/baseline.py` from this repository with Python 3.10 or later. The tests use temporary directories and synthetic skills.

- Codex checks require `codex` on your PATH.
- Vercel Skills checks require Node.js and `PRIENE_SKILLS_CLI` set to the absolute path of the installed package's `bin/cli.mjs`.

Missing clients produce skipped tests. The filesystem tests use Python's copy operations to illustrate what a complete transfer must preserve.
