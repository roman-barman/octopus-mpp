# Architecture

This document describes how octopus-mpp is put together: which processes run,
which crates they are built from, which ports they serve, and how a query
travels from a client to the executors and back. It is the entry point for a
reader of the code; the decisions behind it are recorded as ADRs in
[`adr/`](adr/), and the full v1 design is `design.md` of the OpenSpec change
`v1-read-only-engine` (under `openspec/changes/`, and under
`openspec/changes/archive/` once the change is archived).

This is a skeleton written before the engine code exists. Sections marked
*placeholder* are filled in by the tasks that build the parts they describe.

## Components

octopus-mpp is two processes built on [Ballista](https://datafusion.apache.org/ballista/)
56, which is used as a dependency, not a fork ([ADR-0001](adr/0001-ballista-as-dependency.md)).

- **`octopus-scheduler`** embeds the Ballista scheduler and adds what Ballista
  does not have: the persistent catalog, authentication, the Flight SQL
  endpoint on its own port, and the HTTP gateway. It plans every query.
- **`octopus-executor`** embeds the Ballista executor with the same storage
  configuration and plan codecs, so any executor can run a Parquet scan. How
  Delta scans reach executors is an open decision, taken at the start of task
  group 9 (design D8, Open Questions).

The code is a Cargo workspace of nine crates, one responsibility each
([ADR-0002](adr/0002-workspace-layout.md)):

| Crate | Responsibility |
|---|---|
| `octopus-config` | TOML and environment configuration types for both processes; validation and secret redaction |
| `octopus-storage` | the object store registry for `s3://` (any S3-compatible storage) and `file://`, built from configuration |
| `octopus-codec` | what the scheduler and the executors must agree on over the wire: the plan codecs and the `OctopusOptions` config extension |
| `octopus-catalog` | the persistent catalog (SQLite), DataFusion catalog and schema providers, table providers for Parquet and Delta, DDL handling |
| `octopus-auth` | users and roles, password verification, the token store, the Flight SQL authenticator and HTTP middleware |
| `octopus-session` | builds a DataFusion session per client session with our catalog, storage, and options; intercepts DDL and session statements |
| `octopus-gateway` | the HTTP API: statements, paged results, catalog endpoints, monitoring passthrough |
| `octopus-scheduler` | binary: wiring only |
| `octopus-executor` | binary: wiring only; links only `octopus-config`, `octopus-storage`, and `octopus-codec` |

Which crate may depend on which is enforced by the `deps` CI gate; the allowed
edges are listed in the "Crate dependency direction" requirement of
[`openspec/specs/ci-quality-gates/spec.md`](../openspec/specs/ci-quality-gates/spec.md).

```
clients (DataGrip / ADBC / curl)
        │ Flight SQL (gRPC)        │ HTTP /v1, /api, /ui
        ▼                          ▼
┌───────────────────────── octopus-scheduler ─────────────────────────┐
│  auth · sessions · catalog (SQLite) · gateway · Ballista scheduler  │
└──────────────────────────────────┬──────────────────────────────────┘
                                   │ cluster-internal gRPC
                 ┌─────────────────┴─────────────────┐
                 ▼                                   ▼
         octopus-executor                     octopus-executor
   (Ballista executor + storage + codecs)
                 │                                   │
                 └────────── S3 / SeaweedFS ─────────┘
                        Parquet · Delta Lake
```

## Ports

This is the target layout of v1. The scheduler serves three ports, the
executor serves its own Ballista ports and a health port. Only the
client-facing ports are published outside the cluster network.

| Process | Port (config key) | Default | Protocol | Audience |
|---|---|---|---|---|
| scheduler | `cluster.bind_port` | 50050 | Ballista gRPC (executor API) | executors only |
| scheduler | `flight_sql.bind_port` | 50060 | Arrow Flight SQL (gRPC) | clients |
| scheduler | `http.bind_port` | 8080 | HTTP: `/v1/*`, `/api/*`, `/ui`, `/metrics`, probes | clients, operators |
| executor | `cluster.bind_port` | 50051 | Arrow Flight (shuffle and result data) | scheduler and other executors |
| executor | `cluster.bind_grpc_port` | 50052 | Ballista gRPC (tasks) | scheduler |
| executor | `cluster.bind_health_port` | 50053 | HTTP: `/healthz`, `/readyz` | orchestrator |

Ballista mounts its Flight SQL service on the cluster port; octopus-mpp serves
it on a separate port instead and refuses client RPCs on the cluster port, so
the cluster port carries executor traffic only (design D3). Two things are not
there yet. Whether both can be built from public Ballista items is checked in
task 6.4; if not, they become upstream items D12-a and D12-f. Until task group
6 lands, the `--standalone` mode and the development Compose override
(`compose.dev.yml`) use Ballista's built-in, unauthenticated Flight SQL on the
cluster port, and the override publishes that port on localhost. Every key that
exists and its default is listed in the [operations guide](operations.md).

## Query lifecycle

*Placeholder.* Filled in by task 11.3: the path of one query from the client
through authentication, the session, the planner, the Ballista scheduler, and
the executors, back to the client, with the code that handles each step.

## Ballista and DataFusion extension points

*Placeholder.* Every Ballista or DataFusion trait or hook that octopus-mpp
implements or installs is listed here with the reason, as the project rules
require. Each task that adds one adds its row; task 11.3 verifies that the list
matches the code.

| Extension point | Implemented in | Why |
|---|---|---|
| `ObjectStoreRegistry` (DataFusion) | `octopus-storage`, `StorageRegistry` | builds the store of an `s3://` bucket on first use from `[storage.s3]`, so that credentials come from the process and never from SQL, and chooses their source once, at process start; DataFusion's default registry knows only `file://` |
| `LogicalExtensionCodec` (DataFusion) | `octopus-codec`, `OctopusLogicalCodec` | the place where Delta Lake tables join the logical plans on the wire (task 9.2); until then it passes every call to Ballista's codec |
| `PhysicalExtensionCodec` (DataFusion) | `octopus-codec`, `OctopusPhysicalCodec` | the same for the physical plans that the scheduler sends to the executors |
| `ConfigExtension`, `ExtensionOptions` (DataFusion) | `octopus-codec`, `OctopusOptions` | registers `octopus.user`, `octopus.role`, and `octopus.query_timeout`; Ballista drops a session option whose namespace the receiving process does not know |
| `RuntimeProducer` (Ballista) | `octopus-executor`, `shared_runtime_producer` | gives every session the one `RuntimeEnv` of the process, with our object stores and spill directory; Ballista's own producer builds a new runtime per call, which would empty the footer cache for each request with tasks (design D7) |
| `ConfigProducer` (Ballista) | `octopus-executor`, `settings` | registers `OctopusOptions` in the empty session configuration into which the executor decodes the options of a task |
| `override_logical_codec`, `override_physical_codec` (Ballista's `ExecutorProcessConfig`) | `octopus-executor`, `settings` | installs our two codecs |
| `ExecutorHealth` (Ballista) | `octopus-executor`, `process` | shares the heartbeat state with our `/readyz` |

## Decisions

| ADR | Title |
|---|---|
| [0001](adr/0001-ballista-as-dependency.md) | Ballista as a dependency |
| [0002](adr/0002-workspace-layout.md) | Workspace layout |
| [0003](adr/0003-config-and-storage.md) | Configuration and storage |
| [0008](adr/0008-engine-set-56.md) | Engine set 56, without delta-rs for now |
