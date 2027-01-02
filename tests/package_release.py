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

LICENSE = ROOT / "LICENSE"


def dependency_notices(host):
    """Collect the license texts shipped by locked crates for this native build."""
    result = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host],
        cwd=ROOT, encoding="utf-8")
    sections = ["Priene build dependencies and third-party notices"]
    for package in json.loads(result)["packages"]:
        directory = Path(package["manifest_path"]).parent
        if directory == ROOT:
            continue
        name = f"{package['name']} {package['version']}"
        files = sorted(p for p in directory.iterdir() if p.is_file() and
                       p.name.lower().startswith(("license", "copyright", "notice")))
        require(files and package["license"], f"Review missing license files for {name}")
        sections.append(f"{name} ({package['license']})")
        for path in files:
            sections.append(f"{path.name}\n{path.read_text(encoding='utf-8').strip()}")
    return "\n\n".join(sections) + "\n"


def archive_files(entries, compression):
    """Use fixed timestamps and Unix permissions even on Windows build hosts."""
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as bundle:
        for name, source, mode in entries:
            require(not source.is_symlink(), f"Refusing a linked input: {name}")
            info = zipfile.ZipInfo(name)
            info.create_system = 3
            info.external_attr = (0o100000 | mode) << 16
            bundle.writestr(info, source.read_bytes(), compress_type=compression)
    return data


def binary_archive(binary, notices):
    require(0 < binary.stat().st_size <= 10 * MIB, "Expected a nonempty CLI up to 10 MiB")
    return archive_files([(binary.name, binary, 0o755), ("LICENSE", LICENSE, 0o644),
                          ("THIRD-PARTY-NOTICES.txt", notices, 0o644)], zipfile.ZIP_DEFLATED)


def skill_archive(skill):
    # Store text verbatim so zlib versions cannot change the skill digest.
    paths = ("SKILL.md", "agents/openai.yaml", "LICENSE")
    require((skill / "LICENSE").read_bytes() == LICENSE.read_bytes(), "Skill license mismatch")
    return archive_files([(f"priene/{name}", skill / name, 0o644) for name in paths],
                         zipfile.ZIP_STORED)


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
        (root / "empty/.git").mkdir(parents=True)
        quick = json.loads(run("quick", "--cwd", "empty", "--format", "json"))
        require(quick["command"] == "quick" and quick["status"] == "empty"
                and quick["skill_ids"] == 0 and not quick["activation_checked"],
                "Unexpected quick check in an empty project")
        demo = run("demo")
        require("1 available  1 source only  1 conflict  0 incomplete" in demo and
                "modified scripts/render.py" in demo and "claude_skill_dir" in demo and
                str(root) not in demo, "Unexpected migration demo in the extracted CLI")
        require(not list(root.glob("priene-demo-*")), "Demo left temporary data behind")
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
    with tempfile.TemporaryDirectory(prefix="priene notices ") as temp:
        notices = Path(temp) / "THIRD-PARTY-NOTICES.txt"
        notices.write_text(dependency_notices(host), encoding="utf-8", newline="\n")
        cli = binary_archive(binary, notices)
    skill = skill_archive(ROOT / "skills/priene")
    smoke_test(cli, skill, version)
    output.mkdir(parents=True)
    save(output / f"priene-v{version}-{host}.zip", cli)
    save(output / f"priene-v{version}-skill.zip", skill)


if __name__ == "__main__":
    main()
