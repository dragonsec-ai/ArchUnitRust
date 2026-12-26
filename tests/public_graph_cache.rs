use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use archunit::{
    CheckOptions, Checkable, EmptyTarget, ExtractionDiagnosticKind, ProjectLocator, SourceOptions,
    clear_graph_cache, extract_graph, extract_graph_with_options, locate_project_from,
    project_files_in,
};

static NEXT_TEMP_PROJECT: AtomicU64 = AtomicU64::new(0);
// The compatibility test intentionally clears the process-wide cache.
static CACHE_TESTS: Mutex<()> = Mutex::new(());

struct TempProject {
    root: PathBuf,
}

impl TempProject {
    fn new(name: &str, source: &str) -> Self {
        let unique = NEXT_TEMP_PROJECT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "archunit-rust-cache-{name}-{}-{unique}",
            process::id()
        ));
        fs::create_dir_all(root.join("src")).expect("temporary source directory should be created");
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"cache-fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        )
        .expect("temporary manifest should be written");
        fs::write(root.join("src/lib.rs"), source)
            .expect("temporary Rust source should be written");
        Self { root }
    }

    fn root(&self) -> &Path {
        &self.root
    }

    fn write_source(&self, source: &str) {
        fs::write(self.root.join("src/lib.rs"), source)
            .expect("temporary Rust source should be replaced");
    }
}

impl Drop for TempProject {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn has_external(extraction: &archunit::GraphExtraction, target: &str) -> bool {
    extraction
        .graph()
        .iter()
        .any(|edge| edge.external && edge.target == target)
}

fn has_unknown(extraction: &archunit::GraphExtraction, subject: &str) -> bool {
    extraction.diagnostics().iter().any(|diagnostic| {
        diagnostic.kind() == ExtractionDiagnosticKind::UnknownReference
            && diagnostic.subject() == Some(subject)
    })
}

#[test]
fn cache_keys_results_and_both_clear_paths_are_observable_without_test_order() {
    let _guard = CACHE_TESTS.lock().expect("lock the cache tests");
    clear_graph_cache().expect("cache should start empty");
    let first_project =
        TempProject::new("first", "pub fn value() -> ghost_dep::Thing { loop {} }\n");
    let project = locate_project_from(&ProjectLocator::from_path(first_project.root()))
        .expect("temporary project should be discoverable");

    let initial =
        extract_graph(&project, SourceOptions::default()).expect("initial graph should extract");
    assert!(has_unknown(&initial, "ghost_dep::Thing"));

    first_project.write_source("pub fn value() -> std::fmt::Result { Ok(()) }\n");
    let cached =
        extract_graph(&project, SourceOptions::default()).expect("cached graph should be reusable");
    assert_eq!(cached, initial);
    assert!(has_unknown(&cached, "ghost_dep::Thing"));
    assert!(!has_external(&cached, "std"));

    let refreshed =
        extract_graph_with_options(&project, &CheckOptions::new().with_clear_cache(true))
            .expect("per-check clearing should force re-extraction");
    assert!(has_external(&refreshed, "std"));
    assert!(!has_unknown(&refreshed, "ghost_dep::Thing"));

    first_project.write_source("pub fn value() -> core::fmt::Result { Ok(()) }\n");
    assert_eq!(
        extract_graph(&project, SourceOptions::default())
            .expect("refreshed graph should now be cached"),
        refreshed
    );

    clear_graph_cache().expect("public clearing should invalidate every entry");
    let globally_refreshed = extract_graph(&project, SourceOptions::default())
        .expect("global clearing should force re-extraction");
    assert!(has_external(&globally_refreshed, "core"));
    assert!(!has_external(&globally_refreshed, "std"));

    let second_project = TempProject::new(
        "second",
        "pub fn value() -> alloc::fmt::Error { alloc::fmt::Error }\n",
    );
    let other = locate_project_from(&ProjectLocator::from_path(second_project.root()))
        .expect("second temporary project should be discoverable");
    let other_extraction = extract_graph(&other, SourceOptions::default())
        .expect("workspace identity should select a distinct cache entry");
    assert!(has_external(&other_extraction, "alloc"));
    assert!(!has_external(&other_extraction, "core"));

    clear_graph_cache().expect("cache cleanup should succeed independently of test order");
}

#[test]
fn fresh_graph_uses_current_source_without_changing_shared_results() {
    let _guard = CACHE_TESTS.lock().expect("lock the cache tests");
    let fixture = TempProject::new(
        "fresh",
        "pub fn value() -> std::fmt::Result { Ok(()) }\nuse unknown_dep::Item;\n",
    );
    let project = locate_project_from(&ProjectLocator::from_path(fixture.root())).expect("project");
    let options = CheckOptions::new();
    let fresh = options.clone().with_fresh_graph(true);
    let cold = extract_graph_with_options(&project, &options).expect("cold graph");
    assert!(has_unknown(&cold, "unknown_dep::Item"));
    assert_eq!(
        cold,
        extract_graph_with_options(&project, &options).expect("warm graph")
    );
    assert_eq!(
        cold,
        extract_graph_with_options(&project, &fresh).expect("fresh graph")
    );

    let rule = project_files_in(fixture.root())
        .in_path("src/lib.rs")
        .should_not()
        .depend_on_external_modules()
        .matching("std");
    clear_graph_cache().expect("start the first rule evaluation cold");
    let initial = rule.check().expect("cold graph verdict");
    assert_eq!(initial.len(), 1);
    for check in [&options, &fresh] {
        let result = rule.check_with(check).expect("equivalent verdict");
        assert_eq!(result.len(), 1);
        assert_eq!(
            initial[0].as_external_module_dependency(),
            result[0].as_external_module_dependency()
        );
    }

    fixture.write_source("pub fn value() -> core::fmt::Result { Ok(()) }\n");
    thread::scope(|scope| {
        let reused = scope.spawn(|| rule.check().expect("cached rule"));
        let refreshed = scope.spawn(|| rule.check_with(&fresh).expect("fresh rule"));
        assert_eq!(reused.join().expect("cache caller").len(), 1);
        assert!(refreshed.join().expect("fresh caller").is_empty());
    });

    let updated = extract_graph_with_options(&project, &fresh).expect("updated source graph");
    assert!(has_external(&updated, "core"));
    assert!(!has_external(&updated, "std"));
    assert!(!has_unknown(&updated, "unknown_dep::Item"));
    assert_eq!(
        cold,
        extract_graph_with_options(&project, &options).expect("original shared entry")
    );

    fs::create_dir(fixture.root().join("tests")).expect("test source directory");
    fs::write(
        fixture.root().join("tests/extra.rs"),
        "pub fn extra() -> alloc::fmt::Error { alloc::fmt::Error }\n",
    )
    .expect("development target");
    let project = locate_project_from(&ProjectLocator::from_path(fixture.root())).expect("project");
    let production = extract_graph_with_options(&project, &fresh).expect("production graph");
    let development = extract_graph_with_options(&project, &fresh.with_test_sources(true))
        .expect("development graph");
    assert!(!has_external(&production, "alloc"));
    assert!(has_external(&development, "alloc"));
    let production =
        extract_graph_with_options(&project, &options).expect("reuse production scope");
    let development = extract_graph_with_options(&project, &options.with_test_sources(true))
        .expect("reuse development scope");
    assert!(!has_external(&production, "alloc"));
    assert!(has_external(&development, "alloc"));
}

#[test]
fn manifest_edits_are_visible_after_project_discovery() {
    let _guard = CACHE_TESTS.lock().expect("lock the cache tests");
    let fixture = TempProject::new("manifest", "use ghost_dep::Item;\n");
    let locator = ProjectLocator::from_path(fixture.root());
    let original = locate_project_from(&locator).expect("original metadata");
    let fresh = CheckOptions::new().with_fresh_graph(true);
    let before = extract_graph(&original, SourceOptions::default()).expect("original graph");
    assert!(has_unknown(&before, "ghost_dep::Item"));
    let rule = project_files_in(fixture.root())
        .should_not()
        .depend_on_external_modules()
        .matching("ghost_dep");
    // No manifest declares `ghost_dep` yet, so the rule cannot see a dependency on it.
    let undeclared = rule.check().expect("original rule");
    assert!(matches!(
        undeclared.as_slice(),
        [violation] if violation
            .as_empty_test()
            .is_some_and(|data| matches!(data.target, Some(EmptyTarget::ExternalCrate { .. })))
    ));

    let manifest = fixture.root().join("Cargo.toml");
    let contents = fs::read_to_string(&manifest).expect("manifest");
    fs::write(
        manifest,
        format!("{contents}\n[dependencies]\nghost-dep = \"1\"\n"),
    )
    .expect("add a metadata-only dependency");
    assert_eq!(
        before,
        extract_graph_with_options(&original, &fresh)
            .expect("original metadata remains a snapshot")
    );
    let rediscovered = locate_project_from(&locator).expect("updated metadata");
    let after =
        extract_graph(&rediscovered, SourceOptions::default()).expect("updated metadata graph");
    assert!(!has_unknown(&after, "ghost_dep::Item"));
    assert!(has_external(&after, "ghost_dep"));
    let result = rule.check().expect("fluent checks rediscover metadata");
    assert_eq!(result.len(), 1);
    assert!(result[0].as_external_module_dependency().is_some());
}

#[test]
#[ignore = "requires the staged, pinned ripgrep workspace"]
fn measure_graph_and_rule_reuse_on_ripgrep() {
    const SAMPLES: usize = 7;
    let root = PathBuf::from(env::var_os("ARCHUNIT_RIPGREP_ROOT").expect("staged ripgrep root"));
    let project = locate_project_from(&ProjectLocator::from_path(&root)).expect("ripgrep metadata");
    let warm = CheckOptions::new();
    let fresh = warm.clone().with_fresh_graph(true);
    let graph = extract_graph_with_options(&project, &warm).expect("prime graph");
    let rule = project_files_in(&root)
        .in_path("crates/core/search.rs")
        .should_not()
        .depend_on_files()
        .in_path("crates/grep/src/lib.rs");
    let expected = rule.check().expect("prime rule");
    assert_eq!(expected.len(), 1);
    assert!(expected[0].as_file_dependency().is_some());

    for (name, options, start_empty) in [
        ("warm", &warm, false),
        ("cold", &warm, true),
        ("fresh", &fresh, false),
    ] {
        let mut graph_times = [Duration::ZERO; SAMPLES];
        let mut rule_times = [Duration::ZERO; SAMPLES];
        for (graph_time, rule_time) in graph_times.iter_mut().zip(rule_times.iter_mut()) {
            if start_empty {
                clear_graph_cache().expect("start the cold graph measurement with no cache");
            }
            let started = Instant::now();
            let current = extract_graph_with_options(&project, options).expect("measure graph");
            *graph_time = started.elapsed();
            assert_eq!(current, graph);

            if start_empty {
                clear_graph_cache().expect("start the cold rule measurement with no cache");
            }
            let started = Instant::now();
            let result = rule.check_with(options).expect("measure native rule");
            *rule_time = started.elapsed();
            assert_eq!(result.len(), 1);
            assert_eq!(
                result[0].as_file_dependency(),
                expected[0].as_file_dependency()
            );
        }
        graph_times.sort_unstable();
        rule_times.sort_unstable();
        println!(
            "{name}: graph {:.3} ms, rule {:.3} ms (median of {SAMPLES})",
            graph_times[SAMPLES / 2].as_secs_f64() * 1_000.0,
            rule_times[SAMPLES / 2].as_secs_f64() * 1_000.0
        );
    }
}
