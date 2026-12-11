# ADR 0028 — Make graph freshness local to one check

- **Status** Proposed
- **Tracking** [#108](https://github.com/dragonsec-ai/ArchUnitRust/issues/108)

## Context

The shared graph cache lets rules reuse syntax extraction. A long-lived caller that edits Rust
source needs a fresh result, and clearing the process-wide cache also affects unrelated callers.

## Decision

Keep snapshot reuse as the default in all runners. The key includes the discovered project,
workspace exclusions, and Cargo target options. A fluent check rediscovers metadata. A caller
with a retained `CargoProject` can rediscover it when metadata changes.

Allow a check to request fresh Rust source with `CheckOptions::with_fresh_graph(true)`. The call
reads and parses the selected source without consulting or updating shared graph entries. The
explicit whole-process clear APIs keep their behavior, including when a check requests both
options.

## Trade-off

The default keeps repeated checks cheap when source is stable. Checking file timestamps or
hashes on every cached call would add discovery work to that path, and a freshness policy based
only on timestamps would miss some edits. Callers that control source rewrites can request fresh
extraction where needed.

## Measurement

The opt-in `measure_graph_and_rule_reuse_on_ripgrep` test uses ripgrep 14.1.1 at
`4649aa9700619f94cf9c66876e9549d83420e16c`. The table shows medians of seven samples per
cache mode on Windows with Rust 1.100.1 in the unoptimized test profile. The samples shared
one process and ran after the initial extraction. Cold samples start with an empty graph cache,
and the timing excludes clearing it. The raw graph measurement reuses a discovered
`CargoProject`, while the fluent rule measurement includes Cargo discovery. Every sample checks
graph or violation equality against the baseline. These measurements have no timing threshold.

| Cache mode | Raw graph | Fluent rule |
| --- | ---: | ---: |
| Warm shared cache | 0.413 ms | 83.039 ms |
| Cold shared cache | 1857.168 ms | 1887.472 ms |
| Fresh extraction | 2006.111 ms | 1965.610 ms |

Set `ARCHUNIT_RIPGREP_ROOT` to the staged corpus root, then run `cargo test --locked --test
public_graph_cache measure_graph_and_rule_reuse_on_ripgrep -- --ignored --nocapture`.
