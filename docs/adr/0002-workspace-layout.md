# ADR-0002: Workspace layout

- Status: accepted
- Date: 2026-11-06, amended before implementation on 2026-11-11 (the `octopus-codec` crate)
- Source: design D2 and D8 of the OpenSpec change `v1-read-only-engine` (`openspec/changes/v1-read-only-engine/design.md` until the change is archived, then under `openspec/changes/archive/`)

## Context

The project owner must be able to understand every line of octopus-mpp. The
code covers several unrelated concerns (configuration, object storage, the
catalog, authentication, sessions, the HTTP gateway, plan serialization) and
two processes that link very different amounts of it: the scheduler needs all
of it, the executor needs only what lets it run the plans the scheduler sends.

## Decision

One Cargo workspace with one crate per responsibility under `crates/`:

```
crates/
  octopus-config/      TOML + env configuration types for both processes
  octopus-storage/     object store registry for s3:// and file://
  octopus-codec/       plan codecs and the OctopusOptions config extension
  octopus-catalog/     persistent catalog, catalog/schema/table providers, DDL
  octopus-auth/        users, roles, tokens, authenticator, HTTP middleware
  octopus-session/     per-session DataFusion state, statement interception
  octopus-gateway/     HTTP API
  octopus-scheduler/   binary: wiring only
  octopus-executor/    binary: wiring only
```

The rules that keep the layout honest:

- **The binaries contain only wiring.** No crate depends on a binary crate.
  The one deliberate exception to "wiring only" is that `octopus-scheduler`
  also links `ballista-executor` to offer a `--standalone` mode.
- **`octopus-codec` is its own crate.** The plan codecs and the
  `OctopusOptions` config extension are what the scheduler and the executors
  must agree on over the wire. Both binaries install them, so they cannot live
  in `octopus-session` or `octopus-catalog` without dragging those crates into
  the executor. `octopus-codec` depends only on `octopus-config` and
  `octopus-storage` (owner decision, 2026-11-11). Design D8 drops the
  `octopus-storage` edge if task 9.2 shows the Delta codec does not need the
  storage options; that would be recorded in a new ADR.
- **The executor links only `octopus-config`, `octopus-storage`, and
  `octopus-codec`.** It never links the catalog, authentication, sessions, or
  the gateway: everything it executes arrives as a serialized plan.
- **Dependencies point one way.** The allowed edges between workspace crates
  are listed in the "Crate dependency direction" requirement of
  [`openspec/specs/ci-quality-gates/spec.md`](../../openspec/specs/ci-quality-gates/spec.md)
  and enforced by the `deps` CI gate.
- **Shared versions live in the root.** Dependency versions and lints are set
  once in `[workspace.dependencies]` and `[workspace.lints]`; crates inherit
  them.

## Consequences

- A reader can learn one crate at a time; the crate name says what it does and
  the dependency edges say what it may know about.
- The executor stays small and cannot reach catalog or user data by accident;
  the `deps` gate turns a forbidden edge into a red pull request.
- Adding a responsibility means adding a crate and a row to the edge table,
  which is a spec change and therefore a reviewed decision.
- More crates mean more manifests to keep in step; the shared workspace
  dependencies and lints keep that cost low.

## Alternatives considered

- **A single crate with modules.** Rejected: compile times grow with the whole
  engine, and module boundaries blur as soon as the gateway and catalog grow;
  nothing would stop the executor from linking the catalog.
- **Codecs inside `octopus-session`.** Rejected: the executor would have to
  link the session crate, and with it the catalog and authentication.
