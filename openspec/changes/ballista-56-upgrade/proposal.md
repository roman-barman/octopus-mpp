# Proposal

## Why

Ballista 56.0.0 was released on 2026-11-29, on DataFusion 56 and Arrow 60. The workspace pins 55.0.0, but the design of `v1-read-only-engine` describes Ballista's `main` as of 2026-11-06, which is newer than the 55.0.0 release of 2026-10-06: pipelined execution (tasks 5.4 and 5.7) and `adaptive_rules` do not exist in 55.0.0 and do exist in 56.0.0. Version 56 also fixes queries that returned wrong rows when a stage was split between tasks, such as some nested-loop joins and `UNION ALL` branches with a `LIMIT`.

The upgrade is cheapest now: no crate calls a Ballista or DataFusion API yet, so only manifests, the dependency policy, and documents change.

## What Changes

- Pin Ballista 56.0.0, DataFusion 56.0.0, Arrow 60.2.0, and `object_store` 0.14.2 in the workspace.
- **Remove the `deltalake` dependency for now.** Its newest release (1.1.2, with `deltalake-core` 1.1.5) requires DataFusion 55 and Arrow 59, so keeping it would put two versions of each in `Cargo.lock`. No code uses it. It returns with task 9.1 of `v1-read-only-engine`, on the first delta-rs release built for DataFusion 56. Delta Lake stays in the scope of v1.
- Remove the two ignored `quick-xml` vulnerabilities from `deny.toml`: `object_store` 0.14 uses the fixed `quick-xml` 0.41. Bring the list of tolerated duplicate crates in line with the new dependency tree.
- Move the pinned `cargo-deny` from 0.20.2 to 0.22.3 in CI and in the README install command, so that the `deny` gate runs the same version as the developer (owner decision, 2026-12-17).
- Update the version statements in `README.md`, `docs/architecture.md`, and the artifacts of `v1-read-only-engine`.
- Record the new engine set and the temporary absence of delta-rs in a new ADR.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

None. No specified behavior changes, so the change sets `skip_specs: true`. The "Dependency policy" requirement of `ci-quality-gates` stays as it is; this change only edits the configuration that implements it.

## Impact

- Files: `Cargo.toml`, `Cargo.lock`, `crates/octopus-catalog/Cargo.toml`, `deny.toml`, `.github/workflows/ci.yml`, `README.md`, `docs/architecture.md`, a new ADR, and `proposal.md`, `design.md`, `tasks.md` of `v1-read-only-engine`.
- No Rust source file is expected to change.
- Task group 9 of `v1-read-only-engine` gains a precondition: a delta-rs version built for DataFusion 56. The open question of design D8 (how Delta scans reach executors) stays open, and Ballista 56 adds a point to it: a scan leaf that Ballista does not know and that has several partitions needs a partition resolver as well as a codec, and the delta-rs leaf in question is not public (see `design.md`, Context).
- Ballista's scheduler-to-executor protocol version goes from 3 to 4. Nothing is deployed, so no cluster has to be migrated.
