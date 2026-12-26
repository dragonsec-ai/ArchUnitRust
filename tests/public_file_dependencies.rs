use std::path::PathBuf;

use archunit::{
    Checkable, DependOnFileCondition, DependOnFileConditionBuilder, PatternTarget, Violation,
    project_files_in,
};

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extraction_workspace")
}

#[test]
fn positive_mood_is_an_allowlist_for_subject_outgoing_dependencies() {
    let rule: DependOnFileCondition = project_files_in(fixture_root())
        .in_file("crates/app/source/api.rs")
        .should()
        .depend_on_files()
        .in_path("crates/app/source/api/model.rs");

    let violations = rule
        .check()
        .expect("fixture file-dependency rule should execute");
    let targets = violations
        .iter()
        .filter_map(Violation::as_file_dependency)
        .map(|violation| violation.dependency.target_label.as_str())
        .collect::<Vec<_>>();

    assert_eq!(targets, ["crates/app/source/shared.rs"]);
    let violation = violations[0]
        .as_file_dependency()
        .expect("fixture should produce file-dependency data");
    assert_eq!(
        violation.dependency.source_label,
        "crates/app/source/api.rs"
    );
    assert!(!violation.is_negated);
    assert!(!violation.dependency.cumulated_edges.is_empty());
}

#[test]
fn negated_mood_is_a_denylist_and_chained_object_selectors_are_alternatives() {
    // The README and the guides promise OR: a dependency is forbidden when its target matches
    // any one of the selectors. Two selectors once had to match the same file, so this rule
    // passed although `api.rs` imports both files.
    let rule = project_files_in(fixture_root())
        .in_file("crates/app/source/api.rs")
        .should_not()
        .depend_on_files()
        .in_folder("crates/app/source/api")
        .with_name("shared.rs");

    let violations = rule
        .check()
        .expect("fixture file-dependency rule should execute");
    let targets = violations
        .iter()
        .filter_map(Violation::as_file_dependency)
        .inspect(|violation| assert!(violation.is_negated))
        .map(|violation| violation.dependency.target_label.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        targets,
        [
            "crates/app/source/api/model.rs",
            "crates/app/source/shared.rs"
        ]
    );
    assert_eq!(rule.object_filters().len(), 2);
    assert_eq!(
        rule.object_filters()[0].target(),
        PatternTarget::PathWithoutFilename
    );
    assert_eq!(rule.object_filters()[1].target(), PatternTarget::Filename);
}

#[test]
fn positive_mood_allows_a_dependency_that_matches_any_object_selector() {
    let rule = project_files_in(fixture_root())
        .in_file("crates/app/source/api.rs")
        .should()
        .depend_on_files()
        .in_path("crates/app/source/api/model.rs")
        .in_path("crates/app/source/shared.rs");

    let violations = rule
        .check()
        .expect("fixture file-dependency rule should execute");

    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn object_stage_and_terminal_are_branchable_values_in_both_moods() {
    let positive: DependOnFileConditionBuilder =
        project_files_in(fixture_root()).should().depend_on_files();
    let negative: DependOnFileConditionBuilder = project_files_in(fixture_root())
        .should_not()
        .depend_on_files();
    let folder = negative.clone().in_folder("crates/app/source/api");
    let named = folder.clone().with_name("model.rs");
    let path = negative.in_path("crates/app/source/api/**");

    assert!(!positive.is_negated());
    assert!(folder.is_negated());
    assert_eq!(folder.object_filters().len(), 1);
    assert_eq!(named.object_filters().len(), 2);
    assert_eq!(path.object_filters().len(), 1);
}

#[test]
fn invalid_object_selector_is_a_user_error_before_project_location() {
    let rule = project_files_in("definitely/missing/project")
        .should_not()
        .depend_on_files()
        .in_path("src/[object");

    let error = rule
        .check()
        .expect_err("invalid object selector should prevent project discovery");

    assert!(error.as_user().is_some());
    assert!(error.to_string().contains("dependency target"));
    assert!(error.to_string().contains("src/[object"));
}

#[test]
fn invalid_subject_selector_precedes_an_invalid_object_selector() {
    let rule = project_files_in("definitely/missing/project")
        .in_path("src/[subject")
        .should()
        .depend_on_files()
        .in_path("src/[object");

    let retained = rule
        .selector_error()
        .expect("the first invalid selector should remain inspectable");
    let error = rule
        .check()
        .expect_err("invalid subject selector should prevent project discovery");

    assert_eq!(retained.pattern(), "src/[subject");
    assert!(error.to_string().contains("file scope"));
    assert!(error.to_string().contains("src/[subject"));
    assert!(!error.to_string().contains("src/[object"));
}

#[test]
fn object_paths_with_a_leading_dot_or_a_trailing_separator_name_the_files_they_spell() {
    // `./` and a trailing `/` once made a target match no file, so these rules passed silently.
    for target in [
        "./crates/app/source/api/model.rs",
        "crates/app/source/api/",
        r"crates\app\source\api\",
    ] {
        let rule = project_files_in(fixture_root())
            .in_file("crates/app/source/api.rs")
            .should_not()
            .depend_on_files()
            .in_path(target);

        let violations = rule
            .check()
            .expect("fixture file-dependency rule should execute");
        let targets = violations
            .iter()
            .filter_map(Violation::as_file_dependency)
            .map(|violation| violation.dependency.target_label.as_str())
            .collect::<Vec<_>>();

        assert_eq!(targets, ["crates/app/source/api/model.rs"], "{target}");
    }
}

#[test]
fn braces_in_a_glob_are_a_user_error_before_project_location() {
    let rule = project_files_in("definitely/missing/project")
        .should_not()
        .depend_on_files()
        .in_path("src/{db,cache}/**");

    let error = rule
        .check()
        .expect_err("braces should be rejected before project discovery");

    assert!(error.as_user().is_some());
    assert!(error.to_string().contains("src/{db,cache}/**"));
    assert!(error.to_string().contains("each alternative"));
}

#[test]
fn the_readme_quickstart_glob_covers_the_module_file_next_to_the_directory() {
    // Since Rust 2018, `src/database.rs` is the file of the module whose other files are in
    // `src/database/`. The README's `src/database/**` once missed it, so the quickstart rule
    // passed although `src/api/handlers.rs` calls `crate::database::connect`.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module_file_project");
    let rule = project_files_in(&root)
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/database/**");

    let violations = rule
        .check()
        .expect("fixture file-dependency rule should execute");
    let dependencies = violations
        .iter()
        .filter_map(Violation::as_file_dependency)
        .map(|violation| {
            (
                violation.dependency.source_label.as_str(),
                violation.dependency.target_label.as_str(),
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(dependencies, [("src/api/handlers.rs", "src/database.rs")]);
}
