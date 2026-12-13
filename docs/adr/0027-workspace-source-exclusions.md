# ADR 0027 — Share source exclusions at the Cargo workspace root

- **Status** Proposed
- **Tracking** [#107](https://github.com/dragonsec-ai/ArchUnitRust/issues/107)

## Context

Rule-specific exclusions shape what a check asks, while project-owned exclusions define what
source ArchUnit analyzes. A single workspace with several Cargo members needs consistent source
selection across rules, metrics, and reports.

## Decision

Read one workspace-root `.archignore` as part of Cargo discovery. It uses portable ArchUnit globs
against normalized workspace-relative paths. The normalized set travels with the discovered
project and participates in the graph cache key. Existing Cargo target selection and directory
exclusions remain in force.

Known excluded module paths can prevent qualified references from being misattributed to a
parent module. The extractor reads no source from those paths and emits no dependency to them.
An actually missing module still yields the usual diagnostic.

## Consequences

Every check and report uses the same workspace policy with its configured Cargo target scope.
Teams can use selectors and per-reference directives inside that inventory. A per-call exclusion
API would add precedence and cache-key behavior, so the workspace file is the project-wide
mechanism for this release.
