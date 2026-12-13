use std::path::PathBuf;

use archunit::{
    ImportKind, ProjectLocator, SourceOptions, assert_passes, extract_graph, locate_project_from,
    project_files_in,
};

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/macro_precision_project")
}

/// Lists every dependency of the fixture apart from `mod` declarations, one line per reference.
fn written_dependencies() -> Vec<String> {
    let project = locate_project_from(&ProjectLocator::from_path(fixture_root()))
        .expect("macro-precision fixture should be discoverable");
    let extraction = extract_graph(&project, SourceOptions::default())
        .expect("macro-precision fixture graph should extract");

    let mut lines = Vec::new();
    for edge in extraction.graph().edges() {
        for location in &edge.locations {
            if location.kind != ImportKind::Mod {
                lines.push(format!(
                    "{}:{}:{} -> {}   {}",
                    edge.source, location.line, location.column, edge.target, location.written
                ));
            }
        }
    }
    lines
}

#[test]
fn macros_and_attributes_add_only_the_dependencies_their_code_has() {
    // Absent on purpose: `$crate::inner!()` names no file, the lifetime in `&'a ::core::..` is no
    // path to `src/a.rs`, the matcher `$name:ident::Verbatim` is no path to `src/ident.rs`,
    // `stringify!` input is text, and the attribute argument `zerovec::yoke_impls::test` does
    // not fall back to the crate root. The `cfg_if!`-style imports are whole use trees, and the
    // name `db` they bind keeps `db::Pool` from falling back to `src/db.rs`.
    assert_eq!(
        written_dependencies(),
        [
            "src/app.rs:8:5 -> src/backend/db.rs   use crate::backend::db::Pool",
            "src/app.rs:9:5 -> src/backend/db.rs   use crate::backend::db",
            "src/app.rs:13:5 -> src/backend/db.rs   db::Pool",
            "src/macros.rs:18:32 -> core   ::core::primitive::u8",
            "src/macros.rs:18:62 -> core   ::core::primitive::u8",
            "src/macros.rs:34:9 -> src/util.rs   $crate::util::record",
            "src/ui.rs:6:32 -> src/db.rs   crate::db::query",
            "src/ui.rs:1:1 -> src/gen.rs   pub(crate) use crate::gen::*",
            "src/ui.rs:4:20 -> src/gen.rs   crate::gen::value",
            "src/ui.rs:7:5 -> src/util.rs   pub(crate) use crate::util::helper as h",
            "src/util.rs:8:16 -> src/gen.rs   crate::gen::value",
        ]
    );
}

#[test]
fn calling_an_exported_macro_through_crate_adds_no_cycle_with_the_crate_root() {
    let rule = project_files_in(fixture_root()).should().have_no_cycles();

    assert_passes!(rule);
}
