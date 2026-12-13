use std::path::PathBuf;

use archunit::{Checkable, ImportKind, project_files_in};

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

    let expected = SIBLINGS[1..]
        .iter()
        .map(|sibling| closed_path("src/tangle/alpha.rs", &format!("src/tangle/{sibling}.rs")))
        .collect::<Vec<_>>();
    assert_eq!(listed_cycles(&rule), expected);
}
