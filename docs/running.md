---
layout: default
title: Running a rule
nav_order: 9
description: Execute ArchUnitRust rules through the built-in test harness or structured results, with explicit options, caching, logging, and ignored imports.
---

# Running a rule

A fluent sentence is lazy. Only a terminal locates the Cargo project, reads sources, extracts the
graph, and evaluates the condition.

## As a Rust test

`assert_passes!` is the native integration for an ordinary `#[test]`. It borrows the completed rule,
evaluates it once, and preserves formatted violations or a classified execution error in the panic
message.

```rust,no_run
use archunit::{assert_passes, project_files};

#[test]
fn source_is_acyclic() {
    let rule = project_files().in_path("src/**").should().have_no_cycles();
    assert_passes!(rule);
}
```

Any Rust test framework that recognizes assertion panics needs no additional adapter or setup.

A failing rule's message states the rule, the reason given with `because`, the regular expression
compiled from each glob, and the `file:line:column` of every offending reference. By default,
colors appear only on a terminal. A non-empty `NO_COLOR` turns them off, `FORCE_COLOR` turns them
on (`0` or `false` turns them off), and `TERM=dumb` and `CI=true` turn them off.

## As structured data

Every terminal implements the object-safe `Checkable` contract:

```rust,no_run
use archunit::{ArchUnitError, Checkable, ViolationKind, project_files};

fn inspect() -> Result<(), ArchUnitError> {
    let rule = project_files()
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/database/**");
    let violations = rule.check()?;

    for violation in &violations {
        println!("{}", violation.kind());
        assert_eq!(violation.kind(), ViolationKind::FileDependency);
    }
    Ok(())
}
```

`Ok(Vec::new())` means the rule passed. `Ok` with violations is an architecture verdict.
`Err(ArchUnitError::User(_))` means invalid API input; `Err(ArchUnitError::Technical(_))` means the
library or environment could not complete the check.

The closed `Violation` enum retains typed data for empty selections, cycles, file patterns,
internal or external dependencies, custom file predicates, layers, slices, metric zones, custom
metrics, numeric thresholds, and metric predicates. `ViolationFactory` and `ResultFactory` turn
that data into consistent test output only at the reporting edge.

### Incomplete dependency analysis

File dependency and cycle checks, layer policies, and slice dependency and diagram checks
return a technical error when a failure to read or parse selected source, or to discover one of
its Rust modules, would otherwise leave the rule with a passing result. The error shows the source
path, diagnostic kind, and line when available. An observed violation remains a rule failure even
when the graph is incomplete. An empty selection still follows the empty-selection policy.

The rule checks the source side of its policy. For ambiguous module discovery, a selected candidate
file can also make the verdict incomplete. A qualified reference from selected source can make the
verdict incomplete when its path continues past a module in the same Cargo target that could not be
read or parsed. The error reports the original module diagnostic. A reference that ends at the
known module and an unrelated read or parse failure outside the selected source scope leave the
verdict unchanged.

Unknown and ambiguous qualified references remain visible in graph extraction and debug logs.
Reference resolution is syntax-based and unresolved names can occur in otherwise valid Rust.
So do `unreached-file` diagnostics, one for each file that no `mod` declaration reaches. In a crate
whose `macro_rules!` macros declare modules, such a file is read as the module its location names,
when it names one. No diagnostic about such a file makes a verdict incomplete.

To inspect blocking diagnostics in code, get the error's source through
`std::error::Error::source` and downcast it to `IncompleteDependencyAnalysis`. Use the graph
extraction API for a partial graph together with all of its diagnostics.

## Check options

`CheckOptions::new()` is strict, quiet, cache-friendly, and production-only. Its consuming modifiers
are:

| Modifier | Effect |
| --- | --- |
| `with_allow_empty_tests(bool)` | opt out of the strict empty-selection guard |
| `with_logging(LoggingOptions)` | enable this check's explicit logger |
| `with_fresh_graph(bool)` | read current Rust sources for this check while leaving the shared graph cache alone |
| `with_clear_cache(bool)` | clear the process-wide graph cache before running this check |
| `with_test_sources(bool)` | include Cargo test, example, and benchmark targets |
| `with_test_code_excluded(bool)` | leave out the code that production targets compile only for tests |

Pass the value to `check_with(&options)` or as the macro's second argument:

```rust,no_run
use archunit::{CheckOptions, assert_passes, project_files};

let options = CheckOptions::new().with_test_sources(true);
let rule = project_files().in_path("tests/**").should().have_no_cycles();
assert_passes!(rule, options);
```

A production target is read whole by default, with the unit tests inside it. A unit test may
import what the production code must not, so a rule about production code can fail because of it.
`with_test_code_excluded(true)` leaves out the code that production targets compile only for
tests: items under `#[cfg(test)]` or another `cfg` that holds only with `test`, such as
`#[cfg(all(test, unix))]`, including the file of `#[cfg(test)] mod tests;` and every file below it,
a file that starts with `#![cfg(test)]`, and functions marked `#[test]` or `#[tokio::test]`. Code
under `#[cfg(any(test, feature = "testing"))]` also compiles without `test`, so it stays. With the
option, the graph behind dependency rules, graph reports and distance metrics has no node for a
test-only file, while count and LCOM metrics still read whole files. The option is independent of
`with_test_sources`: test, example, and benchmark targets are always read whole. For the graph
API, `SourceOptions::with_test_code_excluded` controls the same choice.

```rust,no_run
use archunit::{CheckOptions, assert_passes, project_files};

let production_code = CheckOptions::new().with_test_code_excluded(true);
let rule = project_files()
    .in_path("src/service/**")
    .should_not()
    .depend_on_files()
    .in_path("src/infra/**");
assert_passes!(rule, production_code);
```

## Exclude sources for the whole workspace

Put a UTF-8 `.archignore` beside the workspace's `Cargo.toml` to share one set of exclusions
across file and dependency rules, metrics, and graph reports. Use one workspace-relative glob per
line. Blank lines and lines beginning with `#` are ignored. Both slash styles work, and a trailing
slash excludes the directory's contents. Use `**/` to match at any depth.

```text
# Code generated by the bindings task
crates/service/src/generated/
**/*_fixture.rs
```

The workspace file applies even when a check starts from a member directory. Member-local
`.archignore` files are outside this policy. Absolute paths, parent segments, and negation are
invalid. A file can be up to 1 MiB.

Cargo target selection and the built-in directory exclusions still apply. Workspace exclusions
remove files and references to known excluded files before selectors and per-reference ignore
directives are evaluated. An outlined module whose file is genuinely absent still produces a
missing-module diagnostic. A rule whose entire selection is excluded follows the empty-selection
policy.

Fluent checks read the workspace policy on each discovery. Changing the effective globs selects a
new graph cache entry. If you reuse a `CargoProject` directly, locate it again to read an edited
`.archignore`.

## Cache behavior

Graph-based checks reuse immutable extraction results by default when the discovered Cargo project
and effective source options match. Cargo tests and long-lived callers have the same default.
Regular fluent checks discover the project's metadata and workspace exclusions again. Changes to
that discovery select a different cache entry, while edits to Rust files alone can leave a cached
graph stale.

Use `with_fresh_graph(true)` when a check needs the current Rust files after an edit. It bypasses
the graph cache for that call and leaves existing snapshots available for parallel callers.
Use it on each check that needs current sources. The lower-level graph API still uses the
`CargoProject` you supply, so discover the project again after editing Cargo metadata or
`.archignore`.

```rust,no_run
use archunit::{CheckOptions, assert_passes, project_files};

let rule = project_files().in_path("src/**").should().have_no_cycles();
assert_passes!(rule, CheckOptions::new().with_fresh_graph(true));
```

`clear_graph_cache()` and `with_clear_cache(true)` reset the graph cache for the entire process.
When both options are enabled, the check clears the shared entries and then runs without caching
its own result. Debug logging reports `hit`, `miss`, or `bypass` for graph extraction.

## Per-check logging

Logging has no environment-variable or process-global switch. Put one `LoggingOptions` value into
the options for the check that needs it:

```rust,no_run
use archunit::{
    ArchUnitError, CheckOptions, Checkable, LogFileMode, LogLevel, LoggingOptions, project_files,
};

fn logged_check() -> Result<(), ArchUnitError> {
    let logging = LoggingOptions::new()
        .with_level(LogLevel::Debug)
        .with_console_output(false)
        .with_file_output("target/architecture-logs")
        .with_file_mode(LogFileMode::Overwrite);
    let options = CheckOptions::new().with_logging(logging);
    let rule = project_files()
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/database/**");

    assert!(rule.check_with(&options)?.is_empty());
    Ok(())
}
```

The levels are `Debug`, `Info`, `Warn`, and `Error`. The event vocabulary distinguishes check start
and end, progress, violations, metrics, and ordinary caller records. File output creates parent
directories and a collision-resistant timestamped `.log`; `file_path()` exposes the artifact path
before the check so CI can archive it.

## Keep one import out of the graph

Put `archunit: ignore` on the same line as an import or immediately above it:

```text
use legacy_client::Client; // archunit: ignore

// Only this member of the grouped import is ignored.
use crate::adapters::{legacy, current}; // archunit: ignore crate::adapters::legacy
```

An optional scope matches the written Rust path exactly or by `::` prefix. Ignored imports still
establish aliases for resolving later qualified paths. An ignored `use local_crate::api as facade`
retains its binding when `local_crate` is declared with `extern crate self as local_crate`. A later
`facade::Model` expression or type path can still produce dependency evidence.

## When a rule selects nothing

The default `EmptyTestViolation` protects against misspelled and stale scopes. It checks selected
subjects, not derived edges, so an existing isolated file is not empty. Make a genuinely optional
scope explicit:

```rust,no_run
use archunit::{CheckOptions, assert_passes, project_files};

let rule = project_files()
    .in_path("generated/**")
    .should()
    .have_no_cycles();
let options = CheckOptions::new().with_allow_empty_tests(true);

assert_passes!(rule, options);
```

Continue with [how it works](internals.md) for the extraction pipeline and the boundaries the crate
enforces on itself.
