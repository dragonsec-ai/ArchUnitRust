use std::fs;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[test]
fn manifest_and_archive_metadata_are_ready_for_crates_io() {
    let manifest = read("Cargo.toml");

    assert!(manifest.contains("name = \"archunit\""));
    assert!(manifest.contains(&format!("version = \"{VERSION}\"")));
    assert!(manifest.contains("rust-version = \"1.85\""));
    assert!(manifest.contains("license = \"MIT\""));
    assert!(manifest.contains("publish = [\"crates-io\"]"));
    for repository_only in [
        "\".github/**\"",
        "\"AGENTS.md\"",
        "\"RELEASING.md\"",
        "\"docs/adr/**\"",
        "\"docs/assets/**\"",
        "\"tests/**\"",
    ] {
        assert!(
            manifest.contains(repository_only),
            "publish exclusions are missing {repository_only}"
        );
    }
    assert!(manifest.contains("homepage = \"https://dragonsec-ai.github.io/ArchUnitRust/\""));
    assert!(
        !manifest.lines().any(|line| {
            line.split_once('=')
                .is_some_and(|(key, _)| key.trim() == "documentation")
        }),
        "crates.io should link to the documentation for the selected version on docs.rs"
    );

    let license = read("LICENSE");
    assert!(license.starts_with("Copyright 2026 Lukas Niessen"));
    assert!(license.contains("Permission is hereby granted, free of charge"));

    let changelog = read("CHANGELOG.md");
    assert!(changelog.contains(&format!("## [{VERSION}] - ")));
    assert!(changelog.contains("### Known limitations"));
}

#[test]
fn release_requires_a_selected_main_commit_and_uses_its_quality_gate() {
    let workflow = read(".github/workflows/release.yml");

    assert!(workflow.starts_with("name: Release\n\non:\n  workflow_dispatch:\n"));
    assert!(!workflow.contains("\n  push:"));
    assert!(workflow.contains("      version:\n"));
    assert!(workflow.contains("      revision:\n"));
    assert!(workflow.contains("[ \"$GITHUB_REF\" != refs/heads/main ]"));
    assert!(workflow.contains("[ \"$GITHUB_SHA\" != \"$RELEASE_SHA\" ]"));
    assert!(workflow.contains("  cancel-in-progress: false\n"));
    assert!(workflow.contains("if: github.ref == 'refs/heads/main'"));
    assert!(workflow.contains("environment: release"));
    assert!(workflow.contains("needs: request"));
    assert!(workflow.contains("uses: ./.github/workflows/ci.yml"));
    assert!(workflow.contains("needs: checks"));
    assert!(workflow.contains("ref: ${{ github.sha }}"));
    assert!(workflow.contains("persist-credentials: false"));
    assert!(!workflow.contains("git push"));
    assert!(workflow.contains("CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}"));
}

#[test]
fn release_checks_the_tested_archive_before_publication_and_tagging() {
    let workflow = read(".github/workflows/release.yml");
    let evidence = position(
        &workflow,
        "            \"$RUNNER_TEMP/release-package-evidence/archive.json\"",
    );
    let plan = position(&workflow, "python3 .github/scripts/release.py plan");
    let tag_preflight = position(&workflow, "      - name: Check that the release tag");
    let rebuild = position(&workflow, "cargo +stable package --locked --no-verify");
    let dry_run = position(&workflow, "cargo +stable publish --dry-run --locked");
    let local_archive = position(&workflow, "--local-archive");
    let publish = position(&workflow, "          cargo +stable publish --locked");
    let verify = position(
        &workflow,
        "      - name: Install the exact registry version",
    );
    let consumer = position(&workflow, "cargo +stable test --manifest-path");
    let registry_archive = position(&workflow, "      - name: Match the registry archive");
    let release = position(&workflow, "            gh release create");

    assert!(workflow.contains("name: packaged-consumer"));
    assert!(plan < evidence && evidence < tag_preflight);
    assert!(tag_preflight < rebuild && rebuild < local_archive);
    assert!(local_archive < dry_run && dry_run < publish);
    assert!(publish < verify);
    assert!(verify < consumer);
    assert!(consumer < registry_archive && registry_archive < release);
    assert!(workflow.contains("if: steps.plan.outputs.publish == 'true'"));
    assert!(workflow.contains("for attempt in $(seq 1 18)"));
    assert!(workflow.contains("contents: write"));
}

#[test]
fn pages_deploy_only_the_latest_verified_release_with_its_source_revision() {
    let release = read(".github/workflows/release.yml");
    let pages = read(".github/workflows/pages.yml");
    let documentation = position(&release, "  documentation:");
    assert!(position(&release, "            gh release create") < documentation);
    for (job_output, pages_input) in [("version", "release_version"), ("sha", "release_revision")] {
        assert!(release[..documentation].contains(&format!(
            "{job_output}: ${{{{ steps.plan.outputs.{job_output} }}}}"
        )));
        assert!(release[documentation..].contains(&format!(
            "{pages_input}: ${{{{ needs.publish.outputs.{job_output} }}}}"
        )));
    }
    assert!(release[documentation..].contains("needs: publish"));
    assert!(release[documentation..].contains("uses: ./.github/workflows/pages.yml"));
    assert!(!pages.contains("\n  push:"));
    assert!(pages.contains("if: inputs.release_version != ''"));
    assert!(pages.contains("releases/latest"));
    assert!(pages.contains("needs.build.outputs.current_release == 'true'"));
}

#[test]
fn standalone_fixture_pins_and_exercises_the_exact_registry_version() {
    let fixture = read("tests/fixtures/registry_consumer/Cargo.toml.template");
    let architecture = read("tests/fixtures/registry_consumer/tests/architecture.rs");

    assert!(fixture.contains("publish = false"));
    assert!(fixture.contains(&format!("archunit = \"={VERSION}\"")));
    assert!(architecture.contains("use archunit::{assert_passes, project_files_in};"));
    assert!(architecture.contains(".should_not()"));
    assert!(architecture.contains(".depend_on_files()"));
    assert!(architecture.contains("assert_passes!(rule);"));
}

#[test]
fn public_installation_docs_name_the_verified_registry_version() {
    let readme = read("README.md");
    let guide = read("docs/index.md");
    let plan = read("docs/PORTING_PLAN.md");

    for public_entry_point in [&readme, &guide] {
        assert!(public_entry_point.contains(&format!("cargo add --dev archunit@{VERSION}")));
        assert!(public_entry_point.contains(&format!("archunit = \"{VERSION}\"")));
        assert!(!public_entry_point.contains("cargo add --dev --git"));
        assert!(!public_entry_point.contains("not on crates.io"));
        assert!(!public_entry_point.contains("not published on"));
    }
    assert!(readme.contains("https://crates.io/crates/archunit"));
    assert!(
        plan.contains("`archunit` 0.0.1 is published and its exact registry install is tested")
    );
}

fn read(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("failed to read {path}: {error}"))
        .replace("\r\n", "\n")
}

fn position(content: &str, needle: &str) -> usize {
    content
        .find(needle)
        .unwrap_or_else(|| panic!("missing expected release workflow fragment: {needle}"))
}
