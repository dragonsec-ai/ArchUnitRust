use std::path::PathBuf;

use archunit::{
    Checkable, GraphExtraction, ProjectLocator, SourceOptions, assert_passes, extract_graph,
    locate_project_from, pattern, project_files_in,
};

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/macro_module_project")
}

fn extraction() -> GraphExtraction {
    let project = locate_project_from(&ProjectLocator::from_path(fixture_root()))
        .expect("macro-module fixture should be discoverable");
    extract_graph(&project, SourceOptions::default()).expect("macro-module fixture should extract")
}

/// Lists every dependency of the fixture, one line per reference.
fn dependency_lines(extraction: &GraphExtraction) -> Vec<String> {
    let mut lines = Vec::new();
    for edge in extraction.graph().edges() {
        for location in &edge.locations {
            lines.push(format!(
                "{}:{}:{} -> {}   {}",
                edge.source, location.line, location.column, edge.target, location.written
            ));
        }
    }
    lines
}

#[test]
fn modules_declared_in_macro_calls_and_cfg_alternatives_are_read() {
    // `cfg_net!`, `cfg_feature!` with an inner attribute, nested macro calls and both branches of
    // `cfg_if!` declare modules, and an inline module in a macro call declares a file module.
    // `cfg_atomic!` and `cfg_not_atomic!` declare `atomic` once for each `cfg`: the second file is
    // read in the same module, so its `super::db` leads to `src/db.rs`, while the module path
    // keeps leading to the first file. `loom_only` has no file, which a macro call may declare.
    // `sys` and `poll` have one file for each `cfg` outside macro calls. A file named by `#[path]`
    // declares its modules as siblings, as `src/sys/helper.rs` shows. `mod r#match;` is in
    // `src/match.rs`.
    let extraction = extraction();
    assert_eq!(
        dependency_lines(&extraction),
        [
            "src/atomic/mutex.rs:1:22 -> src/db.rs   super::db::Pool",
            "src/atomic/native.rs:1:1 -> std   pub use std::sync::atomic::AtomicU64",
            "src/client.rs:1:1 -> src/net.rs   use crate::net::connect",
            "src/inline/leaf.rs:1:1 -> src/db.rs   use crate::db::Pool",
            "src/lib.rs:39:5 -> src/atomic/native.rs   mod atomic",
            "src/lib.rs:22:5 -> src/client.rs   pub mod client",
            "src/lib.rs:4:1 -> src/db.rs   pub mod db",
            "src/lib.rs:33:9 -> src/inline/leaf.rs   pub mod leaf",
            "src/lib.rs:2:1 -> src/macros.rs   mod macros",
            "src/lib.rs:62:1 -> src/match.rs   mod r#match",
            "src/lib.rs:27:9 -> src/nested.rs   pub mod nested",
            "src/lib.rs:7:5 -> src/net.rs   pub mod net",
            "src/lib.rs:15:9 -> src/other.rs   mod other",
            "src/lib.rs:16:9 -> src/other.rs   pub use other::Platform",
            "src/lib.rs:60:1 -> src/poll/epoll.rs   mod poll",
            "src/lib.rs:53:1 -> src/sys/unix.rs   mod sys",
            "src/lib.rs:12:9 -> src/unix.rs   mod unix",
            "src/lib.rs:13:9 -> src/unix.rs   pub use unix::Platform",
            "src/match.rs:1:1 -> src/db.rs   use crate::db::Pool",
            "src/nested.rs:1:1 -> src/db.rs   use crate::db::Pool",
            "src/net.rs:1:1 -> src/db.rs   use crate::db::Pool",
            "src/other.rs:1:25 -> src/db.rs   super::db::Pool",
            "src/poll/epoll.rs:1:1 -> src/net.rs   use crate::net",
            "src/poll/iocp.rs:1:1 -> src/db.rs   use super::db::Pool",
            "src/sys/helper.rs:1:18 -> src/db.rs   crate::db::Pool",
            "src/sys/helper.rs:2:5 -> src/db.rs   crate::db::Pool",
            "src/sys/unix.rs:1:1 -> src/sys/helper.rs   mod helper",
            "src/sys/unix.rs:3:1 -> src/sys/helper.rs   pub use helper::open",
            "src/sys/windows.rs:1:1 -> src/db.rs   use super::db::Pool",
            "src/unix.rs:1:25 -> src/db.rs   crate::db::Pool",
        ]
    );
    assert!(
        extraction.diagnostics().is_empty(),
        "{:?}",
        extraction.diagnostics()
    );
}

#[test]
fn a_rule_sees_the_dependencies_of_a_module_declared_in_a_macro_call() {
    // Before modules in macro calls were read, `src/unix.rs` had no dependencies and this rule
    // passed without a diagnostic.
    let rule = project_files_in(fixture_root())
        .in_path("src/unix.rs")
        .should_not()
        .depend_on_files()
        .in_path("src/db.rs");

    let violations = rule.check().expect("the fixture should be analyzable");
    let [violation] = violations.as_slice() else {
        panic!("expected one dependency violation, got {violations:?}");
    };
    let dependency = &violation
        .as_file_dependency()
        .expect("file dependency violation")
        .dependency;
    assert_eq!(dependency.source_label, "src/unix.rs");
    assert_eq!(dependency.target_label, "src/db.rs");
}

#[test]
fn cfg_alternatives_and_raw_module_names_do_not_block_rules() {
    // Two `#[cfg]` declarations of `sys`, the `#[cfg_attr(.., path = "..")]` files of `poll` and
    // `mod r#match;` used to be reported as ambiguous or missing modules, which kept every rule
    // over `src/**` from being checked.
    let rule = project_files_in(fixture_root())
        .in_path(pattern("src/**").except("src/lib.rs"))
        .should_not()
        .depend_on_files()
        .in_path("src/macros.rs");

    assert_passes!(rule);
}
