use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use archunit::{
    CheckOptions, Checkable, EmptyTarget, FileConditionBuilder, ViolationKind, assert_passes,
    project_files_in, project_layers_in, project_slices_in,
};

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extraction_workspace")
}

fn missing_scope() -> FileConditionBuilder {
    project_files_in(fixture_root())
        .in_folder("missing/**")
        .with_name("*_missing.rs")
}

fn current_terminals(predicate_calls: Arc<AtomicUsize>) -> Vec<Box<dyn Checkable>> {
    let custom_calls = Arc::clone(&predicate_calls);

    vec![
        Box::new(missing_scope().should().have_no_cycles()),
        Box::new(missing_scope().should_not().have_name("*.rs")),
        Box::new(
            missing_scope()
                .should()
                .depend_on_files()
                .in_folder("crates/app/source"),
        ),
        Box::new(
            missing_scope()
                .should_not()
                .depend_on_external_modules()
                .matching("std"),
        ),
        Box::new(missing_scope().should().adhere_to(
            move |_| {
                custom_calls.fetch_add(1, Ordering::Relaxed);
                true
            },
            "satisfy the fixture predicate",
        )),
    ]
}

#[test]
fn every_current_terminal_reports_one_mood_aware_empty_test_by_default() {
    let predicate_calls = Arc::new(AtomicUsize::new(0));
    let expected_moods = [false, true, false, true, false];

    for (rule, expected_negated) in current_terminals(Arc::clone(&predicate_calls))
        .iter()
        .zip(expected_moods)
    {
        let violations = rule
            .check()
            .expect("fixture empty-scope rule should execute");
        let data = violations[0]
            .as_empty_test()
            .expect("empty scope should produce typed empty-test data");

        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].kind(), ViolationKind::EmptyTest);
        assert_eq!(data.subject, "files");
        assert_eq!(data.selectors.len(), 2);
        assert_eq!(data.selectors[0].pattern().source(), "missing/**");
        assert_eq!(data.selectors[1].pattern().source(), "*_missing.rs");
        assert_eq!(data.is_negated, expected_negated);
    }

    assert_eq!(predicate_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn explicit_check_option_allows_empty_scopes_for_every_current_terminal() {
    let predicate_calls = Arc::new(AtomicUsize::new(0));
    let options = CheckOptions::new().with_allow_empty_tests(true);

    for rule in current_terminals(Arc::clone(&predicate_calls)) {
        assert!(
            rule.check_with(&options)
                .expect("allowed empty-scope rule should execute")
                .is_empty()
        );
    }

    assert_eq!(predicate_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn selected_file_without_dependency_edges_is_not_an_empty_test() {
    let rule = project_files_in(fixture_root())
        .in_file("crates/app/cmd/server.rs")
        .should()
        .have_no_cycles();

    let violations = rule
        .check()
        .expect("isolated-file cycle rule should execute");

    assert!(violations.is_empty());
}

fn layered_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/layered_project")
}

fn empty_targets(violations: &[archunit::Violation]) -> Vec<EmptyTarget> {
    violations
        .iter()
        .map(|violation| {
            violation
                .as_empty_test()
                .and_then(|empty| empty.target.clone())
                .unwrap_or_else(|| panic!("expected an empty target, got {violation:?}"))
        })
        .collect()
}

#[test]
fn a_dependency_target_that_matches_no_file_fails_instead_of_passing() {
    let rule = project_files_in(layered_fixture())
        .in_folder("src/api")
        .should_not()
        .depend_on_files()
        .in_path("src/databse/**")
        .in_path("src/support/**");

    let violations = rule
        .check()
        .expect("the layered fixture should be analyzable");

    assert_eq!(empty_targets(&violations), [EmptyTarget::Files]);
    let data = violations[0]
        .as_empty_test()
        .expect("the typo should produce empty-test data");
    assert_eq!(data.selectors.len(), 1);
    assert_eq!(data.selectors[0].pattern().source(), "src/databse/**");
    let message = archunit::ViolationFactory::from_violation(&violations[0]).message;
    assert_eq!(
        message,
        "Empty target: no file matches 'src/databse/**' (a dependency target of this rule), so the rule never sees a dependency on it."
    );

    // The option that allows an empty selection allows an empty target too, and the remaining
    // target still finds the real dependency.
    let allowed = rule
        .check_with(&CheckOptions::new().with_allow_empty_tests(true))
        .expect("the layered fixture should be analyzable");
    let [violation] = allowed.as_slice() else {
        panic!("expected the dependency on support, got {allowed:?}");
    };
    assert_eq!(
        violation
            .as_file_dependency()
            .expect("file dependency")
            .dependency
            .target_label,
        "src/support/mod.rs"
    );
}

#[test]
fn an_external_module_pattern_whose_crate_matches_no_crate_fails_instead_of_passing() {
    let rule = |patterns: &[&str]| {
        let (first, rest) = patterns.split_first().expect("one pattern");
        rest.iter().fold(
            project_files_in(fixture_root())
                .in_file("crates/app/source/api.rs")
                .should_not()
                .depend_on_external_modules()
                .matching(*first),
            |rule, pattern| rule.matching(*pattern),
        )
    };
    let empty_patterns = |violations: &[archunit::Violation]| {
        violations
            .iter()
            .filter_map(archunit::Violation::as_empty_test)
            .map(|data| data.selectors[0].pattern().source().to_owned())
            .collect::<Vec<_>>()
    };

    // `serde` is renamed to `wire_format` in the manifest, and `std:fs` lacks a colon.
    let violations = rule(&["tokioo", "std::collections", "serde", "std:fs"])
        .check()
        .expect("the extraction fixture should be analyzable");

    assert_eq!(empty_patterns(&violations), ["tokioo", "serde", "std:fs"]);
    assert!(empty_targets(&violations).iter().all(|target| {
        *target
            == EmptyTarget::ExternalCrate {
                workspace_crates: Vec::new(),
            }
    }));
    let message = archunit::ViolationFactory::from_violation(&violations[0]).message;
    assert_eq!(
        message,
        "Empty target: no external crate matches 'tokioo' (an external module target of this rule), so the rule never sees a dependency on it."
    );

    // Declared crates under the names the code uses, sysroot crates, globs and modules below
    // them all name a crate that exists, whether or not the code uses it.
    let existing = rule(&["tokio::sync", "wire_*", "build_only", "alloc", "std::fs"])
        .check()
        .expect("the extraction fixture should be analyzable");
    assert!(empty_patterns(&existing).is_empty(), "{existing:?}");
    assert_passes!(
        rule(&["tokioo"]),
        CheckOptions::new().with_allow_empty_tests(true)
    );
}

#[test]
fn an_external_module_pattern_for_a_workspace_crate_points_to_file_rules() {
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workspace_modules_project");
    let violations = project_files_in(fixture)
        .in_path("app/src/**")
        .should_not()
        .depend_on_external_modules()
        .matching("kernel::telemetry")
        .check()
        .expect("the workspace fixture should be analyzable");

    assert_eq!(
        empty_targets(&violations),
        [EmptyTarget::ExternalCrate {
            workspace_crates: vec!["kernel".to_owned()],
        }]
    );
    let details = archunit::ViolationFactory::from_violation(&violations[0]).details;
    assert!(
        details.starts_with("'kernel' is a crate of this workspace, so a dependency on it is a dependency on its files: name them with depend_on_files() instead."),
        "{details}"
    );
}

#[test]
fn a_target_layer_that_selects_no_file_fails_instead_of_passing() {
    let rule = project_layers_in(layered_fixture())
        .layer("api")
        .defined_by_folder("src/api")
        .layer("database")
        .defined_by_folder("src/databse")
        .where_layer("api")
        .may_not_depend_on_layers(&["database"]);

    let violations = rule
        .check()
        .expect("the layered fixture should be analyzable");

    assert_eq!(
        empty_targets(&violations),
        [EmptyTarget::Layer("database".to_owned())]
    );
    let message = archunit::ViolationFactory::from_violation(&violations[0]).message;
    assert_eq!(
        message,
        "Empty target: no file matches 'src/databse' (the files of layer 'database'), so the rule never sees a dependency on this layer."
    );
    assert_passes!(rule, CheckOptions::new().with_allow_empty_tests(true));
}

#[test]
fn a_slice_name_that_no_file_belongs_to_fails_instead_of_passing() {
    let slices = || project_slices_in(layered_fixture()).defined_by("src/(**)/");

    let violations = slices()
        .should_not()
        .contain_dependency("api", "databse")
        .check()
        .expect("the layered fixture should be analyzable");

    assert_eq!(
        empty_targets(&violations),
        [EmptyTarget::Slice {
            name: "databse".to_owned(),
            existing: ["api", "application", "database", "support"]
                .map(str::to_owned)
                .to_vec(),
        }]
    );
    let message = archunit::ViolationFactory::from_violation(&violations[0]).message;
    assert_eq!(
        message,
        "Empty slice: this rule names the slice 'databse', but no file belongs to it (the slices are 'api', 'application', 'database' and 'support'), so the rule never sees a dependency from or to it."
    );

    let source_typo = slices()
        .should_not()
        .contain_dependency("apii", "database")
        .check()
        .expect("the layered fixture should be analyzable");
    assert_eq!(source_typo.len(), 1);
    assert!(matches!(
        &empty_targets(&source_typo)[0],
        EmptyTarget::Slice { name, .. } if name == "apii"
    ));

    // A slice that exists but has no forbidden dependency still passes, and so does a typo when
    // empty targets are allowed.
    assert_passes!(slices().should_not().contain_dependency("database", "api"));
    assert_passes!(
        slices().should_not().contain_dependency("api", "databse"),
        CheckOptions::new().with_allow_empty_tests(true)
    );
}
