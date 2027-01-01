use std::{
    any::Any,
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
};

use archunit::{
    CheckOptions, CheckResult, Checkable, EmptyTestViolation, Violation, assert_passes, metrics_in,
    project_files_in, project_layers_in, project_slices_in,
};

const CLOSING_NOTE: &str = "Architecture rules record deliberate design decisions, so usually the right fix is to change the code. Edit, skip or loosen this rule only if your task includes that, or if you are sure the rule itself is wrong or outdated. Changing or working around a rule just to make the tests pass or to get unblocked is never the right fix.";

const MISSING_PROJECT: &str = "definitely/missing/project";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_else(|| "non-string panic payload".to_owned())
}

/// Removes ANSI styling, which the macro applies when the test runs in a terminal.
fn plain(message: &str) -> String {
    let mut plain = String::new();
    let mut characters = message.chars();
    while let Some(character) = characters.next() {
        if character == '\x1b' {
            characters.by_ref().find(|code| *code == 'm');
        } else {
            plain.push(character);
        }
    }
    plain
}

/// Returns the unstyled message with which `assert_passes!` rejects the rule.
fn failure_of(rule: &dyn Checkable) -> String {
    let payload = panic::catch_unwind(AssertUnwindSafe(|| assert_passes!(rule)))
        .expect_err("the rule should fail");
    plain(&panic_message(payload.as_ref()))
}

#[test]
fn a_file_dependency_failure_states_rule_reason_patterns_and_the_written_reference() {
    let rule = project_files_in(fixture("layered_project"))
        .in_folder("src/api/**")
        .should_not()
        .depend_on_files()
        .in_folder("src/database/**")
        .because("  the API reaches the database only through application services \n")
        .with_name("*.rs");

    assert_eq!(
        failure_of(&rule),
        format!(
            r"Found 1 architecture violation:

Rule:     files in folder 'src/api/**' should not depend on files in folder 'src/database/**' and with name '*.rs'
Because:  the API reaches the database only through application services
Compiled: 'src/api/**' = /\A(?:src/api(?:/.*)?)\z/
          'src/database/**' = /\A(?:src/database(?:/.*)?)\z/
          '*.rs' = /\A(?:[^/]*\.rs)\z/

  1. File 'src/api/mod.rs' depends on forbidden file 'src/database/repository.rs'.
     src/api/mod.rs:2:1 -> src/database/repository.rs   use crate::database::repository::Repository

{CLOSING_NOTE}"
        )
    );
}

#[test]
fn the_readme_quickstart_rule_names_the_module_file_and_the_directory() {
    let rule = project_files_in(fixture("module_file_project"))
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/database.rs")
        .in_path("src/database/**")
        .because("handlers reach the database only through the application layer");

    assert_eq!(
        failure_of(&rule),
        format!(
            r"Found 1 architecture violation:

Rule:     files in path 'src/api/**' should not depend on files in path 'src/database.rs' or in path 'src/database/**'
Because:  handlers reach the database only through the application layer
Compiled: 'src/api/**' = /\A(?:src/api(?:/.*)?)\z/
          'src/database.rs' = /\A(?:src/database\.rs)\z/
          'src/database/**' = /\A(?:src/database(?:/.*)?)\z/

  1. File 'src/api/handlers.rs' depends on forbidden file 'src/database.rs'.
     src/api/handlers.rs:1:1 -> src/database.rs   use crate::database::connect

{CLOSING_NOTE}"
        )
    );
}

#[test]
fn a_layer_failure_keeps_a_reason_given_before_the_layers() {
    let rule = project_layers_in(fixture("layered_project"))
        .because("controllers delegate to services")
        .layer("api")
        .defined_by("src/api/**")
        .layer("application")
        .defined_by("src/application/**")
        .layer("database")
        .defined_by("src/database/**")
        .where_layer("api")
        .may_only_depend_on_layers(&["application"]);

    assert_eq!(
        failure_of(&rule),
        format!(
            r"Found 1 architecture violation:

Rule:     layers 'api' (in path 'src/api/**'), 'application' (in path 'src/application/**') and 'database' (in path 'src/database/**'), where 'api' may only depend on 'application'
Because:  controllers delegate to services
Compiled: 'src/api/**' = /\A(?:src/api(?:/.*)?)\z/
          'src/application/**' = /\A(?:src/application(?:/.*)?)\z/
          'src/database/**' = /\A(?:src/database(?:/.*)?)\z/

  1. Layer 'api' depends on layer 'database', which is outside its allowed layer set.
     src/api/mod.rs:2:1 -> src/database/repository.rs   use crate::database::repository::Repository

{CLOSING_NOTE}"
        )
    );
}

#[test]
fn a_slice_diagram_failure_names_the_slice_pattern() {
    let diagram = "@startuml
[api] --> [application]
[api] --> [support]
[application] --> [database]
@enduml";
    let rule = project_slices_in(fixture("layered_project"))
        .defined_by("src/(**)/")
        .should()
        .adhere_to_diagram(diagram);

    assert_eq!(
        failure_of(&rule),
        format!(
            r"Found 1 architecture violation:

Rule:     slices defined by 'src/(**)/' should adhere to the inline PlantUML diagram
Compiled: 'src/(**)/' = /\Asrc/([^/]+)/.*\z/

  1. Slice 'api' depends on slice 'database', which is not allowed by the architecture diagram.
     src/api/mod.rs:2:1 -> src/database/repository.rs   use crate::database::repository::Repository

{CLOSING_NOTE}"
        )
    );
}

#[test]
fn a_metric_failure_describes_the_measured_types_and_the_threshold() {
    let rule = metrics_in(fixture("metrics_project"))
        .in_path("src/domain.rs")
        .for_types_matching("*Service")
        .count()
        .method_count()
        .should_be_below(3.0)
        .because("services keep a narrow interface");

    assert_eq!(
        failure_of(&rule),
        format!(
            r"Found 1 architecture violation:

Rule:     types in path 'src/domain.rs' and matching '*Service' should have method_count below 3
Because:  services keep a narrow interface
Compiled: 'src/domain.rs' = /\A(?:src/domain\.rs)\z/
          '*Service' = /\A(?:[^/]*Service)\z/

  1. Metric 'method_count' for 'Service' in src/domain.rs was 4; expected below 3.

{CLOSING_NOTE}"
        )
    );
}

#[test]
fn an_empty_test_names_the_pattern_and_the_opt_out_without_the_closing_note() {
    let rule = project_files_in(fixture("layered_project"))
        .in_folder("src/apii/**")
        .should_not()
        .depend_on_files()
        .in_folder("src/database/**");

    assert_eq!(
        failure_of(&rule),
        r"Found 1 architecture violation:

Rule:     files in folder 'src/apii/**' should not depend on files in folder 'src/database/**'
Compiled: 'src/apii/**' = /\A(?:src/apii(?:/.*)?)\z/
          'src/database/**' = /\A(?:src/database(?:/.*)?)\z/

  1. Empty test: no file matches 'src/apii/**' (the files this rule checks), so it checks nothing.
     This check is deliberate: a rule that selects no files always passes and protects nothing.
     Usually the pattern has a typo, or the files were moved or renamed.
     If the selection is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true)."
    );
}

struct UnselectiveRule;

impl Checkable for UnselectiveRule {
    fn check_with(&self, _options: &CheckOptions) -> CheckResult {
        Ok(vec![Violation::from(EmptyTestViolation::new("files", []))])
    }
}

#[test]
fn custom_rules_print_no_rule_header() {
    assert_eq!(
        failure_of(&UnselectiveRule),
        r"Found 1 architecture violation:

  1. Empty test: this rule found no files to check, so it checks nothing.
     This check is deliberate: a rule that selects no files always passes and protects nothing.
     Usually the pattern has a typo, or the files were moved or renamed.
     If the selection is meant to be empty, or you have another clear reason, you can turn this check off with CheckOptions::new().with_allow_empty_tests(true)."
    );
}

#[test]
fn every_rule_terminal_rejects_a_blank_reason_before_reading_the_project() {
    let missing = Path::new(MISSING_PROJECT);
    let files = || project_files_in(missing);
    let slices = || project_slices_in(missing).defined_by("src/(**)/");
    let metrics = || metrics_in(missing);
    let rules: Vec<(&str, Box<dyn Checkable>)> = vec![
        (
            "file name",
            Box::new(files().should().have_name("*.rs").because(" ")),
        ),
        (
            "file cycles",
            Box::new(files().should().have_no_cycles().because(" ")),
        ),
        (
            "file dependencies",
            Box::new(
                files()
                    .should_not()
                    .depend_on_files()
                    .in_folder("src/database/**")
                    .because(" "),
            ),
        ),
        (
            "external modules",
            Box::new(
                files()
                    .should_not()
                    .depend_on_external_modules()
                    .matching("tokio")
                    .because(" "),
            ),
        ),
        (
            "custom file predicate",
            Box::new(files().should().adhere_to(|_| true, "be fine").because(" ")),
        ),
        (
            "layers",
            Box::new(
                project_layers_in(missing)
                    .because("\n\t")
                    .layer("api")
                    .defined_by("src/api/**"),
            ),
        ),
        (
            "slice diagram",
            Box::new(slices().should().adhere_to_diagram("[api]").because("")),
        ),
        (
            "forbidden slice dependency",
            Box::new(
                slices()
                    .should_not()
                    .contain_dependency("api", "database")
                    .because(" "),
            ),
        ),
        (
            "count threshold",
            Box::new(
                metrics()
                    .count()
                    .method_count()
                    .should_be_below(3.0)
                    .because(" "),
            ),
        ),
        (
            "lcom threshold",
            Box::new(metrics().lcom().lcom4().should_be(1.0).because(" ")),
        ),
        (
            "distance threshold",
            Box::new(
                metrics()
                    .distance()
                    .normalized_distance()
                    .should_be_below_or_equal(0.5)
                    .because(" "),
            ),
        ),
        (
            "custom metric threshold",
            Box::new(
                metrics()
                    .custom_metric("one", "always one", |_| 1.0)
                    .should_be_above(0.0)
                    .because(" "),
            ),
        ),
        (
            "count predicate",
            Box::new(
                metrics()
                    .count()
                    .method_count()
                    .should_satisfy(|_, _| true)
                    .because(" "),
            ),
        ),
        (
            "zone",
            Box::new(metrics().distance().not_in_zone_of_pain().because(" ")),
        ),
        (
            "custom metric predicate",
            Box::new(
                metrics()
                    .custom_metric("one", "always one", |_| 1.0)
                    .should_satisfy(|_, _| true)
                    .because(" "),
            ),
        ),
    ];

    for (name, rule) in &rules {
        let error = rule
            .check()
            .expect_err("a blank reason should fail the check");

        assert_eq!(
            error.as_user().map(|error| error.message()),
            Some("the because reason must not be blank"),
            "{name}"
        );
    }
    assert_eq!(
        failure_of(rules[0].1.as_ref()),
        "Architecture rule is invalid: archunit: the because reason must not be blank"
    );
}
