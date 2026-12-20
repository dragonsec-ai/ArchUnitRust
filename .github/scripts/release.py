"""Stage release metadata and verify an explicitly selected source and package."""
import argparse
import datetime
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tomllib
import urllib.error
import urllib.request

REPOSITORY = "https://github.com/LukasNiessen/ArchUnitRust"
METADATA_FILES = (
    "Cargo.toml", "Cargo.lock", "CHANGELOG.md", "README.md", "docs/index.md",
    "tests/fixtures/registry_consumer/Cargo.toml.template",
)


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def version_tuple(version):
    if not re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", version):
        raise ValueError(f"Expected a stable x.y.z version, got {version!r}")
    return tuple(map(int, version.split(".")))


def fetch(url):
    request = urllib.request.Request(url, headers={
        "User-Agent": f"ArchUnitRust release automation ({REPOSITORY})",
    })
    with urllib.request.urlopen(request, timeout=45) as response:
        return response.read()


def registry_versions():
    try:
        data = json.loads(fetch("https://crates.io/api/v1/crates/archunit"))
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return {}
        raise
    if (data["crate"].get("repository") or "").rstrip("/") != REPOSITORY:
        raise RuntimeError("The existing archunit crate belongs to a different repository.")
    # Include yanked versions: their version numbers cannot be reused either.
    return {entry["num"]: entry for entry in data["versions"]}


def already_published(version, versions):
    requested = version_tuple(version)
    stable = [version_tuple(v) for v in versions if re.fullmatch(r"\d+\.\d+\.\d+", v)]
    if stable and requested < max(stable):
        raise RuntimeError(f"archunit {version} is older than a version already published.")
    if version not in versions:
        return False
    if versions[version]["yanked"]:
        raise RuntimeError(f"archunit {version} is yanked and cannot be reused.")
    return True


def verify_registry(version, revision, expected_checksum):
    info = json.loads(fetch(f"https://crates.io/api/v1/crates/archunit/{version}"))["version"]
    if info["num"] != version or info["yanked"]:
        raise RuntimeError(f"crates.io did not return an active archunit {version}.")
    if info["checksum"] != expected_checksum:
        raise RuntimeError("The registry checksum differs from the tested package.")
    archive = fetch(f"https://static.crates.io/crates/archunit/archunit-{version}.crate")
    if hashlib.sha256(archive).hexdigest() != expected_checksum:
        raise RuntimeError("The downloaded archive does not match the registry checksum.")
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as crate:
        metadata = crate.extractfile(f"archunit-{version}/.cargo_vcs_info.json")
        if metadata is None:
            raise RuntimeError("Published crate has no source commit metadata.")
        identity = json.load(metadata)["git"]
    if identity["sha1"] != revision or identity.get("dirty", False):
        raise RuntimeError("The registry archive is not from the selected clean commit.")
    print(f"Verified archunit {version} at {revision} with SHA-256 {expected_checksum}.")


def replace_once(content, pattern, replacement, path):
    result, count = re.subn(pattern, lambda _: replacement, content, count=1, flags=re.MULTILINE)
    if count != 1:
        raise RuntimeError(f"Missing release version field in {path}")
    return result


def update_metadata(root, old, new, source, today=None):
    today = today or datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    manifest_path = root / "Cargo.toml"
    manifest = manifest_path.read_text(encoding="utf-8")
    manifest = replace_once(manifest, rf'^version = "{re.escape(old)}"$',
                            f'version = "{new}"', manifest_path)
    manifest_path.write_text(manifest, encoding="utf-8")

    lock_path = root / "Cargo.lock"
    lock = lock_path.read_text(encoding="utf-8")
    lock = replace_once(lock, rf'(\[\[package\]\]\nname = "archunit"\n)version = "{re.escape(old)}"',
                        f'[[package]]\nname = "archunit"\nversion = "{new}"', lock_path)
    lock_path.write_text(lock, encoding="utf-8")

    fixture_path = root / METADATA_FILES[-1]
    fixture = fixture_path.read_text(encoding="utf-8")
    fixture = replace_once(fixture, r'^archunit = "=[^"]+"$', f'archunit = "={new}"', fixture_path)
    fixture_path.write_text(fixture, encoding="utf-8")

    for name in ("README.md", "docs/index.md"):
        path = root / name
        content = path.read_text(encoding="utf-8")
        for before, after in (
            (f"archunit@{old}", f"archunit@{new}"),
            (f"archunit@={old}", f"archunit@={new}"),
            (f'archunit = "{old}"', f'archunit = "{new}"'),
            (f'archunit = "={old}"', f'archunit = "={new}"'),
            (f"archunit\N{GRAVE ACCENT} {old}", f"archunit\N{GRAVE ACCENT} {new}"),
            (f"ArchUnitRust {old} installs", f"ArchUnitRust {new} installs"),
        ):
            content = content.replace(before, after)
        path.write_text(content, encoding="utf-8")

    changelog_path = root / "CHANGELOG.md"
    changelog = changelog_path.read_text(encoding="utf-8")
    if f"## [{new}]" not in changelog:
        heading = (
            f"## [Unreleased]\n\n## [{new}] - {today}\n\n"
            f"- Release prepared from [{source[:7]}]({REPOSITORY}/commit/{source})."
        )
        changelog = changelog.replace("## [Unreleased]", heading, 1)
        changelog += f"\n[{new}]: {REPOSITORY}/releases/tag/v{new}\n"
    changelog = re.sub(r"(?m)^\[Unreleased\]: .+$",
                       f"[Unreleased]: {REPOSITORY}/compare/v{new}...HEAD", changelog)
    changelog_path.write_text(changelog, encoding="utf-8")


def manifest_version(root):
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    if manifest["package"]["name"] != "archunit":
        raise RuntimeError("This workflow only publishes archunit.")
    return manifest["package"]["version"]


def validate_metadata(root, version):
    current = manifest_version(root)
    if current != version:
        raise RuntimeError(f"Requested archunit {version}, but Cargo.toml declares {current}.")
    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    locked = [package["version"] for package in lock["package"] if package["name"] == "archunit"]
    if locked != [version]:
        raise RuntimeError("Cargo.lock must carry the selected archunit version.")
    fixture = tomllib.loads((root / METADATA_FILES[-1]).read_text(encoding="utf-8"))
    if fixture["dev-dependencies"]["archunit"] != f"={version}":
        raise RuntimeError("The registry consumer must pin the selected version.")
    for path in ("README.md", "docs/index.md"):
        documentation = (root / path).read_text(encoding="utf-8")
        for expected in (f"cargo add --dev archunit@{version}", f'archunit = "{version}"'):
            if expected not in documentation:
                raise RuntimeError(f"{path} must show the selected installation version.")
        workspace_install = (
            f'cargo add --package service --dev "archunit@={version}"',
            f'archunit = "={version}"',
        )
        if path == "docs/index.md" and any(step not in documentation for step in workspace_install):
            raise RuntimeError("The workspace quickstart must pin the selected version.")
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    if not re.search(rf"(?m)^## \[{re.escape(version)}\] - ", changelog):
        raise RuntimeError("CHANGELOG.md must have a heading for the selected version.")


def validate_request(version, revision, evidence_path):
    version_tuple(version)
    if not re.fullmatch(r"[0-9a-f]{40}", revision) or revision != git("rev-parse", "HEAD"):
        raise RuntimeError("The selected release commit must equal the checked-out full SHA.")
    if git("status", "--porcelain"):
        raise RuntimeError("Release checkout must be clean.")
    validate_metadata(Path.cwd(), version)
    evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
    if evidence["version"] != version or evidence["commit"] != revision:
        raise RuntimeError("Consumer evidence is for a different version or revision.")
    checksum = evidence["sha256"]
    if not re.fullmatch(r"[0-9a-f]{64}", checksum):
        raise RuntimeError("Consumer evidence must include the artifact's SHA-256.")
    return checksum


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    stage = commands.add_parser("stage", help="Update release metadata in a clean local worktree")
    stage.add_argument("version")
    for command in ("plan", "verify"):
        operation = commands.add_parser(command)
        operation.add_argument("version")
        operation.add_argument("revision")
        operation.add_argument("evidence", type=Path)
        if command == "verify":
            operation.add_argument("--local-archive", type=Path)
    args = parser.parse_args(argv)
    version = args.version
    if args.command == "stage":
        stable, separator, candidate = version.partition("-rc.")
        version_tuple(stable)
        if separator and not re.fullmatch(r"[1-9][0-9]*", candidate):
            raise RuntimeError("Expected a candidate version such as 1.0.0-rc.1.")
        if git("status", "--porcelain"):
            raise RuntimeError("Stage release metadata from a clean worktree.")
        root = Path.cwd()
        current = manifest_version(root)
        validate_metadata(root, current)
        if version == current:
            raise RuntimeError(f"The manifest already declares {version}.")
        update_metadata(root, current, version, git("rev-parse", "HEAD"))
        validate_metadata(root, version)
        return

    checksum = validate_request(version, args.revision, args.evidence)
    if args.command == "plan":
        retry = already_published(version, registry_versions())
        if retry:
            verify_registry(version, args.revision, checksum)
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
            output.write(f"version={version}\nsha={args.revision}\npublish={str(not retry).lower()}\n")
    elif args.local_archive:
        with args.local_archive.open("rb") as archive:
            if hashlib.file_digest(archive, "sha256").hexdigest() != checksum:
                raise RuntimeError("The rebuilt archive differs from the tested package.")
    else:
        verify_registry(version, args.revision, checksum)


if __name__ == "__main__":
    main()
