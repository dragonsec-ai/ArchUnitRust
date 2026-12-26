use std::{
    any::Any,
    panic::{self, AssertUnwindSafe},
    path::PathBuf,
};

use archunit::{
    CheckOptions, Checkable, ProjectLocator, Violation, assert_passes, extract_graph_with_options,
    locate_project_from, project_files_in,
};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/external_module_project")
}

/// The file and line of each reference that the violations report.
fn reported(violations: &[Violation]) -> Vec<(String, usize)> {
    violations
        .iter()
        .filter_map(Violation::as_external_module_dependency)
        .flat_map(|data| &data.dependency.cumulated_edges)
        .flat_map(|edge| {
            edge.locations
                .iter()
                .map(|location| (edge.source.clone(), location.line))
        })
        .collect()
}

fn lines(file: &str, lines: &[usize]) -> Vec<(String, usize)> {
    lines.iter().map(|line| (file.to_owned(), *line)).collect()
}

#[test]
fn a_reference_into_an_external_crate_keeps_the_path_it_names_there() {
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_graph_with_options(&project, &CheckOptions::new()).expect("graph");
    let paths = extraction
        .graph()
        .edges()
        .iter()
        .filter(|edge| edge.source == "src/domain.rs" && edge.external)
        .flat_map(|edge| &edge.locations)
        .map(|location| {
            (
                location.line,
                location.written.as_str(),
                location.external_path.as_deref(),
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(
        paths,
        [
            (
                1,
                "use std::collections::HashMap",
                Some("std::collections::HashMap")
            ),
            (2, "use std::fs", Some("std::fs")),
            (
                5,
                "std::fs::read_to_string",
                Some("std::fs::read_to_string")
            ),
            // The import is followed: `fs` is `std::fs`.
            (9, "fs::read_to_string", Some("std::fs::read_to_string")),
            (13, "HashMap::new", Some("std::collections::HashMap::new")),
        ]
    );
}

#[test]
fn an_import_named_like_its_crate_leaves_longer_paths_to_the_crate() {
    // `use memchr::memchr;` imports the crate's function `memchr`, so `memchr::memmem::find`
    // still names the crate's module `memmem`.
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_graph_with_options(&project, &CheckOptions::new()).expect("graph");
    let paths = extraction
        .graph()
        .edges()
        .iter()
        .filter(|edge| edge.source == "src/search.rs" && edge.external)
        .flat_map(|edge| &edge.locations)
        .map(|location| (location.line, location.external_path.as_deref()))
        .collect::<Vec<_>>();

    assert_eq!(
        paths,
        [
            (1, Some("memchr::memchr")),
            (8, Some("memchr::memmem::find"))
        ]
    );
}

#[test]
fn a_forbidden_module_below_the_crate_fails_each_reference_into_it() {
    let violations = project_files_in(fixture())
        .in_path("src/**")
        .should_not()
        .depend_on_external_modules()
        .matching("std::fs")
        .check()
        .expect("the rule executes");

    let mut expected = lines("src/domain.rs", &[2, 5, 9]);
    expected.extend(lines("src/infra.rs", &[2]));
    assert_eq!(reported(&violations), expected);
    assert!(violations.iter().all(|violation| {
        violation
            .as_external_module_dependency()
            .is_some_and(|data| data.forbidden_modules == ["std::fs"])
    }));
}

#[test]
fn an_allowed_module_below_the_crate_passes_only_the_references_into_it() {
    let violations = project_files_in(fixture())
        .in_path("src/domain.rs")
        .should()
        .depend_on_external_modules()
        .matching("std::collections")
        .check()
        .expect("the rule executes");

    assert_eq!(reported(&violations), lines("src/domain.rs", &[2, 5, 9]));
}

#[test]
fn the_failure_names_the_forbidden_module_and_each_reference_into_it() {
    let rule = project_files_in(fixture())
        .in_path("src/domain.rs")
        .should_not()
        .depend_on_external_modules()
        .matching("std::fs");
    let payload = panic::catch_unwind(AssertUnwindSafe(|| assert_passes!(rule)))
        .expect_err("the rule should fail");
    let message = plain(&panic_message(payload.as_ref()));

    assert!(
        message.contains(concat!(
            "Rule:     files in path 'src/domain.rs' should not depend on external modules matching 'std::fs'\n",
            "Compiled: 'src/domain.rs' = /\\A(?:src/domain\\.rs)\\z/\n",
            "          'std::fs' = /\\A(?:std::fs(?:::.*)?)\\z/\n",
            "\n",
            "  1. File 'src/domain.rs' depends on forbidden external module 'std::fs'.\n",
            "     src/domain.rs:2:1 -> std   use std::fs\n",
            "     src/domain.rs:5:5 -> std   std::fs::read_to_string\n",
            "     src/domain.rs:9:5 -> std   fs::read_to_string\n",
        )),
        "{message}"
    );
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
