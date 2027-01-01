---
layout: default
title: ArchUnitRust
nav_order: 1
description: Install ArchUnitRust, write a first boundary rule, and choose the next guide chapter.
---

# ArchUnitRust

Write the sentence your team already says — *the API must not reach the database* — as an ordinary
Rust test, and let `cargo test` show the dependency evidence when the code disagrees.

```rust,no_run
use archunit::{assert_passes, project_files};

#[test]
fn api_does_not_reach_database() {
    let rule = project_files()
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/database.rs")
        .in_path("src/database/**");

    assert_passes!(rule);
}
```

The two target selectors are alternatives: `src/database/**` matches the files in that directory,
and `src/database.rs` is the module file next to it, where paths to `crate::database` lead when
there is no `src/database/mod.rs`.

There is no configuration file, registry, or test adapter. A rule is an immutable value. Building
one reads nothing; `assert_passes!` or `Checkable::check` locates the Cargo project, extracts the
graph, and evaluates the rule.

## Install

ArchUnitRust 1.0.0 installs from crates.io as a development dependency and requires Rust 1.85 or
newer:

```console
cargo add --dev archunit@1.0.0
```

The equivalent manifest entry is `archunit = "1.0.0"` under `[dev-dependencies]`. Cargo records the
resolved registry version in `Cargo.lock`.

## Your first rule

Put architecture tests in `tests/architecture.rs`, change the paths in the opening example to
match the project, then run:

```console
cargo test --test architecture
```

Three details matter before the second rule:

- **Selectors match normalized, project-relative identifiers.** Plain strings are complete,
  case-sensitive globs. Read [patterns and identifiers](patterns.md) before translating filesystem
  assumptions into rules.
- **An empty scope fails.** A misspelled or stale selector returns an `EmptyTestViolation` rather
  than a false green result. Intentional empty scopes require `CheckOptions`.
- **Violations are data; execution failures are errors.** `Checkable::check` returns
  `Result<Vec<Violation>, ArchUnitError>`. The assertion macro turns either a non-empty violation
  list or an error into one useful test failure.

## Cargo workspace quickstart

Put the architecture test in one member crate and use workspace-relative paths for its layers.
In this example, `service` can link against `storage`, and the architecture test keeps its API
module independent of storage.

Use this root `Cargo.toml` with library crates in `crates/service` and `crates/storage`.

```toml
[workspace]
members = ["crates/service", "crates/storage"]
resolver = "3"
```

In the service manifest, declare the local Cargo dependency. Expose the service API with
`pub mod api;` in `crates/service/src/lib.rs`.

```toml
[dependencies]
storage = { path = "../storage" }
```

Install the exact release from the workspace root.

```console
cargo add --package service --dev "archunit@=1.0.0"
```

The equivalent entry in `crates/service/Cargo.toml` is:

```toml
[dev-dependencies]
archunit = "=1.0.0"
```

Save this rule as `crates/service/tests/architecture.rs`. Discovery starts at the member
manifest directory and finds the enclosing workspace.

```rust,no_run
use archunit::{assert_passes, project_layers_in};

#[test]
fn api_stays_out_of_storage() {
    let rule = project_layers_in(env!("CARGO_MANIFEST_DIR"))
        .layer("api")
        .defined_by("crates/service/src/api.rs")
        .layer("storage")
        .defined_by("crates/storage/src/**")
        .where_layer("api")
        .may_not_depend_on_layers(&["storage"]);

    assert_passes!(rule);
}
```

To try the boundary, let `health()` in `crates/service/src/api.rs` return `"ok"` and give
`crates/storage/src/lib.rs` a public `schema_version() -> u32` function. Run this command from the
workspace root. Commit `Cargo.lock` so CI uses the same resolution.

```console
cargo test --workspace --locked
```

Add `let _version = storage::schema_version();` inside `health()` and run the same command.
The rule reports the forbidden `api` → `storage` layer dependency and includes the concrete
`crates/service/src/api.rs` → `crates/storage/src/lib.rs` path reference. Remove the call and the
rule passes again. A copy of the complete example lives in
[`tests/fixtures/workspace_quickstart`](https://github.com/dragonsec-ai/ArchUnitRust/tree/main/tests/fixtures/workspace_quickstart).

## Where to go next

- [The grammar](grammar.md) explains entry points, scopes, moods, conditions, and terminals.
- [Patterns and identifiers](patterns.md) defines glob behavior and selector targets.
- [The files family](files.md) covers dependencies, cycles, naming, placement, and callbacks.
- [The layers family](layers.md) turns named folders into one dependency policy.
- [The slices family](slices.md) captures components and checks or draws their relationships.
- [The metrics family](metrics.md) measures Rust code and turns values into thresholds or zones.
- [Dependency-graph reports](graph.md) renders the analyzed graph in six formats.
- [Running a rule](running.md) covers options, logging, ignored imports, results, and failures.
- [How it works](internals.md) describes the source-to-report pipeline and repository boundaries.
- [Compatibility](compatibility.md) defines the 1.x API, defaults, and report formats.
- [Upgrade to 1.0](migration.md) covers changes you may see when moving from 0.0.4.

The generated [Rust API reference]({{ site.api_reference_path | relative_url }}) sits beside this
guide. The source code and its public doc comments remain the authority when a guide explanation
and a symbol signature differ.
