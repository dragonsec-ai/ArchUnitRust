use std::path::PathBuf;

use archunit::{
    Checkable, ProjectLocator, SourceOptions, extract_dependencies, locate_project_from,
    project_files_in,
};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workspace_modules_project")
}

#[test]
fn a_path_into_another_workspace_crate_leads_to_the_module_it_names() {
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_dependencies(&project, SourceOptions::default()).expect("extraction");
    let mut targets = extraction
        .references()
        .iter()
        .filter(|reference| reference.source() == "app/src/domain.rs")
        .map(|reference| {
            (
                reference.line(),
                reference.referenced_path().to_owned(),
                reference.internal_target().unwrap_or_default().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    targets.sort();

    let expected = [
        // `kernel::Money` is re-exported by the kernel crate's root from its own module.
        (1, "kernel::Money", "kernel/src/lib.rs"),
        (1, "kernel::Money", "kernel/src/money.rs"),
        (2, "kernel::telemetry", "kernel/src/telemetry.rs"),
        (5, "kernel::telemetry::emit", "kernel/src/telemetry.rs"),
        (6, "telemetry::emit", "kernel/src/telemetry.rs"),
    ]
    .map(|(line, path, target)| (line, path.to_owned(), target.to_owned()));
    assert_eq!(targets, expected);
}

#[test]
fn a_rule_about_a_module_of_another_workspace_crate_can_fail() {
    let violations = project_files_in(fixture())
        .in_path("app/src/**")
        .should_not()
        .depend_on_files()
        .in_path("kernel/src/telemetry.rs")
        .because("the domain reports through ports")
        .check()
        .expect("the fixture should be analyzable");

    let [violation] = violations.as_slice() else {
        panic!("expected one forbidden dependency, got {violations:?}");
    };
    let dependency = &violation
        .as_file_dependency()
        .expect("file dependency")
        .dependency;
    let lines = dependency
        .cumulated_edges
        .iter()
        .flat_map(|edge| &edge.locations)
        .map(|location| location.line)
        .collect::<Vec<_>>();
    assert_eq!(dependency.source_label, "app/src/domain.rs");
    assert_eq!(lines, [2, 5, 6]);
}
