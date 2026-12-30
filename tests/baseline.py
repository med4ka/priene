"""Compare client discovery and file-copy behavior in disposable profiles."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time
import unittest


PACKAGE = Path(__file__).resolve().parents[1] / "skills" / "priene"
CODEX = shutil.which("codex.exe" if os.name == "nt" else "codex")
SKILLS = os.environ.get("PRIENE_SKILLS_CLI")


def fixture(root, folder, name, description="Test discovery in a disposable project."):
    package = root / folder / "skills" / name
    package.mkdir(parents=True)
    (package / "SKILL.md").write_text(
        f"---\nname: {name}\ndescription: {description}\n---\n\nSynthetic fixture.\n",
        encoding="utf-8",
    )
    return package


def contents(folder):
    """Compare relative paths and file contents, including scripts and references."""
    return {p.relative_to(folder): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


def profile(home):
    """Give each client isolated writable locations without inheriting API keys."""
    env = {key: os.environ[key] for key in (
        "PATH", "SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT", "LANG", "LC_ALL"
    ) if key in os.environ}
    env.update(HOME=str(home), USERPROFILE=str(home), DO_NOT_TRACK="1",
               DISABLE_TELEMETRY="1", NODE_DISABLE_COMPILE_CACHE="1")
    # A background plugin lookup can outlive Codex and keep its temporary
    # profile locked on Windows. Discovery fixtures need only local Git files.
    env["GIT_ALLOW_PROTOCOL"] = "file"
    for key in ("CODEX_HOME", "APPDATA", "LOCALAPPDATA", "XDG_DATA_HOME",
                "XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "TEMP", "TMP"):
        location = home / key
        location.mkdir(parents=True)
        env[key] = str(location)
    return env


def fixture_skills(skills, cwd, home):
    """Only accept paths within the disposable workspace and home, regardless of scope."""
    rows = []
    for skill in skills:
        name, scope = skill["name"], skill["scope"]
        if name != "priene" and not name.startswith("priene-"):
            continue
        path = Path(skill["path"])
        # On Windows, Codex can still read the real user's skills when HOME
        # points to a temporary profile. Keep scope errors inside the fixtures visible.
        if ".." in path.parts or not (path.is_relative_to(home) or path.is_relative_to(cwd)):
            continue
        rows.append((name, scope, path))
    return rows


def codex_skills(cwd, env):
    """Request metadata over stdio without starting an agent turn or sending prompts."""
    with subprocess.Popen(
        [CODEX, "app-server"], env=env, cwd=cwd, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, encoding="utf-8",
    ) as client:
        def send(message):
            client.stdin.write(json.dumps(message) + "\n")
            client.stdin.flush()

        def request(number, method, params):
            send(dict(id=number, method=method, params=params))
            for line in client.stdout:
                message = json.loads(line)
                if message.get("id") == number:
                    if "error" in message:
                        raise RuntimeError(f"Codex rejected {method}")
                    return message["result"]
            raise RuntimeError(f"Codex closed before replying to {method}")

        timer = threading.Timer(20, client.kill)
        timer.start()
        try:
            request(1, "initialize", {"clientInfo": {"name": "priene", "version": "0.1.0"}})
            send({"method": "initialized"})
            result = request(2, "skills/list", {"cwds": [str(cwd)], "forceReload": True})
            listing = result["data"][0]
            if listing.get("errors"):
                raise RuntimeError("Codex reported a skill discovery error")
            return fixture_skills(listing["skills"], cwd, Path(env["HOME"]))
        finally:
            client.stdin.close()
            try:
                client.wait(timeout=3)
            except subprocess.TimeoutExpired:
                client.kill()
            timer.cancel()


def cleanup_profile(profile_dir):
    """Allow Windows to release a transient app-server handle, then fail visibly."""
    for delay in (0.1, 0.2, 0.4, 0.8, 1.6, 3.2, 6.4, 8.0, 8.0):
        try:
            profile_dir.cleanup()
            return
        except PermissionError as exc:
            if getattr(exc, "winerror", None) != 32:
                raise
            time.sleep(delay)
    profile_dir.cleanup()


class Baseline(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="priene baseline ")
        self.addCleanup(cleanup_profile, temporary)
        self.root = Path(temporary.name).resolve()
        self.home = self.root / "home"
        self.env = profile(self.home)
        self.parent = self.root / "workspace"
        self.repo = self.parent / "old project"
        (self.repo / ".git").mkdir(parents=True)
        self.local = fixture(self.repo, ".agents", "priene-review")
        self.personal = fixture(self.home, ".agents", "priene-review")
        fixture(self.repo, ".agents", "priene-helper", "Mentions priene-absent only.")
        self.origin = fixture(self.repo, ".claude", "priene-release")
        fixture(self.repo, ".opencode", "priene-private")
        self.addCleanup(self.check_isolation)

    def check_isolation(self):
        self.assertTrue(self.local.is_relative_to(self.root))
        self.assertTrue(self.personal.is_relative_to(self.root))
        self.assertFalse((self.home / ".agents/skills/priene-release").exists())

    def test_external_install_cannot_supply_a_pilot_match(self):
        external = self.root / "other user" / ".agents/skills/priene-review/SKILL.md"
        entries = [
            {"name": "priene-review", "scope": "user", "path": str(external)},
            {"name": "priene-review", "scope": "user", "path": str(self.personal / "SKILL.md")},
            {"name": "priene-review", "scope": "repo", "path": str(self.local / "SKILL.md")},
        ]
        self.assertEqual(fixture_skills(entries[:1], self.repo, self.home), [])
        self.assertEqual(fixture_skills(entries, self.repo, self.home), [
            ("priene-review", "user", self.personal / "SKILL.md"),
            ("priene-review", "repo", self.local / "SKILL.md"),
        ])

    @unittest.skipUnless(CODEX, "Codex CLI unavailable")
    def test_standalone_skill_in_an_empty_project(self):
        temp = tempfile.TemporaryDirectory(prefix="priene skill only ")
        self.addCleanup(cleanup_profile, temp)
        root = Path(temp.name).resolve()
        env = profile(root / "personal")
        env["PATH"] = ""
        project = root / "project"
        (project / ".git").mkdir(parents=True)

        self.assertEqual(codex_skills(project, env), [])
        installed = project / ".agents/skills/priene"
        shutil.copytree(PACKAGE, installed)
        self.assertEqual(codex_skills(project, env), [("priene", "repo", installed / "SKILL.md")])
        self.assertEqual(contents(PACKAGE), contents(installed))

    @unittest.skipUnless(CODEX, "Codex CLI unavailable")
    def test_codex_discovery(self):
        user = fixture(self.home, "CODEX_HOME", "priene-review")
        fixture(self.home, ".agents", "priene-home-control")
        shutil.copytree(PACKAGE, self.repo / ".agents/skills/priene")
        before = contents(self.repo)
        parent = codex_skills(self.parent, self.env)
        local = codex_skills(self.repo, self.env)
        self.assertFalse(any(scope == "repo" for _, scope, _ in parent))
        self.assertIn(("priene-review", "repo", self.local / "SKILL.md"), local)
        self.assertIn(("priene-review", "user", user / "SKILL.md"), local)
        self.assertIn(("priene", "repo", self.repo / ".agents/skills/priene/SKILL.md"), local)
        self.assertIn("priene-helper", [name for name, _, _ in local])
        self.assertFalse({"priene-absent", "priene-private", "priene-release"}
                         & {name for name, _, _ in local})
        print("Codex HOME control visible:", any(n == "priene-home-control" for n, _, _ in local))
        self.assertEqual(contents(self.repo), before)

    @unittest.skipUnless(CODEX, "Codex CLI unavailable")
    def test_codex_lists_relocated_package_without_rewriting_it(self):
        reference = b"${CLAUDE_SKILL_DIR}/scripts/render.py"
        with (self.origin / "SKILL.md").open("ab") as stream:
            stream.write(reference)
        destination = self.repo / ".agents/skills/priene-release"
        shutil.copytree(self.origin, destination)
        self.assertIn(("priene-release", "repo", destination / "SKILL.md"),
                      codex_skills(self.repo, self.env))
        self.assertIn(reference, (destination / "SKILL.md").read_bytes())

    def vercel(self, directory, *flags):
        process = subprocess.run(
            [shutil.which("node"), str(Path(SKILLS).resolve(strict=True)), "list", *flags, "--json"],
            cwd=directory, env=self.env, capture_output=True, encoding="utf-8",
            timeout=20, check=True,
        )
        return json.loads(process.stdout)

    @unittest.skipUnless(SKILLS and shutil.which("node"), "Set PRIENE_SKILLS_CLI to bin/cli.mjs")
    def test_vercel_scopes(self):
        def listing(directory, *flags):
            return {(item["name"], item["scope"], Path(item["path"]))
                    for item in self.vercel(directory, *flags)}

        before = contents(self.repo)
        self.assertFalse(listing(self.parent))
        local = listing(self.repo)
        self.assertIn(("priene-review", "project", self.local), local)
        self.assertIn(("priene-release", "project", self.origin), local)
        self.assertEqual(listing(self.repo), local)
        self.assertIn(("priene-review", "global", self.personal), listing(self.repo, "-g"))
        self.assertNotIn("priene-absent", {name for name, _, _ in local})
        print("Vercel project:", sorted(name for name, _, _ in local))
        self.assertEqual(contents(self.repo), before)

    @unittest.skipUnless(SKILLS and shutil.which("node"), "Set PRIENE_SKILLS_CLI to bin/cli.mjs")
    def test_vercel_source_uses_xdg_state_when_configured(self):
        fixture(self.home, ".agents", "priene-manual")
        lock = Path(self.env["XDG_STATE_HOME"]) / "skills/.skill-lock.json"
        lock.parent.mkdir()
        entry = {"source": "fixture/tool", "sourceType": "github"}
        lock.write_text(json.dumps({"version": 3, "skills": {"priene-review": entry}}),
                        encoding="utf-8")
        before = lock.read_bytes()
        rows = self.vercel(self.repo, "-g")
        sources = {row["name"]: row["source"] for row in rows}
        self.assertEqual(sources["priene-review"], "fixture/tool")
        self.assertIsNone(sources["priene-manual"])
        self.assertEqual(self.vercel(self.repo, "-g"), rows)
        self.assertEqual(lock.read_bytes(), before)

    def test_offline_copy_control(self):
        """Recover every file from the saved copy after the source path disappears."""
        for rel, data in {
            "scripts/render.py": b"VERSION = 1\n",
            "references/guide.md": b"Offline reference\n",
            ".local-note": bytes(range(256)),
        }.items():
            path = self.origin / rel
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(data)
        expected = contents(self.origin)
        saved = self.root / "saved"
        shutil.copytree(self.origin, saved)
        self.origin.rename(self.root / "detached")
        self.assertFalse(self.origin.exists())
        target = self.parent / "new project/.agents/skills/priene-release"
        shutil.copytree(saved, target)
        self.assertEqual(contents(target), expected)
        self.assertEqual(len(expected), 4)

    def test_conflicting_script_control(self):
        """Equal manifests do not imply that the two packages are interchangeable."""
        incoming = self.root / "incoming"
        shutil.copytree(self.local, incoming)
        for folder, version in ((incoming, "incoming"), (self.local, "original")):
            (folder / "render.txt").write_text(version, encoding="utf-8")
        before = contents(self.local)
        self.assertEqual(before[Path("SKILL.md")], contents(incoming)[Path("SKILL.md")])
        self.assertNotEqual(before, contents(incoming))
        with self.assertRaises(FileExistsError):
            shutil.copytree(incoming, self.local)
        self.assertEqual(contents(self.local), before)


if __name__ == "__main__":
    unittest.main(verbosity=2)
