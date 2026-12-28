"""Check distribution contents and integrity without running a compiler."""

import hashlib
from pathlib import Path
import tempfile
import unittest
import zipfile

import package_release as package


class DistributionTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.skill = self.root / "skills/priene"
        (self.skill / "agents").mkdir(parents=True)
        (self.skill / "SKILL.md").write_bytes(b"manifest")
        (self.skill / "LICENSE").write_bytes(package.LICENSE.read_bytes())
        (self.skill / "agents/openai.yaml").write_bytes(b"metadata")
        (self.skill / ".env").write_bytes(b"private")
        self.binary = self.root / "priene.exe"
        self.binary.write_bytes(b"binary")
        self.notices = self.root / "THIRD-PARTY-NOTICES.txt"
        self.notices.write_bytes(b"dependency licenses")

    def test_skill_only_includes_the_public_manifest_metadata_and_license(self):
        archive = package.skill_archive(self.skill)
        with zipfile.ZipFile(archive) as bundle:
            self.assertEqual(bundle.namelist(), ["priene/SKILL.md", "priene/agents/openai.yaml",
                                                 "priene/LICENSE"])
            self.assertEqual(bundle.read("priene/LICENSE"), package.LICENSE.read_bytes())
            self.assertEqual(bundle.read("priene/SKILL.md"), b"manifest")
            self.assertTrue(all(entry.compress_type == zipfile.ZIP_STORED
                                for entry in bundle.infolist()))
        (self.skill / "agents/openai.yaml").unlink()
        with self.assertRaises(FileNotFoundError):
            package.skill_archive(self.skill)

    def test_skill_and_repository_licenses_must_agree(self):
        (self.skill / "LICENSE").write_bytes(b"different")
        with self.assertRaises(RuntimeError):
            package.skill_archive(self.skill)

    def test_binary_archive_is_reproducible_and_executable(self):
        for name in ["priene", "priene.exe"]:
            binary = self.root / name
            binary.write_bytes(b"binary")
            first = package.binary_archive(binary, self.notices)
            binary.touch()
            self.assertEqual(first.getvalue(), package.binary_archive(binary, self.notices).getvalue())
            with zipfile.ZipFile(first) as bundle:
                self.assertEqual(bundle.namelist(), [name, "LICENSE", "THIRD-PARTY-NOTICES.txt"])
                self.assertEqual(bundle.read("LICENSE"), package.LICENSE.read_bytes())
                self.assertEqual(bundle.read("THIRD-PARTY-NOTICES.txt"), b"dependency licenses")
                self.assertEqual(bundle.getinfo("LICENSE").external_attr >> 16 & 0o777, 0o644)
                self.assertEqual(bundle.read(name), b"binary")
                self.assertEqual(bundle.getinfo(name).external_attr >> 16 & 0o777, 0o755)

    def test_rejects_empty_or_oversized_executables(self):
        for size in [0, 10 * 1024 * 1024 + 1]:
            with self.binary.open("wb") as file:
                file.truncate(size)
            with self.assertRaises(RuntimeError):
                package.binary_archive(self.binary, self.notices)

    def test_check_file_covers_the_zip_and_rejects_changes(self):
        archive = self.root / "priene-v1-test.zip"
        package.save(archive, package.binary_archive(self.binary, self.notices))
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksum = self.root / (archive.name + ".sha256")
        self.assertEqual(checksum.read_bytes(), f"{digest}  {archive.name}\n".encode())
        package.verify(archive)
        archive.write_bytes(b"modified")
        with self.assertRaises(RuntimeError):
            package.verify(archive)
        with self.assertRaises(FileExistsError):
            package.save(archive, package.binary_archive(self.binary, self.notices))
        self.assertEqual(archive.read_bytes(), b"modified")

    def test_no_incomplete_pair_if_a_checksum_already_exists(self):
        archive = self.root / "priene.zip"
        (self.root / "priene.zip.sha256").write_bytes(b"existing")
        with self.assertRaises(FileExistsError):
            package.save(archive, package.binary_archive(self.binary, self.notices))
        self.assertFalse(archive.exists())


if __name__ == "__main__":
    unittest.main()
