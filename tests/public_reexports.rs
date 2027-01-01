use std::path::PathBuf;

use archunit::{
    Checkable, ProjectLocator, SourceOptions, extract_dependencies, locate_project_from,
    project_files_in,
};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reexport_project")
}

fn targets_from(source: &str) -> Vec<(usize, String, String)> {
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_dependencies(&project, SourceOptions::default()).expect("extraction");
    let mut targets = extraction
        .references()
        .iter()
        .filter(|reference| reference.source() == source)
        .map(|reference| {
            (
                reference.line(),
                reference.referenced_path().to_owned(),
                reference
                    .target()
                    .map_or_else(String::new, |target| target.as_str().to_owned()),
            )
        })
        .collect::<Vec<_>>();
    targets.sort();
    targets
}

#[test]
fn a_path_through_re_exports_depends_on_the_facade_and_the_file_that_defines_the_name() {
    let expected = [
        (1, "crate::Database", "src/infra/db.rs"),
        (1, "crate::Database", "src/lib.rs"),
        (2, "crate::domain::Order", "src/domain.rs"),
        // `crate::Map` re-exports a name of another crate, so it stays at the facade.
        (4, "crate::Map", "src/lib.rs"),
        (5, "Database::connect", "src/infra/db.rs"),
        (5, "Database::connect", "src/lib.rs"),
        // The imported name stays part of the path, so `new` is no module here.
        (6, "Order::new", "src/domain.rs"),
        (7, "crate::Map::new", "src/lib.rs"),
    ]
    .map(|(line, path, target)| (line, path.to_owned(), target.to_owned()));

    assert_eq!(targets_from("src/api.rs"), expected);
}

#[test]
fn a_rule_about_the_module_file_that_re_exports_a_name_still_sees_paths_through_it() {
    // `infra.rs` declares `mod db;` and re-exports `pub use self::db::Database;`, the Rust 2018
    // layout of a module whose items live in its child files.
    let module_file = project_files_in(fixture())
        .in_file("src/service.rs")
        .should_not()
        .depend_on_files()
        .in_path("src/infra.rs")
        .check()
        .expect("the fixture should be analyzable");
    let whole_module = project_files_in(fixture())
        .in_file("src/service.rs")
        .should_not()
        .depend_on_files()
        .in_path("src/infra.rs")
        .in_path("src/infra/**")
        .check()
        .expect("the fixture should be analyzable");

    let lines_by_target = |violations: &[archunit::Violation]| {
        violations
            .iter()
            .filter_map(archunit::Violation::as_file_dependency)
            .map(|data| {
                let lines = data
                    .dependency
                    .cumulated_edges
                    .iter()
                    .flat_map(|edge| &edge.locations)
                    .map(|location| location.line)
                    .collect::<Vec<_>>();
                (data.dependency.target_label.clone(), lines)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines_by_target(&module_file),
        [("src/infra.rs".to_owned(), vec![1, 4])]
    );
    assert_eq!(
        lines_by_target(&whole_module),
        [
            ("src/infra.rs".to_owned(), vec![1, 4]),
            ("src/infra/db.rs".to_owned(), vec![1, 4]),
        ]
    );
}

#[test]
fn a_facade_no_longer_hides_a_forbidden_dependency() {
    let violations = project_files_in(fixture())
        .in_file("src/api.rs")
        .should_not()
        .depend_on_files()
        .in_path("src/infra/**")
        .check()
        .expect("the fixture should be analyzable");

    let [violation] = violations.as_slice() else {
        panic!("expected one forbidden dependency, got {violations:?}");
    };
    let dependency = &violation
        .as_file_dependency()
        .expect("file dependency")
        .dependency;
    assert_eq!(dependency.target_label, "src/infra/db.rs");
    let written = dependency
        .cumulated_edges
        .iter()
        .flat_map(|edge| &edge.locations)
        .map(|location| (location.line, location.written.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        written,
        [
            (1, "use crate::Database".to_owned()),
            (5, "Database::connect".to_owned())
        ]
    );
}
