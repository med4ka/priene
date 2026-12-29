"""Check the measurement protocol without requiring a Rust toolchain."""

from pathlib import Path
import tempfile
import unittest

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


if __name__ == "__main__":
    unittest.main()
