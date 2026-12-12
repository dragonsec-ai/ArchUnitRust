"""Exercise the same native architecture test against passing and failing source."""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
from pathlib import Path


FORBIDDEN_API = '''pub fn health() -> &'static str {
    let _version = crate::persistence::schema_version();
    "ok"
}
'''
EXPECTED_EVIDENCE = (
    "File 'src/api.rs' depends on forbidden file 'src/persistence.rs'. "
    "Evidence: src/api.rs -> src/persistence.rs [path_reference]."
)
FORBIDDEN_WORKSPACE_API = '''pub fn health() -> &'static str {
    let _version = storage::schema_version();
    "ok"
}
'''
WORKSPACE_EVIDENCE = (
    "Layer 'api' depends on forbidden layer 'storage'. "
    "File dependency: 'crates/service/src/api.rs' -> 'crates/storage/src/lib.rs'. "
    "Evidence: crates/service/src/api.rs -> crates/storage/src/lib.rs [path_reference]."
)


def run_cargo(arguments, consumer, environment, logfile):
    result = subprocess.run(
        ["cargo", *arguments],
        cwd=consumer,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    logfile.write_text(result.stdout, encoding="utf-8")
    return result


def fail_with_log(message, result):
    raise SystemExit(f"{message}\n\n{result.stdout}")


def verify_archive_resolution(consumer, crate_root, version, host, environment, evidence):
    metadata = run_cargo(
        ["metadata", "--format-version", "1", "--filter-platform", host],
        consumer,
        environment,
        evidence / "cargo-metadata.log",
    )
    if metadata.returncode:
        fail_with_log("Could not resolve the standalone consumer.", metadata)
    # Cargo's JSON is on stdout, but resolving dependencies can also emit diagnostics.
    metadata_json = next(line for line in metadata.stdout.splitlines() if line.startswith("{"))
    packages = json.loads(metadata_json)["packages"]
    resolved = [package for package in packages if package["name"] == "archunit"]
    if len(resolved) != 1 or (
        resolved[0]["version"] != version
        or Path(resolved[0]["manifest_path"]).resolve() != (crate_root / "Cargo.toml").resolve()
    ):
        raise SystemExit(f"The consumer did not resolve archunit {version} from the extracted archive.")


def archive_patch(crate_root):
    package_path = json.dumps(crate_root.as_posix(), ensure_ascii=False)
    return f"\n[patch.crates-io]\narchunit = {{ path = {package_path} }}\n"


def verify_workspace(fixture, workspace, crate_root, version, host, environment, evidence):
    evidence.mkdir(exist_ok=True)
    shutil.copytree(fixture, workspace, ignore=shutil.ignore_patterns("Cargo.lock", "target"))
    manifest = workspace / "Cargo.toml"
    manifest.write_text(manifest.read_text(encoding="utf-8") + archive_patch(crate_root), encoding="utf-8")
    installed = run_cargo(
        ["add", "--package", "service", "--dev", f"archunit@={version}"],
        workspace,
        environment,
        evidence / "install.log",
    )
    if installed.returncode:
        fail_with_log("Could not install the packaged crate in the workspace.", installed)
    verify_archive_resolution(workspace, crate_root, version, host, environment, evidence)

    command = ["test", "--workspace", "--locked"]
    passing = run_cargo(command, workspace, environment, evidence / "passing.log")
    if passing.returncode or "api_stays_out_of_storage ... ok" not in passing.stdout:
        fail_with_log("Expected the documented workspace rule to pass.", passing)

    source = workspace / "crates/service/src/api.rs"
    original = source.read_bytes()
    try:
        source.write_text(FORBIDDEN_WORKSPACE_API, encoding="utf-8")
        failing = run_cargo(command, workspace, environment, evidence / "failing.log")
        if (
            not failing.returncode
            or "api_stays_out_of_storage ... FAILED" not in failing.stdout
            or WORKSPACE_EVIDENCE not in failing.stdout
        ):
            fail_with_log("Expected the workspace edit to report the forbidden layer dependency.", failing)
    finally:
        source.write_bytes(original)

    restored = run_cargo(command, workspace, environment, evidence / "restored.log")
    if restored.returncode or "api_stays_out_of_storage ... ok" not in restored.stdout:
        fail_with_log("Expected the documented workspace rule to pass after restoring source.", restored)


def verify(fixture, archive, expected_revision, evidence, workspace_fixture=None):
    evidence.mkdir(parents=True, exist_ok=True)
    template = (fixture / "Cargo.toml.template").read_text(encoding="utf-8")
    version_requirement = tomllib.loads(template)["dev-dependencies"]["archunit"]
    if not version_requirement.startswith("="):
        raise SystemExit("The registry consumer must specify one exact archunit version.")
    version = version_requirement[1:]

    with tempfile.TemporaryDirectory(prefix="archunit-package-check-") as temporary:
        work = Path(temporary)
        with tarfile.open(archive, "r:gz") as packaged:
            packaged.extractall(work, filter="data")
        crate_root = work / f"archunit-{version}"
        identity = json.loads((crate_root / ".cargo_vcs_info.json").read_text(encoding="utf-8"))
        actual_revision = identity["git"]["sha1"]
        if actual_revision != expected_revision or identity["git"].get("dirty", False):
            raise SystemExit(
                f"Expected a clean archive from {expected_revision}, found {identity['git']}."
            )
        with archive.open("rb") as archive_bytes:
            archive_sha256 = hashlib.file_digest(archive_bytes, "sha256").hexdigest()
        archive_evidence = {"version": version, "commit": actual_revision, "sha256": archive_sha256}
        (evidence / "archive.json").write_text(
            json.dumps(archive_evidence, indent=2) + "\n",
            encoding="utf-8",
        )

        consumer = work / "consumer"
        for directory in ("src", "tests"):
            shutil.copytree(fixture / directory, consumer / directory)
        (consumer / "Cargo.toml").write_text(
            template + archive_patch(crate_root),
            encoding="utf-8",
        )
        environment = os.environ.copy()
        environment.setdefault("CARGO_TARGET_DIR", str(work / "target"))
        environment["CARGO_TERM_COLOR"] = "never"

        compiler = subprocess.check_output(["rustc", "-vV"], cwd=consumer, text=True)
        (evidence / "rustc.txt").write_text(compiler, encoding="utf-8")
        host = next(line.removeprefix("host: ") for line in compiler.splitlines() if line.startswith("host: "))
        verify_archive_resolution(consumer, crate_root, version, host, environment, evidence)

        command = ["test", "--locked", "--test", "architecture"]
        passing = run_cargo(command, consumer, environment, evidence / "passing.log")
        if passing.returncode or "api_does_not_depend_on_persistence ... ok" not in passing.stdout:
            fail_with_log("Expected the fixture's native architecture test to pass.", passing)

        compatibility = run_cargo(
            ["test", "--locked", "--test", "compatibility"],
            consumer,
            environment,
            evidence / "compatibility.log",
        )
        if compatibility.returncode or any(
            f"{test} ... ok" not in compatibility.stdout
            for test in (
                "native_assertion_accepts_a_downstream_object_safe_rule",
                "json_and_csv_graphs_agree_on_documented_fields",
            )
        ):
            fail_with_log("Expected the downstream compatibility tests to pass.", compatibility)

        (consumer / "src" / "api.rs").write_text(FORBIDDEN_API, encoding="utf-8")
        failing = run_cargo(command, consumer, environment, evidence / "failing.log")
        if (
            not failing.returncode
            or "api_does_not_depend_on_persistence ... FAILED" not in failing.stdout
            or EXPECTED_EVIDENCE not in failing.stdout
        ):
            fail_with_log("Expected the source-only edit to produce the forbidden dependency finding.", failing)

        if workspace_fixture is not None:
            verify_workspace(
                workspace_fixture, work / "workspace", crate_root, version, host, environment,
                evidence / "workspace",
            )

    print(f"Verified archunit {version} from {actual_revision} on passing and failing consumer source.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--workspace-fixture", type=Path)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    options = parser.parse_args()
    verify(options.fixture, options.archive, options.revision, options.evidence, options.workspace_fixture)


if __name__ == "__main__":
    main()
