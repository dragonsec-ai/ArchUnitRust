use std::path::PathBuf;

use archunit::{
    CheckOptions, Checkable, ExtractionDiagnosticKind, ProjectLocator, SourceOptions,
    assert_passes, extract_distance_infos, extract_graph, locate_project_from, project_files_in,
    project_to_nodes,
};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/test_code_project")
}

fn service_must_not_use_infra() -> archunit::DependOnFileCondition {
    project_files_in(fixture())
        .in_path("src/service**")
        .should_not()
        .depend_on_files()
        .in_path("src/infra.rs")
}

fn violating_references(violations: &[archunit::Violation]) -> Vec<(String, usize)> {
    let mut references = violations
        .iter()
        .flat_map(|violation| {
            let dependency = &violation
                .as_file_dependency()
                .expect("file dependency violation")
                .dependency;
            dependency.cumulated_edges.iter().flat_map(|edge| {
                edge.locations
                    .iter()
                    .map(|location| (edge.source.clone(), location.line))
            })
        })
        .collect::<Vec<_>>();
    references.sort();
    references
}

#[test]
fn code_that_compiles_only_for_tests_is_left_out_by_default() {
    assert_passes!(service_must_not_use_infra());

    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_graph(&project, SourceOptions::default()).expect("graph");
    let files = project_to_nodes(extraction.graph())
        .into_iter()
        .map(|node| node.label)
        .collect::<Vec<_>>();
    assert_eq!(
        files,
        [
            "src/api.rs",
            "src/domain.rs",
            "src/infra.rs",
            "src/lib.rs",
            "src/service.rs"
        ]
    );
    // The files of test modules are neither read by their location nor reported.
    assert!(
        extraction
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.kind() != ExtractionDiagnosticKind::UnreachedFile),
        "{:?}",
        extraction.diagnostics()
    );
}

#[test]
fn test_sources_bring_the_test_code_back() {
    let options = CheckOptions::new().with_test_sources(true);

    let violations = service_must_not_use_infra()
        .check_with(&options)
        .expect("the fixture should be analyzable");

    assert_eq!(
        violating_references(&violations),
        [
            ("src/service.rs".to_owned(), 12),
            ("src/service.rs".to_owned(), 18),
            ("src/service.rs".to_owned(), 23),
            ("src/service/more_tests.rs".to_owned(), 1),
            ("src/service/more_tests/nested.rs".to_owned(), 2),
        ]
    );

    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction =
        extract_graph(&project, SourceOptions::new().with_test_code(true)).expect("graph");
    assert!(
        project_to_nodes(extraction.graph())
            .iter()
            .any(|node| node.label == "src/fixtures.rs")
    );
}

#[test]
fn code_that_also_compiles_without_tests_stays_production_code() {
    let violations = project_files_in(fixture())
        .in_file("src/api.rs")
        .should_not()
        .depend_on_files()
        .in_path("src/infra.rs")
        .check()
        .expect("the fixture should be analyzable");

    assert_eq!(
        violating_references(&violations),
        [("src/api.rs".to_owned(), 4)]
    );
}

#[test]
fn distance_metrics_leave_out_test_only_files_with_the_graph() {
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let components = |options: &CheckOptions| {
        extract_distance_infos(&project, options)
            .expect("distance inputs")
            .iter()
            .map(|info| info.identifier().to_owned())
            .collect::<Vec<_>>()
    };

    let production = components(&CheckOptions::default());
    let everything = components(&CheckOptions::new().with_test_sources(true));

    // Without the test code, a test-only file would have no dependencies left and would land in
    // the zone of pain.
    assert_eq!(
        production,
        [
            "src/api.rs",
            "src/domain.rs",
            "src/infra.rs",
            "src/lib.rs",
            "src/service.rs"
        ]
    );
    for test_file in [
        "src/fixtures.rs",
        "src/service/more_tests.rs",
        "src/service/more_tests/nested.rs",
    ] {
        assert!(
            everything.iter().any(|file| file == test_file),
            "{test_file}"
        );
    }
}
