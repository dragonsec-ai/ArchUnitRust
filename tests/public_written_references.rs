use std::{any::Any, panic, path::PathBuf};

use archunit::{
    DependencyLocation, Edge, ImportKind, ProjectLocator, SourceOptions, assert_passes,
    extract_graph, locate_project_from, project_files_in,
};

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/written_reference_project")
}

fn graph_edges() -> Vec<Edge> {
    let project = locate_project_from(&ProjectLocator::from_path(fixture_root()))
        .expect("written-reference fixture should be discoverable");
    extract_graph(&project, SourceOptions::default())
        .expect("written-reference fixture graph should extract")
        .into_graph()
        .edges()
        .to_vec()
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

#[test]
fn paths_in_macros_attributes_and_root_aliases_become_located_edges() {
    let edges = graph_edges();

    for (source, target, location) in [
        (
            "src/billing.rs",
            "src/checkout.rs",
            DependencyLocation::new(2, 41, ImportKind::PathReference, "crate::checkout::total"),
        ),
        (
            "src/catalog.rs",
            "src/report.rs",
            DependencyLocation::new(2, 10, ImportKind::PathReference, "crate::report::title"),
        ),
        (
            "src/invoice.rs",
            "src/report.rs",
            DependencyLocation::new(1, 40, ImportKind::MacroReference, "crate::report::Summary"),
        ),
        (
            "src/macros.rs",
            "src/audit.rs",
            DependencyLocation::new(4, 9, ImportKind::PathReference, "$crate::audit::record"),
        ),
        (
            "src/shipping.rs",
            "src/report.rs",
            DependencyLocation::new(2, 5, ImportKind::PathReference, "shop::report::title"),
        ),
    ] {
        let edge = edges
            .iter()
            .find(|edge| edge.source == source && edge.target == target)
            .unwrap_or_else(|| panic!("missing written dependency {source} -> {target}"));

        assert!(!edge.external);
        assert_eq!(edge.locations, [location], "{source} -> {target}");
    }
}

#[test]
fn located_edges_equal_edges_built_without_locations() {
    let edges = graph_edges();
    let billing = |kind| Edge::new("src/billing.rs", "src/checkout.rs", false, [kind]);

    assert!(edges.contains(&billing(ImportKind::PathReference)));
    assert!(!edges.contains(&billing(ImportKind::Use)));
}

#[test]
fn a_cycle_closed_only_by_a_println_argument_fails_with_both_references() {
    let rule = project_files_in(fixture_root())
        .in_path("src/**")
        .should()
        .have_no_cycles()
        .because(" billing and checkout must stay separable ")
        .excluding_dependency_kinds([ImportKind::Mod, ImportKind::PubUse]);

    let panic = panic::catch_unwind(|| assert_passes!(rule))
        .expect_err("the cycle through a macro argument should fail the rule");

    assert_eq!(
        plain(&panic_message(panic.as_ref())),
        r"Found 1 architecture violation:

Rule:     files in path 'src/**' should have no cycles, ignoring `pub use` re-exports and `mod` declarations
Because:  billing and checkout must stay separable
Compiled: 'src/**' = /\A(?:src(?:/.*)?|src\.rs)\z/

  1. Cycle: src/billing.rs -> src/checkout.rs -> src/billing.rs.
     src/billing.rs:2:41 -> src/checkout.rs   crate::checkout::total
     src/checkout.rs:6:5 -> src/billing.rs   crate::billing::charge

Architecture rules record deliberate design decisions, so usually the right fix is to change the code. Edit, skip or loosen this rule only if your task includes that, or if you are sure the rule itself is wrong or outdated. Changing or working around a rule just to make the tests pass or to get unblocked is never the right fix."
    );
}
