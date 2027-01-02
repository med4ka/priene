"""Run the release job's Bash steps against local artifacts and a recording gh stub."""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import textwrap
import unittest


WORKFLOW = Path(__file__).resolve().parents[1] / ".github/workflows/prerelease.yml"
TARGETS = {
    "ubuntu-24.04": "x86_64-unknown-linux-gnu",
    "windows-latest": "x86_64-pc-windows-msvc",
    "macos-26": "aarch64-apple-darwin",
    "macos-15-intel": "x86_64-apple-darwin",
}
STUB = r"""
gh() {
  case "$1 $2" in
    "run list") echo "$RUN_ID" ;;
    "run download") [[ "$3" == "$RUN_ID" && "$4" == --dir && "$5" == builds ]] ;;
    "release create") printf '%s\n' "$@" >> arguments ;;
    *) exit 1 ;;
  esac
}
readonly -f gh
"""


class PublishWorkflow(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="priene publish ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.record = self.root / "arguments"

    def artifacts(self, tag):
        expected = set()
        for runner, target in TARGETS.items():
            folder = self.root / "builds" / f"priene-{runner}"
            folder.mkdir(parents=True)
            for kind in (target, "skill"):
                path = folder / f"priene-{tag}-{kind}.zip"
                self.write_pair(path, kind.encode())
                expected.update([path.name, path.name + ".sha256"])
        return expected

    @staticmethod
    def write_pair(path, data):
        path.write_bytes(data)
        checksum = f"{hashlib.sha256(data).hexdigest()}  {path.name}\n"
        path.with_suffix(".zip.sha256").write_bytes(checksum.encode())

    def simulate(self, tag, run_id="123"):
        # Each step starts a fresh shell. Only GITHUB_ENV crosses step boundaries.
        env = {k: os.environ[k] for k in ("SYSTEMROOT", "WINDIR") if k in os.environ}
        env.update(GITHUB_SHA="a" * 40, GITHUB_REF_NAME=tag, GITHUB_ENV="env",
                   GH_REPO="example/priene", RUN_ID=run_id, PATH="/usr/bin:/bin")
        steps = WORKFLOW.read_text(encoding="utf-8").split("\n      - name: ")[1:]
        self.assertEqual(len(steps), 3)
        for step in steps:
            _, marker, script = step.partition("\n        run: |\n")
            self.assertTrue(marker)
            result = subprocess.run([shutil.which("bash"), "--noprofile", "--norc", "-s"], env=env,
                                    input=(STUB + textwrap.dedent(script)).encode(), cwd=self.root,
                                    capture_output=True, timeout=30)
            if result.returncode:
                break
            if (self.root / "env").exists():
                for line in (self.root / "env").read_text().splitlines():
                    key, value = line.split("=", 1)
                    env[key] = value
        return result

    def check_release(self, tag):
        expected = self.artifacts(tag)
        result = self.simulate(tag)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        args = self.record.read_text().splitlines()
        self.assertEqual(args[:3], ["release", "create", tag])
        self.assertEqual(args.count("create"), 1)
        self.assertIn("--verify-tag", args)
        self.assertCountEqual([a for a in args if a.startswith("packages/")],
                              ["packages/" + name for name in expected])
        notes = (self.root / args[args.index("--notes-file") + 1]).read_text(encoding="utf-8")
        self.assertIn(f"example/priene/blob/{tag}/README.md", notes)
        self.assertIn("example/priene/actions/runs/123", notes)
        self.assertIn("Backups are unencrypted", notes)
        return args, notes

    def test_candidate_is_never_latest(self):
        args, notes = self.check_release("v0.2.0-rc.1")
        self.assertIn("--prerelease", args)
        self.assertIn("--latest=false", args)
        self.assertIn("test release", notes)

    def test_final_is_a_regular_release(self):
        args, notes = self.check_release("v0.2.0")
        self.assertNotIn("--prerelease", args)
        self.assertNotIn("--latest=false", args)
        self.assertNotIn("test release", notes)

    def reject(self, tag="v0.2.0", run_id="123"):
        self.assertNotEqual(self.simulate(tag, run_id).returncode, 0)
        self.assertFalse(self.record.exists())

    def test_no_successful_main_build(self):
        self.artifacts("v0.2.0")
        self.reject(run_id="")

    def test_wrong_version(self):
        self.artifacts("v0.2.0-rc.1")
        self.reject()

    def test_missing_zip(self):
        self.artifacts("v0.2.0")
        next(self.root.glob("builds/*/*windows-msvc.zip")).unlink()
        self.reject()

    def test_wrong_checksum(self):
        self.artifacts("v0.2.0")
        next(self.root.glob("builds/*/*linux-gnu.zip")).write_bytes(b"changed")
        self.reject()

    def test_different_skill_with_valid_checksum(self):
        self.artifacts("v0.2.0")
        self.write_pair(next(self.root.glob("builds/*/*skill.zip")), b"different")
        self.reject()


if __name__ == "__main__":
    unittest.main()
