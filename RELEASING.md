# Releasing ArchUnitRust

The crates.io package and Rust import are both named **archunit**. A maintainer selects the
exact version and full reviewed commit SHA when dispatching **Release** from `main`.
Publishing is a separate action from merging a pull request.

## Prepare and rehearse

1. Stage the chosen version on a clean release branch with
   `python .github/scripts/release.py stage <version>`. This updates the manifest, lockfile,
   changelog, installation examples, and exact-version consumer fixture.
2. Use a candidate version such as `1.0.0-rc.1` for a local or CI package rehearsal. Commit the
   candidate metadata on its rehearsal branch and run the quality gates in
   [CONTRIBUTING.md](CONTRIBUTING.md). The **packaged-consumer** artifact records the version,
   commit, SHA-256, and the standalone native test on passing and failing source.
3. Before final promotion, finish the compatibility, migration, and candidate checks in the
   [1.0 roadmap](https://github.com/dragonsec-ai/ArchUnitRust/issues/103). Review the stable
   version and release notes in a metadata pull request. Run the package and repository gates
   again for that versioned revision.

In the 1.x series, choose a patch for compatible fixes, a minor for compatible additions, and
a major for a breaking change to the supported contract. Use a higher stable version than each
published stable release, including a yanked one. Candidate versions are for staged package
verification in this workflow.

## Publish a reviewed stable version

1. In GitHub Actions, dispatch **Release** from `main` with the exact stable version from
   `Cargo.toml` and the full SHA of the reviewed commit. If `main` advanced before dispatch,
   review the new commit and its package evidence before selecting it.
2. The release runs the complete CI matrix, including Rust 1.85 and the clean packaged consumer.
   The job rebuilds the crate and compares its checksum with the tested package before running
   Cargo's publish dry run.
   A GitHub release tag must be available or already point to the selected commit.
3. After upload, a fresh standalone project installs the exact version from crates.io. The workflow
   compares the downloaded archive checksum and source revision with the CI evidence before
   creating the tag and release. Pages then builds both the guide and API reference from that
   verified commit. A standalone Documentation dispatch produces a preview artifact.

Verify the version on crates.io and docs.rs, the release commit and notes on GitHub, and the
version shown in the public guide. The workflow exposes `CARGO_REGISTRY_TOKEN` only to the Cargo
upload step. Maintainers can manage the secret in the repository settings.

## Retry a release

Rerun the failed jobs in the original run to keep the selected commit and package evidence.
If crates.io already has the tested archive from that commit, the workflow resumes at verification.
An archive or tag mismatch stops the release. A yanked crate version remains reserved and a
released tag stays attached to its original commit.

If documentation deployment fails, rerun that job in the release run. The Pages job checks the
latest GitHub release before deployment so a retry for an older version leaves the current guide
and API reference in place.

## Local checks

Run the Cargo gates in [CONTRIBUTING.md](CONTRIBUTING.md) and
`python -m unittest discover -s .github/scripts -p "test_*.py"`.
`cargo package --locked` builds the versioned artifact for a standalone consumer.
