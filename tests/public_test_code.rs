use std::path::PathBuf;

use archunit::{
    CheckOptions, Checkable, ExtractionDiagnosticKind, ProjectLocator, SourceOptions,
    extract_distance_infos, extract_graph, locate_project_from, project_files_in, project_to_nodes,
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

fn graph_files(options: SourceOptions) -> Vec<String> {
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_graph(&project, options).expect("graph");
    assert!(
        extraction
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.kind() != ExtractionDiagnosticKind::UnreachedFile),
        "{:?}",
        extraction.diagnostics()
    );
    project_to_nodes(extraction.graph())
        .into_iter()
        .map(|node| node.label)
        .collect()
}

const PRODUCTION_FILES: [&str; 5] = [
    "src/api.rs",
    "src/domain.rs",
    "src/infra.rs",
    "src/lib.rs",
    "src/service.rs",
];

const TEST_ONLY_FILES: [&str; 5] = [
    "src/fixtures.rs",
    "src/service/branch_tests.rs",
    "src/service/more_tests.rs",
    "src/service/more_tests/nested.rs",
    "src/service/unix_tests.rs",
];

#[test]
fn code_that_compiles_only_for_tests_is_read_by_default() {
    let test_code_references = [
        ("src/service.rs".to_owned(), 12),
        ("src/service.rs".to_owned(), 18),
        ("src/service.rs".to_owned(), 23),
        ("src/service/branch_tests.rs".to_owned(), 1),
        ("src/service/more_tests.rs".to_owned(), 1),
        ("src/service/more_tests/nested.rs".to_owned(), 2),
        ("src/service/unix_tests.rs".to_owned(), 1),
    ];

    for options in [
        CheckOptions::default(),
        CheckOptions::new().with_test_sources(true),
    ] {
        let violations = service_must_not_use_infra()
            .check_with(&options)
            .expect("the fixture should be analyzable");
        assert_eq!(violating_references(&violations), test_code_references);
    }

    let mut every_file = PRODUCTION_FILES.to_vec();
    every_file.extend(TEST_ONLY_FILES);
    every_file.sort_unstable();
    assert_eq!(graph_files(SourceOptions::default()), every_file);
}

#[test]
fn excluding_test_code_leaves_out_what_compiles_only_for_tests() {
    // `#[cfg(test)]` items, `#[test]` functions, `#[cfg(test)] mod tests` with the files below a
    // test module, a file that starts with `#![cfg(test)]`, the module of a `cfg_if!` branch
    // under `#[cfg(test)]`, and the module of a `cfg_if!` call under `#[cfg(test)]`, which this
    // crate would otherwise read by its location.
    for options in [
        CheckOptions::new().with_test_code_excluded(true),
        CheckOptions::new()
            .with_test_code_excluded(true)
            .with_test_sources(true),
    ] {
        let violations = service_must_not_use_infra()
            .check_with(&options)
            .expect("the fixture should be analyzable");
        assert_eq!(violating_references(&violations), []);
    }

    // The files of test modules are neither nodes, nor read by their location, nor reported.
    assert_eq!(
        graph_files(SourceOptions::new().with_test_code_excluded(true)),
        PRODUCTION_FILES
    );
}

#[test]
fn code_that_also_compiles_without_tests_stays_production_code() {
    for options in [
        CheckOptions::default(),
        CheckOptions::new().with_test_code_excluded(true),
    ] {
        let violations = project_files_in(fixture())
            .in_file("src/api.rs")
            .should_not()
            .depend_on_files()
            .in_path("src/infra.rs")
            .check_with(&options)
            .expect("the fixture should be analyzable");

        assert_eq!(
            violating_references(&violations),
            [("src/api.rs".to_owned(), 4)]
        );
    }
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

    let everything = components(&CheckOptions::default());
    let production = components(&CheckOptions::new().with_test_code_excluded(true));

    for test_file in TEST_ONLY_FILES {
        assert!(
            everything.iter().any(|file| file == test_file),
            "{test_file}"
        );
    }
    // Without the test code, a test-only file would have no dependencies left and would land in
    // the zone of pain.
    assert_eq!(production, PRODUCTION_FILES);
}
