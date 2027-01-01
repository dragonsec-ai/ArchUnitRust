---
layout: default
title: The files family
nav_order: 4
description: File rules for dependency boundaries, external crates, cycles, naming, placement, and custom Rust predicates.
---

# The files family

File rules are the direct view of the extracted Cargo source graph: select source files, choose a
mood, and state the condition each selected file must satisfy.

## Scope

Start with `project_files()` or its `project_files_in(path)` form. Subject selectors can be chained
in any order and use AND semantics:

- `with_name(pattern)` matches the final filename;
- `in_folder(pattern)` matches the containing path;
- `in_path(pattern)` matches the complete project-relative path;
- `in_file(path)` selects one exact normalized source file.

The aliases are `files()` and `files_in(path)`. See [patterns and identifiers](patterns.md) for glob
and exclusion behavior.

## The conditions

| Condition | Positive mood | Negative mood |
| --- | --- | --- |
| cycles | `should().have_no_cycles()` | — |
| filename | `should().have_name(pattern)` | `should_not().have_name(pattern)` |
| folder | `should().be_in_folder(pattern)` | `should_not().be_in_folder(pattern)` |
| path | `should().be_in_path(pattern)` | `should_not().be_in_path(pattern)` |
| internal dependency | `should().depend_on_files()` | `should_not().depend_on_files()` |
| external Cargo crate | `should().depend_on_external_modules()` | `should_not().depend_on_external_modules()` |
| callback | `should().adhere_to(...)` | `should_not().adhere_to(...)` |

Each completed condition implements `Checkable` and returns typed `Violation` values.

## A boundary between two folders

A negative dependency rule is a denylist. Every matching internal edge becomes a
`FileDependencyViolation` carrying the source, target, and raw Rust import evidence.

```rust
use archunit::{Checkable, project_files};

let rule = project_files()
    .in_path("src/api/**")
    .should_not()
    .depend_on_files()
    .in_path("src/database/**");

let _: &dyn Checkable = &rule;
```

A positive dependency rule is an allowlist: every outgoing internal dependency from each selected
source must match the target selectors. Repeated selectors of one kind, such as two `in_path`
calls, are alternatives, while selectors of different kinds narrow one another, so
`in_folder("src/shared").with_name("types.rs")` allows only `src/shared/types.rs`. Dependencies
within the selected source set are not implicitly exempt; list every permitted area deliberately.

## External crates

External rules judge each reference into another crate by the path it names there, starting with
the crate's name as Rust code sees it. A pattern matches the path it names and every path below
it: `std` covers everything in `std`, and `std::fs` covers `std::fs::read_to_string`, also where
the code writes `fs::read_to_string` after `use std::fs;`. Repeated `matching` calls are OR
alternatives:

```rust
use archunit::{Checkable, project_files};

let rule = project_files()
    .in_path("src/common/**")
    .should()
    .depend_on_external_modules()
    .matching("std")
    .matching("core")
    .matching("syn");

let _: &dyn Checkable = &rule;
```

Use `should_not()` for a denylist instead. A denylist failure lists the references into the
forbidden modules and names those modules; an allowlist failure lists the references that no
pattern allows:

```rust
use archunit::{Checkable, project_files};

let no_io = project_files()
    .in_path("src/domain/**")
    .should_not()
    .depend_on_external_modules()
    .matching("std::fs")
    .matching("std::net");

let _: &dyn Checkable = &no_io;
```

Cargo renames matter: a dependency renamed in `Cargo.toml` is matched by the name available to
source code. A pattern whose crate, the part before the first `::`, matches no dependency in a
`Cargo.toml` of the workspace and no sysroot crate such as `std` fails the rule with an empty
target, as a misspelt file target does. A crate of the workspace is no external crate: a
dependency on it is a dependency on its files, which `depend_on_files()` checks, and the failure
says so. A misspelt module below an existing crate, such as `std::fss`, cannot be told from a
module that the code does not use yet, so it is not reported. When imports for different `cfg`s lead one name to different paths, such as
`std::os::unix` and `std::os::windows`, a reference through it is matched by the part the paths
share, `std::os`.

## Cycles

`have_no_cycles` checks cycles wholly inside the selected file set. Every dependency counts,
including the structural `Mod` and `PubUse` edges of Rust module ownership, so a parent that
declares `mod order;` and re-exports `pub use order::Order;` while `order.rs` uses the parent's
error type forms a cycle with it.

`ignoring_module_facades()` leaves out the facades of modules: every `mod` declaration, and every
`pub use` re-export of a name from a module below the re-exporting one, such as that
`pub use order::Order;` or `pub use crate::infra::db::Database;` in the crate root. A re-export
from a sibling, a parent or another crate still counts: `pub use crate::engine::Engine;` in
`config.rs` still forms a cycle with an `engine.rs` that uses `crate::config::Config`. Re-exports
with a restricted visibility, such as `pub(crate) use`, are `pub use` re-exports too. To leave out
whole syntax kinds instead, exclude them:

```rust
use archunit::{Checkable, ImportKind, project_files};

let facades_ignored = project_files()
    .in_path("src/files**")
    .should()
    .have_no_cycles()
    .ignoring_module_facades();
let executable_only = project_files()
    .in_path("src/files**")
    .should()
    .have_no_cycles()
    .excluding_dependency_kinds([ImportKind::Mod, ImportKind::PubUse]);

let _: [&dyn Checkable; 2] = [&facades_ignored, &executable_only];
```

The `Rule:` line names what a rule ignores: "files in path 'src/files**' should have no cycles,
ignoring `pub use` re-exports from submodules and `mod` declarations". Filtering is evidence-aware.
If a merged source-target edge also contains `Use`, `PathReference`, or another retained kind, the
edge remains in the cycle graph with that evidence.

A failing rule lists the shortest cycle through each file that is part of a cycle, with the
reference behind every step, shortest cycles first. A few modules that `use super::*` and call each
other can form thousands of overlapping cycles, so the rule does not list every one. Fix the listed
cycles and run the rule again. `project_shortest_cycles` returns the same cycles for a projected
graph, while `project_cycles` still enumerates every elementary cycle.

## Naming and placement

Naming and placement conditions use the same matcher targets as the scope:

```rust
use archunit::{Checkable, project_files};

let services = project_files()
    .in_folder("src/services")
    .should()
    .have_name("*_service.rs");
let tests = project_files()
    .with_name("*_test.rs")
    .should_not()
    .be_in_path("src/**");

let _: [&dyn Checkable; 2] = [&services, &tests];
```

## A project-specific predicate

`adhere_to` receives immutable `FileInfo` for every selected source. It exposes the normalized path,
filename without extension, extension, containing directory, full source, and non-blank line count.

```rust
use archunit::{Checkable, FileInfo, project_files};

let rule = project_files().in_path("src/**").should().adhere_to(
    |file: &FileInfo| file.non_blank_line_count <= 200,
    "contain at most 200 non-blank lines",
);

let _: &dyn Checkable = &rule;
```

The stored callback must be `Send + Sync + 'static`. Panics from user callbacks propagate normally;
returning `false` produces a `CustomFileViolation` with the supplied message and file facts.

Next, give several file scopes names in [the layers family](layers.md).
