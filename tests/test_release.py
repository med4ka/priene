"""Check the measurement protocol without requiring a Rust toolchain."""

from contextlib import redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import pilot_cases
import release_check as checks


class ReleaseProtocol(unittest.TestCase):
    def test_p95_discards_first_launch_and_uses_rank_29(self):
        measurements = [(9999, 2000)] + [(ms, 1000) for ms in range(30, 0, -1)]
        summary = checks.summarize(measurements)
        self.assertEqual(summary["first_ms"], 9999)
        self.assertEqual(summary["p95_ms"], 29)
        self.assertEqual(summary["peak_bytes"], 2000)
        with self.assertRaises(ValueError):
            checks.summarize(measurements[:-1])

    def test_exact_fixture_sizes_and_independent_copies(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            checks.comparison_fixture(root)
            for folder in [".agents", ".claude"]:
                packages = sorted((root / folder / "skills").iterdir())
                self.assertEqual(len(packages), 100)
                for package in packages:
                    self.assertEqual(sorted(f.stat().st_size for f in package.iterdir()),
                                     [4096, 16384, 16384])
                    self.assertIn(package.name.encode(), (package / "SKILL.md").read_bytes())
            source = root / ".claude/skills/check-001/SKILL.md"
            target = root / ".agents/skills/check-001/SKILL.md"
            self.assertFalse(source.samefile(target))
            self.assertEqual(source.read_bytes(), target.read_bytes())

    def test_executable_environment_excludes_credentials_and_tool_paths(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            env = checks.environment(root)
            self.assertEqual(env["PATH"], "")
            self.assertEqual(Path(env["HOME"]), root / "home")
            self.assertNotIn("GITHUB_TOKEN", env)
            self.assertNotIn("CARGO_HOME", env)

    def test_pilot_clients_allow_only_local_git_transports(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            _, env, _, _ = pilot_cases.prepare(root, 2, 1)
            self.assertEqual(Path(env["CODEX_HOME"]), root / "home" / "CODEX_HOME")
            self.assertEqual(env.get("GIT_ALLOW_PROTOCOL"), "file")


class PilotProtocol(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="private pilot ")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.binary = self.root / ("Candidate build " + checks.BINARY)
        self.binary.write_bytes(b"selected build")
        self.binary.chmod(0o700)

    def run_pilot(self, *args, success=True):
        stdout, stderr = io.StringIO(), io.StringIO()
        with redirect_stdout(stdout), redirect_stderr(stderr):
            if success:
                pilot_cases.main(args)
            else:
                with self.assertRaises(SystemExit) as stopped:
                    pilot_cases.main(args)
                self.assertNotEqual(stopped.exception.code, 0)
        self.assertNotIn(str(self.root), stdout.getvalue() + stderr.getvalue())
        if not success:
            self.assertEqual(stdout.getvalue(), "")
            return stderr.getvalue()
        return [json.loads(line.removeprefix("PILOT ")) for line in stdout.getvalue().splitlines()]

    def test_one_snapshot_of_the_selected_binary_serves_all_six_cases(self):
        def run(command, **kwargs):
            binary, action, name, *_ = command
            self.assertEqual(action, "explain")
            self.assertEqual(kwargs["env"]["PATH"], "")
            self.assertNotEqual(Path(binary), self.binary)
            self.assertEqual(Path(binary).read_bytes(), b"selected build")
            self.binary.write_bytes(b"later build")
            if name in ("priene-review", "priene-audit"):
                return subprocess.CompletedProcess(command, 2, f"multiple: {name} (repo)")
            reason = "outside_scope" if name in ("priene-release", "priene-publish") else "name_mismatch"
            return subprocess.CompletedProcess(command, 1, f"not_found: {name} (repo)\n  candidate {reason}")

        with mock.patch.object(pilot_cases.subprocess, "run", side_effect=run) as process:
            reports = self.run_pilot("--binary", str(self.binary))
        self.assertEqual(len(reports), 6)
        self.assertEqual(len({row["name"] for row in reports}), 6)
        self.assertTrue(all(set(row) == {"name", "command", "report"} for row in reports))
        self.assertFalse(Path(process.call_args.args[0][0]).exists())

    def test_missing_binary_and_directory_never_fall_back_to_local_build(self):
        with mock.patch.object(pilot_cases.subprocess, "run") as process:
            for path in (self.root / "missing", self.root):
                with self.subTest(path=path):
                    error = self.run_pilot("--binary", str(path), success=False)
                    self.assertIn("--binary", error)
            process.assert_not_called()

    def test_codex_does_not_accept_an_executable_override(self):
        with mock.patch.object(pilot_cases.baseline, "codex_skills") as client:
            self.run_pilot("--codex", "--binary", str(self.binary), success=False)
            client.assert_not_called()


if __name__ == "__main__":
    unittest.main()
