# ADR 0029 — Explain a failing rule to whoever fixes it

- **Status** Proposed
- **Supersedes** the result layout and `Auto` color detection of
  [ADR 0006](0006-format-closed-violations-in-one-testing-layer.md)

## Context

A failing architecture test is often read by a coding agent instead of the person who wrote the
rule. The previous message named each violation and its raw evidence. It did not state the rule,
why the rule exists, what a glob was compiled to, or where the offending reference is written.
Without that, an agent cannot tell a deliberate design decision from an incidental check, and
loosening the rule looks as good a fix as changing the code. References written inside macro
arguments, `macro_rules!` bodies, and attribute arguments were not extracted, so they could cross
a boundary unnoticed. The sibling ports adopt the same failure contract.

## Decision

### Reasons and rule descriptions

Every rule terminal accepts `because(reason)`. The reason is trimmed. A blank reason is reported
by the check as a user error, like other deferred input errors in
[ADR 0002](0002-defer-fluent-selector-errors-to-check.md). Selectors, layers, and policies added
after `because` keep the reason.

Built-in terminals describe themselves through a hidden `Checkable::rule_description` method. It
returns a `RuleDescription` that is not exported at the crate root: a sentence built from the
selectors as written, the reason, and the regular expression compiled from each glob. Regexes and
literal paths are shown as written. Custom `Checkable` implementations keep the default `None`, and
their failures have no header. The `&T` implementation forwards the description.

### Output

`ResultFactory` keeps its title and numbering and adds a header and a closing note:

```text
Found 1 architecture violation:

Rule:     files in path 'src/api/**' should not depend on files in path 'src/database/**'
Because:  handlers reach the database only through the application layer
Compiled: 'src/api/**' = /\A(?:src/api(?:/.*)?)\z/
          'src/database/**' = /\A(?:src/database(?:/.*)?)\z/

  1. File 'src/api/mod.rs' depends on forbidden file 'src/database/mod.rs'.
     src/api/mod.rs:2:5 -> src/database/mod.rs   crate::database::query

Architecture rules record deliberate design decisions, so usually the right fix is to change ...
```

Each `Edge` carries the `DependencyLocation` of every reference behind it: line, one-based column,
syntax kind, and the reference as written, such as `pub(crate) use tokio::sync::*`, so that a text
search finds it. Merged edges merge their locations, and excluded dependency kinds also remove
their locations. The closing note is printed once per failure message. An
empty-test failure has no closing note; it names the patterns that matched nothing and the opt-out
`CheckOptions::new().with_allow_empty_tests(true)`.

`ColorChoice::Auto` disables color for a non-empty `NO_COLOR`. Otherwise a set `FORCE_COLOR`
decides: `0` or `false` disables color and any other value enables it. Without either variable,
color still requires a terminal and stays off for `TERM=dumb` and `CI=true`.

### Written references

The extractor also reads macro and attribute input, but only what it can read reliably. A false
dependency fails a correct project and teaches the reader, often an agent, that the rule is wrong.
A missed one only weakens a rule. So precision comes before recall:

- Macro arguments are parsed with `syn` as comma-separated expressions, statements, or items, or
  else one argument at a time as an expression, a type, or brace-delimited items, and the result
  is visited like any other code. An import keeps its whole use tree, and an import in a
  module-level macro such as `cfg_if!` binds its name. Input that does not parse is skipped, and
  so is the input of macros that take text: `stringify!`, `concat!`, `concat_idents!`, `env!`,
  `option_env!`, `include_str!`, `include_bytes!`, `compile_error!`, and the `quote!` family.
- `macro_rules!` matchers are skipped. Transcribers are scanned for paths that name the defining
  crate, `$crate::...` and, in a macro without `#[macro_export]`, `crate::...`, and for paths into
  other crates. The lifetime in `&'a ::core::primitive::u8` is no path segment. Paths through
  `self`, `super`, or a metavariable, and relative paths that name no Cargo dependency, resolve
  where the macro is called and are dropped without a diagnostic.
- A `crate::name!` or `$crate::name!` call names an exported macro, which can be defined in any
  file, so it adds no dependency on the crate root.
- Attribute arguments are read as nested attribute syntax. Derives and `cfg_attr` contents count
  as macro input; `cfg`, `doc`, and lint attributes are skipped.
- A relative path in macro or attribute input resolves only from its own module, never through
  the crate-root fallback.
- Macro input, `macro_rules!` bodies, and attribute arguments that nest brackets more than 24
  levels deep are skipped. `syn` parses and visits them recursively, and in a debug build about
  140 nested arrays exhaust the 2 MiB stack of a test thread. Real macro input rarely nests more
  than a dozen levels.
- `gen` is an ordinary path segment: before edition 2024 it is a name, and from edition 2024 on it
  cannot precede `::`.

A reference keeps its text as written: an import with its visibility, glob, and rename, and a
transcriber path with `$crate::`. A grouped import is written once per name it imports.
`DependencyLocation::written` and `DependencyReference::written` expose the text. A root
`extern crate self as name` alias also resolves in child modules. The extractor still does not
expand macros. Paths inside string literals, `include!`d files, `cfg_attr` module paths, and
generated code stay invisible. A path into another workspace crate leads to that crate's root file,
because the module resolver does not carry the other crate's context through aliases and
re-exports.

### Cycles

A failing cycle rule lists, for each file that is part of a cycle, the shortest cycle through it.
The search runs breadth-first inside the file's strongly connected component and ignores
self-loops. Each cycle starts at its lexicographically smallest file, duplicates are dropped, and
cycles are ordered by length, then by files. When a file has one successor in the component and
that successor has one predecessor, both lie on exactly the same cycles, so the second file is not
searched again. A long ring of modules therefore costs one search.

`project_shortest_cycles` exposes the same projection. `project_cycles` and
`project_internal_cycles` keep enumerating every elementary cycle for callers that ask for them.
Tarjan's and Johnson's searches keep explicit stacks, so a ring of 20,000 modules no longer
overflows the 2 MiB stack of a test thread.

## Alternatives considered

- **Scan macro and attribute tokens for anything shaped like a path.** Rejected after review.
  It read matchers, `stringify!` text, lifetimes, and split use trees as paths, and it resolved
  `$crate::name!` calls to the crate root. In serde_json, 42 of the 55 references from
  `src/macros.rs` to `src/lib.rs` were such calls. Where macros only call each other, such calls
  made a false cycle with the crate root.
- **Keep listing every elementary cycle.** Rejected. Their number grows exponentially with the
  density of a tangle, and the listing buries the few references that cause it.
- **List one cycle per strongly connected component.** Rejected. A long cycle through a large
  component hides the short cycles that are easiest to fix, and some files appear on no listed
  cycle.
- **Export `RuleDescription` and document `rule_description`.** Deferred. The wording is still
  converging across ports, and a hidden method can change without a breaking release.
- **Keep treating an empty `NO_COLOR` as set.** Rejected. The `NO_COLOR` convention requires a
  non-empty value, and the sibling ports follow it.

## Consequences

- Every failure message changes. Tests and tools that match the old text need updating.
- Rules can now fail on references in macro input, `macro_rules!` transcribers, and attribute
  arguments, and such paths can add unknown-reference diagnostics. Dependencies that only macro
  expansion reveals stay invisible, such as a transcriber's `use` with a metavariable.
- `Edge` equality and hashing ignore locations, so an edge built with `Edge::new` equals the
  extracted edge. A hand-built edge has no locations until `with_locations` adds them.
- A failing cycle rule reports fewer cycles. Its message stays short for dense tangles, and fixing
  the listed cycles can reveal further ones on the next run.

## Measurement

Cycle counts and wall time of `in_path("src/**").should().have_no_cycles()` from a release build on
macOS. "Executable" excludes `Mod` and `PubUse`. The tangle is
`tests/fixtures/module_tangle_project`: a parent and eight children that use `super::*` and call
each other, mostly inside `format!`, `vec!`, and `assert!`. Times are the median of three runs,
each timing a second check on a cached graph.

| Project | Rule | Previous extraction, all cycles | New extraction, all cycles | New extraction, shortest cycles |
| --- | --- | ---: | ---: | ---: |
| This repository | all kinds | 1,503 cycles, longest 11, 38 ms | 1,503 cycles, longest 11, 38 ms | 119 cycles, longest 5, 34 ms |
| This repository | executable | 0 | 0 | 0 |
| Module tangle | all kinds | 65 cycles, longest 9, 33 ms | 125,664 cycles, longest 9, 198 ms | 8 cycles, longest 2, 29 ms |
| Module tangle | executable | 1 cycle, longest 8, 33 ms | 16,064 cycles, longest 8, 52 ms | 7 cycles, longest 2, 29 ms |

The listed shortest cycles pass through all 147 files on cycles in this repository and all 9 files
of the tangle. Listing every cycle of the tangle peaked at about 565 MiB of memory.
