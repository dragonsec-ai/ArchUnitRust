use std::{
    any::Any,
    panic::{self, AssertUnwindSafe},
    path::PathBuf,
};

use archunit::{
    CheckOptions, Checkable, ProjectLocator, RegexFactory, Violation, assert_passes,
    extract_graph_with_options, gather_external_module_dependency_violations, locate_project_from,
    per_external_edge, project_edges, project_files_in,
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

/// The violations of a denylist with one external module pattern over the files that `subject`
/// selects.
fn denied(subject: &str, pattern: &str) -> Vec<Violation> {
    project_files_in(fixture())
        .in_path(subject)
        .should_not()
        .depend_on_external_modules()
        .matching(pattern)
        .check()
        .expect("the rule executes")
}

fn forbidden_modules(violations: &[Violation]) -> Vec<String> {
    violations
        .iter()
        .filter_map(Violation::as_external_module_dependency)
        .flat_map(|data| data.forbidden_modules.clone())
        .collect()
}

#[test]
fn a_pattern_without_a_path_separator_matches_crate_names_only() {
    // A pattern without `::` names a crate, as in 1.0. `*serde*` selects the crate `serde`, not
    // the module `chrono::serde`, and no crate here is named like `*sys` or `*fs`, whatever
    // modules named like that the code uses.
    let serde = denied("src/platform.rs", "*serde*");

    assert_eq!(reported(&serde), lines("src/platform.rs", &[10]));
    assert_eq!(forbidden_modules(&serde), ["serde"]);
    assert!(denied("src/platform.rs", "*sys").is_empty());
    assert!(denied("src/**", "*fs").is_empty());
}

#[test]
fn a_pattern_with_a_path_separator_matches_the_modules_on_a_path() {
    let chrono_serde = denied("src/platform.rs", "*::serde");
    let nix_sys = denied("src/platform.rs", "nix::sys");
    let std_fs = denied("src/**", "std::fs");

    assert_eq!(reported(&chrono_serde), lines("src/platform.rs", &[1, 12]));
    assert_eq!(forbidden_modules(&chrono_serde), ["chrono::serde"]);
    assert_eq!(reported(&nix_sys), lines("src/platform.rs", &[2]));
    assert_eq!(forbidden_modules(&nix_sys), ["nix::sys"]);
    let mut std_fs_lines = lines("src/domain.rs", &[2, 5, 9]);
    std_fs_lines.extend(lines("src/infra.rs", &[2]));
    assert_eq!(reported(&std_fs), std_fs_lines);
}

#[test]
fn a_filter_built_for_crate_names_keeps_its_meaning_in_the_primitive() {
    // Callers of 1.0 gave the primitive filters built for crate names, such as
    // `path_matcher("*serde*")`. Such a filter still selects crates by name only, while one with
    // `::` selects the modules on a path, where in 1.0 it matched nothing.
    let project = locate_project_from(&ProjectLocator::from_path(fixture())).expect("metadata");
    let extraction = extract_graph_with_options(&project, &CheckOptions::new()).expect("graph");
    let edges = project_edges(extraction.graph(), per_external_edge());
    let factory = RegexFactory::default();
    let denied = |subject: &str, pattern: &str| {
        gather_external_module_dependency_violations(
            &edges,
            &[factory
                .path_matcher(subject)
                .expect("fixture pattern should compile")],
            &[factory
                .path_matcher(pattern)
                .expect("fixture pattern should compile")],
            true,
        )
    };

    let serde = denied("src/platform.rs", "*serde*");
    assert_eq!(reported(&serde), lines("src/platform.rs", &[10]));
    assert_eq!(forbidden_modules(&serde), ["serde"]);
    assert!(denied("src/platform.rs", "*sys").is_empty());
    assert!(denied("src/**", "*fs").is_empty());

    let chrono_serde = denied("src/platform.rs", "*::serde");
    assert_eq!(reported(&chrono_serde), lines("src/platform.rs", &[1, 12]));
    assert_eq!(forbidden_modules(&chrono_serde), ["chrono::serde"]);
    let mut std_fs_lines = lines("src/domain.rs", &[2, 5, 9]);
    std_fs_lines.extend(lines("src/infra.rs", &[2]));
    assert_eq!(reported(&denied("src/**", "std::fs")), std_fs_lines);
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
