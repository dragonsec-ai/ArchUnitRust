use std::path::PathBuf;

use archunit::{Checkable, ImportKind, assert_passes, project_files_in};

/// Eight sibling modules that use `super::*` and call each other, mostly inside `format!`, `vec!`
/// and `assert!` arguments.
fn tangle_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module_tangle_project")
}

/// Sibling names in the order of their file paths.
const SIBLINGS: [&str; 8] = [
    "alpha", "beta", "delta", "epsilon", "eta", "gamma", "theta", "zeta",
];

fn listed_cycles(rule: &dyn Checkable) -> Vec<Vec<String>> {
    rule.check()
        .expect("the tangle should reach a verdict")
        .iter()
        .map(|violation| {
            violation
                .as_cycle()
                .expect("every violation should be a cycle")
                .path
                .clone()
        })
        .collect()
}

fn closed_path(first: &str, second: &str) -> Vec<String> {
    [first, second, first].map(str::to_owned).to_vec()
}

#[test]
fn a_dense_module_tangle_lists_one_shortest_cycle_per_module() {
    // The parent and its eight children form 125,664 elementary cycles.
    let rule = project_files_in(tangle_root())
        .in_path("src/**")
        .should()
        .have_no_cycles();

    let expected = SIBLINGS
        .map(|sibling| closed_path("src/tangle.rs", &format!("src/tangle/{sibling}.rs")))
        .to_vec();
    assert_eq!(listed_cycles(&rule), expected);
}

#[test]
fn sibling_cycles_stay_bounded_without_module_declarations() {
    // Without `mod` and `pub use`, the eight siblings alone form 16,064 elementary cycles.
    let rule = project_files_in(tangle_root())
        .in_path("src/**")
        .should()
        .have_no_cycles()
        .excluding_dependency_kinds([ImportKind::Mod, ImportKind::PubUse]);
    let facades_ignored = project_files_in(tangle_root())
        .in_path("src/**")
        .should()
        .have_no_cycles()
        .ignoring_module_facades();

    let expected = SIBLINGS[1..]
        .iter()
        .map(|sibling| closed_path("src/tangle/alpha.rs", &format!("src/tangle/{sibling}.rs")))
        .collect::<Vec<_>>();
    assert_eq!(listed_cycles(&rule), expected);
    assert_eq!(listed_cycles(&facades_ignored), expected);
}

fn parent_child_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/parent_child_project")
}

fn written_evidence(cycle: &archunit::CycleViolation) -> Vec<String> {
    cycle
        .cycle
        .iter()
        .flat_map(|edge| &edge.cumulated_edges)
        .flat_map(|raw| &raw.locations)
        .map(|location| location.written.clone())
        .collect()
}

#[test]
fn a_parent_that_declares_and_re_exports_a_child_using_it_is_a_cycle_unless_facades_are_ignored() {
    let rule = || {
        project_files_in(parent_child_root())
            .in_path("src/**")
            .should()
            .have_no_cycles()
    };

    // Every dependency counts by default, so the parent and the child form a cycle, with the
    // reference behind each step.
    let violations = rule().check().expect("the fixture should reach a verdict");
    let [violation] = violations.as_slice() else {
        panic!("expected one cycle, got {violations:?}");
    };
    let cycle = violation.as_cycle().expect("cycle violation");
    assert_eq!(
        cycle.path,
        closed_path("src/domain.rs", "src/domain/order.rs")
    );
    assert_eq!(
        written_evidence(cycle),
        [
            "mod order",
            "pub use order::Order",
            "use super::DomainError"
        ]
    );

    assert_passes!(rule().ignoring_module_facades());
}

fn module_read_twice_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module_read_twice_project")
}

#[test]
fn a_re_export_that_is_a_facade_in_only_one_reading_of_its_file_still_counts() {
    // `lib.rs` reads `common.rs` as the module `common` and, through `#[path]`, as `again`. As
    // `common`, its `pub use crate::common::sub::Thing;` re-exports a name from a submodule, a
    // facade; as `again`, it re-exports a name from another module, which is none. Both readings
    // report the same line, so it still counts, and `common/sub.rs` uses `common.rs` back.
    let violations = project_files_in(module_read_twice_root())
        .in_path("src/**")
        .should()
        .have_no_cycles()
        .ignoring_module_facades()
        .check()
        .expect("the fixture should reach a verdict");

    let [violation] = violations.as_slice() else {
        panic!("expected one cycle, got {violations:?}");
    };
    let cycle = violation.as_cycle().expect("cycle violation");
    assert_eq!(
        cycle.path,
        closed_path("src/common.rs", "src/common/sub.rs")
    );
    assert_eq!(
        written_evidence(cycle),
        [
            "pub use crate::common::sub::Thing",
            "use crate::common::Helper"
        ]
    );
}

fn module_facade_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/module_facade_project")
}

#[test]
fn ignoring_module_facades_keeps_re_exports_that_do_not_come_from_submodules() {
    let rule = || {
        project_files_in(module_facade_root())
            .in_path("src/**")
            .should()
            .have_no_cycles()
    };
    let cycles = |rule: &dyn Checkable| {
        rule.check()
            .expect("the fixture should reach a verdict")
            .iter()
            .map(|violation| {
                let cycle = violation.as_cycle().expect("cycle violation");
                (cycle.path.clone(), written_evidence(cycle))
            })
            .collect::<Vec<_>>()
    };
    let config_and_engine = (
        closed_path("src/config.rs", "src/engine.rs"),
        vec![
            "pub use crate::engine::Engine".to_owned(),
            "use crate::config::Config".to_owned(),
        ],
    );

    // `domain.rs` declares and re-exports `order`, and the crate root re-exports `domain::Order`,
    // which `order.rs` defines: facades, although `order.rs` uses `DomainError` and `Version`.
    // `config.rs` re-exports its sibling's `Engine`, and the inline module `plugins` in `lib.rs`
    // re-exports its sibling's `Registry`, so those cycles stay; only the `mod registry`
    // declaration leaves the second one.
    assert_eq!(
        cycles(&rule().ignoring_module_facades()),
        [
            config_and_engine,
            (
                closed_path("src/lib.rs", "src/registry.rs"),
                vec![
                    "pub use crate::registry::Registry".to_owned(),
                    "use crate::Version".to_owned(),
                ],
            ),
        ]
    );
    assert_eq!(
        cycles(&rule())
            .into_iter()
            .map(|(path, _)| path)
            .collect::<Vec<_>>(),
        [
            closed_path("src/config.rs", "src/engine.rs"),
            closed_path("src/domain.rs", "src/domain/order.rs"),
            closed_path("src/domain/order.rs", "src/lib.rs"),
            closed_path("src/lib.rs", "src/registry.rs"),
        ]
    );
    // Leaving out every `mod` declaration and `pub use` re-export hides the sibling cycles too.
    assert_passes!(rule().excluding_dependency_kinds([ImportKind::Mod, ImportKind::PubUse]));
}
