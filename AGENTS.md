# Engineering Rules for `yt-rs` (`/gravitas` + `/ponytail` + `/karpathy`)

Follow these rules strictly on every step of development, testing, and compilation inside `yt-rs/`:

## 0. Continuity & Audit Log (Mandatory First & Last Action)
- **Read [PROGRESS.md](PROGRESS.md) and [ARCHITECTURE.md](ARCHITECTURE.md) first:** Before planning, editing, or building in `yt-rs/`, understand the locked module boundaries, invariants, and current phase.
- **Update [PROGRESS.md](PROGRESS.md) on every change:** Record every edit, dependency change, phase transition, and post-edit verification result before concluding.

## 1. Workspace & Reference Repo Boundaries
- **Standalone target:** `yt-rs` is a standalone `[workspace]` package (`d:\Bot\ytm-rs\yt-rs\Cargo.toml`). Target only `yt-rs/` for builds, tests, binaries, and docs.
- **Read-only reference:** The upstream `ytm-rs` codebase is mirrored read-only in [reference/](reference/) (and `../` locally) as an architectural reference. Never modify `reference/` (or `../`) or compile it into `yt-rs`'s Cargo workspace.
- **License boundary:** [reference/LICENSE](reference/LICENSE) (`../`) is `GPL-3.0-only`. Study architectural ideas only; never copy or translate source code from `reference/` or `../`.

## 2. Discipline (`/gravitas` + `/ponytail` + `/karpathy`)
- **Ground before mutating:** Read target files, callers, and existing tests before changing code. Clarify ambiguity and surface tradeoffs upfront.
- **Simplicity first (YAGNI):** Reuse `std`, OS capabilities, or existing dependencies/helpers before adding crates, traits, or abstractions. Keep surgical diffs; delete dead code.
- **Document ceilings:** Annotate deliberate simplifications with `// ponytail: <ceiling>; upgrade when <condition>`.

## 3. Verification Gates & Reporting
After the final edit of every step (never rely on stale runs or compile-only checks):
1. `cargo fmt --check` passes cleanly.
2. `cargo clippy --locked --all-targets -- -D warnings` passes with zero warnings.
3. `cargo test --locked` passes with zero failures or skipped/relaxed assertions.
4. Run the built binary against real runtime flows (`--probe`, `YT_ROUTE`, or interactive UI) and report exact observed counts, metrics, and any untested edges.
5. Never exact-retry a failed command without changing diagnosis, inputs, or strategy.
6. End verification summaries with `VERDICT: PASS` or `VERDICT: FAIL`.

## 4. Documentation Index (Keep Single-Source, Non-Duplicated)
- [ARCHITECTURE.md](ARCHITECTURE.md) — module map, dependency DAG, ownership, and threading.
- [PROGRESS.md](PROGRESS.md) — completed phases/steps and verification ledger.
- [ROADMAP.md](ROADMAP.md) — upcoming phases.
- [REFERENCE_ANALYSIS.md](REFERENCE_ANALYSIS.md) — findings from `../` (`ytm-rs`).
- [BENCHMARKS.md](BENCHMARKS.md) — reproducible performance baselines and measurements.
- [KNOWN_ISSUES.md](KNOWN_ISSUES.md) — current bugs, security risks, and technical debt.
