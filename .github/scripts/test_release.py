import contextlib
import hashlib
import io
import json
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import release


def crate_archive(version, revision, dirty=False):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        identity = json.dumps({"git": {"sha1": revision, "dirty": dirty}}).encode()
        member = tarfile.TarInfo(f"archunit-{version}/.cargo_vcs_info.json")
        member.size = len(identity)
        archive.addfile(member, io.BytesIO(identity))
    return buffer.getvalue()


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.repo = work / "repo"
        self.repo.mkdir()
        self.output = work / "output"
        self.evidence = work / "archive.json"
        self.revision = "a" * 40
        self.dirty = False
        self.enterContext(contextlib.chdir(self.repo))
        self.enterContext(patch.dict("os.environ", {"GITHUB_OUTPUT": str(self.output)}))
        self.enterContext(patch.object(release, "git", side_effect=self.read_git))

        install = 'cargo add --dev archunit@1.0.0\narchunit = "1.0.0"\n'
        files = {
            "Cargo.toml": '[package]\nname = "archunit"\nversion = "1.0.0"\n',
            "Cargo.lock": 'version = 4\n[[package]]\nname = "archunit"\nversion = "1.0.0"\n'
                          '[[package]]\nname = "other"\nversion = "1.0.0"\n',
            "README.md": install,
            "docs/index.md": (
                'cargo add --dev archunit@1.0.0\nUse `archunit = "1.0.0"` in the manifest.\n'
                'cargo add --package service --dev "archunit@=1.0.0"\n'
                'archunit = "=1.0.0"\n'
            ),
            "CHANGELOG.md": "# Changelog\n\n## [Unreleased]\n\n## [1.0.0] - 2026-12-11\n"
                            "[Unreleased]: old\n",
            release.METADATA_FILES[-1]: '[dev-dependencies]\narchunit = "=1.0.0"\n',
        }
        for name, content in files.items():
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content, encoding="utf-8")
        self.archive = crate_archive("1.0.0", self.revision)
        self.digest = hashlib.sha256(self.archive).hexdigest()
        self.evidence.write_text(json.dumps({
            "version": "1.0.0", "commit": self.revision, "sha256": self.digest,
        }), encoding="utf-8")

    def read_git(self, *args):
        if args == ("rev-parse", "HEAD"):
            return self.revision
        if args == ("status", "--porcelain"):
            return " M Cargo.toml" if self.dirty else ""
        raise AssertionError(f"Unexpected Git command: {args}")

    def plan(self, version="1.0.0", revision=None):
        release.main(["plan", version, revision or self.revision, str(self.evidence)])

    def verify(self, *args):
        release.main(["verify", "1.0.0", self.revision, str(self.evidence), *args])

    def registry_info(self, digest, yanked=False):
        return json.dumps({
            "version": {"num": "1.0.0", "checksum": digest, "yanked": yanked},
        }).encode()

    def test_candidate_metadata_stays_in_the_worktree(self):
        release.main(["stage", "1.1.0-rc.1"])
        release.validate_metadata(Path.cwd(), "1.1.0-rc.1")
        lock = Path("Cargo.lock").read_text(encoding="utf-8")
        self.assertIn('name = "other"\nversion = "1.0.0"', lock)
        guide = Path("docs/index.md").read_text(encoding="utf-8")
        self.assertIn('cargo add --package service --dev "archunit@=1.1.0-rc.1"', guide)
        self.assertIn('archunit = "=1.1.0-rc.1"', guide)
        self.assertIn("## [1.0.0] - 2026-12-11", Path("CHANGELOG.md").read_text(encoding="utf-8"))
        self.assertEqual(self.revision, release.git("rev-parse", "HEAD"))

    def test_unselected_and_mismatched_release_inputs_fail_before_registry_access(self):
        with patch.object(release, "fetch") as fetch:
            with self.assertRaisesRegex(RuntimeError, r"Cargo\.toml declares 1\.0\.0"):
                self.plan("0.0.10")
            with self.assertRaisesRegex(RuntimeError, "checked-out full SHA"):
                self.plan(revision="b" * 40)
            for value in ("v1.0.0", "1.0.0-rc.1", "1.0", "01.0.0", "../other"):
                with self.subTest(value=value), self.assertRaises(ValueError):
                    self.plan(value)
            fetch.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_mismatched_metadata_or_evidence_fails_before_publication(self):
        metadata = self.repo / release.METADATA_FILES[-1]
        original = metadata.read_text(encoding="utf-8")
        metadata.write_text(original.replace("1.0.0", "0.0.10"), encoding="utf-8")
        with self.assertRaisesRegex(RuntimeError, "registry consumer"):
            release.validate_metadata(self.repo, "1.0.0")
        self.dirty = True
        with self.assertRaisesRegex(RuntimeError, "checkout must be clean"):
            self.plan()
        self.dirty = False
        metadata.write_text(original, encoding="utf-8")
        evidence = json.loads(self.evidence.read_text(encoding="utf-8"))
        evidence["commit"] = "0" * 40
        self.evidence.write_text(json.dumps(evidence), encoding="utf-8")
        with self.assertRaisesRegex(RuntimeError, "different version or revision"):
            self.plan()

    def test_first_publication_and_retry_keep_the_same_version_and_commit(self):
        with patch.object(release, "registry_versions", return_value={"0.0.10": {"yanked": False}}):
            self.plan()
        self.assertIn(f"version=1.0.0\nsha={self.revision}\npublish=true", self.output.read_text())
        self.output.write_text("")
        with patch.object(release, "registry_versions", return_value={"1.0.0": {"yanked": False}}):
            with patch.object(release, "fetch", side_effect=[self.registry_info(self.digest), self.archive]):
                self.plan()
        self.assertIn(f"version=1.0.0\nsha={self.revision}\npublish=false", self.output.read_text())
        self.assertEqual(self.revision, release.git("rev-parse", "HEAD"))
        self.assertEqual("", release.git("status", "--porcelain"))

    def test_older_versions_and_yanked_numbers_cannot_be_promoted(self):
        with self.assertRaisesRegex(RuntimeError, "older"):
            release.already_published("0.0.9", {"0.0.10": {"yanked": True}})
        with self.assertRaisesRegex(RuntimeError, "yanked"):
            release.already_published("1.0.0", {"1.0.0": {"yanked": True}})
        self.assertFalse(release.already_published("1.0.0", {"1.1.0-rc.1": {"yanked": False}}))

    def test_rebuilt_archive_must_match_tested_archive(self):
        archive = self.evidence.with_suffix(".crate")
        archive.write_bytes(self.archive)
        self.verify("--local-archive", str(archive))
        archive.write_bytes(self.archive + b"extra bytes")
        with self.assertRaisesRegex(RuntimeError, "rebuilt archive differs"):
            self.verify("--local-archive", str(archive))

    def test_registry_checksum_and_archive_bytes_are_both_checked(self):
        with patch.object(release, "fetch", return_value=self.registry_info("0" * 64)) as fetch:
            with self.assertRaisesRegex(RuntimeError, "registry checksum differs"):
                self.verify()
            self.assertEqual(1, fetch.call_count)
        with patch.object(release, "fetch", side_effect=[self.registry_info(self.digest), b"wrong"]):
            with self.assertRaisesRegex(RuntimeError, "downloaded archive"):
                self.verify()

    def test_archive_from_wrong_commit_or_dirty_checkout_fails(self):
        for revision, dirty in (("0" * 40, False), (self.revision, True)):
            with self.subTest(revision=revision, dirty=dirty):
                archive = crate_archive("1.0.0", revision, dirty)
                digest = hashlib.sha256(archive).hexdigest()
                with patch.object(release, "fetch", side_effect=[self.registry_info(digest), archive]):
                    with self.assertRaisesRegex(RuntimeError, "selected clean commit"):
                        release.verify_registry("1.0.0", self.revision, digest)


if __name__ == "__main__":
    unittest.main()
