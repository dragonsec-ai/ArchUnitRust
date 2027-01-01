# Changelog

All notable changes to ArchUnitRust are documented in this file. The project follows Semantic
Versioning; the `0.0.x` line deliberately signals that the public API is still experimental.

## [Unreleased]

### Changes to rule behavior

- Modules declared inside a macro call are read. When the input of a module-level macro call
  declares a module, as tokio's `cfg_rt! { pub mod runtime; }` does, the whole input, or each
  brace-delimited branch as in `cfg_if!`, is read as items of the calling module, up to the
  24-level nesting limit. Before, these modules and everything they import were invisible, so
  rules over them passed without a diagnostic; existing rules can find new violations. A
  declaration in a macro call whose file is missing is skipped, since the macro can drop it.
- Each file that `cfg` can pick for a module is read in that module: a second declaration under
  another `#[cfg]` or in a macro call, and every file named by `#[cfg_attr(..., path = "...")]`.
  These were reported as ambiguous or missing modules, which kept rules over the declaring files
  from being checked. Paths to such a module lead to its first file. An inline module declared once
  per `cfg` has each of its bodies read. A file named by `#[path]` declares its modules as its
  siblings, as rustc reads it, and `mod r#match;` finds `match.rs`.
- In a crate that defines a `macro_rules!` macro whose transcriber declares a module, as serde's
  `crate_root!` declares `pub mod de;`, a file that no `mod` declaration reaches is read as the
  module its location names. In any other crate no declaration can lead to such a file, so rustc
  never compiles it and it stays unread, as before. Each such file is reported with the new
  `unreached-file` diagnostic (`ExtractionDiagnosticKind::UnreachedFile`), which says how the file
  was read or why it was not. Diagnostics about such files never keep a rule from being checked. A
  file below a module that does not parse stays unread, so paths through that module still report
  incomplete analysis.

## [1.0.0] - 2026-12-26

### Stable release

- Define the supported [1.x Rust API and report formats](docs/compatibility.md), with Rust 1.85 as the minimum toolchain.
- Add a [Cargo workspace quickstart](docs/index.md#cargo-workspace-quickstart) and an [upgrade guide from 0.0.4](docs/migration.md). Existing native architecture tests and documented constructor aliases remain supported.

### Changes to rule behavior

- Use a workspace-root `.archignore` to apply the same source exclusions to rules, metrics, and graph reports.
- Request fresh Rust source with `CheckOptions::with_fresh_graph(true)` for one check while other callers keep their cached graphs.
- Report dependencies reached through chained crate aliases, including qualified paths whose binding import is ignored.
- Apply the empty-selection guard to files actually assigned to a layer by first-match precedence.
- Report incomplete dependency analysis when a selected path crosses a module that could not be read or parsed. Keep any architecture violation already observed.
- Macro arguments that parse as Rust, the transcribers of `macro_rules!`, attribute arguments
  written as attribute syntax, including derives inside `cfg_attr`, and paths through a root
  `extern crate self as name` alias now count as dependencies, so existing rules can find new
  violations. What cannot be read reliably is skipped: input that does not parse or that nests
  brackets more than 24 levels deep, the input of macros that take text such as `stringify!` or
  `quote!`, `macro_rules!` matchers, transcriber paths through `self`, `super` or a metavariable,
  and `crate::name!` calls of exported macros. A relative path in macro or attribute input
  resolves only from its own module.
- The cycle rule lists the shortest cycle through each file on a cycle instead of every elementary
  cycle, and `project_shortest_cycles` returns those cycles. Cycle searches no longer recurse, so a
  long ring of modules cannot overflow the stack.
- Repeated target selectors of one kind after `depend_on_files()`, such as
  `.in_path("src/db/**").in_path("src/cache/**")`, are alternatives, as the README and the guides
  said: a dependency matches when it matches any one of them. They had to match the same file, so
  such a denylist never found a violation and such an allowlist rejected every dependency.
  Selectors of different kinds still narrow one another, as in 1.0:
  `.in_folder("src/shared").with_name("types.rs")` selects only `src/shared/types.rs`. The `Rule:`
  line joins alternatives with "or". `gather_file_dependency_violations` still requires a target
  to match every object filter.
- Globs drop `.` segments, so `./src/db/**` matches what `src/db/**` matches, and a path selector
  that ends with `/` names a directory: `in_path("src/db/")` matches what `in_path("src/db/**")`
  matches. Braces such as `src/{db,cache}/**` are rejected as an invalid pattern. Each of these
  once matched no file, and on the target side of a rule that meant a silent pass.
- A path pattern that ends in `/**` also matches the module file next to the directory, so the
  README quickstart's `in_path("src/database/**")` covers `src/database.rs`, the module's file in
  the Rust 2018 layout. Paths to `crate::database` lead to that file, so the quickstart rule passed
  although handlers called the database. The `Compiled:` line shows the extra alternative.
- A path that leads to an import of its module also depends on the file that defines the name:
  after `pub use crate::infra::db::Database;` in the crate root, `use crate::Database;` is a
  dependency on `infra/db.rs` as well as on `lib.rs`. A facade hid such dependencies from rules
  over the defining files. The module that the path names stays a dependency, so
  `domain should not depend on storage.rs` still sees `use crate::storage::SqlStore;` when
  `storage.rs` re-exports `SqlStore` from `storage/sql.rs`. Files that pass the name on in
  between are not counted. Only imports of names in the same crate are followed; a re-export of
  another crate's name, a glob import and an import with one target for each `cfg` keep only the
  dependency on the re-exporting file. The imported name stays part of later paths, so
  `Client::new` after `use crate::api::Client;` no longer leads to a module `api::new`. The new
  dependencies can make existing rules fail; cycles between sibling files that a facade hid become
  visible.
- A path into another crate of the workspace leads to the module it names there:
  `kernel::telemetry::emit` is a dependency on `kernel/src/telemetry.rs`, no longer on
  `kernel/src/lib.rs`, so a rule about a module of another workspace crate can fail. Paths follow
  that crate's own re-exports, as within one crate.
- External module patterns match below the crate. Each reference into an external crate keeps
  the path it names there, such as `std::fs::read_to_string`, also when the code writes
  `fs::read_to_string` after `use std::fs;`, and a pattern matches the path it names and every
  path below it. `should_not().depend_on_external_modules().matching("std::fs")` never matched
  anything before, so it passed whatever the code did, and an allowlist such as
  `matching("std::collections")` rejected every use of `std`. A violation lists only the
  references that fail the rule, and a denylist failure names the forbidden module
  (`depends on forbidden external module 'std::fs'`). A leading or trailing `::` in a pattern is
  dropped. `DependencyLocation::external_path`, `DependencyReference::external_path`,
  `ExternalModuleDependencyViolation::forbidden_modules` and `PatternTarget::ModulePath` expose
  the paths and patterns. `gather_external_module_dependency_violations` matches its filters
  against every module on a path, from the crate name on, so a filter built for crate names, such
  as `RegexFactory::default().path_matcher("std")`, still matches every reference into `std`.
- Code that production targets compile only for tests is left out by default: items under
  `#[cfg(test)]` or another `cfg` that holds only with `test`, the file of `#[cfg(test)] mod tests;`
  and every file below it, a file that starts with `#![cfg(test)]`, and functions marked `#[test]`
  or `#[tokio::test]`. Before, a unit test that imported the database made
  `service should not depend on infra` fail although the service never did. A test-only file is no
  node of the graph. `CheckOptions::with_test_sources(true)` brings test code back with the test
  targets, and `SourceOptions::with_test_code(true)` does so for the graph API. Code under
  `#[cfg(any(test, feature = ".."))]` compiles without `test` and stays. Count and LCOM metrics still
  read whole files.
- `have_no_cycles().ignoring_module_facades()` leaves out the facades of modules: `mod`
  declarations and `pub use` re-exports of names from submodules, of any visibility. A parent that
  declares `mod order;` and re-exports `pub use order::Order;` while `order.rs` uses the parent's
  error type then forms no cycle with it, while a re-export from a sibling, a parent or another
  crate still counts, as does every other dependency between the same files. The `Rule:` line
  names what the rule ignores. By default every dependency still counts.
- The empty-selection guard also covers the target side of a rule. A dependency target selector
  that matches no file, a layer that a policy names as target but that has no file, a slice
  name in `contain_dependency` that no file belongs to (or, for the target, no external crate has),
  and an external module pattern whose crate matches no dependency in a `Cargo.toml` of the
  workspace and no sysroot crate each fail with an empty-test violation whose new `target` field
  (`EmptyTarget`) says which target matched nothing. Before,
  `should_not().depend_on_files().in_path("src/dbb/**")` and
  `should_not().depend_on_external_modules().matching("reqwset")` passed without checking
  anything. A pattern that names a crate of the workspace, such as `kernel::telemetry`, fails the
  same way and says to name the crate's files with `depend_on_files()`.
  `CheckOptions::with_allow_empty_tests(true)` turns this check off too.

### Failure messages and evidence

- Every rule terminal accepts `because(reason)`. The reason is printed with every failure of the
  rule; a blank reason is a user error.
- Failure messages start with the rule (`Rule:`), its reason (`Because:`) and the regular
  expressions compiled from its globs (`Compiled:`). Each offending reference is listed as
  `file:line:column -> target   reference`, with the reference as written, such as
  `pub(crate) use tokio::sync::*`, and a closing note says that the usual fix is to change the
  code. Empty-test failures name the patterns that matched nothing and the opt-out. A layer's
  patterns are joined with "or", since a file needs to match only one of them.
- A metric-zone violation names the file (`File 'src/a.rs' is in the zone of pain ...`) instead of
  a component, as its rule does.
- `DependencyLocation`, `Edge::locations`, `Edge::with_locations`, `DependencyReference::column`
  and `DependencyReference::written` expose where and how each dependency is written. A grouped
  import is written once per name it imports. `Edge` equality and hashing ignore locations.
- `EmptyTestViolation::alternative_selectors` and `with_alternative_selectors` mark selectors of
  which a subject needs to match only one.
- `ColorChoice::Auto` ignores an empty `NO_COLOR` and honors `FORCE_COLOR` (`0` or `false` turns
  colors off).

## [0.0.9] - 2026-12-12

- Automated release of changes through [43ad462](https://github.com/LukasNiessen/ArchUnitRust/commit/43ad4628fe1adfbdce477432b729d1dd9199c1c7).

- Point the crate homepage to the current guide and let crates.io link to versioned docs.rs.

## [0.0.8] - 2026-12-11

- Automated release of changes through [8a15eb2](https://github.com/LukasNiessen/ArchUnitRust/commit/8a15eb2b662140dac974bca4e6038ee64169661b).

## [0.0.7] - 2026-12-11

- Automated release of changes through [234c696](https://github.com/LukasNiessen/ArchUnitRust/commit/234c696f5c6b93e6142a342c2acc9861a849c2a2).

## [0.0.6] - 2026-12-07

- Automated release of changes through [a3cf771](https://github.com/LukasNiessen/ArchUnitRust/commit/a3cf771b96ac56cb1719a835d69eae5814a18fe3).

## [0.0.5] - 2026-12-07

- Automated release of changes through [70a2ad4](https://github.com/LukasNiessen/ArchUnitRust/commit/70a2ad4a21374057df21aa520a2a0d905d72fcc7).

## [0.0.4] - 2026-11-26

- Automated release of changes through [04a6ad3](https://github.com/LukasNiessen/ArchUnitRust/commit/04a6ad37fd6dab2be6e4f530866daedfdc55f532).

## [0.0.3] - 2026-11-26

- Automated release of changes through [94f89bb](https://github.com/LukasNiessen/ArchUnitRust/commit/94f89bb7d7e92d9463e70ed6735cdf43ef765254).

## [0.0.2] - 2026-09-30

- Automated release of changes through [ef9f1c5](https://github.com/LukasNiessen/ArchUnitRust/commit/ef9f1c53fddb643966a53d9a9a0fbed163a01c07).

## [0.0.1] - 2026-09-20

### Added

- Deterministic Cargo package and workspace discovery with Rust module-tree and dependency
  extraction.
- Fluent architecture rules for files, named layers, captured slices, and external Cargo modules.
- Public graph projections, cycle analysis, six offline report formats, and PlantUML policies.
- Rust-native count, cohesion, coupling, distance, custom-metric, and metrics-report APIs.
- Strict empty-test protection, reusable pattern exclusions, typed violations, deterministic
  diagnostics, `assert_passes!`, and opt-in per-check logging.
- Self-hosting architecture tests, a cross-platform CI matrix, a source-checked user guide, and
  generated API documentation.

### Known limitations

- Analysis is syntax-based and does not expand macros or build-script-generated source.
- Conditional compilation branches are modeled as a conservative union.
- Dependency nodes are source files rather than individual Rust items.

[Unreleased]: https://github.com/LukasNiessen/ArchUnitRust/compare/v1.0.0...HEAD
[0.0.1]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.1

[0.0.2]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.2

[0.0.3]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.3

[0.0.4]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.4

[0.0.5]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.5

[0.0.6]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.6

[0.0.7]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.7

[0.0.8]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.8

[0.0.9]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v0.0.9

[1.0.0]: https://github.com/LukasNiessen/ArchUnitRust/releases/tag/v1.0.0
