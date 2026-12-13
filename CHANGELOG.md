# Changelog

All notable changes to ArchUnitRust are documented in this file. The project follows Semantic
Versioning; the `0.0.x` line deliberately signals that the public API is still experimental.

## [Unreleased]

## [1.0.0] - 2026-12-13

### Stable release

- Define the supported [1.x Rust API and report formats](docs/compatibility.md), with Rust 1.85 as the minimum toolchain.
- Add a [Cargo workspace quickstart](docs/index.md#cargo-workspace-quickstart) and an [upgrade guide from 0.0.4](docs/migration.md). Existing native architecture tests and documented constructor aliases remain supported.

### Changes to rule behavior

- Use a workspace-root `.archignore` to apply the same source exclusions to rules, metrics, and graph reports.
- Request fresh Rust source with `CheckOptions::with_fresh_graph(true)` for one check while other callers keep their cached graphs.
- Report dependencies reached through chained crate aliases, including qualified paths whose binding import is ignored.
- Apply the empty-selection guard to files actually assigned to a layer by first-match precedence.
- Report incomplete dependency analysis when a selected path crosses a module that could not be read or parsed. Keep any architecture violation already observed.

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
