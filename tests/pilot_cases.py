"""Collect reproducible evidence for the three usability tasks, with two variants each."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import baseline
from release_check import BINARY, ROOT, require


CASES = (("priene-release", "priene-publish"),
         ("priene-review", "priene-audit"),
         ("priene-format", "priene-polish"))
OTHER_NAMES = ("priene-style", "priene-editor")


def prepare(root, case, variant):
    working = root / "workspace"
    working.mkdir()
    home = root / "home"
    env = baseline.profile(home)
    name = CASES[case][variant]
    args = ["explain", name]
    if case == 0:
        project = working / ["atlas", "orbit"][variant]
        (project / ".git").mkdir(parents=True)
        package = baseline.fixture(project, ".agents", name)
        args.extend(["--candidate", package.relative_to(working).as_posix()])
    else:
        (working / ".git").mkdir()
        if case == 1:
            baseline.fixture(working, ".agents", name, "Review project changes.")
            baseline.fixture(home, "CODEX_HOME", name, "Review personal notes.")
        else:
            package = baseline.fixture(working, ".agents", OTHER_NAMES[variant], "Works with " + name + ".")
            args.extend(["--candidate", package.relative_to(working).as_posix()])
    return working, env, name, args


def checked_report(output, case, name):
    """Accept only the expected diagnosis and paths from the synthetic projects."""
    require(output.returncode == [1, 2, 1][case], "Unexpected case exit")
    text = output.stdout.rstrip("\n")
    require(all(c == "\n" or c.isprintable() for c in text), "Unexpected control character")
    lines = text.splitlines()
    status = "multiple" if case == 1 else "not_found"
    boundary = "cwd_only" if case == 0 else "repo"
    require(lines and lines[0] == f"{status}: {name} ({boundary})", "Unexpected diagnosis")
    candidates = [line for line in lines if line.startswith("  candidate ")]
    expected = [["  candidate outside_scope"], [], ["  candidate name_mismatch"]]
    require(candidates == expected[case], "Unexpected candidate diagnosis")

    copies = [f"repo:/.agents/skills/{name}/SKILL.md", f"codex:/skills/{name}/SKILL.md"]
    matches = [line.removeprefix("  match ") for line in lines if line.startswith("  match ")]
    require(sorted(matches) == (sorted(copies) if case == 1 else []), "Unexpected skill copies")

    # A CLI can print paths in a different spelling from the host temporary directory.
    paths = {"cwd:/.agents/skills", "repo:/.agents/skills", "user:/.agents/skills",
             "codex:/skills", "cwd:/atlas", "cwd:/orbit", *copies}
    for word in text.split():
        if "/" in word or "\\" in word:
            require(word in paths, "Unexpected path in pilot report")
    return text


def capture(stage, case, variant, binary):
    """Run one isolated case, using Codex metadata when no CLI snapshot is supplied."""
    temporary = tempfile.TemporaryDirectory(prefix="case ", dir=stage)
    try:
        root = Path(temporary.name).resolve()
        working, env, name, args = prepare(root, case, variant)
        if binary is None:
            files = {}
            for folder, alias in [(working, "."), (Path(env["CODEX_HOME"]), "CODEX_HOME")]:
                for item in sorted(folder.rglob("priene-*/SKILL.md")):
                    label = alias + "/" + item.relative_to(folder).as_posix()
                    files[label] = item.read_text(encoding="utf-8").split("---")[1].strip()
            listing = sorted((n, scope) for n, scope, _ in baseline.codex_skills(working, env))
            require(len(files) == [1, 2, 1][case], "Unexpected fixture count")
            expected = [[], [(name, "repo"), (name, "user")], [(OTHER_NAMES[variant], "repo")]]
            require(listing == expected[case], "Unexpected client listing")
            return dict(name=name, files=files, listing=listing)
        env["PATH"] = ""
        output = subprocess.run([binary, *args], cwd=working, env=env, capture_output=True,
                                encoding="utf-8", timeout=15)
        return dict(name=name, command="priene " + " ".join(args),
                    report=checked_report(output, case, name))
    finally:
        baseline.cleanup_profile(temporary)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--codex", action="store_true", help="Collect installed Codex client data")
    mode.add_argument("--binary", type=Path, metavar="PATH",
                      help="Run a trusted Priene executable instead of the local release build")
    options = parser.parse_args(argv)
    if options.codex and not baseline.CODEX:
        parser.error("Codex CLI is required for --codex.")

    try:
        with tempfile.TemporaryDirectory(prefix="priene pilot ") as temp:
            stage = Path(temp).resolve()
            # The child-project case searches up to the nearest Git boundary.
            # A checkout above the temporary workspace would add unrelated skills.
            for parent in stage.parents:
                try:
                    (parent / ".git").lstat()
                except FileNotFoundError:
                    continue
                parser.error("Choose a temporary directory outside any Git checkout.")

            binary = None
            if not options.codex:
                source = options.binary or ROOT / "target/release" / BINARY
                if not source.is_file():
                    parser.error("Choose a Priene executable with --binary or build the release CLI.")
                # A rebuild during the pilot must not change the program between cases.
                binary = stage / BINARY
                shutil.copy(source, binary)
            reports = []
            for case, variants in enumerate(CASES):
                for variant, name in enumerate(variants):
                    try:
                        reports.append(capture(stage, case, variant, binary))
                    except (RuntimeError, ValueError, KeyError, IndexError):
                        parser.error(f"Unexpected pilot data for {name}. Check the CLI version and fixture.")
    except subprocess.TimeoutExpired:
        parser.error("The selected CLI timed out while collecting pilot reports.")
    except OSError:
        parser.error("Could not stage or run the pilot. Check the executable and temporary folder.")

    for report in reports:
        print("PILOT", json.dumps(report))


if __name__ == "__main__":
    main()
