"""Measure the installed release executable in disposable Windows or Linux profiles."""

import argparse
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import time

MIB = 1024 * 1024
ROOT = Path(__file__).resolve().parents[1]
BINARY = "priene.exe" if os.name == "nt" else "priene"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def stage_cli(parser, selected, directory):
    """Use one copy per run, even if another build replaces the source during a check."""
    source = ROOT / "target/release" / BINARY if selected is None else selected
    target = directory / BINARY
    try:
        if not source.is_file():
            parser.error("Choose a Priene executable with --binary or build the release CLI.")
        shutil.copy(source, target)
    except OSError:
        parser.error("Could not copy the Priene executable into the temporary profile.")
    return target


def environment(root):
    home = root / "home"
    home.mkdir()
    env = {key: os.environ[key] for key in ("SYSTEMROOT", "WINDIR") if key in os.environ}
    env.update(PATH="", USERPROFILE=str(home), HOME=str(home), CODEX_HOME=str(home / ".codex"),
               TEMP=str(root), TMP=str(root), TMPDIR=str(root))
    return env


def comparison_fixture(root):
    (root / ".git").mkdir(parents=True)
    for i in range(100):
        name = f"check-{i:03d}"
        header = f"---\nname: {name}\ndescription: Check changes.\n---\n".encode()
        folder = root / ".claude/skills" / name
        folder.mkdir(parents=True)
        (folder / "SKILL.md").write_bytes(header.ljust(4096, b"a"))
        (folder / ".hidden").write_bytes(bytes([i]) * 16384)
        (folder / "sample.bin").write_bytes(bytes([255 - i]) * 16384)
    shutil.copytree(root / ".claude/skills", root / ".agents/skills")


def summarize(samples):
    if len(samples) != 31:
        raise ValueError("Expected one initial and thirty warm launches")
    times = sorted(ms for ms, _ in samples[1:])
    return {"first_ms": samples[0][0], "p95_ms": times[28],
            "peak_bytes": max(peak for _, peak in samples)}


def windows_peak(proc):
    """Read the process high-water mark before releasing the Windows handle."""
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD),
                    ("peak", ctypes.c_size_t), ("other", ctypes.c_size_t * 7)]

    counters = Counters()
    counters.cb = ctypes.sizeof(counters)
    read = ctypes.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
    read.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
    read.restype = wintypes.BOOL
    if not read(int(proc._handle), ctypes.byref(counters), counters.cb):
        raise ctypes.WinError(ctypes.get_last_error())
    return counters.peak


def launch(root, env, args, expected=0):
    command = [str(root / "bin" / BINARY), *args, "--format", "json"]
    peak_file = root / "peak"
    if sys.platform == "linux":
        command = ["/usr/bin/time", "-q", "-o", str(peak_file), "-f", "%M", *command]
    start = time.perf_counter_ns()
    with subprocess.Popen(command, env=env, cwd=root, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as proc:
        try:
            output, _ = proc.communicate(timeout=90)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.communicate()
            raise
        elapsed = round((time.perf_counter_ns() - start) / 1e6, 3)
        require(proc.returncode == expected, f"Unexpected exit {proc.returncode} for {args[0]}")
        peak = windows_peak(proc) if os.name == "nt" else int(peak_file.read_text()) * 1024
    require(peak > 0, "The process did not return a memory measurement")
    report = json.loads(output)
    require(report["exit_code"] == expected and report["command"] == args[0], "Report mismatch")
    return report, (elapsed, peak)


def inventory_checks(root, env):
    """Check shared profile counts and per-client duplicates on the installed binary."""
    args = ["--cwd", "project", "--all"]
    listing, listed = launch(root, env, ["list", *args])
    require(len(listing["profiles"]) == 8 and len(listing["rows"]) == 100,
            "Expected one row per ID across eight profiles")
    require(all(len(row["locations"]["codex"]) == 1
                and len(row["locations"]["opencode"]) == 2 for row in listing["rows"]),
            "Inventory lost a location")
    health, checked = launch(root, env, ["doctor", *args], 2)
    groups = {(g["agent"], g["name"]) for g in health["duplicates"]}
    expected = {(agent, row["name"]) for agent in ("opencode", "github-copilot")
                for row in listing["rows"]}
    require(groups == expected and len(health["duplicates"]) == 200,
            "Duplicates must be grouped within each profile")
    print("INVENTORY", json.dumps({"list_ms": listed[0], "list_peak": listed[1],
                                  "doctor_ms": checked[0], "doctor_peak": checked[1]}))


def digest_tree(path):
    result = {}
    for item in path.rglob("*"):
        if item.is_file():
            digest = hashlib.sha256()
            with item.open("rb") as stream:
                for block in iter(lambda: stream.read(MIB), b""):
                    digest.update(block)
            result[item.relative_to(path)] = digest.digest()
    return result


def recovery(root, env):
    (root / "private").mkdir(mode=0o700)
    (root / "new/.git").mkdir(parents=True)
    (root / "old/.git").mkdir(parents=True)
    source = root / "old/.claude/skills/large"
    source.mkdir(parents=True)
    (source / "SKILL.md").write_bytes(b"---\nname: large\ndescription: Test.\n---\n")
    (source / ".hidden").write_bytes(b"\x00local edit")
    with (source / "data.bin").open("wb") as stream:
        for i in range(128):
            stream.write(bytes([i]) * MIB)
    original = digest_tree(source)
    export = ["passport", "export", "--agent", "claude-code", "--cwd", "old",
              "--out", "private/before.json", "--apply"]
    saved, _ = launch(root, env, export)
    require(saved["status"] == "saved" and saved["packages"] == 1, "Passport export failed")
    save = ["backup", "--from", "claude-code", "--cwd", "old", "--skill",
            "old/.claude/skills/large", "--out", "private/save", "--apply"]
    report, backup = launch(root, env, save)
    require(report["status"] == "saved" and report["verified"], "Failed backup")
    expected = hashlib.sha256((root / "private/save/manifest.json").read_bytes()).hexdigest()
    require(report["manifest_sha256"] == expected, "Incorrect saved manifest digest")
    require(digest_tree(root / "private/save/files") == original, "Backup differs")
    shutil.rmtree(root / "old")
    pin = ["--expect-sha256", expected]
    check, verified = launch(root, env, ["verify", "private/save", *pin])
    require(check["status"] == "verified" and check["verified"]
            and check["manifest_sha256"] == expected, "Backup verification failed")
    restore = ["restore", "private/save", "--to", "codex", "--cwd", "new", "--apply", *pin]
    report, restored = launch(root, env, restore)
    require(report["status"] == "restored" and report["verified"], "Failed restore")
    dest = root / "new/.agents/skills/large"
    require(digest_tree(dest) == original, "Restored bytes differ")
    check = ["passport", "check", "private/before.json", "--agent", "codex", "--cwd", "new"]
    same, _ = launch(root, env, check)
    require(same["status"] == "unchanged", "Passport mismatch after offline recovery")
    (dest / ".hidden").write_bytes(b"new local edit")
    changed, _ = launch(root, env, check, 2)
    require(changed["rows"][0]["status"] == "modified", "Passport missed a local edit")
    edited = digest_tree(dest)
    conflict, _ = launch(root, env, restore, 2)
    require(conflict["status"] == "conflict" and digest_tree(dest) == edited, "Overwrite")
    return {"backup_ms": backup[0], "backup_peak": backup[1],
            "verify_ms": verified[0], "verify_peak": verified[1],
            "restore_ms": restored[0], "restore_peak": restored[1]}


def measure(parser, selected):
    with tempfile.TemporaryDirectory(prefix="priene release ") as temp:
        root = Path(temp).resolve()
        env = environment(root)
        (root / "bin").mkdir()
        installed = stage_cli(parser, selected, root / "bin")
        comparison_fixture(root / "project")
        samples = []
        for _ in range(31):
            result, sample = launch(root, env, ["compare", "--from", "claude-code", "--to",
                                                "codex", "--cwd", "project"])
            rows = result["rows"]
            require(len(rows) == 100 and all(row["status"] == "identical" for row in rows),
                    "The comparison must inspect 100 independent copies")
            samples.append(sample)
        summary = summarize(samples)
        summary.update(binary_bytes=installed.stat().st_size, os=platform.platform(),
                       sha256=hashlib.sha256(installed.read_bytes()).hexdigest())
        print("SAMPLES", json.dumps(samples), flush=True)
        inventory_checks(root, env)
        summary.update(recovery(root, env))
        print("BENCH", json.dumps(summary), flush=True)
        require(summary["binary_bytes"] <= 10 * MIB, "Binary exceeds 10 MiB")
        require(max(summary[key] for key in ("peak_bytes", "backup_peak", "verify_peak", "restore_peak"))
                <= 64 * MIB, "Peak exceeds 64 MiB")
        if summary["p95_ms"] > 500:
            print("::warning::Warm p95 exceeded 500 ms on this host. Investigate before release.")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--binary", type=Path, metavar="PATH",
                        help="Measure a trusted Priene executable instead of the local release build")
    options = parser.parse_args(argv)
    if os.name != "nt" and sys.platform != "linux":
        parser.error("Release checks require Windows or Linux.")
    try:
        measure(parser, options.binary)
    except subprocess.TimeoutExpired:
        parser.error("A release check exceeded the 90-second time limit.")
    except OSError:
        parser.error("Check the executable, temporary space and platform measurement tools.")
    except (ValueError, KeyError, IndexError, TypeError):
        parser.error("Unexpected measurement data. Check the CLI version and measurement tools.")
    except RuntimeError as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
