<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/priene-dark.svg">
    <img src="assets/priene.svg" width="96" height="96" alt="">
  </picture>
  <br>
  Priene
</h1>

<p align="center">Find missing skills and keep your local edits when you switch coding agents.</p>

<p align="center">
  <a href="#install-the-skill">Install the skill</a> ·
  <a href="https://github.com/med4ka/priene/releases/tag/v0.3.0">Download v0.3.0</a> ·
  <a href="#try-the-demo">Try the demo</a> ·
  <a href="#build-the-rust-cli">Build the CLI</a> ·
  <a href="#contributing">Contribute</a> ·
  <a href="LICENSE">MIT license</a>
</p>

Install the [agent skill](skills/priene) for [Claude Code](#claude-code), [OpenCode](#opencode), [Codex](#codex), [Gemini CLI](#gemini-cli) or [GitHub Copilot](#github-copilot). You can ask in your own language without installing Rust.

> I switched from Claude Code to Codex. Why is my `release-notes` skill missing? Check both locations without changing any files.

Priene checks project and personal folders. For example, it can show that `release-notes` is still in `.claude/skills/` while Codex looks in `.agents/skills/` for project skills.

## Start with a quick check

Run `priene` in a terminal and choose a number. You can check all eight built-in profiles, list skills, preview a migration or try the sample project. The menu runs one action and exits. Type `q` to cancel. Use `priene interactive` to open it explicitly. With redirected input or output, a bare invocation keeps its usage error (64).

For a direct check, run these commands from the project directory.

```sh
priene quick
priene quick --format json
```

The check reads local folders. An agent-specific folder can exist even if the client is no longer installed. Shared `.agents/skills` roots count separately. A compatible client reading another client's folders does not establish a separate installation.

- **Empty** ? Try `priene demo` or select the project with `--cwd DIR`.
- **Clear** ? Use `priene list --all` to inspect the locations behind the counts.
- **Review** ? Use `priene doctor --all` to inspect warnings and repeated IDs within each profile. One shared package can be visible to several profiles.
- **Incomplete** ? Resolve skipped locations before treating any skill as missing.

Quick Check counts distinct IDs across profiles. It does not compare package contents. For a conflict between two agents, choose the migration preview and keep both copies. Add `--files` to the corresponding [preview command](#preview-a-migration) to inspect changed file names.

## Try the demo

Run `priene demo` to preview a migration using three sample skills. You can [download the portable CLI](#use-a-portable-cli) and run it without installing Rust, connecting an agent or using any personal skills.

Already have the repository and Rust 1.85 or newer? Run the demo from the checkout.

```sh
cargo run --locked -- demo
```

![Abridged terminal demo showing an identical review skill, a changed ship script and a write skill found only in Claude Code](assets/migration-demo.svg)

The demo creates three temporary skills, runs the real [migration preview](#preview-a-migration) and removes the sample project. It leaves your own folders alone. The sample conflict is intentional, so a successful demo exits with 0. A real preview with a conflict exits with 2.

## CLI at a glance

The optional [Rust CLI](src) works locally and never runs package scripts. [Install with Cargo](#build-the-rust-cli) or [verify a portable ZIP](#use-a-portable-cli).

| Question | Command |
| --- | --- |
| Can my terminal find Priene and can my agent see its skill? | [`priene setup`](#check-your-setup) |
| Which agents can find a copy on disk? | [`priene list`](#find-skills-from-the-terminal) |
| Which IDs appear twice or have metadata problems? | [`priene doctor`](#find-skills-from-the-terminal) |
| Why is one skill missing? | [`priene explain`](#check-one-skill) |
| Which copies differ between two agents? | [`priene compare`](#compare-two-collections) |
| What should I check before switching agents? | [`priene migrate --preview`](#preview-a-migration) |
| What changed since I last checked? | [`priene passport`](#track-changes-with-a-skill-passport) |
| How do I move a skill to Codex, Claude Code or OpenCode? | [`priene backup`](#back-up-one-skill) and [`priene restore`](#restore-a-backup) |
| Did my backup survive a transfer? | [`priene verify`](#verify-a-backup) |

**Using a different agent?** Try [a JSON profile](#inspect-another-agent) for Junie CLI, Kiro, Cline or your own client. The menu and Quick Check require v0.3.0 or newer. For the original release, see the [v0.1.0 guide](https://github.com/med4ka/priene/blob/v0.1.0/README.md).

## Use Priene in a coding agent

The [skill folder](skills/priene) contains the instructions for your agent. Install it once in a folder the agent reads. With no CLI installed, the agent can still inspect local folders and explain what it found. Passport, backup, verification and restore require the Rust executable.

### Use Priene through Agensi

[Priene is free on Agensi](https://www.agensi.io/skills/priene). Connect your agent to Agensi and ask it to use Priene. When the agent loads instructions on demand, a local scan may find no `SKILL.md`. Your agent still needs permission to read the folders you want to check. Install the Rust CLI separately for Passport, backup and restore.

### Install the skill

If you use the Skills CLI, run this command from the project you want to inspect. Replace `codex` with `claude-code` or `opencode` for another client.

```sh
npx skills add med4ka/priene --skill priene --agent codex --project --copy
```

Check the client picker before installing a second copy. The installer can place OpenCode skills in `.agents/skills`, which Codex also reads. This command follows the repository's default branch. For a specific release, choose the skill ZIP instead.

For a manual installation, clone the repository and open the checkout.

```sh
git clone https://github.com/med4ka/priene.git
cd priene
```

For an installation without Git, download [the skill ZIP](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-skill.zip) and its [checksum](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-skill.zip.sha256). Verify the ZIP, extract it into an empty directory and copy its `priene` folder to one destination below. The ZIP contains `SKILL.md`, `agents/openai.yaml` and `LICENSE`. The shell examples use the Git checkout.

Choose **one** destination per agent. Project paths start at the root of the project you want to inspect. Personal paths apply across projects on this machine. `~` means your home folder.

| Agent | Project folder | Personal folder |
| --- | --- | --- |
| [Claude Code](#claude-code) | `.claude/skills/priene` | `~/.claude/skills/priene` |
| [OpenCode](#opencode) | `.opencode/skills/priene` | `~/.config/opencode/skills/priene` |
| [Codex](#codex) | `.agents/skills/priene` | `~/.agents/skills/priene` |
| [Gemini CLI](#gemini-cli) | `.gemini/skills/priene` | `~/.gemini/skills/priene` |
| [GitHub Copilot](#github-copilot) | `.github/skills/priene` | `~/.copilot/skills/priene` |

Copy the contents of `skills/priene` into the chosen destination. Keep `SKILL.md` directly inside `priene`. If a copy already exists, inspect it before making changes. The examples below install for your Codex user. Replace the destination with a path from the table for another client.

**PowerShell** from the Priene checkout

```powershell
$dest = Join-Path $HOME '.agents/skills/priene'
if (Test-Path -LiteralPath $dest) { throw "Priene already exists at $dest" }
New-Item -ItemType Directory -Path $dest -ErrorAction Stop | Out-Null
Copy-Item -Path './skills/priene/*' -Destination $dest -Recurse -ErrorAction Stop
Test-Path -LiteralPath (Join-Path $dest 'SKILL.md')
```

**macOS or Linux** from the Priene checkout

```sh
dest="$HOME/.agents/skills/priene"
mkdir -p "$(dirname "$dest")" && mkdir "$dest" && cp -R skills/priene/. "$dest/"
test -f "$dest/SKILL.md" && echo "Priene skill found"
```

Open a fresh session in the project you want to inspect. If several agents share a machine, check whether they already see the same copy. For example, OpenCode also reads `.agents/skills` and `.claude/skills`. Another copy may override the first.

### Claude Code

Start `claude` in your project. Type `/priene` in the prompt to select the [Claude Code skill](https://code.claude.com/docs/en/skills). Claude can also load it when a request matches its description.

```text
/priene I'm moving this project to Codex. Which Claude Code skills are absent there?
List conflicts and leave all files unchanged.
```

If the command is missing, check `.claude/skills/priene/SKILL.md` in the project or your personal Claude folder. Start Claude from the same project.

### OpenCode

Start `opencode` in your project. Ask the agent to load the exact [OpenCode skill ID](https://opencode.ai/docs/skills/). The folder name supplies the ID.

```text
Load the priene skill using the skill tool. Check why review appears twice in
OpenCode. Compare project and personal locations without changing either.
```

If it cannot load the skill, check that the directory is named `priene`, the manifest has a description and your agent permits the `skill` tool. Check for another copy under the shared roots.

### Codex

Open the project in Codex. In the CLI or IDE, select Priene with `/skills` or type `$priene` in the prompt. [Codex can also select skills automatically](https://learn.chatgpt.com/docs/build-skills).

```text
$priene Aku pindah dari Claude Code ke Codex. Skill mana yang harus kusimpan?
Periksa dulu tanpa mengubah berkas.
```

If Priene is missing, verify `.agents/skills/priene/SKILL.md` from the project root or your home folder. Check the working directory and reopen the picker.

### Gemini CLI

Start `gemini`. Run `/skills reload` and `/skills list` to check discovery. Ask [Gemini CLI](https://geminicli.com/docs/cli/skills/) to use the skill in a normal prompt.

```text
Use the priene skill to compare this project's Gemini CLI skills with Codex.
Which packages have different files?
```

### GitHub Copilot

Open the repository in a [Copilot client that supports agent skills](https://docs.github.com/en/copilot/concepts/customizations/agent-skills). For a shared project, put the package under `.github/skills/priene`. Ask Copilot in agent mode.

```text
Use the priene skill to inspect this repository's Copilot skills.
Which ones would also be visible on disk to Claude Code?
```

A remote session can only inspect files available in that environment. For personal skills on your laptop, use a local session.

### Verify the result

Ask the agent to identify which folders it checked and whether it used the CLI. If the [Rust CLI](#build-the-rust-cli) is on your PATH, you can independently check one profile from the project directory.

```sh
priene explain priene --agent claude-code
priene explain priene --agent opencode
priene explain priene --agent codex
```

Run the line for the agent you installed. A `found` result confirms a local file match. Use the client itself to verify that it can load the skill.

## Build the Rust CLI

The Rust crate lives at the repository root. [Cargo.toml](Cargo.toml) defines the package, [src/main.rs](src/main.rs) handles terminal commands and [src/lib.rs](src/lib.rs) exposes the library. [src/passport.rs](src/passport.rs) handles inventory snapshots and comparisons.

With [Rust and Cargo](https://rustup.rs/) 1.85 or newer, you can build the same tagged release as the portable downloads.

```sh
cargo install --locked --git https://github.com/med4ka/priene.git --tag v0.3.0 priene
priene --version
```

Expect `priene 0.3.0`. To try ongoing development, replace `--tag v0.3.0` with `--branch main`.

If you already cloned the repository, use `cargo install --path . --locked` instead. Include Cargo's bin directory on your PATH. To try the CLI from the checkout without installing it globally, run these commands.

```sh
cargo build --release --locked
cargo run --release --locked -- list --skills-dir ./skills
```

Look for `priene` in the `custom` profile. To run the executable directly, use `.\target\release\priene.exe --help` in PowerShell or `./target/release/priene --help` on macOS and Linux.

### Use a portable CLI

Choose your computer in the table and download both files from [Priene v0.3.0](https://github.com/med4ka/priene/releases/tag/v0.3.0). The CLI runs without Rust, Python, Node or Git.

| Computer | CLI ZIP | SHA-256 |
| --- | --- | --- |
| Windows x64 | [`x86_64-pc-windows-msvc.zip`](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-x86_64-pc-windows-msvc.zip) | [Checksum](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-x86_64-pc-windows-msvc.zip.sha256) |
| Linux x64 with glibc | [`x86_64-unknown-linux-gnu.zip`](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-x86_64-unknown-linux-gnu.zip) | [Checksum](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-x86_64-unknown-linux-gnu.zip.sha256) |
| Mac with Apple silicon | [`aarch64-apple-darwin.zip`](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-aarch64-apple-darwin.zip) | [Checksum](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-aarch64-apple-darwin.zip.sha256) |
| Mac with Intel processor | [`x86_64-apple-darwin.zip`](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-x86_64-apple-darwin.zip) | [Checksum](https://github.com/med4ka/priene/releases/download/v0.3.0/priene-v0.3.0-x86_64-apple-darwin.zip.sha256) |

Keep the ZIP and its matching `.zip.sha256` together. Open **Verified build** in the [release notes](https://github.com/med4ka/priene/releases/tag/v0.3.0) and compare the digest with the build log before running the executable. A checksum can detect a damaged download. Anyone who can replace both files can also replace the checksum. The binaries have no publisher signature. Keep the included `LICENSE` and `THIRD-PARTY-NOTICES.txt` with any copies you distribute.

**Windows PowerShell** from the folder containing the ZIP. Change the filename to match your build.

```powershell
$zip = 'priene-v0.3.0-x86_64-pc-windows-msvc.zip'
$expected = (Get-Content -LiteralPath "$zip.sha256" -Raw -ErrorAction Stop).Split(' ')[0]
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
if (Test-Path -LiteralPath './priene-bin') { throw 'Choose a new extraction folder' }
Expand-Archive -LiteralPath $zip -DestinationPath './priene-bin' -ErrorAction Stop
.\priene-bin\priene.exe --version
```

**Linux or macOS** from the folder containing the ZIP. Replace the Linux filename with the matching one for your Mac.

```sh
zip=priene-v0.3.0-x86_64-unknown-linux-gnu.zip
if [ "$(uname -s)" = Darwin ]; then
  shasum -a 256 -c "$zip.sha256"
else
  sha256sum -c "$zip.sha256"
fi &&
  mkdir priene-bin &&
  unzip "$zip" -d priene-bin &&
  chmod +x priene-bin/priene &&
  ./priene-bin/priene --version
```

Expect `priene 0.3.0`. Try `.\priene-bin\priene.exe demo` in PowerShell or `./priene-bin/priene demo` on macOS and Linux. The example conflict is intentional.

For regular use, move the executable into a trusted personal bin directory on your PATH, outside the project being inspected. Open a new terminal and run `priene --help`. To remove the portable CLI, delete that executable. Your skill folders and backups stay in place.

## Check your setup

The agent skill and the Rust CLI are installed separately. If Priene is missing from PATH, use the extracted CLI directly or run this check from a trusted source checkout with Cargo.

```sh
cargo run --locked -- setup --agent codex
```

With the CLI on PATH, run `priene setup` for Codex or select the clients you use.

```sh
priene setup --agent claude-code --agent opencode
priene setup --skills-dir ./skills --format json
```

The CLI compares the first native `priene` executable on PATH with the running file. `current` means they match. `other` means another copy comes first, which is common with `cargo run`. `not_found` means no matching executable was seen. `unverified` means a relative, linked or inaccessible location blocked the check. Shell aliases and wrappers can affect what actually runs.

Each profile reports a separate skill result. `found` means one package matched. With `multiple`, inspect both copies. With `not_found`, check the search folders. With `incomplete`, resolve the reported gaps before installing another copy. The check never starts a client, edits PATH or runs another executable.

## Inspect another agent

For one folder, use `priene list --skills-dir PATH` with the directory containing the skill packages. For multiple roots, use a local JSON file. The [example profiles](profiles) live in the repository. Run these examples from the checkout or adjust the paths to your copies.

```sh
priene list --agent codex --profile profiles/kiro.json --profile profiles/cline.json
priene doctor --profile profiles/cline.json
priene explain review --profile profiles/kiro.json
priene compare --from-profile profiles/kiro.json --to codex
priene compare --from-profile profiles/junie.json --to codex
priene compare --from claude-code --to-profile profiles/cline.json
```

| Local client | Project root | Personal root |
| --- | --- | --- |
| [Kiro](https://kiro.dev/docs/skills/) · [profile](profiles/kiro.json) | `.kiro/skills` | `~/.kiro/skills` |
| [Cline](https://docs.cline.bot/customization/skills) · [profile](profiles/cline.json) | `.cline/skills` | `~/.cline/skills` |
| [Junie CLI](https://junie.jetbrains.com/docs/agent-skills.html) · [profile](profiles/junie.json) | `.junie/skills`, `.agents/skills` | `~/.junie/skills`, `~/.agents/skills` |

When comparing Junie to Codex, a single package in `.agents/skills` appears as `shared`. A skill found only in `.junie/skills` appears as `source_only`. Priene checks local files. Junie CLI can skip skills in untrusted projects or when default skill locations are disabled.

For a client that uses folder names, copy the [example profile](examples/agent-profile.json). For a client that uses the manifest name, save the following example as `my-agent.json` outside the skill folders. Replace the example roots with the locations documented by your agent.

```json
{
  "schema_version": 1,
  "name": "my-agent",
  "project": [".my-agent/skills", ".agents/skills"],
  "user": [".config/my-agent/skills"],
  "identity": "name"
}
```

Run `priene setup --profile my-agent.json --cwd "./my project"`. Profile filenames resolve from the terminal's working directory. Priene checks project roots from `--cwd` up to the nearest Git root. Personal roots are relative to your home. Omit either list if the client only uses one scope. `name` reads the manifest ID and `folder` uses the package directory name.

Review profiles before selecting them. Priene never auto-loads profiles, and `--all` covers only the eight built-ins. A profile describes where to look for local `SKILL.md` files. It cannot verify activation, grant write access or change a client's settings. Profiles work with `setup`, `list`, `doctor`, `explain`, `compare` and `migrate --preview`. See [profile requirements and tests](.github/CONTRIBUTING.rst) to share one.

## Find skills from the terminal

The remaining examples assume the binary is on your PATH. Replace `../my project` with your project folder or omit `--cwd` to start in the current directory.

```sh
priene list --cwd "../my project"
```

`list` shows how many copies of each skill ID it found per profile. A dash (`-`) means no match in the checked folders. A question mark (`?`) means the scan was incomplete. A count like `2?` means at least two copies were found.

If Codex shows two copies of `release-notes`, use `doctor` to locate duplicates and metadata problems, then `explain` to see the exact paths checked for that ID.

```sh
priene doctor --agent codex --cwd "../my project"
priene explain release-notes --agent codex --cwd "../my project"
```

Both `list` and `doctor` check Codex, Claude Code and OpenCode by default. Repeat `--agent` for a subset (e.g. `--agent codex --agent hermes`), use `--all` for all eight [profiles](#use-priene-with-other-agents), or use `--skills-dir DIR` for one custom collection. A shared folder can appear in several profiles. `doctor` flags duplicates only when one profile has the same ID at multiple locations.

If one search root sits inside another, Priene keeps the first scan and reports `overlapping_roots` with exit 3. Inspect each collection separately with `--skills-dir`. When the working directory is your home, personal skills keep their `user:/` labels.

## Check one skill

`explain` defaults to Codex. It checks `.agents/skills` up to the nearest Git root, the user's `.agents/skills`, and `CODEX_HOME/skills` when configured. Outside Git it checks only the starting directory and personal roots.

| Exit | Result | What to do |
| --- | --- | --- |
| 0 | `found` | Confirm the listed file appears in the client's picker. |
| 1 | `not_found` | Check the exact frontmatter name and the starting folder. |
| 2 | `multiple` | Compare the listed copies before editing either one. |
| 3 | `incomplete` | Review warnings before drawing conclusions, even if a match appears. |
| 64 | Invalid input | Run `priene --help` for syntax. |

Search is case-sensitive. Links, unreadable locations and scan limits can make a result incomplete. The CLI reports filesystem evidence only. It cannot confirm plugin availability, enablement or successful execution.

## Compare two collections

Run these commands from the project you want to inspect.

```sh
priene compare --from antigravity --to codex
priene compare --from opencode --to claude-code
priene explain release-notes --agent gemini-cli --candidate .claude/skills/release-notes
priene compare --from-dir "./other tool/skills" --to github-copilot
priene explain review --skills-dir "./other tool/skills"
```

`compare` starts with counts by outcome and lists each source package. Reverse the direction to see target-only packages. An explicit `--from-dir`, `--to-dir` or `--skills-dir` replaces that profile's usual roots. Point it at the folder **containing** the packages. Use `--candidate` for a single package containing `SKILL.md`. The candidate does not change the search roots or exit code. Relative arguments resolve from the process directory, even with `--cwd`.

| Result | Meaning |
| --- | --- |
| `shared` | Both inventories point to the same package directory. |
| `identical` | Separate copies have matching relative file paths and bytes. |
| `source_only` | No matching package was found in the target roots checked. |
| `conflict` | Names, project depths, personal scopes, contents or multiple copies on either side require review. |
| `incomplete` | A skipped path, uncertain layout, changed file or limit prevented a conclusion. |

Comparison exits with 3 for incomplete evidence, 2 for a conflict, 0 otherwise, or 64 for invalid arguments. For explicit directories, check the intended project or personal scope yourself. Priene compares files without inferring scope from a custom path.

A comparison reads local package files including hidden files. It skips links, avoids embedded Git data and compares at most 128 MiB per pair. Keep the directories stable during inspection.

### Inspect a conflict

Check `priene --help` for `--files` and `migrate --preview`. The v0.1.0 binaries lack both options.

```sh
priene compare --from claude-code --to codex --files
```

| Reason | What to check |
| --- | --- |
| `duplicate_source` or `multiple_targets` | Several copies match. Check each location before choosing a pair. |
| `id_mismatch` | Check the folder name and the `name` in each manifest. |
| `scope_mismatch` | Check whether a copy belongs to a user, project or subproject. |
| `content_mismatch` | Inspect the changed files, including scripts and hidden files. |
| `projected_id_collision` | Two distinct source IDs would become one under the destination's naming rule. This check runs in a migration preview. |

By default, the report identifies packages and keeps their internal file names private. Add `--files` to inspect an unambiguous pair. The report lists up to 100 changed paths relative to the package and counts any additional changes. A file can be `source_only`, `target_only` or `modified`. Both sides are preserved. Priene never quotes the file contents. Review names before sharing the report.

## Preview a migration

Run a preview from the project where you use the skills. This command reads local files only. It requires `--preview` and rejects `--apply`.

```sh
priene migrate --preview --from claude-code --to codex --files
```

For example, two copies of `ship` have matching instructions but different scripts. Only Claude Code has a copy of `write`.

```text
Migration preview  claude-code -> codex
3 source packages
  1 available  1 source only  1 conflict  0 incomplete
  1 needs review for compatibility
  identical review  repo:/.claude/skills/review -> repo:/.agents/skills/review
  conflict ship  repo:/.claude/skills/ship -> repo:/.agents/skills/ship
    content_mismatch  The packages have different files or file contents.
    modified scripts/render.py
  source_only write  repo:/.claude/skills/write
    claude_skill_dir  Check references to the Claude skill directory.
No files changed.
```

Keep both copies of `ship` until you have reviewed the script. Check how `write` locates its files before copying it. The review count overlaps the other counts. Here it refers to `write`, one of the three packages.

A preview checks which ID the destination would assign if you kept the folder name. It flags missing descriptions, unverified or unavailable scopes and declarations of `compatibility` or `allowed-tools`. It also looks for literal references to `$CLAUDE_SKILL_DIR`, `$CLAUDE_PLUGIN_ROOT` and `$CODEX_HOME`, including braced forms, when switching away from the corresponding client. It reads up to 1 MiB per source `SKILL.md`. Larger or unreadable manifests make the result incomplete.

These checks can flag examples in documentation and miss dependencies inside scripts. Verify runtime requirements and check the destination's skill picker separately. For a real move, keep a [backup](#back-up-one-skill) and [preview the restore](#restore-a-backup) before writing anything.

Use the same profile and directory options as `compare`. From this checkout, for example, you can check a Junie project elsewhere with a profile file.

```sh
priene migrate --preview --from-profile profiles/junie.json --to codex --cwd ../my-project --format json
```

## Track changes with a Skill Passport

A passport records one profile's inventory in a portable JSON file. Skill IDs and digests can reveal what you use. Choose a new file in an existing private folder **outside Git working trees and skill folders**.

In this example, `old`, `new` and `private` are sibling directories. Run the commands from their parent, outside any repository. Start with a preview.

```sh
priene passport export --agent claude-code --cwd ./old --out ./private/before.json
```

After reviewing the preview, add `--apply` to save. Then check the new project against the saved inventory.

```sh
priene passport export --agent claude-code --cwd ./old --out ./private/before.json --apply
priene passport check ./private/before.json --agent codex --cwd ./new
```

Both commands default to `codex` and `priene-passport.json`. The shell's working directory determines where relative file paths resolve. `--cwd` selects the project to scan. If your terminal is inside a checkout, pass an absolute path outside it with `--out`. Output paths cannot contain `..` segments.

The v0.3.0 CLI checks each parent directory for a `.git` file or directory. If it finds one, both preview and save return `unsafe_destination` (exit 3), even for ignored paths. Choose a private folder outside the checkout and preview again. The v0.1.0 release lacks this check. Existing passports remain readable with `check` and `diff`.

Select the same profile to check for local edits, a different profile to check a move, or `--skills-dir DIR` for one custom collection. Client IDs can differ across profiles. If you already saved two passports, compare them without scanning live folders.

```sh
priene passport diff ./private/before.json ./private/after.json
```

Entries are sorted by ID and include scope (`project`, `user` or `custom`) and a SHA-256 digest of relative file names and bytes, including hidden files. For project packages the passport records the depth below the project root. Moving a skill into a subproject can change its visibility. A move between folders at the same depth with an identical ID and contents is invisible. The passport omits paths, source URLs, timestamps, permission bits and file contents. It cannot recover files or establish authenticity. Keep a [backup](#back-up-one-skill) for recovery.

Each scan accepts up to 1,000 manifests and 1 GiB of package data. A passport can occupy up to 4 MiB. Files must stay stable while scanning. Use `--format json` for a report with `schema_version` 1, `command` set to `passport` and `action` set to `export`, `check` or `diff`. Export exits with 0 for a preview or save and 2 for an existing destination. Check and diff exit with 0 for no changes and 2 for changes. Rows include before and after counts. For single copies, `scope_changed` can be true alongside a `modified` status. Rows show `unchanged`, `added`, `missing`, `modified`, `scope_changed` or `conflict` for a changed group of duplicates. Exit 3 means incomplete evidence. Resolve the problem before drawing conclusions.

## Back up one skill

Choose an existing private parent folder outside Git repositories and skill locations. In this example, `old` is your project and `private` is its sibling. Run from their parent directory. Replace the paths with your own.

```sh
priene backup --from claude-code --cwd ./old --skill ./old/.claude/skills/release-notes --out ./private/save-01
```

Review the file count, size and destination. The preview reads files to calculate checksums and writes nothing. **Backups are unencrypted and include hidden files.** Check the selected folder for secrets. On Windows, choose a parent with private access permissions. On Unix, the parent must disallow writes by group and other users.

To save this package after reviewing it, repeat the command with `--apply`.

```sh
priene backup --from claude-code --cwd ./old --skill ./old/.claude/skills/release-notes --out ./private/save-01 --apply
```

Use a named source profile and the exact package folder containing `SKILL.md`. Relative arguments resolve from the directory where you start Priene. Use absolute paths for locations outside it. Parent traversal segments (`..`) in the selected package or output path are rejected.

- The destination must be new, even if an existing directory is empty. The CLI verifies a temporary copy, publishes it with an exclusive rename and checks the final files again.
- Personal skills retain user scope even when you run the backup from your home directory. Priene rejects overlapping roots that make the destination ambiguous and reserved folders such as `.github` in a subproject prefix.
- `files/` holds the original bytes. `manifest.json` records the profile, scope, project prefix, package identity, timestamp, file sizes, SHA-256 checksums and Unix execute bits where available.
- The limits are 1 GiB of file data, 10,000 entries and eight directory levels per package. Links, embedded Git data, nested skills, special files and incompatible names stop the operation.
- Keep directories stable during the copy. A forced stop may leave a private `.priene-` staging folder. Never treat it as a finished backup. Keep the original and consider a second storage device.

Append `--format json` to read the backup result. Check `command` is `backup`, `schema_version` is 1 and `mode` matches `preview` or `apply`. Only exit 0 with `status` equal to `saved` and `verified` equal to true confirms a completed save. A preview returns 0 with `verified` false. Exit 2 signals an existing destination. Exit 3 signals an incomplete check or write. Inspect `reason` before retrying. For `published_unverified`, keep the original and inspect the destination separately.

## Verify a backup

After a successful save, keep the printed `manifest SHA-256` somewhere separate from the backup. The JSON field is `manifest_sha256`. It covers the exact bytes of `manifest.json`, including the list of files, their hashes and the original scope.

After moving the backup, run this read-only check. You can do it before installing a coding agent, even when the original project is gone.

```sh
priene verify ./private/save-01
```

Priene checks the manifest, package identity, file list, sizes, contents and applicable Unix execute bits. It reports the source profile, scope, file count, total bytes and manifest digest. It does not create a destination or run any package scripts.

For a stronger check, replace `SAVED_DIGEST` below with the 64 hexadecimal digits you kept when saving. Use the same value when previewing a restore and again if you decide to add `--apply`.

```sh
priene verify ./private/save-01 --expect-sha256 SAVED_DIGEST
priene restore ./private/save-01 --to codex --cwd ./new --expect-sha256 SAVED_DIGEST
```

Exit 0 with `verified` confirms the files match the manifest. Without a separately kept digest, someone could replace both the files and their manifest. Exit 3 means verification could not finish or the backup failed a check. If the reason is `manifest_digest_mismatch`, stop and check your original record. Never substitute a new checksum from a suspect backup.

## Restore a backup

You can recover a saved package offline even if the original project is gone. Use a backup you trust. Every preview and restore rechecks the backup. Pass [`--expect-sha256`](#verify-a-backup) on both commands if you kept the manifest checksum.

Start with a preview. Here, `new` is an existing project folder and `private/save-01` is the backup from the previous example.

```sh
priene restore ./private/save-01 --to codex --cwd ./new
```

Choose the target with `--to`. Each destination below receives the original package folder. Project restores start at the nearest Git root or the selected directory outside Git and preserve the saved subproject prefix. Personal restores use the current user's home regardless of `--cwd`.

| Target | Project destination | Personal destination |
| --- | --- | --- |
| `codex` | `.agents/skills` | `~/.agents/skills` |
| `claude-code` | `.claude/skills` | `~/.claude/skills` |
| `opencode` | `.opencode/skills` | `~/.config/opencode/skills` |

Priene checks the target’s other roots in the same scope before it writes. For example, OpenCode may already see a matching ID under `.claude/skills`. An existing match blocks recovery.

Review the destination and warnings. For example, a Codex restore warns if the original manifest lacks a frontmatter `name`. Priene preserves the original bytes. If the preview matches your intent, add `--apply` and then check discovery in the target profile.

```sh
priene restore ./private/save-01 --to codex --cwd ./new --apply
priene explain release-notes --agent codex --cwd ./new
```

Priene verifies the manifest, the set of files, their sizes and SHA-256 checksums. It checks Unix execute bits when available. Temporary folders starting with `.priene-` are reserved for unfinished work. The copy is staged outside active skill roots and published only to a new path. Existing folders, even empty ones, are preserved.

Add `--format json` for a structured report. A successful preview has `status: preview` and `verified: false`. A successful write has exit 0, `status: restored` and `verified: true`. Exit 2 indicates a conflict. Exit 3 indicates an incomplete operation. Inspect the destination if the reason is `published_unverified`. Keep the backup and confirm the skill appears in the target client. Agent-specific instructions and external tools may still need attention.

## Read a JSON report

Add `--format json` to any read-only command. Text remains the default.

```sh
priene explain review --agent codex --format json
priene compare --from antigravity --to codex --format json
```

Capture stdout even on a nonzero exit. A completed check writes one JSON object on one line. Verify `schema_version` is `1`, `mode` is `read_only` and `exit_code` matches the process. Check the command and requested profiles before using the evidence.

| Command | Status by exit code | Fields to inspect |
| --- | --- | --- |
| `quick` | 0 `empty` or `clear`, 2 `review`, 3 `incomplete` | `detected` (profiles with native folders), `shared_roots`, `skill_ids`, `duplicate_groups` and `warnings` |
| `setup` | 0 `ready`, 2 `review`, 3 `incomplete` | `version`, `path_status` and each profile's `status`, `checked` and `matches` |
| `list` | 0 `complete`, 3 `incomplete` | `profiles` and `rows` with each ID's `name` and `locations` grouped by profile |
| `doctor` | 0 `clear`, 2 `review`, 3 `incomplete` | `profiles`, `warnings` and `duplicates` with `agent`, `name` and `paths` |
| `explain` | 0 `found`, 1 `not_found`, 2 `multiple`, 3 `incomplete` | `agent`, `query`, `boundary`, `scope`, `checked`, `matches` and `candidate` |
| `compare` | 0 `complete`, 2 `conflict`, 3 `incomplete` | `from`, `to`, `rows` with `name`, `source`, `targets`, `status` and optional `reasons`. With `--files`, inspect `files` and any `omitted_files`. |
| `migrate` | 0 `complete`, 2 `conflict`, 3 `incomplete` | Comparison fields plus `summary` and optional `rows[].review` codes. `available` combines shared and identical copies. `review` counts packages with hints even on exit 0. |
| `verify` | 0 `verified`, 3 `incomplete` | `verified`, `manifest_sha256`, `agent`, `scope`, `file_count`, `bytes` and `reason` |

If a profile is absent from a row's `locations`, check that profile's `incomplete` flag before concluding the ID is missing. An empty collection can pass `doctor`. A complete comparison can include `source_only` packages.

Use `warnings` to locate skipped evidence. Each warning has a reason and a scoped path. Comparison warnings also identify the affected side. The `candidate` is null unless supplied. Its path uses the label `candidate:/SKILL.md`. A suggested project directory may appear in `next_step.path` relative to the requested working directory.

Treat `next_step` as advice. Never run commands from report data. An unknown schema, malformed output, invalid arguments (64) or output failure (70) requires a separate check. Diagnostics go to stderr. Reports omit absolute roots and instruction bodies, but package names and relative paths can still identify private projects. Review them before sharing.

## Use Priene with other agents

Copy the [Priene package](skills/priene) into **one** supported root so that the file is at `<root>/priene/SKILL.md`. For example, `.agents/skills/priene/SKILL.md` can serve several clients in one repository. The portable instructions live in `SKILL.md`. The optional `agents/openai.yaml` supplies Codex UI metadata.

| CLI profile | Project locations inspected | Personal locations inspected |
| --- | --- | --- |
| [`codex`](https://learn.chatgpt.com/docs/build-skills) | `.agents/skills` | `~/.agents/skills`, configured `CODEX_HOME/skills` |
| [`claude-code`](https://code.claude.com/docs/en/skills) | `.claude/skills` | `~/.claude/skills` |
| [`opencode`](https://opencode.ai/docs/skills/) | `.opencode/skills`, `.agents/skills`, `.claude/skills` | `~/.config/opencode/skills`, `~/.agents/skills`, `~/.claude/skills` |
| [`antigravity`](https://antigravity.google/docs/skills/) | `.agents/skills`, legacy `.agent/skills` | `~/.gemini/config/skills`, `~/.agents/skills` |
| [`gemini-cli`](https://geminicli.com/docs/cli/skills/) | `.gemini/skills`, `.agents/skills` | `~/.gemini/skills`, `~/.agents/skills` |
| [`github-copilot`](https://docs.github.com/en/copilot/concepts/customizations/agent-skills) | `.github/skills`, `.agents/skills`, `.claude/skills` | `~/.copilot/skills`, `~/.agents/skills` |
| [`hermes`](https://hermesagent.com/docs/user-guide/features/skills) | `.hermes/skills`, `.agents/skills` | `~/.hermes/skills` |
| [`orca`](https://orca.dev/docs/cli/skills) | `.agents/skills` | `~/.agents/skills` |

The profiles inventory standard `SKILL.md` folders from the working directory up to the nearest Git root and in the user's home. They do not simulate each client's precedence rules, plugin settings, extra directories or permissions. OpenCode uses the package folder as the ID. Antigravity layouts deeper than one package level are marked for review. For Orca, `orca` covers shared folders only. Also check the profile of the agent running the session.

For a different agent that can read files, ask it to read [SKILL.md](skills/priene/SKILL.md) and follow its read-only review steps. This requires access to the project. Automatic discovery depends on the client.

## What to expect

Suppose two copies of `release-notes` have identical instructions, but each has a different `scripts/render.py`. Priene flags the conflict so you can preserve the local edits. After a move, it distinguishes files present on disk, skills listed by the client, and skills you have actually run.

Keep the original folder until you have tested recovery. A successful file check cannot establish whether a client invoked the skill.

## Verify a release candidate

From the checkout, use the default native Cargo target and Python 3.11 or newer for packaging. Choose a new output folder for each build.

```sh
python -B -m unittest discover -s tests -p "test_*.py"
python -B tests/package_release.py --output target/dist
```

The [packaging check](tests/package_release.py) builds with `--locked`, extracts the CLI and skill into a temporary profile, checks the CLI version and help with an empty PATH, runs the demo against its expected sample conflict and looks up `priene` in the extracted package. It writes two ZIPs and a SHA-256 file for each. To test the skill separately, copy only the extracted skill into a disposable project and check the client picker.

[Priene CI](.github/workflows/ci.yml) verifies native builds on Windows, Ubuntu and both Mac architectures. Pushes to `main` retain verified packages for three days. To inspect a build on another branch, [run CI manually](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow) with `keep_candidates` selected. The [release workflow](.github/workflows/prerelease.yml) publishes `vX.Y.Z-rc.N` as a pre-release and `vX.Y.Z` as a regular release. It requires a successful push build of the same commit on `main` and verifies all checksums and matching skill archives before uploading the files.

On Windows and Linux, run these checks from the checkout using Python 3.10 or newer after building the release binary. Linux measurements require GNU time at `/usr/bin/time`. Allow at least 600 MiB of temporary space.

```sh
python -B tests/test_release.py
python -B tests/release_check.py
python -B tests/pilot_cases.py
```

The measurement script installs one executable in a temporary profile with an empty PATH. It compares 100 pairs of independent packages, records the first launch separately and calculates p95 from the next 30 launches. It also saves a package with a 128 MiB file, independently calculates the manifest hash, removes the synthetic source, verifies the backup and restores it with the saved digest. It checks all restored file hashes and confirms that a second restore preserves a local edit. The Linux CI job repeats the migration with networking disabled.

`SAMPLES` contains elapsed milliseconds and peak bytes per comparison. `BENCH` contains the executable size and digest, timing and peak memory for each operation. Machine-specific results are evidence for that run. The initial goals are a binary of at most 10 MiB, warm p95 of at most 500 ms and peak memory of at most 64 MiB.

### Check a pilot build

Both scripts use the executable in `target/release` by default. To check a downloaded build without compiling Rust, [verify and extract the CLI ZIP](#use-a-portable-cli) first. Run the following commands from the repository root, adjusting the path to the extracted file. The scripts run that program with your permissions, so use a build you trust.

```powershell
python -B tests/pilot_cases.py --binary ".\priene-bin\priene.exe"
python -B tests/release_check.py --binary ".\priene-bin\priene.exe"
```

```sh
python3 -B tests/pilot_cases.py --binary "./priene-bin/priene"
# Linux only, with GNU time and at least 600 MiB of temporary space
python3 -B tests/release_check.py --binary "./priene-bin/priene"
```

Each script takes one temporary copy of the selected executable. An invalid path stops the run.

- `pilot_cases.py` runs six cases in separate temporary profiles outside any Git checkout. It prints the reports only after all six match the expected diagnoses and synthetic paths.
- `release_check.py` runs the Windows or Linux measurements and recovery checks described above. The `sha256` value in `BENCH` identifies the extracted executable. The release checksum covers the ZIP file.

Run `python -B tests/pilot_cases.py --codex` separately with an installed Codex CLI to check the corresponding skill names and scopes without starting a model session. Keep participant scores and CSV exports outside the checkout.

## Reproduce the discovery checks

Run `cargo test --all-targets --locked` for the Rust suite. On Linux, run `python3 -B tests/backup_faults.py` afterward to test interruptions and destination changes in disposable profiles. Run `cargo test --test roundtrip --locked` for the focused recovery tests. The separate client checks below exercise real clients and reference file operations.

Run `python -B tests/baseline.py` from this repository with Python 3.10 or later. The tests use temporary directories and synthetic skills.

- Codex checks require `codex` on your PATH.
- Vercel Skills checks require Node.js and `PRIENE_SKILLS_CLI` set to the absolute path of the installed package's `bin/cli.mjs`.

Missing clients produce skipped tests. The filesystem tests use Python's copy operations to illustrate what a complete transfer must preserve.

## Contributing

A first contribution can take just a few minutes.

- **Give feedback.** Run [the demo](#try-the-demo) and [tell us which step was confusing](https://github.com/med4ka/priene/issues/new?template=preview-feedback.yml).
- **Test a client.** Try a disposable skill in your client and [report which folder worked](https://github.com/med4ka/priene/issues/new?template=agent-profile.yml). Include the client version and operating system. Keep real skill contents, absolute paths and credentials private.
- **Add a profile.** Copy the [JSON example](examples/agent-profile.json) and follow the [contributor guide](.github/CONTRIBUTING.rst). CI tests each declared folder automatically. No Rust changes are required.

For a small first task, see [good first issues](https://github.com/med4ka/priene/issues?q=is%3Aissue%20is%3Aopen%20label%3A%22good%20first%20issue%22). If a command behaves unexpectedly, [file a bug](https://github.com/med4ka/priene/issues/new?template=bug.yml) with a minimal example.

## License

Priene's Rust source and agent skill are available under the [MIT License](LICENSE). Third-party dependencies retain their own licenses.
