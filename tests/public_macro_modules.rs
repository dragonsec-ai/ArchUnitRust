use std::path::PathBuf;

use archunit::{
    Checkable, ExtractionDiagnosticKind, GraphExtraction, ProjectLocator, SourceOptions,
    assert_passes, extract_graph, locate_project_from, pattern, project_files_in,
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
fn modules_declared_in_macro_calls_cfg_alternatives_and_unreached_files_are_read() {
    // `cfg_net!`, `cfg_feature!` with an inner attribute, nested macro calls and both branches of
    // `cfg_if!` declare modules, and an inline module in a macro call declares a file module.
    // `cfg_atomic!` and `cfg_not_atomic!` declare `atomic` once for each `cfg`: the second file is
    // read in the same module, so its `super::db` leads to `src/db.rs`, while the module path
    // keeps leading to the first file. `loom_only` has no file, which a macro call may declare.
    // `sys` and `poll` have one file for each `cfg` outside macro calls. A file named by `#[path]`
    // declares its modules as siblings, as `src/sys/helper.rs` shows. `mod r#match;` is in
    // `src/match.rs`. `src/generated.rs` is declared by a `macro_rules!` transcriber, so it is
    // read by its location, while `src/not-a-module.rs` names no module and stays unread.
    let extraction = extraction();
    assert_eq!(
        dependency_lines(&extraction),
        [
            "src/atomic/mutex.rs:1:22 -> src/db.rs   super::db::Pool",
            "src/atomic/native.rs:1:1 -> std   pub use std::sync::atomic::AtomicU64",
            "src/client.rs:1:1 -> src/net.rs   use crate::net::connect",
            "src/generated.rs:1:1 -> src/db.rs   use super::db::Pool",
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
}

#[test]
fn files_that_no_mod_declaration_reaches_are_reported() {
    let extraction = extraction();
    let reports = extraction
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.kind(),
                diagnostic.source(),
                diagnostic.subject(),
                diagnostic.detail().unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(
        reports,
        [
            (
                ExtractionDiagnosticKind::UnreachedFile,
                "src/generated.rs",
                Some("generated"),
                "no mod declaration reaches the file, so it is read by its location as \
                 crate::generated of crate archunit_macro_module_fixture",
            ),
            (
                ExtractionDiagnosticKind::UnreachedFile,
                "src/not-a-module.rs",
                None,
                "no mod declaration reaches the file and not-a-module is no module name, so it \
                 is not read",
            ),
        ]
    );
    assert_eq!(
        ExtractionDiagnosticKind::UnreachedFile.as_str(),
        "unreached-file"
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
fn cfg_alternatives_raw_module_names_and_unread_files_do_not_block_rules() {
    // Two `#[cfg]` declarations of `sys`, the `#[cfg_attr(.., path = "..")]` files of `poll` and
    // `mod r#match;` used to be reported as ambiguous or missing modules, which kept every rule
    // over `src/**` from being checked. The unreached-file diagnostics never block a rule.
    let rule = project_files_in(fixture_root())
        .in_path(pattern("src/**").except("src/lib.rs"))
        .should_not()
        .depend_on_files()
        .in_path("src/macros.rs");

    assert_passes!(rule);
}

#[test]
fn an_unreached_file_belongs_to_the_closest_crate_root_preferring_the_library() {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/unreached_file_project");
    let project = locate_project_from(&ProjectLocator::from_path(&root))
        .expect("unreached-file fixture should be discoverable");
    let extraction = extract_graph(&project, SourceOptions::default())
        .expect("unreached-file fixture should extract");
    let reports = extraction
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.kind(),
                diagnostic.source(),
                diagnostic.detail().unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();

    // `src/bin/first.rs` and `src/bin/second.rs` could each declare `src/bin/shared.rs`, so it is
    // not read. `src/stray.rs` sits next to the library and the `tool` binary and is read in the
    // library.
    let [shared, broken, stray] = reports.as_slice() else {
        panic!("expected three unreached files, got {reports:?}");
    };
    assert_eq!(
        *shared,
        (
            ExtractionDiagnosticKind::UnreachedFile,
            "src/bin/shared.rs",
            "no mod declaration reaches the file and the crates first, second could each own it, \
             so it is not read",
        )
    );
    assert_eq!(broken.0, ExtractionDiagnosticKind::UnreachedFile);
    assert_eq!(broken.1, "src/broken_stray.rs");
    assert!(
        broken
            .2
            .starts_with("no mod declaration reaches the file and it does not parse: "),
        "{}",
        broken.2
    );
    assert_eq!(
        *stray,
        (
            ExtractionDiagnosticKind::UnreachedFile,
            "src/stray.rs",
            "no mod declaration reaches the file, so it is read by its location as crate::stray \
             of crate archunit_unreached_file_fixture",
        )
    );
    assert_eq!(
        dependency_lines(&extraction),
        [
            "src/lib.rs:1:1 -> src/storage.rs   pub mod storage",
            "src/stray.rs:1:1 -> src/storage.rs   use crate::storage::Pool",
        ]
    );
}

#[test]
fn a_crate_whose_macros_declare_no_module_leaves_unreached_files_unread() {
    // No `mod` declaration reaches `src/old_api.rs`, and no `macro_rules!` macro of the crate
    // declares a module, so rustc never compiles the file. Its import of `src/db.rs` is no
    // dependency of the crate, and the rule passes.
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dead_file_project");
    let rule = project_files_in(root.clone())
        .in_path("src/*api*.rs")
        .should_not()
        .depend_on_files()
        .in_path("src/db.rs");
    assert_passes!(rule);

    let project = locate_project_from(&ProjectLocator::from_path(&root))
        .expect("dead-file fixture should be discoverable");
    let extraction = extract_graph(&project, SourceOptions::default())
        .expect("dead-file fixture should extract");
    let reports = extraction
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.kind(),
                diagnostic.source(),
                diagnostic.detail().unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        reports,
        [(
            ExtractionDiagnosticKind::UnreachedFile,
            "src/old_api.rs",
            "no mod declaration reaches the file and no macro_rules! macro of crate \
             archunit_dead_file_fixture declares a module, so it is not read",
        )]
    );
    assert!(
        dependency_lines(&extraction)
            .iter()
            .all(|line| !line.starts_with("src/old_api.rs"))
    );
}
