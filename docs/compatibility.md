---
layout: default
title: Compatibility
nav_order: 11
description: The stable Rust API, analysis defaults, and report formats in ArchUnitRust 1.x.
---

# Compatibility

The 1.x contract starts with ArchUnitRust 1.0.0. It covers the documented crate-root API and
the behavior described here. The 0.0.x releases remain experimental.

## Supported Rust API

Documented entry points, builders, public types, traits, signatures, and extension points are
supported. This includes the [native test assertion](running.md), typed results and errors,
file and metric callbacks, formatting hooks, and the graph, projection, and assertion primitives
available to callers that supply their own inputs. The documented short aliases remain supported.
New examples use `project_files`, `project_layers`, `project_slices`, and `project_graph`.
`metrics` is already the canonical name.

Compatible fixes can ship in patches and compatible additions in minor releases. An incompatible
change to a supported surface requires a major release and migration notes. Match public
`#[non_exhaustive]` types with a wildcard arm so new cases can be added. Private modules and
documentation-hidden helpers are implementation details. The exported `assert_passes!` macro
remains supported when it uses one of those helpers.

The 1.0 crate exposes its documented API under a single support policy. Any future experimental
API needs an explicit label before it is introduced.

Both forms of `assert_passes!` accept reusable borrowed rules, including a downstream
`&dyn Checkable`. A terminal evaluates the rule once. Implement `Checkable::check_with` to
receive the caller's options. `check()` uses the defaults.

Rust 1.85 is the minimum supported toolchain for the 1.x series. Release verification includes a
fresh standalone Cargo consumer on that toolchain in addition to the repository's locked build.

## Rule behavior

- **Identity and patterns.** Internal files use case-preserving, workspace-relative paths with
  forward slashes. External nodes use the Cargo-visible crate name. An external module pattern
  without `::` selects a reference when it matches the crate name, as in 1.0, and a pattern with
  `::` when it matches a module on the path the reference names in that crate, such as `std::fs`
  in `std::fs::read_to_string`. Globs and regular expressions match the complete selected value
  and are case-sensitive by default. Chained selectors narrow the selection, also when a selector
  repeats, such as two `in_path` calls after `depend_on_files()`. Any matching exclusion removes
  a file, and `in_file` takes an exact path.
  See [patterns and identifiers](patterns.md) for the selector variants.
- **Default scope.** Production Cargo targets are selected by default, with the code they compile
  only for tests. Development targets are opt-in, and so is leaving out that test code with
  `CheckOptions::with_test_code_excluded(true)`. The workspace root's `.archignore` applies to
  file rules, extraction, metrics, and graph reports. Fluent checks rediscover metadata and the
  workspace policy.
- **Empty selections.** An empty subject produces `EmptyTestViolation` by default, including
  a policy's source layer with no files assigned after first-match layer assignment. Use
  `CheckOptions::with_allow_empty_tests(true)` to allow a deliberate empty selection for one check.
  The targets of a rule are not guarded: a rule whose dependency target selects nothing passes,
  so it can forbid a file or an external crate before the code has one.
- **Results and errors.** A passing rule returns `Ok([])`. A rule with findings returns a nonempty
  `Ok` with typed violations. An unusable selector produces a user error. Failed analysis can
  produce a technical error with typed `IncompleteDependencyAnalysis` diagnostics. An observed
  dependency violation keeps its precedence. See
  [incomplete dependency analysis](running.md#incomplete-dependency-analysis) for the blocking
  cases and how to inspect a partial graph.
- **Graph freshness.** A cached graph can outlive a Rust source edit. Use
  `CheckOptions::with_fresh_graph(true)` to read current source for one check while other callers
  keep their shared snapshots. A retained `CargoProject` represents the metadata discovered when
  it was created. See [cache behavior](running.md#cache-behavior).

Dependency analysis follows the [syntax model](internals.md). Corrections to discovery, path
resolution, and diagnostics can change a rule's verdict on the same input. A fix can reveal a
missed dependency, remove a spurious finding, or report an incomplete analysis. Release notes
describe those outcome changes.

## Machine-readable graph reports

The [graph JSON and CSV](graph.md) formats preserve these field types and meanings.

| JSON path | Type and meaning |
| --- | --- |
| `title` | String from the report options or the default title. |
| `nodes` | Array of objects with string `id` and `label`. IDs identify nodes within a snapshot. Labels are original or collapsed node names. |
| `edges` | Array of objects with string `source` and `target` referencing node labels, nonnegative integer `count`, boolean `external`, and string array `import_kinds`. |
| `summary` | Object with nonnegative integers `node_count`, `edge_count`, `raw_edge_count`, and `external_edge_count`. The raw count covers selected file edges before collapse. The other fields count the final nodes, edges, and external edges. |

CSV uses the fixed header `source,target,count,external,import_kinds`. It contains one row per
aggregated edge and separates import kinds with `|`. JSON and CSV use the same source and target
labels. Consumers can tolerate additional JSON fields and kind values. Existing
`ImportKind::as_str()` and `ViolationKind::as_str()` keys are stable. Diagnostic prose, debug log
text, and the presentation of HTML and diagrams can evolve.

## Upgrading from 0.0.4

The short constructors remain available alongside the `project_*` constructors. For explicit
project paths, `Path::new("workspace")` works across every rule family, including metrics.
Existing rules can keep their selectors and terminals. Revisit any rule that depended on an
ignored alias dropping a later qualified dependency, macro and attribute input going unread, a
shadowed layer passing an empty policy, or incomplete analysis returning a clean result. A
workspace `.archignore` can narrow the sources a rule sees. If a custom runner edits source
between checks, opt into a fresh graph for the checks that need it.

## Release verification

Run the standalone consumer tests against the verified baseline crate and the exact packaged
candidate. Run both on Rust 1.85 and stable with clean consumer lockfiles. Retain the package
version, commit, checksum, and test output. The fixture in
`tests/fixtures/registry_consumer` exercises both native assertion forms, custom callbacks,
typed verdicts, aliases, normalized paths, and the JSON and CSV contract.

Use the reviewed version of [cargo-semver-checks](https://github.com/obi1kenobi/cargo-semver-checks/tree/v0.52.0)
to compare the Rust API. The pre-freeze check treats removals from the published baseline as
incompatible so an accidental deletion still fails a 1.0 comparison.

```sh
cargo semver-checks check-release \
  --manifest-path <extracted-candidate>/Cargo.toml \
  --baseline-version 0.0.4 \
  --release-type minor
```

Record the scanner and Rust toolchain versions with the evidence. Keep the candidate's Rustdoc
snapshot for comparison with the final 1.0.0 artifact. For later 1.x reviews, use the relevant
published 1.x version as the baseline. Follow [Cargo's SemVer guidance](https://doc.rust-lang.org/cargo/reference/semver.html)
when deciding whether a change is compatible.
