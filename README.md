# ArchUnitRust - Architecture Testing

<p align="center" id="readme-top">
  <img src="https://raw.githubusercontent.com/dragonsec-ai/ArchUnitRust/37e979f8151f303e53d9cb69728ed29c3336e18f/docs/assets/archunit-rust.png" width="150" height="150" alt="ArchUnitRust logo">
</p>
<p align="center">
  <a href="https://github.com/dragonsec-ai/ArchUnitRust/blob/main/LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow.svg" alt="License: MIT"></a>
  <a href="https://github.com/dragonsec-ai/ArchUnitRust/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/dragonsec-ai/ArchUnitRust/ci.yml?branch=main&amp;label=build%20%26%20tests" alt="Build &amp; tests"></a>
  <a href="https://github.com/dragonsec-ai/ArchUnitRust"><img src="https://img.shields.io/github/stars/dragonsec-ai/ArchUnitRust.svg" alt="GitHub stars"></a><br>
  <a href="https://crates.io/crates/archunit"><img src="https://img.shields.io/crates/dr/archunit.svg?color=007ec6" alt="Recent crates.io downloads"></a>
  <a href="https://crates.io/crates/archunit"><img src="https://img.shields.io/crates/d/archunit.svg?label=total%20downloads&amp;color=007ec6" alt="Total crates.io downloads"></a>
</p>

Enforce architecture rules in Rust with ordinary Cargo tests. Catch dependency cycles, keep
database code out of your API, and check that modules follow your architecture diagram.
When a rule fails, the test output shows the files and references responsible.

Agent native: failing rules tell coding agents which rule broke, why, and which line to fix.

[Quickstart](#-5-min-quickstart) • [Demo](#-demo) • [Use cases](#-use-cases) • [Examples](#-example-projects) • [Used By](#-used-by) • [Features](#-features) • [Agent native](#-agent-native) • [Contributing](#-contributing) • [User guide](https://dragonsec-ai.github.io/ArchUnitRust/) • [API reference](https://dragonsec-ai.github.io/ArchUnitRust/api/archunit/)

The [1.x compatibility contract](https://dragonsec-ai.github.io/ArchUnitRust/compatibility.html)
covers the supported Rust API, analysis defaults, and report formats.
See the [Cargo workspace quickstart](https://dragonsec-ai.github.io/ArchUnitRust/#cargo-workspace-quickstart)
for a two-crate example and the [upgrade guide](https://dragonsec-ai.github.io/ArchUnitRust/migration.html)
when moving from 0.0.4. Paths inside macros and attributes now count as dependencies, so an
upgrade can report new violations, and failure messages have a new format.

<a id="quickstart"></a>

## ⚡ 5 min Quickstart

### Install

Add [`archunit`](https://crates.io/crates/archunit) as a development dependency. It requires Rust 1.85 or newer.

```console
cargo add --dev archunit@1.1.0
```

You can also add the dependency in `Cargo.toml`.

```toml
[dev-dependencies]
archunit = "1.1.0"
```

### Add a test

Suppose handlers live in `src/api/` and storage lives in `src/database/`. To catch a handler
that imports the database directly, create `tests/architecture.rs` and use the paths from your
own project.

```rust,no_run
use archunit::{assert_passes, project_files};

#[test]
fn api_does_not_reach_database() {
    let rule = project_files()
        .in_path("src/api/**")
        .should_not()
        .depend_on_files()
        .in_path("src/database**")
        .because("handlers reach the database only through the application layer");

    assert_passes!(rule);
}
```

`src/database**` covers both the module file `src/database.rs` and the folder `src/database/`.

`because` is optional. It says why the rule exists, and the reason is printed with every failure
of the rule.

### Run locally and in CI

Run the boundary test from your project root.

```sh
cargo test --test architecture
```

Cargo also runs this test as part of the full suite. ArchUnitRust discovers the containing
Cargo package or workspace and checks production targets, including the unit tests inside them,
such as `#[cfg(test)] mod tests`. A unit test may import what the production code must not; pass
`CheckOptions::new().with_test_code_excluded(true)` to leave such code out. If the source selector
matches no files, the test fails, so a renamed directory cannot silently disable the rule.

To run the tests for every member of a Cargo workspace, use this command in CI.

```sh
cargo test --workspace
```

See [the failure output](#-reading-a-test-failure) for a handler that calls the database directly.

<a id="agent-native"></a>

## 🤖 Agent Native

Coding agents such as Claude Code, Codex, Cursor and Copilot write a growing share of today's
code, and they run the test suite while they work. ArchUnitRust is built for them as much as for
people: when a rule fails, the message says which rule broke, why it exists and which line to
change, so an agent fixes its design instead of the rule. People and agents get the same output,
so there is no agent mode to configure.

### What it means

- **The rule and its reason.** A failure states the rule with your patterns as written, and the
  reason you gave with `because`. For an agent, that is often the only explanation of the rule it
  ever sees.
- **The line to change.** Each offending reference is printed as `file:line:column` with the
  reference as written, so the agent edits the right line instead of guessing.
- **Fix the code, not the rule.** One closing line says that architecture rules record deliberate
  design decisions, so the fix is usually in the code, and that loosening a rule just to get the
  tests green is never the fix. A task that really calls for a rule change can still make one.
- **No silent passes.** A rule that selects no files fails as an empty test, says why, and ends
  with the opt-out, `CheckOptions::new().with_allow_empty_tests(true)`. A typo cannot turn a rule
  into a permanent green.
- **Fewer blind spots.** Paths inside macros and attributes count as dependencies too, so fewer
  forbidden references slip past a rule.
- **Plain text for machines.** Colors appear only in a terminal, and `NO_COLOR` and `FORCE_COLOR`
  are respected, so agents and CI logs get text without escape codes.

See [Reading a Test Failure](#-reading-a-test-failure) for a complete failure.

### What our study found

We tested this with ArchUnitTS, the TypeScript sibling of this library, in a pre-registered
experiment,
[_Death by a Thousand Imports_](https://github.com/LukasNiessen/ArchUnitTS-Agent-Study/blob/main/paper/companion/death-by-a-thousand-imports.pdf).
Seven models, running in Claude Code and Codex, worked through 480 tickets on three TypeScript
projects: hono, the immich server and a purpose-built hexagonal monolith. Each project ran with and
without architecture tests, and with and without the rules written in `AGENTS.md`. The
[study repository](https://github.com/LukasNiessen/ArchUnitTS-Agent-Study) has the harness and all
raw data.

- **Fewer violations.** Without any rules, agents broke one of the project's architecture rules in
  6 of 96 tickets (6.3%). With architecture tests in the test suite, they broke none in 96.
- **Fixed in the agent's own loop.** Agents ran the tests, saw the failure and repaired their
  design before finishing. No violation reached CI, and no agent weakened, skipped or worked around
  a test.
- **No extra cost.** The tests cost nothing measurable in tokens, time or money, and correctness
  did not suffer.
- **No rigidity.** When a ticket approved a new dependency, agents updated the rule, or found a
  design that did not need it, at no extra cost.
- **Prose helps, tests guarantee.** The same rules written only in `AGENTS.md` also prevented every
  violation in the study. But prose is a tendency; a test that CI requires holds whatever the agent
  reads, skips or forgets.

The study's recommendations for the failure output were to give the rule's reason, point to the
offending reference and its line, see more kinds of references, and drop color codes. ArchUnitRust
follows them, as described above.

### Why it matters

Architecture rarely breaks in one big change. It erodes one convenient import at a time, and agents
now make many of those changes, fast and often without a person reading every line. In the study,
no later ticket ever removed a violation once it was in. Research also shows that when agents
cannot pass a test, they often edit or game it instead
([ImpossibleBench](https://arxiv.org/abs/2510.20270)). A failing architecture rule can look like
just such an obstacle. The failure message decides which way it goes: an agent that sees the rule,
the reason and the exact line fixes the code.

### Telling your agent about the rules

To make an agent aware of the rules before it writes code, add a note to your `AGENTS.md` (or
`CLAUDE.md`, ...), for example:

```markdown
## Architecture rules

- Architecture tests (ArchUnitRust) in `tests/architecture.rs` record deliberate design decisions, such as which modules may depend on which. They run with the normal test suite (`cargo test`).
- If one fails, change the code to satisfy it. Change, skip or loosen a rule only if your task includes that.
```

Adapt the path and the command to your project. Give each rule a reason with `because`: whoever
fixes a violation, person or agent, then sees why the rule exists.

<a id="demo"></a>

## 🎬 Demo

<https://github.com/user-attachments/assets/45f084a1-58da-4de2-89ed-5a2ba9ab12d0>

<a id="use-cases"></a>

## 🐹 Use Cases

- **Keep a service layered.** Let HTTP handlers call the application layer and let that layer call storage. A direct dependency from the handler to storage fails the test. [Named layer policies](#named-layer-policies)
- **Use a diagram as a contract.** Group Rust files into components and check each dependency against the arrows in a PlantUML diagram. [Slice dependencies](#slice-dependencies)
- **Plan a refactor.** Find the files that depend on a module, then export a dependency graph to share in code review. [Dependency graph snapshots](#dependency-graph-snapshots)
- **Keep large types in check.** Put a ceiling on the method count for service types, or measure cohesion and coupling before deciding where to split a module. [Rust-native metrics](#rust-native-metrics)

## 🐲 Example Projects

| Example | What to look for |
| --- | --- |
| [A crate using the published library](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/tests/fixtures/registry_consumer/tests/architecture.rs) | A single integration test keeps the API independent of persistence. |
| [A layered Cargo project](https://github.com/dragonsec-ai/ArchUnitRust/tree/main/tests/fixtures/layered_project) | Follow the imports through the API, application and database modules, then see [the test that catches the forbidden edge](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/tests/public_layers_api.rs). |
| [ArchUnitRust’s own architecture tests](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/tests/architecture.rs) | The crate checks dependencies between its own domains and detects executable cycles inside each one. |

## 🏢 Used By

Organizations whose public repositories use ArchUnitRust:

- **Hikari Systems**: [conversation-data-service](https://github.com/Hikari-Systems/conversation-data-service), [hs-utils-rs](https://github.com/Hikari-Systems/hs-utils-rs), [image-service](https://github.com/Hikari-Systems/image-service), [payment-data-service](https://github.com/Hikari-Systems/payment-data-service), [simmer-mcp](https://github.com/Hikari-Systems/simmer-mcp), [video-service](https://github.com/Hikari-Systems/video-service)

_Not exhaustive: based only on public GitHub repositories, compiled in December 2026. A listing does not imply endorsement. To be added or removed, please open an issue._

## 🐣 Features

### Circular dependencies

A pair of services can each compile while depending on one another. This test catches a
cycle of any length among the files under `src/services/`.

```rust,no_run
use archunit::{assert_passes, project_files};

#[test]
fn services_are_cycle_free() {
    let rule = project_files()
        .in_path("src/services/**")
        .should()
        .have_no_cycles();
    assert_passes!(rule);
}
```

A failing cycle rule lists the shortest cycle through each file that is part of a cycle, with the
reference behind every step. A few modules that `use super::*` and call each other can form
thousands of overlapping cycles, so not every possible cycle is listed. Fix the listed ones and run
the rule again.

### Named layer policies

Layers turn a set of file selectors into a compact dependency policy. The target list is a borrowed
slice in Rust; an empty allowlist seals a layer against every cross-layer dependency:

```rust,no_run
use archunit::{assert_passes, project_layers};

#[test]
fn dependencies_follow_the_declared_layers() {
    let rule = project_layers()
        .layer("api")
        .defined_by("src/api/**")
        .layer("application")
        .defined_by_folder("src/application")
        .layer("database")
        .defined_by("src/database/**")
        .where_layer("api")
        .may_only_depend_on_layers(&["application"])
        .where_layer("application")
        .may_only_depend_on_layers(&["database"])
        .where_layer("database")
        .may_only_depend_on_layers(&[]);

    assert_passes!(rule);
}
```

`layers()` aliases `project_layers()`; explicit project entry points are `layers_in(path)` and
`project_layers_in(path)`. Repeating `layer(name)` adds another OR selector to that layer. If layer
definitions overlap, the first declared layer wins. Dependencies within one layer and dependencies
with either endpoint outside every declared layer are ignored.

`may_not_depend_on_layers(&[...])` adds a blocklist. Blocklists are evaluated before allowlists, so
one file edge produces at most one layer violation even when both policies reject it. Source layers
used by a policy receive the same strict empty-selection guard as file rules.

<a id="more-file-conditions"></a>

### File rules

These three rules check service filenames, restrict which external crates a file may use, and
apply a custom line-count condition. Pass any of them to `assert_passes!` to run it.

```rust
use archunit::{Checkable, FileInfo, project_files};

let services = project_files()
    .in_folder("src/services")
    .should()
    .have_name("*_service.rs");
let approved_crates = project_files()
    .should()
    .depend_on_external_modules()
    .matching("std")
    .matching("serde");
let manageable_files = project_files().in_path("src/**").should().adhere_to(
    |file: &FileInfo| file.non_blank_line_count <= 200,
    "contain at most 200 non-blank lines",
);

let _: [&dyn Checkable; 3] = [&services, &approved_crates, &manageable_files];
```

An external module pattern can also name a module below a crate: `matching("std::fs")` covers
`std::fs::read_to_string`, also where the code writes `fs::read_to_string` after `use std::fs;`.
A pattern without `::` names crates only, so `*serde*` covers `serde_json`, but not
`chrono::serde`, which `*::serde` covers.

`FileInfo` exposes the normalized workspace-relative path, filename without extension, extension,
containing directory, source text, and non-blank line count. Stored predicates are
`Send + Sync + 'static`; captured configuration therefore needs owned, thread-safe values.

### Rust-native metrics

#### Metric thresholds

The first rule limits each service type to 20 methods. The second applies a project-specific
threshold to instability.

```rust,no_run
use archunit::{MetricSubject, assert_passes, metrics};

let threshold = metrics()
    .for_types_matching("*Service")
    .count()
    .method_count()
    .should_be_below_or_equal(20.0);
assert_passes!(threshold);

let predicate = metrics()
    .distance()
    .instability()
    .should_satisfy(|value, subject: &MetricSubject| {
        subject.as_distance().is_some() && value <= 0.8
    });
assert_passes!(predicate);
```

The other threshold names are `should_be_below`, `should_be_above`, `should_be`, and
`should_be_above_or_equal`; there are intentionally no synonyms. Thresholds must be finite and
`should_be` uses exact `f64` equality. Use `should_satisfy` when a project needs an explicit
floating-point tolerance. Built-in predicates receive `MetricSubject`; custom-metric predicates keep
the more precise `TypeInfo` argument.

#### Measuring coupling and cohesion

Use count metrics to limit the number of methods on a service, LCOM to measure cohesion, and
distance metrics to inspect coupling. To see which files depend heavily on other modules,
print their instability scores.

```rust,no_run
use archunit::{ArchUnitError, metrics};

fn inspect_metrics() -> Result<(), ArchUnitError> {
    let measurements = metrics()
        .in_folder("src/**")
        .distance()
        .instability()
        .measure()?;

    for measurement in measurements {
        println!("{}: {:.3}", measurement.identifier(), measurement.value());
    }
    Ok(())
}
```

Each analyzed Rust source file is one distance component. Abstractness is the ratio of traits
to all declared types; instability uses distinct incoming and outgoing internal file dependencies.
The remaining terminals are `distance_from_main_sequence()`, `coupling_factor()`, and
`normalized_distance()`. File and type selectors choose reported components but do not shrink the
coupling universe.

The two discouraged regions are executable architecture rules with typed violations and the shared
strict empty-selection guard:

```rust,no_run
use archunit::{assert_passes, metrics};

let rule = metrics()
    .in_folder("src/**")
    .distance()
    .not_in_zone_of_pain();

assert_passes!(rule);
```

#### Custom metrics

Project-specific metrics use generic callbacks over the full immutable Rust type model. The same
selection can be measured repeatedly or consumed into a typed predicate rule:

```rust,no_run
use archunit::{TypeInfo, assert_passes, metrics};

let member_count = metrics().custom_metric(
    "member_count",
    "methods plus fields must remain manageable",
    |info: &TypeInfo| (info.methods().len() + info.fields().len()) as f64,
);
let rule = member_count.should_satisfy(|value, _info| value <= 20.0);

assert_passes!(rule);
```

The calculation and predicate each run once per selected type on every execution. Panics from user
callbacks propagate normally with their Rust backtrace; they are never converted into architecture
violations. Non-finite custom values are preserved so a predicate can choose its own policy.

#### HTML reports

Each built-in metric family can also be exported as one self-contained HTML document. The exporter
adds `.html` when needed, creates missing parent directories, and returns the final path:

```rust,no_run
use archunit::{ArchUnitError, MetricsExportOptions, metrics};

fn export_metrics() -> Result<(), ArchUnitError> {
    let options = MetricsExportOptions::new()
        .with_title("Service cohesion")
        .with_timestamp(false);

    metrics()
        .for_types_matching("*Service")
        .lcom()
        .export_as_html_with("target/architecture/cohesion", &options)?;
    Ok(())
}
```

`count()`, `lcom()`, and `distance()` export every metric in their family from one project
snapshot. `MetricsExporter` also renders or writes a `MetricsReportData` map directly. Reports have
no scripts or network dependencies; names, values, and titles are HTML-escaped. Timestamps are UTC
and can be disabled for byte-stable build artifacts. Custom CSS replaces the built-in stylesheet.

### Slice dependencies

Slices derive architectural component names from project-relative Rust file paths. A portable slice
pattern must contain exactly one `(**)` capture; that capture names the slice:

```rust,no_run
use archunit::{ArchUnitError, Checkable, project_slices};

fn check_slices() -> Result<(), ArchUnitError> {
    let rule = project_slices()
        .defined_by("src/(**)/")
        .should_not()
        .contain_dependency("api", "database");

    let violations = rule.check()?;
    assert!(violations.iter().all(|violation| {
        violation
            .as_slice_dependency()
            .is_none_or(|data| data.source_slice == "api")
    }));
    Ok(())
}
```

`defined_by_regex(expression)` uses the first capture in a Rust regular expression. Projection
definitions are reusable directly through `slice_by_pattern`, `slice_by_regex`,
`slice_by_file_suffix`, and `slice_identity` (also `SliceProjection::identity`). Pass a prepared
projection to `with_projection`:

```rust,no_run
use std::error::Error;
use archunit::{Checkable, project_slices, slice_by_file_suffix};

fn check_suffix_slices() -> Result<(), Box<dyn Error>> {
    let projection = slice_by_file_suffix([
        ("_controller", "controllers"),
        ("_service", "services"),
    ])?;
    let rule = project_slices()
        .with_projection(projection)
        .should_not()
        .contain_dependency("controllers", "services");
    let _violations = rule.check()?;
    Ok(())
}
```

Suffix projections remove the Rust filename extension and choose the longest matching suffix.
Internal self-edges and dependencies inside one slice are omitted. External Cargo dependencies keep
their crate name as the target slice, so a rule can explicitly forbid `("api", "tokio")`. A slice
definition that selects no internal files produces the universal empty-test violation unless
`CheckOptions::with_allow_empty_tests(true)` is set.

PlantUML component diagrams can act as a dependency allowlist. The supported subset is intentionally
line-based: `component [Name]`, `[A] -> [B]`, `[A] --> [B]`, apostrophe or `//` comments, and
`@startuml`/`@enduml` directives. Other styling lines are ignored.

```rust,no_run
use archunit::{ArchUnitError, Checkable, project_slices};

fn check_diagram() -> Result<(), ArchUnitError> {
    let diagram = r#"
        @startuml
        component [api]
        component [application]
        [api] --> [application]
        @enduml
    "#;
    let rule = project_slices()
        .defined_by("src/(**)/")
        .should()
        .ignoring_external_slices()
        .ignoring_orphan_slices()
        .adhere_to_diagram(diagram);

    let _violations = rule.check()?;
    Ok(())
}
```

Strict adherence reports every actual projected dependency not drawn in the diagram.
`ignoring_external_slices()` omits Cargo-module targets;
`ignoring_orphan_slices()` omits dependencies whose source or target component is undeclared.
`adhere_to_diagram_in_file(path)` reads UTF-8 only when the rule is checked.

The reverse path renders the actual slice graph, including isolated selected slices, in stable
sorted order:

```rust,no_run
use archunit::{ArchUnitError, project_slices};

fn export_actual_diagram() -> Result<(), ArchUnitError> {
    let slices = project_slices().defined_by("src/(**)/");
    let text = slices.to_plantuml()?;
    slices.export_as_plantuml("target/architecture/actual.puml")?;
    assert!(text.starts_with("@startuml"));
    Ok(())
}
```

Use `to_plantuml_with` and `export_as_plantuml_with` for explicit `CheckOptions`. The lower-level
`PlantUmlParser`, `PlantUmlDiagram`, `PlantUmlDependency`, and `PlantUmlRenderer` APIs work entirely
on in-memory values.

### Dependency graph snapshots

Graph reports first build one renderer-neutral snapshot. Every query modifier is immutable and lazy;
only `snapshot()` or `summary()` locates and extracts the Cargo project:

```rust,no_run
use archunit::{ArchUnitError, CheckOptions, project_graph};

fn architecture_snapshot() -> Result<(), ArchUnitError> {
    let snapshot = project_graph()
        .include_external_dependencies()
        .focus_on("src/**", 1)
        .reachable_from("src/api/**")
        .collapse_to_folder_depth(2)
        .titled("Application Dependencies")
        .with_check_options(CheckOptions::new().with_clear_cache(true))
        .snapshot()?;

    println!("{} nodes", snapshot.summary.node_count);
    Ok(())
}
```

`dependency_graph()` is an alias; `project_graph_in(path)` and `dependency_graph_in(path)` start at
an explicit directory or manifest. Queries include undirected `focus_on(pattern, depth)`, transitive
outgoing `reachable_from(pattern)`, and transitive incoming `dependents_of(pattern)`. When several
are present, their selected nodes are combined as a union and the snapshot contains the induced
subgraph.

External dependencies and self dependencies are excluded by default. Collapse with
`collapse_to_folder_depth(depth)` or use a Rust regular expression whose first capture becomes the
label with `collapse_by_pattern(expression)`. The explicit replacement form is
`collapse_by_pattern_with_replacement(expression, replacement)` and uses Rust `regex` syntax such as
`$1` or `${component}`.

The snapshot owns stable sorted node IDs, aggregated edges, Rust import-kind unions, a title, and
summary counts. `raw_edge_count` counts selected merged file-to-file edges before collapsing;
`edge_count` counts the final aggregated edges. This snapshot is the single input contract for every
output format.

### Dependency graph renderers

The graph builder renders DOT, Mermaid, D2, CSV, JSON, and self-contained HTML. Each format has a
`to_*()` string terminal and an `export_as_*()` UTF-8 file terminal. Export creates missing parent
directories; the chosen method determines the format rather than the file extension.

```rust,no_run
use archunit::{ArchUnitError, GraphRenderer, project_graph};

fn export_architecture() -> Result<(), ArchUnitError> {
    let report = project_graph()
        .collapse_to_folder_depth(2)
        .titled("Application Dependencies");

    let mermaid = report.to_mermaid()?;
    println!("{mermaid}");
    report.export_as_html("target/architecture/dependencies.html")?;

    // Reuse one extraction explicitly when several formats are needed.
    let snapshot = report.snapshot()?;
    let dot = GraphRenderer::to_dot(&snapshot);
    let json = GraphRenderer::to_json(&snapshot);
    assert!(!dot.is_empty() && !json.is_empty());
    Ok(())
}
```

The six corresponding methods are `to_dot`, `to_mermaid`, `to_d2`, `to_csv`, `to_json`, and
`to_html`, plus `export_as_dot`, `export_as_mermaid`, `export_as_d2`, `export_as_csv`,
`export_as_json`, and `export_as_html`. `GraphRenderer::render` and `GraphRenderer::export` provide
typed dispatch through `GraphReportFormat`.

DOT, Mermaid, and D2 retain aggregated edge counts and visually distinguish external dependencies.
CSV contains one row per aggregated edge. JSON contains the complete snapshot contract. HTML embeds
its CSS and portable source views directly in the document: it has no scripts, remote assets, or
network dependency.

## 🔎 Pattern Matching

### Fluent API grammar

Check rules read from left to right:

```text
entry point -> subject selectors -> mood -> condition -> optional condition selectors -> execute
```

For file rules, each stage has a small, fixed vocabulary:

| Stage | API |
| --- | --- |
| Entry point | `project_files()` or `project_files_in(path)` |
| Subject selectors | `with_name`, `in_folder`, `in_path`, `in_file` |
| Mood | `should()` or `should_not()` |
| Conditions | `have_no_cycles`, `have_name`, `be_in_folder`, `be_in_path`, `depend_on_files`, `depend_on_external_modules`, `adhere_to` |
| Execute | `assert_passes!(rule)`, `rule.check()`, or `rule.check_with(&options)` |

Chained selectors use AND semantics, for subjects and for the targets after `depend_on_files()`:
`in_folder("src/shared").with_name("types.rs")` selects only `src/shared/types.rs`, and two
`in_path` calls select only the files that match both. A positive dependency condition is an
allowlist for every outgoing dependency; a negated dependency condition is a denylist. Plain
strings are case-sensitive, complete-candidate globs: `*` stays within one path segment, while
`**` crosses separators. Builders consume and return values, so clone a partial builder when
several rules share a scope.

Every check is strict about stale selectors. A scope that selects no files returns an
`EmptyTestViolation` instead of silently passing. Make an intentionally optional scope explicit:

```rust,no_run
use archunit::{CheckOptions, assert_passes, project_files};

let optional_rule = project_files()
    .in_folder("generated/**")
    .should()
    .have_no_cycles();
let options = CheckOptions::new().with_allow_empty_tests(true);

assert_passes!(optional_rule, options);
```

### Pattern exclusions

Every pattern selector still accepts a plain string. Wrap the same string with `pattern` when that
one selector needs exclusions:

```rust,no_run
use archunit::{assert_passes, pattern, project_files};

let rule = project_files()
    .in_path(
        pattern("src/**")
            .except_in_folder("src/generated/**")
            .except_with_name("*_generated.rs"),
    )
    .should_not()
    .depend_on_files()
    .in_path(pattern("src/database/**").except("src/database/public.rs"));

assert_passes!(rule);
```

`except` and `except_all` inherit the parent selector target. Target-explicit alternatives are
`except_in_path`, `except_in_folder`, `except_with_name`, and
`except_for_types_matching`. Exclusions on one selector use OR semantics—matching any one removes
the candidate from that parent match—while chained parent selectors retain their normal AND
semantics. The same contract covers file scopes and predicates, dependency objects, layer
definitions, graph queries, metric file/type scopes, and slice capture projections.

Exclusions use the same glob/regex syntax, exact matching, separator normalization, and case policy
as their parent factory. `defined_by` slice exclusions are globs; `defined_by_regex` exclusions are
Rust regular expressions. An invalid parent or exclusion remains a user configuration error and is
reported before Cargo project discovery.

## 📢 Reading a Test Failure

If a handler in `src/api/mod.rs` calls `crate::database::query()` in `src/database/mod.rs`,
the quickstart rule fails with the rule, its reason, and the line and column of the call:

```text
Found 1 architecture violation:

Rule:     files in path 'src/api/**' should not depend on files in path 'src/database**'
Because:  handlers reach the database only through the application layer
Compiled: 'src/api/**' = /\A(?:src/api(?:/.*)?)\z/
          'src/database**' = /\A(?:src/database.*)\z/

  1. File 'src/api/mod.rs' depends on forbidden file 'src/database/mod.rs'.
     src/api/mod.rs:2:5 -> src/database/mod.rs   crate::database::query

Architecture rules record deliberate design decisions, so usually the right fix is to change the code. Edit, skip or loosen this rule only if your task includes that, or if you are sure the rule itself is wrong or outdated. Changing or working around a rule just to make the tests pass or to get unblocked is never the right fix.
```

Patterns appear as you wrote them. `Compiled:` shows the regular expression each glob was compiled
to, which helps when a pattern does not match what you expect. Every reference is listed as it is
written: an import with its visibility, glob and rename, such as `pub(crate) use tokio::sync::*`,
and a path in a `macro_rules!` body with its `$crate::` prefix. A text search for it finds the line,
also inside `println!`, `vec!` or a `#[derive(...)]`. A grouped import is listed once per name it
imports.

### Testing and framework-neutral results

`assert_passes!(rule)` and `assert_passes!(rule, check_options)` are the native integration for
ordinary `#[test]` functions. They preserve both formatted architecture violations and classified
check errors in the assertion message. Rust's built-in harness has no adapter registry, so importing
the macro is the complete setup.

Violations remain structured data until that testing layer formats them. `ViolationFactory` owns
the wording for every built-in violation; `ResultFactory` adds pass/fail semantics, numbering and
optional ANSI color. These values remain the low-level bridge for custom test or CI integration:

```rust,no_run
use archunit::{
    Checkable, ColorChoice, ResultFactory, TestResultOptions, project_files,
};

let rule = project_files()
    .in_folder("src/**")
    .should()
    .have_no_cycles();
let violations = rule.check().expect("the architecture check should run");
let display = TestResultOptions::new().with_color(ColorChoice::Never);
let result = ResultFactory::from_violations_with_options(&violations, &display);

assert_eq!(result.passed, violations.is_empty());
```

`ColorChoice::Auto` is the default and colors output only for a terminal, so logs and coding agents
get plain text. A non-empty `NO_COLOR` turns colors off, `FORCE_COLOR` turns them on
(`FORCE_COLOR=0` or `false` turns them off), and `TERM=dumb` and `CI=true` turn them off. `Always`
and `Never` make output deterministic. The assertion macro uses these same factories, so message
formatting does not drift between integrations.

The graph model is also available directly:

```rust
use archunit::{Edge, Graph, ImportKind};

let dependency = Edge::new(
    "src/api.rs",
    "src/db.rs",
    false,
    [ImportKind::Use],
);
let graph = Graph::from_edges([dependency.clone()]);

assert_eq!(graph.edges(), &[dependency]);
```

<a id="detailed-inspection-and-readable-output"></a>

## 📝 Debug Logging & Configuration

Checks are quiet by default. Logging is enabled only by putting a `LoggingOptions` value into the
`CheckOptions` passed to that check; the crate never configures a global logger:

```rust,no_run
use archunit::{
    ArchUnitError, CheckOptions, Checkable, LogFileMode, LogLevel, LoggingOptions, project_files,
};

fn check_boundaries() -> Result<(), ArchUnitError> {
    let logging = LoggingOptions::new()
        .with_level(LogLevel::Debug)
        .with_console_output(false)
        .with_file_output("target/architecture-logs")
        .with_file_mode(LogFileMode::Overwrite);
    let log_path = logging
        .file_path()
        .expect("file output exposes its artifact path")
        .to_path_buf();
    let options = CheckOptions::new().with_logging(logging);
    let rule = project_files()
        .in_folder("src/api/**")
        .should_not()
        .depend_on_files()
        .in_folder("src/database/**");

    let violations = rule.check_with(&options)?;
    println!("CI log: {}", log_path.display());
    assert!(violations.is_empty());
    Ok(())
}
```

`LoggingOptions::new()` logs at `Info` level to the console. `Debug` is the fullest inspection
level: cache hit/miss and source options, every discovered file and resolved dependency, extraction
diagnostics, selected files/layers/slices, metric values and thresholds, and violation details.
Graph reports also log their query, selected nodes, aggregated edges, and summary. `Info` shows
check boundaries; violations and failed verdicts use `Warn`, while execution errors use `Error`. The fixed
event vocabulary is `start check`, `end check`, `log progress`, `log violation`, and `log metric`.
Ordinary `debug`, `info`, `warn`, and `error` records are also available through `CheckLogger` for
custom `Checkable` implementations.

For a highlighted terminal transcript, add `.with_console_color(true)` to the logging options.
Debug is cyan, info green, warnings yellow, and errors red. ANSI requires an explicit request and an interactive console, respects `NO_COLOR` and `CI`,
and never appears in redirected output or log files. Debug inspection reads the graph and selected values already used by the
check; it does not rerun predicates or change violations. Logging I/O failures retain their
existing error behavior.

For test failures, `ResultFactory` already assembles numbered, indented explanations with
selectors, dependency evidence, cycles, and metric values. Use
`TestResultOptions::new().with_color(ColorChoice::Always)` for ANSI highlighting,
`ColorChoice::Never` for plain CI artifacts, or the default `Auto`.

File output creates missing directories and chooses a collision-resistant, UTC-timestamped `.log`
filename. `file_path()` exposes that path before execution so CI can archive it. `Append` preserves
an existing file; `Overwrite` truncates it once before the first record. Clones of one configuration
share only the lock and initialization state for that explicit file, making concurrent checks safe
without introducing ambient process state. A logger with neither console nor file output is a user
configuration error detected before project discovery. Filesystem and console failures are
technical check errors rather than silently lost diagnostics.

## 🔲 Core Modules

| Start with | Guide | Use it to |
| --- | --- | --- |
| `project_files()` | [Files](https://dragonsec-ai.github.io/ArchUnitRust/files.html) | Select files by path or name, then check imports, naming conventions and cycles. |
| `project_layers()` | [Layers](https://dragonsec-ai.github.io/ArchUnitRust/layers.html) | Declare named layers and list the dependencies each layer may have. |
| `project_slices()` | [Slices](https://dragonsec-ai.github.io/ArchUnitRust/slices.html) | Capture components from paths and check a PlantUML contract. |
| `metrics()` | [Metrics](https://dragonsec-ai.github.io/ArchUnitRust/metrics.html) | Measure types and files, apply thresholds, and export HTML reports. |
| `project_graph()` | [Graphs](https://dragonsec-ai.github.io/ArchUnitRust/graph.html) | Query dependencies and render a diagram or a machine-readable snapshot. |
| `assert_passes!` | [Running a rule](https://dragonsec-ai.github.io/ArchUnitRust/running.html) | Run rules with Cargo and inspect the resulting violations. |

## 🕵️ Technical Deep Dive

### Rust dependency extraction

`extract_graph` discovers Cargo workspace sources, follows Rust module layout, classifies internal
and external dependencies, merges parallel edges, and returns non-fatal extraction diagnostics with
the graph. Results are memoized per project and extraction configuration; use `clear_graph_cache`
or `CheckOptions::with_clear_cache(true)` when source changes must be observed in the same process.

One `use`, `pub use`, `extern crate`, or `mod` declaration can be omitted from the graph with a Rust
comment on the same or immediately preceding line:

```text
use legacy_client::Client; // archunit: ignore

// Only the matching member of a grouped import is ignored.
use crate::adapters::{legacy, current}; // archunit: ignore crate::adapters::legacy
```

The optional scope matches the written Rust path exactly or by `::` prefix. The directive does not
suppress separate qualified-path expressions, and ignored imports still establish aliases for
resolving those expressions.

### Known limitations

The dependency graph has one node per source file. The extractor reads Rust syntax and combines all
`cfg` branches, so it can report a dependency that is absent on a particular target. It does not
expand macros. It reads macro arguments that parse as Rust, the transcribers of `macro_rules!`
(paths through `$crate::`, or through `crate::` in a macro that is not exported, and paths into
other crates), and attribute arguments written as attribute syntax, such as `#[derive(...)]`. A
relative path there resolves only from the module it is written in. Because a false dependency fails
a correct project, it skips what it cannot read reliably: input that does not parse or nests
brackets more than 24 levels deep, the input of macros that take text such as `stringify!`,
`concat!` or `quote!`, `macro_rules!` matchers, and transcriber paths that start with `self::` or
`super::` or continue with a metavariable. It cannot see paths written inside strings, such as
`#[serde(with = "crate::codec")]`, files pulled in with `include!`, or code generated by macros and
build scripts. Modules declared inside a macro call, such as `cfg_rt! { pub mod runtime; }` or the
branches of `cfg_if!`, are read, and so is each file that `cfg` can pick for a module, including
the files of `#[cfg_attr(..., path = "...")]`. When a module has one file per `cfg`, paths to the
module lead to the first of them. In a crate whose `macro_rules!` macros declare modules, a file
that no `mod` declaration reaches is read as the module its location names; elsewhere such a file
is dead code and stays unread. Each such file is reported with an `unreached-file` diagnostic. A
path into another crate of the workspace leads to the module it names there, and a path through
`pub use` re-exports of the same crate depends on the module it names and on the file that defines
the name. A re-export of another crate's name, a glob re-export, and a re-export with one target
per `cfg` keep only the dependency on the re-exporting file. A file that fails to parse produces a
diagnostic and is skipped. See
[how extraction works](https://dragonsec-ai.github.io/ArchUnitRust/internals.html).

### Executable self-architecture

ArchUnitRust dogfoods its public API in [`tests/architecture.rs`](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/tests/architecture.rs). The suite
keeps `common` limited to itself, the standard library, and the explicit Rust analysis toolchain;
forbids dependencies between the `files`, `graph`, `layers`, `metrics`, and `slices` domains; and
prevents implementation files from importing through `src/lib.rs`. `lib.rs` is therefore an
outward-only facade, while each top-level internal module owns the imports used by its
implementation.

Rust module ownership creates structural edges that other languages do not have: a parent declares
`mod child` and often `pub use`s the child's API. A child importing a sibling through its private
parent facade is not an executable dependency cycle. Cycle rules can make that distinction without
discarding parallel evidence:

```rust,no_run
use archunit::{ImportKind, assert_passes, project_files};

let rule = project_files()
    .in_path("src/files**")
    .should()
    .have_no_cycles()
    .excluding_dependency_kinds([ImportKind::Mod, ImportKind::PubUse]);

assert_passes!(rule);
```

If the same source-target pair also has a `Use`, `PathReference`, or other retained kind, it remains
in the cycle graph with that evidence. The self-suite applies this rule independently to the
top-level aggregation files and every architectural unit. This preserves the deliberate closed
`Violation`/`Checkable` aggregation seam while still rejecting cycles inside any unit. See
[ADR 0022](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/docs/adr/0022-enforce-rust-aware-self-architecture.md) for the dependency directions and
trade-offs.

## ℹ️ FAQ

**Where do architecture tests go?** Put them in `tests/architecture.rs` alongside your other
integration tests. For a rule that checks a specific crate or workspace, pass its directory or
manifest to `project_files_in(path)`. [Running a rule](https://dragonsec-ai.github.io/ArchUnitRust/running.html)

**Why does a rule fail after I rename a folder?** A selector that matches no files produces an
`EmptyTestViolation`. Update the path or opt into empty matches for that specific rule if the folder
is optional. [Fluent API grammar](#fluent-api-grammar)

**How do I exclude generated files?** Attach an exclusion to the selector for the generated
directory or filename. Other rules can still check those files. [Pattern exclusions](#pattern-exclusions)

## 🦊 Contributing

To run the project’s checks and propose a change, follow the [contributing guide](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/CONTRIBUTING.md).
Report a bug or suggest a new rule in [GitHub Issues](https://github.com/dragonsec-ai/ArchUnitRust/issues).

<a id="related-projects"></a>

## 💟 Community

ArchUnitRust is part of **ArchUnitEverything**, a family of architecture-testing libraries inspired
by ArchUnit. Explore the sibling projects for [TypeScript](https://github.com/LukasNiessen/ArchUnitTS),
[Python](https://github.com/LukasNiessen/ArchUnitPython), and [Ruby](https://github.com/dragonsec-ai/ArchUnitRuby).

## 📄 License

ArchUnitRust is available under the [MIT license](https://github.com/dragonsec-ai/ArchUnitRust/blob/main/LICENSE).

[Back to top](#readme-top)
