# ADR-0001: Ballista as a dependency

- Status: accepted
- Date: 2026-11-06
- Source: design D1 of the OpenSpec change `v1-read-only-engine` (`openspec/changes/v1-read-only-engine/design.md` until the change is archived, then under `openspec/changes/archive/`)

## Context

octopus-mpp needs a distributed scheduler and executor: query planning split
into stages, shuffle between executors, adaptive query execution, task retries,
and cluster membership. Apache DataFusion Ballista 55 provides all of this in
Rust, on DataFusion 55 and Arrow 59, together with public extension points
(`SchedulerConfig::override_*`, the executor's `ExecutorProcessConfig`
producers, the `QueryBackend` and `Authenticator` traits of its Flight SQL
service). It is a toolkit, not a product: it has no persistent catalog, no
authentication, and gaps in its Flight SQL frontend.

Ballista releases a new major version with every DataFusion major, roughly
every two months, and each one requires matching DataFusion and Arrow majors.

## Decision

Use the Ballista crates from crates.io as ordinary dependencies, pinned to one
exact version in the workspace `Cargo.toml` together with DataFusion, Arrow,
and delta-rs, and upgraded together in a dedicated change. Build every
octopus-mpp feature (catalog, authentication, sessions, gateway, Delta wiring,
configuration) in our own crates through Ballista's public extension points.

When something can only be done inside Ballista or DataFusion, it is an
*upstream item*. Before any work on it, the demand upstream is researched and
presented to the project owner, who decides whether to pursue it. Only with
the owner's approval is the change aligned with the maintainers, implemented
on a pinned branch under our control, reviewed by the owner, and proposed
upstream. Until it is merged and released, `Cargo.toml` pins that branch.
Items upstream does not want stay as local patches, listed in
`docs/upstream-patches.md` (created with the first such patch) and rebased on
each Ballista release. The items known at design time are listed in design
D12 of the same change (see Source).

## Consequences

- The distributed engine is maintained upstream; our code stays the thin
  product layer around it, small enough for one person to read.
- Every Ballista upgrade is a coordinated bump of Ballista, DataFusion, Arrow,
  and delta-rs; the `deny` gate rejects a second version of any of them in
  `Cargo.lock`.
- Features that need Ballista internals wait for owner approval and live on a
  pinned branch, which must be rebased on each release until merged.
- Ballista's native client protocol is not a supported client of octopus-mpp:
  clients use Flight SQL or HTTP.

## Alternatives considered

- **A permanent fork of Ballista.** Rejected: merging a new major every
  DataFusion release would consume the whole maintenance budget.
- **DataFusion Distributed.** Rejected: a library without a scheduler, cluster
  state, or fault tolerance; we would rebuild Ballista.
