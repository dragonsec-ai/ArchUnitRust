# Contributing to ArchUnitRust

ArchUnitRust follows the same issue-driven product plan as the other ArchUnitEverything ports, with
an intentionally sequential delivery workflow while the initial public surface is being formed.

Read [AGENTS.md](AGENTS.md), the [porting plan](docs/PORTING_PLAN.md), and the relevant issue before
changing code. Release maintainers must also follow [RELEASING.md](RELEASING.md).

## Workflow

1. Start from an up-to-date, clean `main`.
2. Work on one issue at a time. Do not leave another implementation pull request open.
3. Use a conventional branch name:
   - `feature/issue-<number>-<topic>` for product behavior;
   - `fix/issue-<number>-<topic>` for defects;
   - `chore/issue-<number>-<topic>` for tooling or maintenance;
   - `docs/issue-<number>-<topic>` for documentation.
4. Make small conventional commits such as `feat: add normalized graph edges` or
   `test: cover grouped use resolution`. Do not use agent- or tool-branded branch names.
5. Push the branch and open a pull request that links and closes the issue.
6. Wait for required checks, review the diff and test output, merge with a merge commit, and delete
   the remote branch.
7. Refresh local `main` before starting the next issue.

The branch and pull request are part of the engineering record even for a one-maintainer project.
Do not commit product changes directly to `main`.

## Quality bar

Add focused unit tests beside pure modules and at least one public-API integration test for new rule
behavior. Complete Cargo fixture projects belong under `tests/fixtures/`; avoid fixtures made from
isolated source strings when project or module behavior matters.

Run the gates available at the current stage. The final gate set is:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo test --doc
cargo doc --workspace --all-features --no-deps
cargo package --locked
```

Tests must be deterministic and independent of execution order. Public failures should assert the
useful diagnostic, not merely that some error occurred. Never use `unwrap` or `panic!` in library
code, and keep the crate free of unsafe code.

## CI review

Check `Rust CI gate` on the current pull-request run. The gate requires every job in this table
to succeed and reports the result of each. The ordinary CI workflow uses read-only permissions
and runs with the pull request's test merge commit when GitHub can create it.

| Check | Evidence |
| --- | --- |
| Format, lint, document, and package | Formatting, all-target Clippy, rustdoc with warnings denied, and standalone consumers of the same packaged crate on stable and Rust 1.85. Download `packaged-consumer` for the archive identity, compiler version, compatibility tests, and the passing, failing, and restored workspace controls. |
| Test on Ubuntu, Windows, and macOS | The full Cargo suite on each host. |
| Dogfood the public architecture API | The library's own architecture rules. |
| Build on Rust 1.85.0 | Every Cargo target and feature on the minimum supported compiler. |
| Rust test coverage | The pinned LLVM run retains a JSON report, a readable summary, and the instrumented test log in `rust-coverage`. Establish the hosted baseline before choosing a percentage threshold. |
| RustSec lockfile audit | `rustsec-audit` retains the advisory revision, the scanner control, and the project's scan. Vulnerabilities and yanked versions fail the job. |

For a fork run awaiting approval, review the proposed workflow and scripts before selecting
**Approve and run**. If the run tested an older base, update the pull-request branch from `main`
and use the new pull-request run. Compare its revision with the current test merge commit before
using the gate as review evidence. [Fork run approval](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/approve-runs-from-forks) · [Required check troubleshooting](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)

Prefer a dependency update for audit findings. Any proposed exception needs a maintainer-reviewed
advisory ID, affected versions, rationale, remediation issue, owner, and expiry date. An exception
must fail the audit at expiry. The scanner currently runs without exceptions.

## Pinned extraction canary

The [extraction canary workflow](.github/workflows/extraction-canary.yml) checks ripgrep 14.1.1 at
commit `4649aa9700619f94cf9c66876e9549d83420e16c`. It stages a disposable source archive, omitting
the upstream Cargo configuration and the Homebrew symlink. Only ArchUnitRust is built. Cargo
metadata reads the staged workspace and the analyzer treats its Rust files as static input.

The canary checks a real cross-crate import, qualified path references, and a feature-gated
reference under the conservative `cfg` union. Several references collapse to one file edge.
An unchanged native architecture rule accepts the logger, rejects one inserted dependency, and
accepts it after the staged copy is restored. The workflow retains source coordinates and the
test result as an artifact.

Run the workflow manually to replay the canary, or stage the archive as shown in the workflow and
set `ARCHUNIT_RIPGREP_ROOT` to that disposable directory. Then run
`cargo test --locked --offline --test public_extraction_canary -- --ignored --nocapture`.
The regular fixture suite covers renamed dependencies, library and binary roots, re-exports, local
aliases, literal `#[path]`, and ambiguous modules. Dependencies generated by macros or build
scripts remain outside the syntax analysis.

## Deliberate divergence

The sibling libraries are strong references, not specifications for unidiomatic Rust. If a change
diverges because Rust's module system, type system, ownership model, or testing conventions demand
it, explain the trade-off in the pull request. Add or supersede an ADR when the choice affects future
public behavior.
