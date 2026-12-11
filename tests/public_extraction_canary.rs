use std::{env, fs, path::PathBuf};

use archunit::{
    CheckOptions, Checkable, ImportKind, ProjectLocator, SourceOptions, assert_passes,
    extract_dependencies, locate_project_from, project_files_in,
};

const SEARCH: &str = "crates/core/search.rs";
const LOGGER: &str = "crates/core/logger.rs";
const FACADE: &str = "crates/grep/src/lib.rs";

#[test]
#[ignore = "requires the pinned ripgrep source staged by the extraction canary workflow"]
fn ripgrep_workspace_dependencies_have_source_evidence() {
    let source = env::var_os("ARCHUNIT_RIPGREP_ROOT").expect("path to the staged ripgrep source");
    let source = PathBuf::from(source);
    let project =
        locate_project_from(&ProjectLocator::from_path(&source)).expect("ripgrep Cargo metadata");
    assert!(project.member_roots().len() > 1, "expected a workspace");

    let extraction = extract_dependencies(&project, SourceOptions::default())
        .expect("extract dependencies from the staged workspace");
    for (spelling, kind, line) in [
        ("grep::matcher::Matcher", ImportKind::Use, 12),
        (
            "grep::searcher::BinaryDetection",
            ImportKind::PathReference,
            23,
        ),
        ("grep::pcre2::RegexMatcher", ImportKind::PathReference, 199),
    ] {
        assert!(
            extraction.references().iter().any(|reference| {
                reference.source() == SEARCH
                    && reference.referenced_path() == spelling
                    && reference.kind() == kind
                    && reference.line() == line
                    && reference.internal_target() == Some(FACADE)
            }),
            "missing {kind:?} for {spelling} at {SEARCH}:{line}"
        );
        println!("{SEARCH}:{line} {kind:?} {spelling} -> {FACADE}");
    }

    let search = project_files_in(&source)
        .in_path(SEARCH)
        .should_not()
        .depend_on_files()
        .in_path(FACADE);
    let violations = search.check().expect("search source is analyzable");
    let [violation] = violations.as_slice() else {
        panic!("expected one file edge despite multiple references: {violations:?}");
    };
    let dependency = &violation
        .as_file_dependency()
        .expect("file dependency violation")
        .dependency;
    assert_eq!(dependency.source_label, SEARCH);
    assert_eq!(dependency.target_label, FACADE);

    let logger = project_files_in(&source)
        .in_path(LOGGER)
        .should_not()
        .depend_on_files()
        .in_path(FACADE);
    assert_passes!(&logger);

    let path = source.join(LOGGER);
    let original = fs::read(&path).expect("read logger from the staged copy");
    let mut edited = original.clone();
    edited.extend(b"\nuse grep::matcher::Matcher as _;\n");
    fs::write(&path, edited).expect("add one forbidden reference");
    let options = CheckOptions::new().with_clear_cache(true);
    let result = logger.check_with(&options);
    fs::write(&path, original).expect("restore logger source");

    let violations = result.expect("the edited logger is analyzable");
    let [violation] = violations.as_slice() else {
        panic!("expected the source-only edit to produce one violation: {violations:?}");
    };
    let dependency = &violation
        .as_file_dependency()
        .expect("file dependency violation")
        .dependency;
    assert_eq!(dependency.source_label, LOGGER);
    assert_eq!(dependency.target_label, FACADE);
    assert_eq!(dependency.cumulated_edges.len(), 1);
    assert!(
        dependency.cumulated_edges[0]
            .import_kinds
            .contains(ImportKind::Use)
    );
    assert_passes!(&logger, options);
    println!("Logger boundary passed, rejected the inserted use, and passed after restoring it.");
}
