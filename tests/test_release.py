"""Check the measurement protocol without requiring a Rust toolchain."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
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
    def test_measurement_uses_the_same_selected_copy_for_every_launch(self):
        with tempfile.TemporaryDirectory(prefix="release selection ") as temp:
            candidate = Path(temp) / ("RC build " + checks.BINARY)
            candidate.write_bytes(b"public build")
            installed = set()

            def compare(root, env, args):
                path = root / "bin" / checks.BINARY
                installed.add(path)
                self.assertEqual(path.read_bytes(), b"public build")
                self.assertEqual(env["PATH"], "")
                candidate.write_bytes(b"replacement")
                return {"rows": [{"status": "identical"}] * 100}, (12, 100)

            out = io.StringIO()
            peaks = dict(backup_peak=100, verify_peak=100, restore_peak=100)
            with mock.patch.object(checks.sys, "platform", "linux"), \
                 mock.patch.object(checks.platform, "platform", return_value="test"), \
                 mock.patch.object(checks, "comparison_fixture"), \
                 mock.patch.object(checks, "launch", side_effect=compare) as launch, \
                 mock.patch.object(checks, "inventory_checks"), \
                 mock.patch.object(checks, "recovery", return_value=peaks), redirect_stdout(out):
                checks.main(["--binary", str(candidate)])
            self.assertEqual(launch.call_count, 31)
            self.assertEqual(len(installed), 1)
            self.assertFalse(installed.pop().exists())
            self.assertNotIn(str(candidate), out.getvalue())
            summary = json.loads(out.getvalue().split("BENCH ", 1)[1])
            self.assertEqual(summary["sha256"], hashlib.sha256(b"public build").hexdigest())

    def test_measurement_rejects_an_invalid_selection_before_building_fixtures(self):
        with tempfile.TemporaryDirectory() as temp, \
             mock.patch.object(checks.sys, "platform", "linux"), \
             mock.patch.object(checks, "comparison_fixture") as prepare:
            for path in (Path(temp), Path(temp) / "absent"):
                message = io.StringIO()
                with redirect_stderr(message), self.assertRaises(SystemExit) as stopped:
                    checks.main(["--binary", str(path)])
                self.assertNotEqual(stopped.exception.code, 0)
                self.assertIn("--binary", message.getvalue())
                self.assertNotIn(temp, message.getvalue())
            prepare.assert_not_called()

    def test_failed_measurement_does_not_reprint_child_output(self):
        with mock.patch.object(subprocess, "Popen") as process:
            client = process.return_value.__enter__.return_value
            client.communicate.return_value = (b"private output", b"private error")
            client.returncode = 70
            with self.assertRaisesRegex(RuntimeError, "70.*compare") as caught:
                checks.launch(Path("."), {}, ["compare"])
            self.assertNotIn("private", str(caught.exception))

    def test_invalid_measurements_stop_without_printing_paths_or_report_values(self):
        failures = (OSError("private"), subprocess.TimeoutExpired(["private"], 90),
                    KeyError("private"), ValueError("private"), RuntimeError("Report mismatch"))
        for error in failures:
            message = io.StringIO()
            with self.subTest(error=type(error)), mock.patch.object(checks.sys, "platform", "linux"), \
                 mock.patch.object(checks, "measure", side_effect=error), redirect_stderr(message):
                with self.assertRaises(SystemExit) as stopped:
                    checks.main([])
                self.assertNotEqual(stopped.exception.code, 0)
                self.assertNotIn("private", message.getvalue())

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

    @staticmethod
    def response(name):
        if name in ("priene-review", "priene-audit"):
            text = (f"multiple: {name} (repo)\n"
                    f"  match repo:/.agents/skills/{name}/SKILL.md\n"
                    f"  match codex:/skills/{name}/SKILL.md")
            return subprocess.CompletedProcess([], 2, text)
        child_project = name in ("priene-release", "priene-publish")
        boundary = "cwd_only" if child_project else "repo"
        reason = "outside_scope" if child_project else "name_mismatch"
        return subprocess.CompletedProcess([], 1, f"not_found: {name} ({boundary})\n  candidate {reason}")

    def test_one_snapshot_of_the_selected_binary_serves_all_six_cases(self):
        def run(command, **kwargs):
            binary, action, name, *_ = command
            self.assertEqual(action, "explain")
            self.assertEqual(kwargs["env"]["PATH"], "")
            self.assertNotEqual(Path(binary), self.binary)
            self.assertEqual(Path(binary).read_bytes(), b"selected build")
            self.binary.write_bytes(b"later build")
            return self.response(name)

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

    def test_pilot_stops_before_a_client_can_scan_an_enclosing_checkout(self):
        (self.root / ".git").write_text("gitdir: synthetic", encoding="utf-8")
        with mock.patch.object(tempfile, "tempdir", str(self.root)), \
             mock.patch.object(pilot_cases.subprocess, "run", side_effect=OSError) as process:
            error = self.run_pilot("--binary", str(self.binary), success=False)
        process.assert_not_called()
        self.assertIn("outside", error)

    def test_run_errors_never_echo_commands_or_local_filenames(self):
        for error in (OSError(str(self.root)), subprocess.TimeoutExpired([str(self.binary)], 15),
                      UnicodeDecodeError("utf-8", b"\xff", 0, 1, "invalid report")):
            with self.subTest(error=type(error)), \
                 mock.patch.object(pilot_cases.subprocess, "run", side_effect=error):
                message = self.run_pilot("--binary", str(self.binary), success=False)
                self.assertNotIn("Traceback", message)

    def test_invalid_last_case_releases_no_partial_reports_or_private_paths(self):
        for extra in ("/home/private-user/notes", "C:/private-user/file", r"C:\private-user\file",
                      r"\\private-user\share", "repo:/../private-user", "\x1b[31mprivate-user"):
            with self.subTest(extra=extra):
                results = [self.response("priene-" + name) for name in
                           ("release", "publish", "review", "audit", "format", "polish")]
                results[-1].stdout += "\n  checked " + extra + " (read)"
                with mock.patch.object(pilot_cases.subprocess, "run", side_effect=results) as run:
                    error = self.run_pilot("--binary", str(self.binary), success=False)
                self.assertEqual(run.call_count, 6)
                self.assertNotIn("private-user", error)
                self.assertIn("priene-polish", error)

    def test_duplicate_case_must_show_both_copies(self):
        name = "priene-review"
        duplicate = self.response(name)
        duplicate.stdout = duplicate.stdout.replace("codex:/skills", "repo:/.agents/skills")
        with self.assertRaises(RuntimeError):
            pilot_cases.checked_report(duplicate, 1, name)

    def test_unexpected_boundary_or_extra_candidate_is_rejected(self):
        name = "priene-release"
        for report in (f"not_found: {name} (repo)\n  candidate outside_scope",
                       self.response(name).stdout + "\n  candidate missing"):
            with self.subTest(report=report), self.assertRaises(RuntimeError):
                pilot_cases.checked_report(subprocess.CompletedProcess([], 1, report), 0, name)

    def test_wrong_diagnosis_cannot_pass_by_mentioning_the_expected_reason(self):
        output = subprocess.CompletedProcess([], 1, "not_found: other (repo)\n  candidate outside_scope")
        with mock.patch.object(pilot_cases.subprocess, "run", return_value=output) as run:
            self.run_pilot("--binary", str(self.binary), success=False)
            self.assertEqual(run.call_count, 1)

    def test_client_counts_alone_cannot_substitute_an_unrelated_skill(self):
        external = ("priene-private", "repo", self.root / "SKILL.md")
        with mock.patch.object(pilot_cases.baseline, "CODEX", "codex"), \
             mock.patch.object(pilot_cases.baseline, "codex_skills",
                               side_effect=[[], [], [external] * 2, [external] * 2, [external], [external]]):
            error = self.run_pilot("--codex", success=False)
        self.assertNotIn("priene-private", error)

    def test_external_sources_are_filtered_regardless_of_reported_scope(self):
        working = self.root / "project"
        rows = [{"name": "priene-private", "scope": scope, "path": str(path / "SKILL.md")}
                for scope in ("repo", "user", "system")
                for path in (self.root / "outside", working / ".." / "outside")]
        self.assertEqual(pilot_cases.baseline.fixture_skills(rows, working, self.root / "home"), [])


if __name__ == "__main__":
    unittest.main()
