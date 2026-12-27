"""Exercise the real Linux process in temporary profiles without exhausting a disk."""

import json
import os
from pathlib import Path
import resource
import signal
import subprocess
import tempfile
import time
import unittest


BINARY = Path(__file__).resolve().parents[1] / "target" / "debug" / "priene"


def small_file_limit():
    """A per-process write ceiling makes the kernel reject a partial copy."""
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (65536, 65536))


class BackupFaults(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.private = self.root / "private"
        self.private.mkdir(mode=0o700)
        self.package = self.root / "repo/.agents/skills/review"
        self.package.mkdir(parents=True)
        (self.root / "repo/.git").mkdir()
        self.skill = self.package / "SKILL.md"
        self.skill.write_bytes(b"---\nname: review\ndescription: Test.\n---\n")
        with (self.package / "large.bin").open("wb") as data:
            data.truncate(32 * 1024 * 1024)

    def start(self, **options):
        process = subprocess.Popen(
            [BINARY, "backup", "--from", "codex", "--cwd", "repo",
             "--skill", self.package, "--out", "private/save", "--apply", "--format", "json"],
            cwd=self.root, env={"HOME": str(self.root / "home")}, stdout=subprocess.PIPE,
            **options,
        )
        self.addCleanup(process.__exit__, None, None, None)
        self.addCleanup(process.kill)
        return process

    def pause_while_copying(self):
        process = self.start()
        deadline = time.monotonic() + 30
        while process.poll() is None and time.monotonic() < deadline:
            if any(self.private.glob(".priene-*/files/large.bin")):
                process.send_signal(signal.SIGSTOP)
                _, status = os.waitpid(process.pid, os.WUNTRACED)
                self.assertTrue(os.WIFSTOPPED(status))
                return process
            time.sleep(0.005)
        self.fail("No copy in progress")

    def assert_unpublished(self, process):
        output, _ = process.communicate(timeout=30)
        self.assertEqual(process.returncode, 3)
        self.assertEqual(json.loads(output)["status"], "incomplete")
        self.assertEqual(list(self.private.iterdir()), [])

    def test_kernel_write_limit(self):
        self.assert_unpublished(self.start(preexec_fn=small_file_limit))

    def test_source_changed_after_inventory(self):
        process = self.pause_while_copying()
        self.skill.write_bytes(self.skill.read_bytes().replace(b"Test", b"Edit"))
        process.send_signal(signal.SIGCONT)
        self.assert_unpublished(process)
        self.assertIn(b"Edit", self.skill.read_bytes())

    def test_abrupt_stop_never_publishes_partial_files(self):
        process = self.pause_while_copying()
        process.kill()
        process.wait(timeout=10)
        self.assertFalse((self.private / "save").exists())
        self.assertTrue(self.skill.is_file())
        leftovers = list(self.private.iterdir())
        self.assertEqual(len(leftovers), 1)
        self.assertTrue(leftovers[0].name.startswith(".priene-"))
        self.assertEqual(leftovers[0].stat().st_mode & 0o077, 0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
