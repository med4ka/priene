"""Build and smoke-test native release candidates without publishing them."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import tomllib
import zipfile

from release_check import BINARY, MIB, ROOT, environment, require


def archive_files(entries, mode, compression):
    """Use fixed timestamps and Unix permissions even on Windows build hosts."""
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as bundle:
        for name, source in entries:
            require(not source.is_symlink(), f"Refusing a linked input: {name}")
            info = zipfile.ZipInfo(name)
            info.create_system = 3
            info.external_attr = (0o100000 | mode) << 16
            bundle.writestr(info, source.read_bytes(), compress_type=compression)
    return data


def binary_archive(binary):
    require(0 < binary.stat().st_size <= 10 * MIB, "Expected a nonempty CLI up to 10 MiB")
    return archive_files([(binary.name, binary)], 0o755, zipfile.ZIP_DEFLATED)


def skill_archive(skill):
    # Store the two small text files verbatim so zlib versions cannot change the skill digest.
    paths = ("SKILL.md", "agents/openai.yaml")
    return archive_files([(f"priene/{name}", skill / name) for name in paths],
                         0o644, zipfile.ZIP_STORED)


def checksum(path, data):
    return f"{hashlib.sha256(data).hexdigest()}  {path.name}\n".encode("ascii")


def verify(path):
    expected = checksum(path, path.read_bytes())
    require(path.with_suffix(".zip.sha256").read_bytes() == expected, "ZIP checksum mismatch")


def save(path, archive):
    sidecar = path.with_suffix(".zip.sha256")
    if sidecar.exists():
        raise FileExistsError(sidecar)
    with path.open("xb") as output:
        output.write(archive.getbuffer())
    with sidecar.open("xb") as output:
        output.write(checksum(path, archive.getbuffer()))
    verify(path)
    print(sidecar.read_text(encoding="ascii").strip())


def smoke_test(cli, skill, version):
    """Run only our newly built ZIP contents in a disposable, empty profile."""
    with tempfile.TemporaryDirectory(prefix="priene package ") as temp:
        root = Path(temp).resolve()
        env = environment(root)
        with zipfile.ZipFile(cli) as bundle:
            binary = Path(bundle.extract(BINARY, root))
            binary.chmod(bundle.getinfo(BINARY).external_attr >> 16 & 0o777)
        with zipfile.ZipFile(skill) as bundle:
            bundle.extractall(root / "skills")

        def run(*args):
            return subprocess.check_output([binary, *args], cwd=root, env=env,
                                           encoding="utf-8", timeout=15)

        require(run("--version").strip() == f"priene {version}", "CLI version mismatch")
        require("--version" in run("--help"), "Missing version help")
        result = json.loads(run("list", "--skills-dir", "skills", "--format", "json"))
        require(result["status"] == "complete" and
                [row["name"] for row in result["rows"]] == ["priene"], "Invalid skill ZIP")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target/dist",
                        help="A new directory for the two ZIPs and their checksums")
    output = parser.parse_args().output
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    compiler = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, encoding="utf-8")
    host = next(line.split()[1] for line in compiler.splitlines() if line.startswith("host:"))
    build = subprocess.check_output(
        ["cargo", "build", "--release", "--locked", "--message-format=json-render-diagnostics"],
        cwd=ROOT, encoding="utf-8")
    binary = ROOT / "target/release" / BINARY
    require(any(json.loads(line).get("executable") == str(binary) for line in build.splitlines()),
            "Use the default native Cargo target and output directory")
    cli = binary_archive(binary)
    skill = skill_archive(ROOT / "skills/priene")
    smoke_test(cli, skill, version)
    output.mkdir(parents=True)
    save(output / f"priene-v{version}-{host}.zip", cli)
    save(output / f"priene-v{version}-skill.zip", skill)


if __name__ == "__main__":
    main()
