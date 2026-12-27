"""Collect reproducible evidence for the three usability tasks, with two variants each."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import baseline
from release_check import BINARY, ROOT, require


def prepare(root, case, variant):
    working = root / "workspace"
    working.mkdir()
    home = root / "home"
    env = baseline.profile(home)
    names = [("release", "publish"), ("review", "audit"), ("format", "polish")]
    name = "priene-" + names[case][variant]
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
            other = ["priene-style", "priene-editor"][variant]
            package = baseline.fixture(working, ".agents", other, "Works with " + name + ".")
            args.extend(["--candidate", package.relative_to(working).as_posix()])
    return working, env, name, args


def capture(case, variant, client):
    temporary = tempfile.TemporaryDirectory(prefix="priene cases ")
    try:
        root = Path(temporary.name).resolve()
        working, env, name, args = prepare(root, case, variant)
        if client:
            files = {}
            for folder, alias in [(working, "."), (Path(env["CODEX_HOME"]), "CODEX_HOME")]:
                for item in sorted(folder.rglob("priene-*/SKILL.md")):
                    label = alias + "/" + item.relative_to(folder).as_posix()
                    files[label] = item.read_text(encoding="utf-8").split("---")[1].strip()
            listing = sorted((n, scope) for n, scope, _ in baseline.codex_skills(working, env))
            require(len(files) == [1, 2, 1][case], "Unexpected fixture count")
            require(len(listing) == [0, 2, 1][case], "Unexpected client listing")
            return dict(name=name, files=files, listing=listing)
        binary = root / BINARY
        shutil.copy2(ROOT / "target/release" / BINARY, binary)
        env["PATH"] = ""
        output = subprocess.run([binary, *args], cwd=working, env=env, capture_output=True,
                                encoding="utf-8", timeout=15)
        require(output.returncode == [1, 2, 1][case], "Unexpected case exit")
        expected = ["outside_scope", "multiple", "name_mismatch"][case]
        require(expected in output.stdout, "Missing diagnosis")
        require(str(root) not in output.stdout, "Absolute path in report")
        return dict(name=name, command="priene " + " ".join(args), report=output.stdout.strip())
    finally:
        baseline.cleanup_profile(temporary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--codex", action="store_true", help="Collect installed Codex client data")
    options = parser.parse_args()
    for category in range(3):
        for version in range(2):
            print("PILOT", json.dumps(capture(category, version, options.codex)))
