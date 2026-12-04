# ADR 0026 — Treat known gaps in selected source as incomplete dependency checks

- **Status** Proposed
- **Tracking** [#105](https://github.com/dragonsec-ai/ArchUnitRust/issues/105)

## Context

The graph preserves discovered files even when extraction cannot parse or read them. A dependency
rule used to pass when there were no forbidden edges in that partial graph, including when a file
selected by the rule could not be analyzed.

## Decision

Keep the partial graph and its diagnostics available for inspection. When a file dependency, cycle,
layer, slice dependency, or diagram check would pass, use the same source scope as the policy to
identify blocking diagnostics. File read and parse failures, missing or ambiguous modules, module
cycles, and invalid path attributes can block a pass. Ambiguous module candidates count as affected
source files in addition to the file where the ambiguity was detected.

Return a technical error with typed diagnostics when a blocking diagnostic applies. Keep observed
violations and empty-selection behavior. The syntax extractor may encounter unresolved or ambiguous
references during normal analysis, so those diagnostics remain advisory.

## Consequences

Checks can fail after upgrading when selected source has a known structural analysis gap. Callers
that need the available graph and every diagnostic can inspect the graph directly. The rule does not
re-parse source or change the cached extraction, and reports can continue to use partial data.
