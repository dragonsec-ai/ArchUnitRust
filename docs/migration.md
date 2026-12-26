---
layout: default
title: Upgrade to 1.0
nav_order: 12
description: Update ArchUnitRust from 0.0.4 and verify the rules your project relies on.
---

# Upgrade to 1.0

Rust 1.85 or newer is supported. Update the development dependency in each package that declares
an architecture test, then commit the regenerated `Cargo.lock`. Use the version and project
layout in the [workspace quickstart](index.md#cargo-workspace-quickstart) to try the upgrade
in a small project first.

```toml
[dev-dependencies]
archunit = "1"
```

Use `archunit = "=1.0.0"` when you need to verify that exact release. Update the lockfile and
run the existing native tests from the workspace root.

```console
cargo update -p archunit
cargo test --workspace --locked
```

The short constructors such as `files_in` and `layers_in` remain available. New examples use
`project_files_in` and `project_layers_in`. The [1.x contract](compatibility.md) covers both forms,
as well as the existing typed violations and formatter hooks.

## Recheck workspace scope

Selectors still use [workspace-relative paths](patterns.md). Put source exclusions that should
apply to rules, metrics, and reports in the `.archignore` beside the workspace's `Cargo.toml`.
Keep exclusions that belong to an individual selector in its `pattern(...).except(...)` values.
For example, the following workspace exclusion omits a generated directory from every analysis.

```text
crates/service/src/generated/
```

Cargo production targets remain the default, now without the code they compile only for tests,
such as `#[cfg(test)] mod tests`. Use `CheckOptions::with_test_sources(true)` to include
development targets and that test code. If an exclusion empties a selection, the rule reports
`EmptyTestViolation` by default. See [workspace exclusions](running.md#exclude-sources-for-the-whole-workspace)
for the supported ignore-file syntax.

## Handle incomplete analysis

A 0.0.4 dependency check could return a clean result with a partial graph. In 1.0, an otherwise
clean verdict returns a technical error when a blocking diagnostic affects the source being
checked. This includes a qualified path that needs to resolve past an unreadable or malformed
module in the same Cargo target. Observed violations still produce rule failures.

Native tests using `assert_passes!` surface both outcomes. If a custom runner calls `check()`
directly, keep the error and its source when reporting the verdict. The source of an incomplete
dependency error provides the original diagnostics.

```rust,no_run
use std::{error::Error, path::Path};

use archunit::{CheckResult, Checkable, IncompleteDependencyAnalysis, project_files_in};

fn check_api(root: &Path) -> CheckResult {
    let rule = project_files_in(root)
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/storage/**");

    rule.check().inspect_err(|error| {
        if let Some(incomplete) = error
            .source()
            .and_then(|source| source.downcast_ref::<IncompleteDependencyAnalysis>())
        {
            for diagnostic in incomplete.diagnostics() {
                eprintln!("{} [{}]", diagnostic.source(), diagnostic.kind().as_str());
            }
        }
    })
}
```

Use [the graph extraction API](running.md#incomplete-dependency-analysis) to retrieve a partial
graph for inspection.

## Refresh a graph after editing source

Use `with_clear_cache(true)` when the entire process should discard its shared snapshots. A
runner that edits Rust source between checks can now use `with_fresh_graph(true)` for that check.
Other callers keep their cached graphs.

```rust,no_run
use archunit::{CheckOptions, assert_passes, project_files};

let rule = project_files().in_path("src/**").should().have_no_cycles();
assert_passes!(rule, CheckOptions::new().with_fresh_graph(true));
```

Discover the project again after editing Cargo metadata or `.archignore` if you hold a
`CargoProject` directly. See [cache behavior](running.md#cache-behavior) for the shared defaults.

## Review newly reported violations

An ignored import can still establish a binding. A later qualified call through that binding can
now reveal a dependency, including a chain through `extern crate self as ...`. Inspect the file
edge and its evidence alongside the [import-ignore directive](running.md#keep-one-import-out-of-the-graph).

Paths inside macros and attributes now count as dependencies: macro arguments that parse as Rust,
such as a `crate::database::query()` call in `println!`, the transcribers of `macro_rules!`, and
attribute arguments such as a derive inside `cfg_attr`. A rule can fail on such a path where 0.0.4
passed. The failure lists the path with its line and column. Handle it like any other violation:
change the code, or change the rule if the dependency is intended. Input that cannot be read
reliably is skipped, as [Rust source extraction](internals.md#rust-source-extraction) describes.

Layer definitions assign each file to the first matching layer. If an earlier, broader definition
claims every file of a policy's source layer, 1.0 reports that the source layer is empty. Put the
more specific definition first or narrow the broader one. See
[layer assignment](layers.md#assignment-semantics).

A failing cycle rule lists the shortest cycle through each file on a cycle instead of every
elementary cycle, so it reports fewer cycles. Fixing the listed cycles can reveal others on the
next run. `project_cycles` still enumerates every elementary cycle of a projected graph.

Cycle rules ignore `mod` declarations and `pub use` re-exports by default, so a parent module and
a child that uses it no longer form a cycle. A rule that relied on those edges needs
`.including_dependency_kinds([ImportKind::Mod, ImportKind::PubUse])`. A rule that already excludes
both kinds keeps its behavior.

## Update code that reads failure output

Every failure message changes. It states the rule, the reason given with `because`, and the
regular expression compiled from each glob, lists the violations, and ends with a note that the
usual fix is to change the code. Each violation lists its offending references:

```text
  1. File 'src/api/mod.rs' depends on forbidden file 'src/database/mod.rs'.
     src/api/mod.rs:2:5 -> src/database/mod.rs   crate::database::query
```

`TestViolation::message` now holds the first line, the statement of what is wrong, instead of a
title such as `File dependency violation`. `TestViolation::details` holds the lines below it, such
as one line per offending reference, and is empty when there are none. A metric-zone violation
names the file (`File 'src/a.rs' is in the zone of pain ...`) instead of a component.

Extracted edges list their references in `Edge::locations`. Equality and hashing ignore the
locations, so an extracted edge still equals the `Edge::new` value with the same endpoints,
classification, and import kinds. Compare `locations` directly when positions matter.

`ColorChoice::Auto`, which `assert_passes!` uses, now honors `FORCE_COLOR`. A set `FORCE_COLOR`
turns color on, even outside a terminal or in CI, unless it is `0` or `false`. An empty `NO_COLOR`
no longer turns color off. Set a non-empty `NO_COLOR` where a tool reads the output as plain text.
