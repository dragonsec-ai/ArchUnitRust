---
layout: default
title: How it works
nav_order: 10
description: The ArchUnitRust source-to-report pipeline, Rust syntax model, repository layout, self-enforced boundaries, and documentation checks.
---

# How it works

ArchUnitRust turns a Cargo workspace into a directed dependency graph, reshapes that graph into the
vocabulary of a rule or report, and keeps the verdict separate from its presentation.

## The pipeline

```text
SOURCE -> EXTRACT -> PROJECT -> ASSERT -> REPORT
```

| Stage | Responsibility | Rust-specific? |
| --- | --- | --- |
| Source | Locate a package or workspace and enumerate selected Cargo targets | Cargo-specific |
| Extract | Parse modules and references into normalized `Edge` values | Yes |
| Project | Relabel or select edges as files, layers, slices, metrics, or report nodes | Mostly no |
| Assert | Compare immutable projected data with one condition and emit violations | No |
| Report | Format test output or render an artifact | Only at integration edges |

Almost all language-specific work belongs in extraction. Projection and assertion operate on the
same graph shapes used across the ArchUnitEverything family.

## Rust source extraction

Project discovery uses `cargo_metadata`; syntax extraction uses `syn` with `proc_macro2` source
locations. The extractor understands Rust module layout, inline and outlined modules, literal
`#[path = "..."]`, `use`, `pub use`, `extern crate`, `mod`, qualified expression/type/pattern paths,
impls, and qualified attribute or derive paths.

Modules declared inside a macro call are part of the module tree. When the input of a
module-level macro call declares a module, as tokio's `cfg_rt! { pub mod runtime; }` does, the
input is read as items of the calling module: the whole input when it parses as the contents of a
file, inner attributes included, or else every brace-delimited group, which covers each branch of
`cfg_if!`. The items of a branch keep the branch's `cfg`, as `mod tests;` keeps `#[cfg(test)]` in
`cfg_if! { if #[cfg(test)] { mod tests; } }`. Since `cfg` is not evaluated, every file that `cfg`
can pick for a module is read: a second declaration under another `#[cfg]` or in a macro call, and
each file named by `#[cfg_attr(..., path = "...")]`. Such an alternative file is read in its
module, while paths to the module lead to the first file. A file named by `#[path]` declares its
modules as its siblings, as rustc reads it. A declaration in a macro call whose file is missing is
skipped, since the macro can drop it.

A file that no `mod` declaration reaches belongs to the crate whose root directory is closest,
preferring a library. When that crate defines a `macro_rules!` macro whose transcriber declares a
module, as serde's `crate_root!` declares `pub mod de;`, the file is read as the module its location
names, since syntax cannot follow the declaration. In any other crate nothing can declare the file,
so rustc never compiles it, and it is not read. Each such file gets an `unreached-file` diagnostic
that says how it was read, or why it was not: no crate root owns its directory, no macro of its
crate declares a module, its name is no module name, the module is already read from another file,
a module around it does not parse, or the file itself does not parse. Diagnostics about these
files never keep a rule from being checked.

A path that leads to an import of its module follows the import. After
`pub use crate::infra::db::Database;` in the crate root, `crate::Database` depends on `lib.rs`, the
module that the path names, and on `infra/db.rs`, the file that defines `Database`, so a facade
cannot hide a dependency and a rule about the facade still sees the path. Files that pass the name
on in between are not counted. Only imports of names in the same crate are followed. A re-export
of another crate's name, such as `pub use reqwest::Client;` or
`pub extern crate grep_matcher as matcher;`, keeps only the dependency on the re-exporting file,
the crate's facade. So do a glob import, which binds no name, and an import with one target for
each `cfg`. The imported name stays part of the path, so `Client::new` after `use crate::api::Client;`
cannot lead to a module `api::new`.

A path whose first segment names another crate of the workspace, such as `kernel::telemetry::emit`
with `kernel` as a path dependency, leads to the module it names in that crate,
`kernel/src/telemetry.rs`, and follows that crate's own re-exports from there in the same way.

It also reads macro and attribute input, but only where it can read it reliably. A false dependency
fails a correct project, so a construct that cannot be read reliably is skipped:

- Macro arguments are parsed as Rust: comma-separated expressions, statements, or items, or else
  one argument at a time as an expression, a type, or brace-delimited items, as in `cfg_if!`. An
  import there keeps its whole use tree, and one in a module-level macro binds its name like any
  `use`. Input that does not parse is skipped, and so is the input of macros that take text rather
  than code: `stringify!`, `concat!`, `concat_idents!`, `env!`, `option_env!`, `include_str!`,
  `include_bytes!`, `compile_error!`, and the `quote!` family.
- In `macro_rules!`, only the transcribers are read, never the matchers. A transcriber keeps the
  paths that name the defining crate (`$crate::...`, and `crate::...` in a macro that is not
  exported) and paths into other crates. It drops `self::` and `super::` paths, which resolve
  where the macro is called, paths that continue with a metavariable, and relative paths that
  name no dependency.
- A call such as `crate::name!` or `$crate::name!` names a `#[macro_export]` macro, which can be
  defined in any file, so it is no dependency on the crate root.
- Attribute arguments are read as attribute syntax, as in `#[derive(...)]`, `#[cfg_attr(...)]`, or
  a `name = value` pair whose value is code. The arguments of `cfg`, `doc`, and lint attributes are
  skipped.
- A relative path in macro or attribute input resolves only from the module it is written in. It
  never falls back to the crate root, as the paths of the surrounding code can.
- Macro input, `macro_rules!` bodies, and attribute arguments that nest brackets more than 24
  levels deep are skipped, because reading them recursively could exhaust the stack.

Every reference keeps the line and column where it is written and its text as written: an import
with its visibility, glob, and rename, such as `pub(crate) use tokio::sync::*`, and a transcriber
path with its `$crate::` prefix. A grouped import is listed once per name it imports.

Every internal source file receives a self-edge so isolated files remain visible. Parallel edges
with the same source and target are merged while unioning their `ImportKind` values and source
locations. Internal identifiers are stable workspace-relative paths with normalized separators.

The analysis is deliberately syntax-based. It does not expand declarative or procedural macros,
follow paths written inside string literals or `include!`d files, inspect build-script-generated
source, evaluate the active target's
`cfg` expressions, promise rust-analyzer semantic parity, or expose item-level architecture nodes.
`cfg` branches are analyzed as a conservative union; non-fatal ambiguities remain available as
`ExtractionDiagnostic` values.

Dependency assertions use those same diagnostics to distinguish a verified pass from a known
failure to analyze selected source. Graph extraction and reporting can still inspect a partial
graph. See [running a rule](running.md#incomplete-dependency-analysis) for the scope of the check.

## Repository layout

```text
src/common/      shared extraction, projection, matching, errors, options, logging
src/files/       file rules and FileInfo extraction
src/layers/      named-layer policies
src/slices/      slice projections, pair rules, PlantUML checking and rendering
src/metrics/     Rust source metrics, conditions, and HTML reports
src/graph/       report queries, snapshots, and six renderers
src/testing/     assertion evaluation and stable violation formatting
src/checkable.rs cross-domain terminal contract
src/violation.rs closed cross-domain violation sum
src/lib.rs       outward-only public re-export surface
```

Each domain owns its `fluentapi` and `assertion` folders, adding `projection`, `extraction`,
`calculation`, or `reporting` only when needed. Pure assertion, projection, and calculation code is
tested with hand-built in-memory values before integration fixtures exercise the Cargo boundary.

## Self-enforced architecture

`tests/architecture.rs` dogfoods the public API and keeps five directions executable:

1. `common` depends only on itself, the standard library, and the explicit analysis toolchain.
2. `files`, `graph`, `layers`, `metrics`, and `slices` do not depend on one another.
3. `checkable` and `violation` are the intentional closed aggregation seam above domain data.
4. `testing` consumes those shared and domain contracts; product domains do not consume testing.
5. `lib.rs` depends outward as the public facade, while implementation files never import through it.

Each architectural unit also rejects executable dependency cycles. The rule excludes structural
`Mod` and `PubUse` evidence while retaining any parallel `Use`, `PathReference`, or other executable
evidence on the same edge.

## Adding a rule

A new check normally follows one path:

1. write the fluent sentence and choose its owning domain;
2. define a data-only domain violation;
3. implement the pure gather/assertion function over projected data;
4. add consuming fluent stages and a terminal implementing `Checkable`;
5. apply the strict empty-subject guard;
6. add centralized formatting in `testing`;
7. test the pure behavior, public builder, fixture project, error path, and failure message;
8. update the family page and API doc comments in the same change.

The closed `Violation` enum is an intentional Rust adaptation: callers get typed accessors and one
stable catalogue, while each domain continues to own its violation data.

## Why the documents are tested

The README is included as crate-level documentation. Every guide page is attached to a private
`cfg(doctest)` host in `src/site_docs.rs`, so every Rust fence compiles against the current public
crate without becoming shipped API. A separate site-integrity test checks front matter, navigation
order, local links and fragments, the expected chapter set, layout wiring, and deployment inputs.

The Pages workflow builds these Markdown chapters with GitHub's Jekyll action and builds the
generated rustdoc from the same commit. The release workflow supplies the source revision of the
verified crate so the published guide and API reference use the released version.

Read the generated [Rust API reference]({{ site.api_reference_path | relative_url }}) for signatures
and type-level contracts, or return to [the landing page](index.md).
