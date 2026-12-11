use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use archunit::{
    CheckOptions, Checkable, ExtractionDiagnosticKind, ProjectLocator, SourceOptions,
    assert_passes, enumerate_source_files, extract_dependencies, extract_graph,
    locate_project_from, metrics_in, project_files_in, project_graph_in,
};

const INCLUDED: [&str; 4] = [
    "crates/app/src/choice.rs",
    "crates/app/src/clean.rs",
    "crates/app/src/lib.rs",
    "crates/app/src/sibling.rs",
];
const KEPT_TEST: &str = "crates/app/tests/kept.rs";

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/source_scope_workspace")
}

#[test]
fn one_workspace_inventory_drives_rules_reports_and_metrics() {
    let root = workspace();
    let app = root.join("crates/app");
    let project = locate_project_from(&ProjectLocator::from_path(&app))
        .expect("find the enclosing workspace");

    for include_tests in [false, true] {
        let options = SourceOptions::new().with_dev_targets(include_tests);
        let mut expected = INCLUDED.to_vec();
        expected.extend(include_tests.then_some(KEPT_TEST));
        let discovered = enumerate_source_files(&project, options).expect("workspace inventory");
        assert_eq!(
            discovered
                .iter()
                .map(|file| file.identifier())
                .collect::<Vec<_>>(),
            expected
        );
        let check_options = CheckOptions::new().with_test_sources(include_tests);
        let report = project_graph_in(&app)
            .with_check_options(check_options.clone())
            .snapshot()
            .expect("workspace graph report");
        assert_eq!(
            report
                .nodes
                .iter()
                .map(|node| node.label.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        let metrics = metrics_in(app.clone())
            .analyze_with(&check_options)
            .expect("ignored malformed sources should never reach the metrics parser");
        assert_eq!(
            metrics
                .files()
                .iter()
                .map(|file| file.path())
                .collect::<Vec<_>>(),
            expected
        );
    }

    let dependencies = extract_dependencies(&project, SourceOptions::default()).expect("extract");
    assert!(
        dependencies.diagnostics().is_empty(),
        "{:?}",
        dependencies.diagnostics()
    );
    assert!(
        dependencies.references().iter().any(|reference| {
            reference.source() == "crates/app/src/clean.rs"
                && reference.internal_target() == Some("crates/app/src/sibling.rs")
        }),
        "expected the retained dependency"
    );
    assert!(dependencies.references().iter().any(|reference| {
        reference.referenced_path() == "choice::selected"
            && reference.internal_target() == Some("crates/app/src/choice.rs")
    }));
    assert!(
        dependencies.references().iter().all(|reference| {
            reference
                .internal_target()
                .is_none_or(|target| INCLUDED.contains(&target))
                && !reference.referenced_path().contains("generated")
                && !reference.referenced_path().contains("redirected")
                && !reference.referenced_path().contains("renamed")
        }),
        "ignored destinations should not reappear as parent edges or unresolved references"
    );

    let cycles = project_files_in(&app)
        .in_path("crates/**")
        .should()
        .have_no_cycles();
    assert_passes!(&cycles);
    let empty = project_files_in(&app)
        .in_path("crates/app/src/generated/**")
        .should()
        .have_no_cycles()
        .check()
        .expect("empty scope is a rule result");
    assert!(matches!(empty.as_slice(), [violation] if violation.as_empty_test().is_some()));
}

struct TempProject(PathBuf);

impl TempProject {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "archunit-source-scope-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).expect("make isolated project");
        let project = Self(root);
        fs::create_dir(project.0.join("src")).expect("make source directory");
        project.write("Cargo.toml", "[package]\nname = \"scope-fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n[workspace]\n");
        project
    }

    fn write(&self, path: &str, content: &str) {
        fs::write(self.0.join(path), content).expect("write fixture");
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn locate(&self) -> archunit::CargoProject {
        locate_project_from(&ProjectLocator::from_path(self.path())).expect("locate fixture")
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn changed_effective_exclusions_select_a_different_cache_entry() {
    let fixture = TempProject::new();
    fixture.write("src/lib.rs", "mod hidden;\n");
    fixture.write("src/hidden.rs", "pub fn visible() {}\n");
    let before = fixture.locate();
    let options = SourceOptions::default();
    let original = extract_graph(&before, options).expect("original graph");
    assert!(
        original
            .graph()
            .edges()
            .iter()
            .any(|edge| edge.source == "src/hidden.rs")
    );

    fixture.write(".archignore", "src\\hidden.rs\n");
    let after = fixture.locate();
    assert_ne!(before, after);
    let filtered = extract_graph(&after, options).expect("filtered graph without clearing cache");
    assert!(filtered.diagnostics().is_empty());
    assert!(
        filtered
            .graph()
            .edges()
            .iter()
            .all(|edge| { edge.source != "src/hidden.rs" && edge.target != "src/hidden.rs" })
    );

    fixture.write(
        ".archignore",
        "# same workspace policy\r\n./src/hidden.rs\r\n",
    );
    assert_eq!(after, fixture.locate());

    fs::remove_file(fixture.path().join("src/hidden.rs")).expect("remove declared module");
    let extraction = extract_dependencies(&after, options).expect("fresh syntactic extraction");
    assert!(extraction.diagnostics().iter().any(|diagnostic| {
        diagnostic.source() == "src/lib.rs"
            && diagnostic.kind() == ExtractionDiagnosticKind::MissingModule
    }));
}
