# Design

## Context

See `proposal.md` for motivation. The facts below were checked on 2026-12-17.

- **Trial resolution.** In a scratch copy of `main` with the new pins and without `deltalake`, Cargo resolved one version each of `ballista-core` (56.0.0), `datafusion` (56.0.0), `arrow` (60.2.0), `object_store` (0.14.2), and `quick-xml` (0.41.0). `cargo deny check` passed after the `deny.toml` edits of D3, on version 0.20.2; 0.22.3 (D6) has not been tried on this tree. **The trial was not compiled**: the sandbox it ran in blocks the C linker. Task 1.1 is the first build.
- **delta-rs.** Its `main` is on DataFusion 56, Arrow 60, and `object_store` 0.14.2 and carries version 2.0.0, unreleased. The "Rust 2.0.0" milestone has 51 closed and 5 open items and no due date.
- **The v1 design against the 56.0.0 sources.** These statements of the `v1-read-only-engine` Context and of its D7 still hold: the `override_*` extension points, `adaptive_rules`, and `job_id_generator`; a public `ExecutorManager::clean_up_job_data`; the defaults of 300 s, 3600 s, and 604800 s with the sweep off; the 30-minute Flight SQL session lifetime; no `PollFlightInfo` and no cancellation; the seven job-level Prometheus metrics; pipelined mode needing push-staged scheduling and not retrying tasks.
- **Dedicated Flight SQL port (v1 task 6.4).** In 56.0.0 the public `SchedulerServer` implements `QueryBackend`, and `create_scheduler` and `BallistaFlightSqlService::new` are public. Task 6.4 of v1 still has to confirm by compiling that this is enough to serve Flight SQL on its own port.
- **Custom scan leaves (v1 D8).** When Ballista 56 splits a stage between tasks, it fails the job if the plan has a leaf it cannot restrict to a task's partitions, unless the embedder sets `SchedulerConfig::partition_sliceable_resolver`. delta-rs `main` plans metadata-only scans (such as `COUNT(*)`) as `DeltaScanMetaExec`, a leaf of its own. A physical codec alone may therefore not be enough for Delta. Whether a stage is split depends on the free task slots, so such a query can pass on an idle cluster and fail on a busy one.
- **Toolchain.** Ballista 56 needs Rust 1.95; `rust-toolchain.toml` pins 1.98.1.

## Goals / Non-Goals

**Goals:**
- One version of Ballista, DataFusion, Arrow, and `object_store` in `Cargo.lock`, with every quality gate green.
- A reader of the v1 artifacts sees which Ballista release they describe.

**Non-Goals:**
- Using APIs that are new in 56. The v1 tasks that need them adopt them.
- Deciding design D8 of `v1-read-only-engine`.
- Upgrading crates outside the engine set.

## Decisions

### D1. Upgrade now, without delta-rs

The engine set moves to 56 and `deltalake` leaves the workspace until task 9.1 of `v1-read-only-engine`, which already says "Add `deltalake` dependency". The crate is declared in `octopus-catalog` but no code uses it.

*Alternatives:*
- *Stay on 55 until delta-rs 2.0.0 is released.* Rejected: there is no release date, and the code of task groups 2 to 8 would be written against 55 and then ported.
- *Pin delta-rs to a git commit of its `main` now.* Rejected: an unreleased dependency that nothing uses, and a new allowed git source in `deny.toml`.

If delta-rs 2.0.0 is still unreleased when group 9 starts, the owner chooses between waiting and a git pin.

### D2. Exact pins, and no explicit `tracing` feature

The crates we name stay pinned with `=`, as before. `arrow` is 60.2.0, the version Ballista 56 itself requires (`^60.2.0`). `object_store` is 0.14.2, the minimum that Ballista and DataFusion 56 require and the version delta-rs `main` names, rather than the newer 0.14.3.

The `tracing` feature of `ballista-scheduler` is dropped from our list: in 55 the REST API did not compile without it, and in 56 `rest-api` enables it. The comment in `Cargo.toml` that explains the workaround goes with it.

### D3. `deny.toml` follows the new tree

- Remove the ignores `RUSTSEC-2026-0194` and `RUSTSEC-2026-0195` with their comment. The comment itself asks for this with the move to `object_store` 0.14.
- Remove the ten `skip` entries that no longer match: `alloc-no-stdlib`, `alloc-stdlib`, `block-buffer`, `brotli-decompressor`, `cpufeatures`, `itertools`, `md-5`, `reqwest`, `zstd`, `zstd-safe`.
- Add three entries for one new, unavoidable duplicate: `lock_api:<0.5`, `parking_lot:<0.13`, and `parking_lot_core:<0.10`. `tokio` and `object_store` use `parking_lot` 0.12; Ballista and DataFusion use 0.13.
- Correct the reasons of the remaining entries that name delta-rs, the delta kernel, or a crate that no longer pulls the old version. For example, `digest` 0.10 now comes only through `crc-fast`.

Some removed entries may return with delta-rs in group 9. They are added then, against the tree of that day.

### D4. A new ADR, numbered 0008

ADR-0001 stays valid, but it names version 55 and lists delta-rs in the set that is upgraded together. The new ADR records the 56 set, the temporary absence of delta-rs, and the condition for its return. Numbers 0003 to 0007 are already assigned to tasks of `v1-read-only-engine`, so this one is `0008-engine-set-56.md`. ADR-0001 is not edited.

### D5. Edit the v1 artifacts in place

`v1-read-only-engine` is still in progress, so its version statements are corrected where they stand. Completed task 1.3 is a record of what was done and keeps its text.

### D6. `cargo-deny` 0.22.3 in the same pull request

`CARGO_DENY_VERSION` in `ci.yml` and the README install command move to 0.22.3 together. The `deny.toml` edits of D3 are then checked once, on the version that stays. It needs Rust 1.95, which the pinned toolchain satisfies. The CI cache key contains the version, so the first run installs the new binary. The job name `deny` does not change, so the ruleset is not affected.

Between 0.20.2 and 0.22.3 the changelog lists new diagnostics and corrected reporting of `unsound` and `unmaintained` advisories, so new warnings are possible. `deny.toml` sets `unmaintained = "workspace"` itself, so the changed default of that field has no effect.

*Alternative:* a separate change for the tool. Rejected: both edits concern the same gate, and `deny.toml` would be verified twice.

## Risks / Trade-offs

- [The set resolves but does not compile, or a gate fails on it] → Task 1.1 builds before anything else is edited. If a fix needs more than manifests, stop and tell the owner.
- [delta-rs 2.0.0 is late or changes `DeltaScanNext`] → Only group 9 depends on it, and it already starts with an owner decision. Task 1.5 adds the version check to that stop.
- [A `.0` release has regressions] → The integration suite of v1 does not exist yet, so this upgrade cannot test query results. TPC-H verification (tasks 5.3 and 5.4 of v1) will run on 56 from the start.
- [`deny` again accepts something it should not] → Every new `skip` entry names the crates that cause it, and the two vulnerability ignores are gone.

## Migration Plan

The planning artifacts land in one `spec/` pull request and the implementation in one `chore/` pull request. Rollback is a revert of the implementation commits; there is no deployed cluster and no stored data.
