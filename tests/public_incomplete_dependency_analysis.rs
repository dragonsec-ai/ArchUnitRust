use std::{error::Error, path::PathBuf};

use archunit::{
    ArchUnitError, CheckOptions, Checkable, EmptyTarget, ExtractionDiagnostic,
    ExtractionDiagnosticKind, IncompleteDependencyAnalysis, ProjectLocator, SourceOptions,
    assert_passes, extract_graph, layers_in, locate_project_from, pattern, project_files_in,
    project_slices_in,
};

fn project() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/incomplete_dependency_project")
}

fn file_dependency_rule(
    source: impl Into<archunit::PatternSpec>,
) -> archunit::DependOnFileCondition {
    project_files_in(project())
        .in_path(source)
        .should_not()
        .depend_on_files()
        .in_path("src/api.rs")
}

#[test]
#[should_panic(expected = "dependency analysis is incomplete")]
fn native_assertion_cannot_pass_with_an_unparsed_selected_file() {
    let source = pattern("src/**")
        .except("src/lib.rs")
        .except("src/consumer.rs");
    assert_passes!(file_dependency_rule(source));
}

#[test]
fn healthy_and_violating_rules_keep_their_public_results() {
    assert_passes!(file_dependency_rule("src/quiet.rs"));
    let project = locate_project_from(&ProjectLocator::from_path(project()))
        .expect("fixture should be discoverable");
    let extraction = extract_graph(&project, SourceOptions::default()).expect("fixture graph");
    assert!(extraction.diagnostics().iter().any(|diagnostic| {
        diagnostic.source() == "src/quiet.rs"
            && diagnostic.kind() == ExtractionDiagnosticKind::UnknownReference
    }));

    let violations = file_dependency_rule(pattern("src/**").except("src/lib.rs"))
        .check()
        .expect("an observed dependency should be a violation");
    let [violation] = violations.as_slice() else {
        panic!("expected exactly one dependency violation, got {violations:?}");
    };
    assert!(violation.as_file_dependency().is_some());
}

fn blocking_diagnostics(error: &ArchUnitError) -> &[ExtractionDiagnostic] {
    assert!(error.as_technical().is_some(), "{error}");
    error
        .source()
        .and_then(|source| source.downcast_ref::<IncompleteDependencyAnalysis>())
        .expect("technical error should retain typed extraction diagnostics")
        .diagnostics()
}

#[test]
fn selected_paths_block_on_an_unparsed_intermediate_module() {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/incomplete_module_path");
    let rule = |source, target| {
        project_files_in(&root)
            .in_file(source)
            .should_not()
            .depend_on_files()
            .in_path(target)
    };
    let hidden = "src/broken/hidden.rs";
    let project = locate_project_from(&ProjectLocator::from_path(&root)).expect("fixture metadata");
    let extraction = extract_graph(&project, SourceOptions::default()).expect("partial graph");
    let original = extraction
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.source() == "src/broken.rs"
                && diagnostic.kind() == ExtractionDiagnosticKind::ParseFile
        })
        .expect("the partial graph should retain the original parse failure");
    assert!(
        extraction
            .diagnostics()
            .iter()
            .all(|diagnostic| diagnostic.source() != "src/excluded.rs")
    );
    // The file below the module that does not parse is not read by its location, so paths
    // through that module keep blocking.
    let unread = extraction
        .diagnostics()
        .iter()
        .find(|diagnostic| {
            diagnostic.source() == hidden
                && diagnostic.kind() == ExtractionDiagnosticKind::UnreachedFile
        })
        .expect("the file below the unparsed module should be reported");
    assert_eq!(
        unread.detail(),
        Some(
            "no mod declaration reaches the file and crate::broken around it cannot be parsed, \
             so it is not read"
        )
    );

    for selected in ["src/selected.rs", "src/through_alias.rs"] {
        let error = rule(selected, hidden)
            .check()
            .expect_err("a selected path crossing the unparsed module cannot verify a pass");
        assert_eq!(blocking_diagnostics(&error), std::slice::from_ref(original));
    }

    assert_passes!(rule("src/unrelated.rs", hidden));
    // The ignored file is no part of the project: a rule whose only target is that file checks
    // nothing and says so, and the file's parse failure never blocks the rule.
    let ignored = rule("src/unrelated.rs", "src/excluded.rs")
        .check()
        .expect("an ignored target is an empty target, not an incomplete analysis");
    let [violation] = ignored.as_slice() else {
        panic!("expected one empty target, got {ignored:?}");
    };
    assert_eq!(
        violation
            .as_empty_test()
            .and_then(|empty| empty.target.clone()),
        Some(EmptyTarget::Files)
    );
    assert_passes!(
        rule("src/unrelated.rs", "src/excluded.rs"),
        CheckOptions::new().with_allow_empty_tests(true)
    );
    assert_passes!(rule("src/direct_import.rs", hidden));

    let violations = rule("src/selected.rs", "src/known.rs")
        .check()
        .expect("an observed dependency should keep its typed violation");
    let [violation] = violations.as_slice() else {
        panic!("expected one observed dependency, got {violations:?}");
    };
    let dependency = &violation
        .as_file_dependency()
        .expect("file violation")
        .dependency;
    assert_eq!(dependency.target_label, "src/known.rs");
}

#[test]
fn selected_structural_failures_retain_the_original_diagnostics() {
    let cases = [
        (
            "src/broken.rs",
            "src/broken.rs",
            ExtractionDiagnosticKind::ParseFile,
        ),
        (
            "src/missing_parent.rs",
            "src/missing_parent.rs",
            ExtractionDiagnosticKind::MissingModule,
        ),
        (
            "src/ambiguous/mod.rs",
            "src/lib.rs",
            ExtractionDiagnosticKind::AmbiguousModule,
        ),
    ];
    let project = locate_project_from(&ProjectLocator::from_path(project()))
        .expect("fixture should be discoverable");
    let extraction = extract_graph(&project, SourceOptions::default()).expect("fixture graph");
    for (selector, source, kind) in cases {
        let error = file_dependency_rule(selector)
            .check_with(&CheckOptions::new().with_allow_empty_tests(true))
            .expect_err("allowing empty selections should not waive incomplete analysis");
        let original = extraction
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.source() == source && diagnostic.kind() == kind)
            .expect("the graph should retain the same structural diagnostic");
        assert_eq!(blocking_diagnostics(&error), std::slice::from_ref(original));
        assert_eq!(original.line(), Some(1));
        assert!(
            error
                .to_string()
                .contains(&format!("{source}:1 [{}]", kind.as_str()))
        );
    }

    let violations = file_dependency_rule("src/absent.rs")
        .check()
        .expect("empty selection");
    assert!(matches!(violations.as_slice(), [violation] if violation.as_empty_test().is_some()));
}

#[test]
fn other_dependency_rules_apply_the_same_policy_to_their_own_sources() {
    let external = project_files_in(project())
        .in_path("src/broken.rs")
        .should_not()
        .depend_on_external_modules()
        .matching("std");
    let cycles = project_files_in(project())
        .in_path("src/broken.rs")
        .should()
        .have_no_cycles();
    let layers = layers_in(project())
        .layer("broken")
        .defined_by("src/broken.rs")
        .layer("api")
        .defined_by("src/api.rs")
        .where_layer("broken")
        .may_not_depend_on_layers(&["api"]);
    let slices = project_slices_in(project()).defined_by_regex(r"^src/(broken|api)\.rs$");
    let pair = slices
        .clone()
        .should_not()
        .contain_dependency("broken", "api");
    let diagram = slices
        .clone()
        .should()
        .adhere_to_diagram("component [broken]\ncomponent [api]");
    for rule in [
        &external as &dyn Checkable,
        &cycles,
        &layers,
        &pair,
        &diagram,
    ] {
        let error = rule.check().expect_err("selected source was not parsed");
        let [diagnostic] = blocking_diagnostics(&error) else {
            panic!("expected one blocking diagnostic: {error}");
        };
        assert_eq!(diagnostic.source(), "src/broken.rs");
        assert_eq!(diagnostic.kind(), ExtractionDiagnosticKind::ParseFile);
    }

    assert_passes!(
        slices
            .clone()
            .should_not()
            .contain_dependency("api", "broken")
    );
    assert_passes!(
        slices
            .should()
            .ignoring_orphan_slices()
            .adhere_to_diagram("component [api]")
    );
}
