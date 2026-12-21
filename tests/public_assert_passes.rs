use std::{any::Any, panic};

use archunit::{CheckOptions, Checkable, assert_passes, project_files_in};

fn fixture_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/extraction_workspace")
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload.downcast_ref::<String>().map_or_else(
        || {
            payload
                .downcast_ref::<&'static str>()
                .copied()
                .unwrap_or("non-string panic payload")
        },
        String::as_str,
    )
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

#[test]
fn default_macro_accepts_an_inline_rule_and_a_trait_object() {
    assert_passes!(
        project_files_in(fixture_root())
            .in_file("crates/app/source/api.rs")
            .should()
            .have_name("api.rs")
    );

    let reusable = project_files_in(fixture_root())
        .in_file("crates/app/source/api/model.rs")
        .should()
        .have_name("model.rs");
    let erased: &dyn Checkable = &reusable;

    assert_passes!(erased);
    assert_passes!(reusable);
}

#[test]
fn options_form_forwards_check_options_and_borrows_both_values() {
    let rule = project_files_in(fixture_root())
        .in_folder("intentionally/missing/**")
        .should()
        .have_no_cycles();
    let options = CheckOptions::new().with_allow_empty_tests(true);

    assert_passes!(&rule, &options);
    assert!(options.allows_empty_tests());
    assert!(rule.filters().len() == 1);
}

#[test]
fn architecture_violations_raise_one_shared_numbered_assertion_message() {
    let rule = project_files_in(fixture_root())
        .in_file("crates/app/source/api.rs")
        .should()
        .have_name("model.rs")
        .because("the API module is named after its model");

    let panic = panic::catch_unwind(|| assert_passes!(rule))
        .expect_err("violating architecture rule should fail the assertion");
    let message = plain(panic_message(panic.as_ref()));

    assert_eq!(
        message,
        r#"Found 1 architecture violation:

Rule:     files in file 'crates/app/source/api.rs' should have name 'model.rs'
Because:  the API module is named after its model
Compiled: 'model.rs' = /\A(?:model\.rs)\z/

  1. File 'crates/app/source/api.rs' does not match the required filename pattern "model.rs".

Architecture rules record deliberate design decisions, so usually the right fix is to change the code. Edit, skip or loosen this rule only if your task includes that, or if you are sure the rule itself is wrong or outdated. Changing or working around a rule just to make the tests pass or to get unblocked is never the right fix."#
    );
}

#[test]
fn check_errors_raise_an_assertion_failure_with_the_original_context() {
    let rule = project_files_in("definitely/missing/project")
        .should()
        .have_name("*.rs");

    let panic = panic::catch_unwind(|| assert_passes!(rule))
        .expect_err("project discovery error should fail the assertion");
    let message = panic_message(panic.as_ref());

    assert!(message.contains("Architecture rule is invalid: archunit:"));
    assert!(message.contains("definitely/missing/project"));
}
