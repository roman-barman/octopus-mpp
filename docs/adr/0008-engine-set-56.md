# ADR-0008: Engine set 56, without delta-rs for now

- Status: accepted
- Date: 2026-12-18
- Source: design D1 and D4 of the OpenSpec change `ballista-56-upgrade` (`openspec/changes/ballista-56-upgrade/design.md` until the change is archived, then under `openspec/changes/archive/`)

## Context

[ADR-0001](0001-ballista-as-dependency.md) pins Ballista, DataFusion, Arrow,
and delta-rs to exact versions and upgrades them together. It was written for
Ballista 55. Ballista 56.0.0 was released on 2026-11-29, on DataFusion 56 and
Arrow 60. It has pipelined execution and the `adaptive_rules` extension point,
which the v1 design relies on and 55.0.0 does not have, and it fixes queries
that returned wrong rows when a stage was split between tasks.

delta-rs has no release for DataFusion 56: the newest, 1.1.2, requires
DataFusion 55 and Arrow 59. Keeping it would put two versions of each in
`Cargo.lock`. No code uses it yet; the first that does is task 9.1 of
`v1-read-only-engine`.

## Decision

- The engine set is Ballista 56.0.0, DataFusion 56.0.0, Arrow 60.2.0, and
  `object_store` 0.14.2, pinned exactly in the workspace `Cargo.toml`.
- The `deltalake` dependency is removed (owner decision, 2026-12-17). It
  returns with task 9.1 of `v1-read-only-engine`, on the first delta-rs release
  built for DataFusion 56. If there is none when that task group starts, the
  owner chooses between waiting and a git pin.
- From then on delta-rs is again part of the set that is upgraded together.

The rest of ADR-0001 stays in force. Delta Lake stays in the scope of v1.

## Consequences

- The code of v1 is written against Ballista 56 from the start instead of being
  ported later.
- `Cargo.lock` holds one version of each engine crate, and the two tolerated
  `quick-xml` vulnerabilities are gone with `object_store` 0.13.
- Until delta-rs returns, nothing checks that it fits the rest of the set, so
  task group 9 starts with that check.

## Alternatives considered

- **Stay on 55 until delta-rs supports 56.** Rejected: its release has no date,
  and the code written until then would have to be ported.
- **Pin delta-rs to a git commit now.** Rejected: an unreleased dependency that
  nothing uses, and a new allowed git source.
