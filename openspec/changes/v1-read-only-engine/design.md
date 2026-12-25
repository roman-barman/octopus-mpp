# Design

## Context

See `proposal.md` for motivation. This section records only the facts about the starting point that shape the design.

- **Greenfield repository.** Nothing exists yet except OpenSpec scaffolding.
- **Ballista 56 (DataFusion 56, Arrow 60)** is the base. Observed state of `apache/datafusion-ballista` at release 56.0.0:
  - Crates: `ballista-core`, `ballista-scheduler`, `ballista-executor`, `ballista` (the client), `ballista-flight-sql`, `ballista-history`, `ballista-result-service`, `ballista-api-types`.
  - Scheduler extension points (`SchedulerConfig`): `override_session_builder`, `override_config_producer`, `override_logical_codec`, `override_physical_codec`, `override_flight_sql_authenticator`, `adaptive_rules`, `job_id_generator`, `partition_sliceable_resolver`. Executor extension points (`ExecutorProcessConfig`): function registry, runtime producer, config producer, codecs.
  - Flight SQL frontend exists (`BallistaFlightSqlService` over a public `QueryBackend` trait with `session`, `close_session`, `execute`; pluggable `Authenticator` returning an `Identity` per request) but: is mounted on the **same gRPC port** as the executor-facing scheduler API (`flight_sql: bool`, no separate address); has **no** `PollFlightInfo`, **no** cancellation, **no** parameter binding; result tickets carry executor addresses that are **not validated**; unauthenticated clients share one anonymous session; sessions and their catalogs are in-memory and expire after 30 minutes idle.
  - Cluster state has one backend: in-memory. Catalog state per session only.
  - REST monitoring API (`/api/*`, OpenAPI, including `/api/job/{id}/stages`), Web TUI (hosted, talks to REST via CORS), history server (JSON Lines event log, separate process), `/healthz`, `/readyz`, graceful shutdown, protocol-version check all exist. Prometheus metrics (`scheduler/src/metrics/prometheus.rs`) are **job-level only**: `job_submitted_total`, `job_completed_total`, `job_failed_total`, `job_cancelled_total`, `job_exec_time_seconds`, `planning_time_ms`, `pending_task_queue_size`. There are no per-executor series and no labels.
  - Staged execution (default, AQE on) and pipelined execution (experimental, needs push-staged scheduling, no AQE, no retries).
  - `ballista-core::object_store` provides an S3-capable `ObjectStoreRegistry` driven by SQL `SET` options; it is an example pattern, not a requirement to reuse.
- **delta-rs 1.1** (`deltalake` 1.1.x, `deltalake-core` 1.1.4) is the version examined for this design. It targets DataFusion 55 / Arrow 59 / `object_store` 0.13, so it cannot be used with Ballista 56: task group 9 needs a release built for DataFusion 56, and `deltalake` is not a dependency until then (ADR-0008). It ships a DataFusion `TableProvider` (`DeltaScanNext`, built with `DeltaTable::table_provider()`) and `DeltaLogicalCodec`, which serializes that provider. It has no physical codec for the `DeltaScanExec` that the provider plans: `DeltaPhysicalCodec` is deprecated and handles only the retired physical `DeltaScan` wrapper, and `DeltaScanExec` has private fields, so no codec can be written outside the crate (upstream issue delta-io/delta-rs#4171). Shipping Delta scans to executors through Ballista's plan serialization is therefore an open question (D8).
- **Custom scan leaves in Ballista 56.** When Ballista splits a stage between tasks, it fails the job if the plan has a leaf with several partitions that it cannot restrict to a task's partitions, unless `partition_sliceable_resolver` handles that leaf. delta-rs `main` (2026-12-17) plans metadata-only scans such as `COUNT(*)` as a leaf of its own, `DeltaScanMetaExec`, which can get several partitions when DataFusion repartitions it. The type is `pub(crate)`, so our crates cannot write a resolver or a codec for it.
- **Constraints from the project owner:** Ballista stays a dependency (no fork); every upstream task and PR is agreed with and reviewed by the owner before it is opened; the owner must be able to understand all code; project artifacts are in English; the reference test environment is Docker Compose with scheduler and executors in separate containers.

## Goals / Non-Goals

**Goals:**
- A codebase where each crate has one job, every Ballista extension point we use is named and explained, and a reader can follow a query from client to executor through our code and the documented Ballista boundaries.
- Keep our code thin: product features (catalog, auth, gateway, Delta wiring, config) live in our crates; distributed execution stays in Ballista.
- Make upstream-dependent work explicit and isolated so that the project can progress on a pinned branch while upstream review happens.

**Non-Goals (design-level):**
- Replacing Ballista's scheduler internals, shuffle, or AQE.
- A custom UI, a custom cluster-state store, or multi-scheduler coordination.
- Performance work beyond sensible defaults; no benchmarking targets in this change.

## Decisions

### D1. Ballista as a dependency, upstream-first for internal gaps

Use the Ballista crates from crates.io (or a git pin on `apache/datafusion-ballista`) and build everything through public extension points. Changes that must land inside Ballista are listed in *D12* and are developed on a fork branch under our control **only** as a staging area for upstream PRs; `Cargo.toml` pins that branch until the PR merges and a release ships. Each such item is proposed to the owner first (scope, approach, diff) and opened upstream only after the owner's review.

*Alternatives:* permanent fork (rejected: Ballista ships a major every DataFusion major; merging that forever is the whole budget); DataFusion Distributed (rejected: library without scheduler, cluster state, or fault tolerance; we would rebuild Ballista).

### D2. Workspace layout

```
octopus-mpp/
  Cargo.toml                 workspace, shared [workspace.dependencies] pinned to Ballista 56.0.0
  crates/
    octopus-config/          TOML + env config types for both processes; redaction; validation
    octopus-storage/         ObjectStoreRegistry for s3:// and file://, built from config
    octopus-catalog/         CatalogStore trait, SQLite store, DataFusion CatalogProvider/SchemaProvider,
                             table providers factory (parquet, delta), DDL handling
    octopus-auth/            users/roles, Argon2id verification, token store, Ballista Authenticator,
                             axum middleware, role checks
    octopus-codec/           what scheduler and executor must agree on over the wire: OctopusLogicalCodec /
                             OctopusPhysicalCodec (Delta first, Ballista default as fallback) and the
                             OctopusOptions config extension; with config and storage, all the executor links
    octopus-session/         SessionBuilder: builds a DataFusion SessionState per session with our
                             catalog, storage, Ballista functions/optimizer rules, octopus.* options
    octopus-gateway/         axum HTTP API: statements, paging (JSON / Arrow IPC), catalog endpoints,
                             OpenAPI, monitoring passthrough
    octopus-scheduler/       binary: wires ballista-scheduler + flight-sql + gateway + auth + catalog + codec
    octopus-executor/        binary: wires ballista-executor + storage + codec
  deploy/compose/            docker-compose.yml, scheduler.toml, executor.toml, bucket bootstrap
  tests/integration/         Rust integration tests driving the Compose stand (Flight SQL + HTTP),
                             TPC-H generation, reference results
  docs/
    architecture.md          components, ports, query lifecycle diagram
    adr/                     one file per decision below (ADR-0001 ...)
    operations.md            configuration reference, running the stand
    clients.md               DataGrip, ADBC, curl recipes
    upstream-patches.md      every local patch on the pinned Ballista branch and its upstream status
```

One crate per responsibility, no crate depends on a binary crate, and the two binaries contain only wiring. This is the main instrument for the "understand all the code" goal. The one deliberate exception: `octopus-scheduler` also links `ballista-executor` for `--standalone` (D3), so the scheduler binary is heavier than pure wiring would need.

*Alternative:* a single crate with modules (rejected: compile times and blurred boundaries as soon as the gateway and catalog grow).

### D3. Two binaries, three scheduler ports

The scheduler process serves:

| Port (config key)            | Protocol                          | Audience          |
|------------------------------|-----------------------------------|-------------------|
| `cluster.bind_port` (50050)  | Ballista gRPC (executor API)      | executors only    |
| `flight_sql.bind_port` (50060) | Arrow Flight SQL (gRPC)         | clients           |
| `http.bind_port` (8080)      | HTTP: `/v1/*`, `/api/*`, `/metrics`, probes | clients, operators |

Ballista mounts Flight SQL on the cluster port. We instead construct `BallistaFlightSqlService` ourselves on a separate tonic server, backed by the scheduler's `QueryBackend` implementation. The trait is public; whether the scheduler's implementation of it is constructible from outside the crate is checked first in task 6.4, and only if it is not does the fix become an upstream item (*D12-a*) living on the pinned branch until merged. The cluster port is never published outside the cluster network; the Compose file only publishes the two client ports.

The cluster port also carries Ballista's native client RPCs (`ExecuteQuery`, `ExecuteQueryPush`, `CreateUpdateSession`, `GetJobStatus`, `CancelJob`, ...), which are unauthenticated. **The Ballista native client is not a supported client of octopus-mpp.** We build the cluster-port tonic server ourselves and add an interceptor that rejects every RPC except the executor-facing ones (`RegisterExecutor`, `HeartBeatFromExecutor`, `PollWork`, `UpdateTaskStatus`, `ExecutorStopped`) with `PERMISSION_DENIED`. Network isolation is defence in depth, not the only control. If the server cannot be assembled from public items, this becomes upstream item *D12-f*.

The executor process serves three ports, none of them published outside the cluster network: `cluster.bind_port` (50051, Arrow Flight: shuffle and result data, for the scheduler and other executors), `cluster.bind_grpc_port` (50052, Ballista gRPC: with the push-staged policy the scheduler connects to it to launch and cancel tasks; owner decision, 2026-12-24), and `cluster.bind_health_port` (50053, HTTP probes, D11). Ballista serves the first two without authentication, and the interceptor above covers only the scheduler's port, so for the executors network isolation is the only control. v1 accepts this (owner decision, 2026-12-24): whoever reaches these ports can run and cancel tasks, stop the executor, and read or delete result data, so `docs/security.md` states the isolation as a requirement on the deployment. *Alternative:* a shared secret or mTLS between the scheduler and the executors (not in v1: it widens the scope and may need changes in Ballista).

*Bootstrapping note (Phase 3 of tasks).* Before our Flight SQL port exists, the stand's smoke tests use Ballista's built-in Flight SQL on the cluster port through a `compose.dev.yml` override that publishes it on localhost. The production Compose file never does; the override is removed when Phase 6 lands.

Result data reaches clients **through the scheduler process** (Ballista's `advertise_flight_endpoint` pointed at our Flight SQL port, which also serves plain Flight `DoGet` for result tickets) so that clients never need executor access. A separate `ballista-result-service` is not used in v1; it can be added later for scale without changing client behavior.

### D4. Persistent catalog in SQLite behind a trait

`octopus-catalog` defines:

```rust
trait CatalogStore {            // sync, small, transactional
    fn list_schemas(&self) -> Result<Vec<SchemaDef>>;
    fn create_schema(&self, s: &SchemaDef) -> Result<()>;
    fn drop_schema(&self, name: &str, cascade: bool) -> Result<()>;
    fn list_tables(&self, schema: &str) -> Result<Vec<TableDef>>;
    fn get_table(&self, schema: &str, name: &str) -> Result<Option<TableDef>>;
    fn create_table(&self, t: &TableDef) -> Result<()>;
    fn update_table_schema(&self, schema: &str, name: &str, arrow: &Schema) -> Result<()>;
    fn drop_table(&self, schema: &str, name: &str) -> Result<()>;
}
struct TableDef { schema, name, format: Parquet | Delta, location: Url,
                  partition_columns: Vec<(String, DataType)>, options: BTreeMap<String,String>,
                  arrow_schema: Option<Schema> /* persisted for Parquet, None for Delta */ }
```

The v1 implementation is `SqliteCatalogStore` (`rusqlite`, bundled SQLite, single file under the scheduler data directory, WAL mode). A single catalog named `octopus` exists in v1; the three-level name is kept in the API so a second catalog or an external metastore adapter is additive.

An `OctopusCatalogProvider` implements DataFusion's `CatalogProvider`/`SchemaProvider` over the store and builds `TableProvider`s at planning time: `ListingTable` (DataFusion) for Parquet with the persisted schema (it lists the location on every query, so new files appear without caching tricks), `DeltaScanNext` (delta-rs) for Delta, **resolving the latest (or pinned) snapshot on every planning** so an external commit is visible to the very next query, as `table-catalog` and `delta-lake-source` promise. Only `TableDef` rows are cached (invalidated on DDL), never providers: a provider cache with a TTL would make the "next query sees the new commit" scenarios false for the length of the TTL. Because the catalog provider is shared, every session sees the same tables immediately.

DDL and session-scope statements are intercepted **before** DataFusion executes them: `octopus-session` inspects the parsed statement; `CREATE EXTERNAL TABLE`, `DROP TABLE`, `CREATE/DROP SCHEMA`, `ALTER TABLE ... REFRESH SCHEMA` are handled by `octopus-catalog` (schema inference, store write, cache invalidation) and never reach Ballista's per-session in-memory catalog. `USE <catalog>.<schema>` and `SET SCHEMA <schema>` are not executed by DataFusion either; `octopus-session` translates them into updates of the session's `datafusion.catalog.default_catalog`/`default_schema` options after checking the schema exists. Read statements pass through untouched.

*Alternatives:* JSON file (rejected: no transactions, awkward concurrent writes from HTTP and SQL); embedded KV such as `redb`/`sled` (rejected: SQLite is better understood and inspectable with standard tools); Postgres (deferred: becomes relevant only with multiple schedulers; the trait makes it a drop-in).

### D5. Object storage configuration

`octopus-storage` builds an `ObjectStoreRegistry` from `[storage.s3]` in the process configuration (endpoint, region, access key, secret key, session token, `path_style`, `allow_http`) and registers `file://` for local development. The same registry is installed in the scheduler's `RuntimeEnv` (planning, schema inference, Delta log reads) and in the executor's (scans). SQL `SET` of storage credentials is rejected (we do not install Ballista's `S3Options` config extension). delta-rs reads the Delta log through a store built by `octopus-storage`.

**delta-rs does not resolve storage settings itself.** Given a storage options map, delta-rs 1.1 fills every key the map lacks from the `AWS_*` environment, endpoint and session token included, and can fall back to the AWS SDK's own credential chain. That breaks the rules below. So the scheduler hands it a finished store (`DeltaTableBuilder::with_storage_backend`); task 9.1 checks this on the release for DataFusion 56. Where D8 speaks of the `[storage.s3]` options for the codec, the same rule holds: they build the store through `octopus-storage` and are never passed to delta-rs as a map, so no credentials travel inside plan bytes either.

**Where credentials come from (owner decision, 2026-12-18).** The keys of `[storage.s3]` win. Without them the process environment is asked: the standard `AWS_*` credential variables (static keys, web identity, container credentials) and, against AWS itself, the instance metadata service. No other `AWS_*` variable is read, so the environment cannot change the endpoint or the region. With a custom `endpoint` the metadata service is not asked: the process refuses to start when neither the configuration nor the environment has a credential source, because the request to the metadata address would otherwise fail late and with an error that says nothing about the missing keys. The price is that an instance role does not work together with a custom `endpoint`, not even one that belongs to AWS.

Each environment source is a set of variables: `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY` (`AWS_SESSION_TOKEN` is optional); `AWS_WEB_IDENTITY_TOKEN_FILE` and `AWS_ROLE_ARN` (`AWS_ROLE_SESSION_NAME` is optional); `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI` alone, or `AWS_CONTAINER_CREDENTIALS_FULL_URI` and `AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE`. The first one in this order with any required variable set is used and must be complete; otherwise the process refuses to start and names the missing variable, with a custom `endpoint` or without. A variable that is empty or not Unicode counts as not set (Compose passes on a variable the host does not have as an empty one); a value with stray whitespace or a control character is refused. `AWS_ACCESS_KEY_ID` and `AWS_SESSION_TOKEN` must be printable ASCII (owner decision, 2026-12-20), because `object_store` puts them into a request header and panics on any other character when it signs. `octopus-config` holds `access_key_id`, `session_token`, and `region` of `[storage.s3]` to the same rule; the secret key is never sent and the path of a token file may hold any text, so neither is restricted to ASCII. All this applies only when `[storage.s3]` exists: a process that reads only `file://` does not look at these variables. Each binary builds the registry once, before it opens a port or registers with the scheduler, and shares it with every session and task, so that a refusal stops the process and not a query. `object_store` would silently go on to the instance metadata service for an incomplete web identity or container set, and so run under another identity. Web identity always exchanges its token at Amazon's STS, since `[storage.s3]` has no key for another one; a store with an STS of its own needs static keys.

An `endpoint` with a user or password in it is refused too, since the endpoint is not treated as a secret and would show in `Debug` output.

**The reference S3 server is SeaweedFS (owner decision, 2026-12-18).** The stand and the integration tests use the image `chrislusf/seaweedfs` pinned to a version (4.58 passed the storage test of task 2.2). MinIO, the first choice, no longer publishes community images: they are gone from Docker Hub, and quay.io refuses anonymous pulls. The stand configures a key pair on the server, because SeaweedFS without one accepts every request, whatever its signature (checked on 4.58). The engine itself depends on no particular server.

*Alternative:* Ballista's `CustomObjectStoreRegistry` driven by `SET` (rejected: credentials in SQL are a security and auditing problem and are per-session, not per-cluster).

### D6. Sessions and authentication

- `octopus-auth` holds `Users` (from config: name, Argon2id hash, role), a `TokenStore` (random 256-bit opaque tokens → `SessionInfo { user, role, session_id, last_seen }`, idle TTL from config), and two adapters: an implementation of `ballista_flight_sql::Authenticator` (Basic credentials in the handshake → token) and an axum middleware (Basic or Bearer). Both adapters resolve to the same `SessionInfo`, which is how one token works on both protocols.
- **Argon2id cost.** Verifying an Argon2id hash takes tens of milliseconds by design. Basic-authenticated HTTP clients (`curl -u`, the browser prompt for `/ui`) present credentials on every request, so `octopus-auth` keeps a small cache of recently verified credentials (key: SHA-256 of `user:password`, value: expiry; TTL a few minutes, bounded size) and bounds concurrent verifications with a semaphore so that a flood of wrong passwords degrades login latency rather than starving query threads. Token clients never hit Argon2id after login.
- One Ballista session per token. The `SessionBuilder` (`octopus-session`) creates a `SessionState` carrying `octopus.user`, `octopus.role`, `octopus.query_timeout`, the shared catalog provider, and the storage registry. The codecs are not session state; the binaries install them (D8).
- **HTTP sessions.** `POST /v1/login` with Basic credentials returns a token; token clients get a private session exactly like Flight SQL clients. A request that carries Basic credentials instead of a token is served from an *implicit session*: one per username, created on first use, idle-expired like any other, so `curl -u` works without a login step. The `session` object in a `POST /v1/statement` body applies `SET`-style options to that statement only.
- **Ownership.** Two different scopes, deliberately: *session* state (`SET` options, current schema, prepared statements, Flight result tickets) is private to the session; *statements* (HTTP handles and jobs) are owned by the **user**. A user may fetch, list, or cancel their own statements from any of their sessions; admins may do so for everyone. This is what makes the ticket-replay test per-session and the reader-cancel test per-user.
- Role checks live in `octopus-session` for DDL (statement inspection) and in `octopus-gateway` for HTTP routes.
- **Attribution.** Every Ballista job carries the `session_id` it was submitted under, and our `TokenStore` maps `session_id → user`. That join is the source of truth for the `user` and `protocol` fields in `/api` and `/v1/statements` (D11): no hook into `BallistaFlightSqlService` is needed to learn which user submitted a Flight SQL job. The gateway additionally keeps `StatementHandle`s for HTTP statements (`job_id`, `sql`, cursor), because HTTP needs paging state that Flight SQL does not.
- Ticket binding (*access-control*): tickets handed to clients are wrapped by us: `{ session_id, inner_ticket }` encrypted/MAC'd with a key generated at scheduler start (tickets are not meant to survive a restart; a restart fails all in-flight queries anyway); `DoGet` on the client port unwraps, checks the session, and forwards only to executors present in the scheduler's executor registry. Whether this can be done entirely in our wrapper or needs an upstream hook depends on how much of the ticket path is public; see *D12-c*.

*Alternatives:* a reverse proxy for authentication (rejected: adds a component and still leaves tickets unverified); JWT (deferred: opaque tokens are simpler and revocable; JWT/OIDC can be a later authenticator).

### D7. HTTP gateway calls the backend in-process

`octopus-gateway` is an axum router inside the scheduler process. It does **not** speak Flight SQL to itself; it calls the same `QueryBackend`/session machinery the Flight SQL service uses. Statement lifecycle:

1. `POST /v1/statement` → **parse synchronously** (a syntax error is HTTP 400 and creates nothing), then create `StatementHandle { id, session, state }` and plan and submit **asynchronously**, returning 202 with `nextUri` at once. Planning may list S3 prefixes or load a Delta log, so planning errors (unknown table, type error) surface as state `FAILED` on the first fetch, not as a 400.
2. `GET /v1/statement/{id}/{page}` → if the job is not finished, return current state with no rows and a `nextUri` pointing at the **same** page number (clients poll it); once finished, stream result partitions in order, slicing into pages of `http.page_rows` rows; JSON encoding per the spec, or Arrow IPC when requested. Pages are addressed by sequence number. **Retention:** results are not buffered whole in the scheduler; the handle keeps a cursor into the result stream plus the last served page, so re-fetching the current page (a retry) is idempotent, fetching the next page advances, and fetching an older page returns HTTP 410 Gone. Memory per handle is bounded by one page.
3. `DELETE` cancels via the backend; an idle sweeper cancels and drops handles not touched for `http.statement_idle_timeout_secs`.

**Staged mode only (owner decision, 2026-12-18).** The gateway rejects a query with HTTP 400 when the execution mode in effect for it is not staged, whether the mode comes from the session (a token is shared with Flight SQL, D6) or from the request's `session` object. Planning is asynchronous and Ballista reads the mode again when the job is submitted, so the gateway copies the session state at `POST` (`SessionContext::new_with_state`, with the `session` object applied) and uses that copy for the check, planning, and submission; a later `SET` in the session cannot change a query that was accepted. Session statements (`SET`, `SET SCHEMA`, `USE`, `SHOW`, `DESCRIBE`) and catalog DDL never become a Ballista job and run in any mode; the parsed statement decides this at `POST`, and everything else counts as a query. `SET`, `SET SCHEMA`, and `USE` are applied before the 202 is sent, so that a client can switch back and go on; DDL runs asynchronously, because schema inference reads S3. `RESET` is not a way back: DataFusion 56 resets only `datafusion.*` keys. The entries of the `session` object go through the same check as `SET` (D5, D9) before they are applied, otherwise a reader could send `octopus.role = admin` with a `DROP TABLE`.

**Statements that run on the scheduler.** `SHOW`, `DESCRIBE`, and queries that read only `information_schema` cannot be shipped to executors. Ballista's Flight SQL service keeps them on the scheduler with a private function (`disposition`), and `QueryBackend::execute` does not check, so the gateway classifies the plan itself before it submits.

**Why pipelined results do not fit.** In Ballista 56.0.0 a pipelined job serves its result while it runs: a result too large for the output queues stalls and the job fails when nobody reads it, and a small one finishes with its locations only in `pipelined_output_locations`, so this lifecycle would return it as empty without an error. *Alternative:* reading the result as soon as its locations are known (rejected for v1: rows would be served before the query has succeeded, and a slow HTTP client would hold back the executors). It can be added later without breaking clients.

Result partitions are Arrow IPC files in each executor's `work_dir` (`<job_id>/<stage_id>/<partition>/data-<task>.arrow`), and the scheduler streams them from the executors on demand; it never buffers a whole result. The defaults below are octopus-mpp's and override those of Ballista 56.0.0 (300 s retention, 3600 s job state, a 604800 s TTL sweep that is off). (1) **Retention:** `cluster.result_retention_secs` (default 1800) is the upper bound. The scheduler passes it plus a margin of `2 × http.page_fetch_timeout_secs` to Ballista as `finished_job_data_clean_up_interval_seconds` (result files are removed that long after a successful job) and as `finished_job_state_clean_up_interval_seconds` raised to at least 3600 (the scheduler must still know where the partitions are while files exist); the margin keeps Ballista's timer, which starts when it handles the job's success, from firing before the gateway's own deadline below, and lets a page that starts just before that deadline finish: fetching one page from the executors is bounded by `http.page_fetch_timeout_secs` (default 30), after which the request fails with an error naming the executor it was waiting for. For HTTP the gateway enforces the bound itself instead of relying on file removal, which is asynchronous and does not stop a partition stream that is already open: the handle records when the job finished, taken from Ballista's job `end_time` (set before Ballista starts its clean-up timer, so the gateway's deadline always comes first), and a request for a page not yet served after `finished_at + cluster.result_retention_secs` gets HTTP 410 with a retention message, while a retry of the current page is still answered from the handle. `octopus-config` rejects a scheduler configuration where `http.statement_idle_timeout_secs >= cluster.result_retention_secs`. A client that keeps reading but needs longer than the retention loses the rest; the operations guide states this. Flight SQL has no handle, so in v1 its results rely on file removal alone. (2) **Early release:** when an HTTP statement of a successfully finished job is read to its last page, deleted, or dropped by the idle sweeper, the gateway calls Ballista's public `ExecutorManager::clean_up_job_data` so the files go away at once; the release is asynchronous, and an executor that is not reachable at that moment keeps its files until the safety net. Cancelled and failed jobs are not released by us: Ballista already removes their data, and a second, unordered removal could run before task cancellation reaches the executor and leave files behind. (3) **Safety net:** executors run Ballista's TTL sweep of `work_dir` (`job_data_ttl_secs`, default 86400; `job_data_cleanup_interval_secs`, default 3600), which removes what (1) and (2) missed after a scheduler restart or a lost clean-up RPC; with the sweep on, Ballista also empties `work_dir` when the executor shuts down, so a result lives no longer than the executors that hold its partitions (a stopped executor could not serve them anyway), and a page from such a partition fails with an error naming the executor; its TTL must exceed the retention plus the running time of the longest query (owner decision, 2026-12-24), with room for the margin of (1), because the sweep counts from the last write to the job's directory on that executor and does not know whether the query still runs, there or on others; the executor cannot check this, and the operations guide states it. `spill_dir` and `work_dir` must be disjoint (neither equal to nor inside the other, compared after resolving symlinks and normalizing the paths), which `octopus-config` checks, because the executor empties one and sweeps the other. The sweep removes every directory under `work_dir` that has not changed for the TTL, so the spill files of DataFusion's operators (sort, aggregation, join) do not live there: the executor's runtime writes them to its own subdirectory `spill_dir/<executor id>/` of a separate `spill_dir`. The executor also sets Ballista's `max_temp_directory_size` itself, to the space free on the filesystem of `spill_dir` at start-up, measured after it has created or emptied its subdirectory, with a `statvfs` call that also works on tmpfs and network filesystems, which Ballista's own measurement skips (owner decision, 2026-12-18): when the option is not set, Ballista 56.0.0 takes the limit from the filesystem of `work_dir`, which can be another volume. If the free space cannot be read, the executor does not start and names `spill_dir` in the error. The limit applies to a runtime's disk manager, and all sessions share one (next paragraph), so it bounds these spill files of the whole executor (a failed write to the volume stays counted until a restart, a small loss per failure): sessions together cannot pass it, and one session that uses it up makes the spills of the others fail until it frees space. v1 accepts this as an exception to the isolation of sessions (`query-execution`, "Concurrent queries"), because a share per session would fail large sorts on an almost empty disk, and has no key for the limit: a volume of its own for `spill_dir` does the same (owner decisions, 2026-12-25). DataFusion deletes a spill file when its operator drops it and the spill directory on a clean exit; what a crash leaves behind is removed by the executor, which empties its own `spill_dir/<executor id>/` (never `spill_dir` itself, so a shared or misconfigured `spill_dir` loses nothing else) at start-up before it runs any task. The disk manager does not create its directory again, so if something else removes it, every later spill fails until a restart; two running executors must therefore never share an id and a `spill_dir`. Ballista's sort-shuffle writer spills on its own, into the job's directory under `work_dir`: neither `spill_dir` nor this limit applies to it, so the volume of `work_dir` needs room for it.

**One runtime per executor (owner decision, 2026-12-25).** The executor builds its `RuntimeEnv` once, at start-up, and its runtime producer returns that same object on every call. Ballista 56.0.0 asks the producer in two places. When tasks are pushed to an executor (our mode, D9), it decodes each launch request with a runtime straight from the producer, and a decoded Parquet scan keeps the object store and the footer cache of that runtime; a producer that builds a new runtime each time would therefore start every launch request with an empty footer cache. When a task runs, its disk manager and memory pool come from Ballista's runtime cache, which holds up to 16 runtimes, one for each pair of session and values of its extension options, `octopus.query_timeout` among them. Ballista separates them because storage credentials can be such options; ours come from the process (D5), so all sessions can share the object stores, the footer cache, and the disk manager. Memory stays separate: Ballista puts a memory pool per task, or per job in pipelined mode, on top of the shared runtime.

What sharing the footer cache means: its limit, DataFusion's default of 50 MB, holds for the whole executor. An entry is used only while the file's size and modification time are unchanged, so a replaced file is read again, unless both stay the same. The key is the object's path without the bucket, so files with the same path in two buckets evict each other's entry, and are confused only if size and modification time are also equal. A query would then fail or return wrong rows; v1 accepts this unlikely case.

*Alternative:* a new runtime on every call, as Ballista's default producer builds it (rejected: an empty footer cache for every launch request).

Catalog endpoints call `octopus-catalog` directly, applying the same role checks as DDL. The Ballista REST API router is mounted under `/api` behind the auth middleware and is **admin-only** (it exposes cancel for any job and cluster internals); the gateway wraps `/api/jobs` and `/api/job/{id}` to add `user` and `protocol` resolved through the session → user mapping (D6), and adds `/api/history` (D11). `/metrics`, `/healthz`, `/readyz` are mounted without auth; `/metrics` carries counters and timings only, never SQL text or user names. OpenAPI is generated with `utoipa` from the handler types.

The monitoring UI is Ballista's Web TUI (a WebAssembly bundle built from `ballista-cli` with the `web` feature), **served by the gateway itself** at `/ui` so it is same-origin with `/api`; the browser's Basic-auth prompt (`WWW-Authenticate: Basic` on 401) supplies admin credentials to both. The hosted copy at nightlies.apache.org is not used: it cannot authenticate against us.

*Alternative:* Trino's exact HTTP protocol (rejected: it would promise compatibility with Trino clients we cannot fully honor; a clean, documented API is better for v1).

### D8. Delta Lake wiring

`deltalake` with features `datafusion`, `s3`. In `octopus-catalog`, a Delta `TableDef` becomes a `DeltaScanNext` provider (`deltalake::delta_datafusion::DeltaScanNext`, the public name of the kernel-based scan): the table is opened and loaded with `DeltaTableBuilder` (latest, or `with_version` for the version pinned in the table's `OPTIONS (version = 'N')`), and `DeltaTable::table_provider()` returns a `TableProviderBuilder` whose async `build()` gives the provider. The builder reuses the loaded snapshot; on a table that was never loaded it reads the latest version without an error, so the pinned version is also passed with `TableProviderBuilder::with_table_version`. **Time travel in v1 is per registration, not per query:** DataFusion's parser has no `FOR VERSION AS OF`, so per-query time travel would mean statement rewriting; an admin instead registers `events_v3 ... OPTIONS (version = '3')`. Per-query syntax is deferred. Plan serialization: our `OctopusLogicalCodec`/`OctopusPhysicalCodec` live in their own crate, `octopus-codec` (owner decision, 2026-11-11), because both binaries install them through `override_*_codec` and the executor must not depend on the session, catalog, or auth crates to get them; `octopus-codec` depends only on `octopus-config` and `octopus-storage`. Task 2.5 implements the pass-through version (Ballista default only) with a constructor that already takes the storage configuration, and both binaries install it from their first version in Phase 3, so that the Delta branch can later be added behind the same constructor without touching the binaries. The logical codec delegates table providers to `DeltaLogicalCodec` first and everything else to Ballista's codec: in delta-rs 1.1 the `Extension` node methods of `DeltaLogicalCodec` are `todo!()` and panic, so only its table-provider methods may be called. **Open, owner decision pending:** delta-rs 1.1 has no physical codec for `DeltaScanExec` (see Context), and Ballista ships physical plans to executors, so how Delta scans reach executors is undecided. A codec alone may not be enough: a custom scan leaf with several partitions also needs a partition resolver, which our crates cannot write for the `pub(crate)` `DeltaScanMetaExec` (see Context); that takes a change in delta-rs or a wrapper node of our own. These findings are from delta-rs 1.1 and its `main`; they are checked again on the release for DataFusion 56 that this group needs. The owner deferred the decision (2026-11-26) to the start of task group 9 (see Open Questions). The rest of this paragraph is the design as it stood before that finding and holds only if the decision provides a physical Delta codec; it is revised together with tasks 9.2 and 9.3 once the owner decides. *Conditional on a physical Delta codec:* the physical codec tries the Delta codec first and falls back to Ballista's default codec. Whether that codec needs the `[storage.s3]` options at all is verified in 9.2; if it does not, the `octopus-storage` dependency is dropped. The executor needs the same delta-rs version and the same storage credentials: the physical codec on the executor rebuilds the Delta log store from the table URI plus our `[storage.s3]` options, so the codec is constructed with those options, not with DataFusion's registry alone. File lists are resolved on the scheduler and travel inside the serialized scan; whether the executor-side decode still opens the log (a `DeltaTable` load) is verified in task 9.2 and, if it does, documented as a known cost rather than hidden.

*Alternative:* converting Delta to a `ListingTable` over the live file list (rejected: loses deletion vectors, column mapping, and per-file statistics).

### D9. Execution mode and planner defaults

Staged mode stays the default (AQE on, retries on). Pipelined is opt-in per session via `SET ballista.execution.mode = 'pipelined'`, for queries over Flight SQL only (D7); the scheduler runs with push-staged scheduling so pipelined jobs are accepted. We expose `octopus.user`, `octopus.role`, and `octopus.query_timeout` through one DataFusion `ConfigExtension`, `OctopusOptions`, defined in `octopus-codec` (it is part of what both processes must agree on, and `octopus-config` stays free of DataFusion): Ballista ships the session's key-value configuration to executors, and a process that has not registered the `octopus` namespace rejects it, so **both** config producers (`override_config_producer` on the scheduler, the executor's config producer) register the type. `octopus.user` and `octopus.role` are identity, not preferences: `octopus-session` sets them from the `TokenStore` when the session is built and its statement interception rejects any `SET` on them, exactly as D5 rejects `SET` of storage credentials; otherwise a reader could `SET octopus.role = 'admin'` and pass the DDL check. The timeout is enforced in the backend by cancelling the job. No other planner tuning in v1.

### D10. Configuration

One TOML per process, parsed with `serde` into typed structs in `octopus-config`, `deny_unknown_fields`, environment override via `OCTOPUS_` prefix with `_`-separated path (`figment` or hand-written layering, whichever keeps the code smaller). Secrets are `SecretString` (redacted `Debug`). Durations are whole seconds in keys ending in `_secs`. The scheduler config contains `[cluster]` (including `result_retention_secs`, D7), `[flight_sql]`, `[http]` (`statement_idle_timeout_secs`, `page_fetch_timeout_secs`, D7; `page_rows`), `[storage.s3]`, `[catalog] path`, `[auth] idle_timeout_secs`, `[[auth.users]]`, `[history] event_log_dir`, `retention_secs`, `[logging]`. The executor config contains `[cluster] scheduler_url`, `bind_*`, `vcores`, `memory_pool_fraction|size`, `work_dir`, `spill_dir`, `job_data_ttl_secs`, `job_data_cleanup_interval_secs` (D7), `[storage.s3]`, `[logging]`.

### D11. Observability

Reuse Ballista's REST API, its job-level Prometheus metrics (`prometheus-metrics` feature on the scheduler), event-log writing (`event_log_dir`), the executor's health probes (`/healthz`, `/readyz` on `bind_health_port`; served by `octopus-executor` itself with a small axum router over Ballista's public `ExecutorHealth` state: owner decision, 2026-12-18, because Ballista's own `spawn_health_server` needs the `build-binary` feature, which also pulls in clap, mimalloc, and log appenders), executor and scheduler `--id`, and `min_ready_executors`.

**Per-executor metrics are ours.** Ballista exports no executor-labelled series (see Context), so `octopus-scheduler` derives them itself from the task status updates the scheduler already receives (`UpdateTaskStatus`: executor id, task timings, shuffle bytes written) and from the executor registry (active executors), and registers them in the same Prometheus registry: `octopus_executor_tasks_running{executor}`, `octopus_executor_task_seconds_total{executor}`, `octopus_executor_shuffle_bytes_total{executor}`, `octopus_executors_active`. **Metrics are scraped from the scheduler's `/metrics` only**; executors expose probes but no Prometheus endpoint of their own in v1 (adding one later is additive). The hook that observes task status updates must be a public extension point or a thin wrapper around the scheduler's gRPC server (the same server we assemble for the cluster-port interceptor, D3); if neither works it becomes upstream item *D12-e*.

**History is served by the gateway, not by a third process.** Ballista's history server is a separate process with its own UI and no authentication, and the reference stand has no slot for it. Instead the gateway reads the JSON Lines event log that the scheduler writes and exposes `GET /api/history` (admin-only, paged, filter by user and state) and `GET /api/history/{job_id}` (summary, plan, per-stage metrics). A retention sweeper deletes event-log files older than `[history] retention_secs` on a timer, since Ballista does not prune the log. The Web TUI does not know this route; history is browsed through the API or `curl` in v1, and `docs/acceptance-v1.md` checks it that way.

User and protocol attribution comes from the session → user mapping (D6), not from Ballista. Logging is `tracing` with a JSON or pretty formatter chosen in config.

### D12. Upstream items (each requires owner approval before any PR)

| Id | Gap | Our fallback until merged |
|----|-----|---------------------------|
| a | Flight SQL service mountable on a separate port with a public `QueryBackend` impl | pinned branch exposing the impl |
| b | `PollFlightInfo` and `CancelFlightInfo`/`CancelQuery` in `ballista-flight-sql` | pinned branch; HTTP gateway already has async + cancel independently |
| c | Hook to validate result-ticket executor addresses against the registry / bind tickets to sessions | our wrapping `DoGet` on the client port (D6) if the inner ticket path is public |
| d | Prepared-statement parameter binding (`DoPutPreparedStatementQuery`) | pinned branch |
| e | (only if needed) an observer hook for task status updates to derive per-executor metrics (D11) | pinned branch |
| f | (only if needed) assembling the cluster-port gRPC server with our interceptor from public items | pinned branch |

Everything else in this change is built from released crates through public extension points (names verified against release 56.0.0): `override_session_builder`, `override_config_producer`, `override_logical_codec`, `override_physical_codec`, `override_flight_sql_authenticator`, `override_create_grpc_client_endpoint` (reserved for TLS later), `advertise_flight_endpoint`, `min_ready_executors`, `event_log_dir`, `scheduler_id`/`executor_id`, the executor's `ExecutorHealth` state (we serve its routes ourselves, D11), `ExecutorProcessConfig` runtime producer, and the public `BallistaFlightSqlService`/`QueryBackend`/`Authenticator` types.

**Acceptance gate for upstream items (owner decision, 2026-11-06):** v1 is complete when a–d (and e, f if needed) work on the pinned branch and the owner has reviewed the diffs; upstream merge is pursued but is not a v1 exit criterion.

**Upstream process (owner requirement: strict control).** For each item, before any code is written for upstream:
1. Research demand: find the existing Ballista issue or discussion (e.g. [#2298](https://github.com/apache/datafusion-ballista/issues/2298) tracks the Flight SQL gaps), check the roadmap, and summarize whether the maintainers want the feature and in what shape.
2. Present to the owner: the gap, evidence of upstream demand, the proposed approach, and the alternative of keeping the change private on the pinned branch. The owner decides whether to pursue upstream at all.
3. If approved: open or comment on the upstream issue first to align with maintainers, implement on the pinned branch, have the owner review the diff, then open the PR.
4. Items the maintainers do not want stay on the pinned branch as a documented local patch (`docs/upstream-patches.md`), rebased on each Ballista release.

### D13. Testing strategy

- Unit tests in each crate (catalog store, DDL interception, config layering, token store, JSON encoding, codec round-trips).
- Integration tests in `tests/integration` run against the Compose stand: they talk Flight SQL (Rust `arrow-flight` client) and HTTP (`reqwest`). A `make stand-up` / `stand-down` wraps Compose. TPC-H SF1 Parquet is generated once by a small Rust helper (DataFusion's `tpchgen` crate) into the stand's bucket; Delta copies of all eight tables are written with delta-rs; reference answers come from single-node DataFusion over the same Parquet files, computed in the harness and cached.
- Fault tests kill an executor container mid-query (staged: must succeed; pipelined: must fail cleanly).
- Client recipes in `docs/clients.md` are executed manually once per release for DataGrip; ADBC and curl recipes run in CI.

### D14. Code comprehensibility rules

- No procedural macros of our own; derive macros from `serde`, `clap`, `utoipa`, `thiserror` only.
- Every use of a Ballista or DataFusion extension point is documented in `docs/architecture.md` with the trait name and why we implement it.
- Each decision above becomes an ADR; changing a decision means a new ADR, not an edit.
- Public items have doc comments explaining intent, not just signature.

## Risks / Trade-offs

- [Ballista majors every ~2 months, strict version coupling] → pin exact versions in the workspace; one `chore: bump ballista` change per release with the Compose stand as the gate.
- [Pipelined mode is experimental] → staged is default; pipelined is documented as opt-in with its failure semantics.
- [Flight SQL gaps need upstream review time] → gateway delivers async submit/cancel without upstream; pinned branch unblocks Flight SQL; the owner decides what to upstream and when.
- [Hash join does not spill] → Ballista's defaults stay: a partitioned join whose build partition is larger than `ballista.optimizer.hash_join_max_build_partition_bytes` (64 MiB) falls back to a sort-merge join, which can spill; smaller builds and broadcast joins still have to fit in memory, and the `query-execution` scenario on exhausted memory covers only joins that stay hash joins (owner decision, 2026-12-18); documented in operations guide; memory errors are per-query, not per-process.
- [DataGrip's Flight SQL JDBC driver requires `useEncryption=false` without TLS] → documented; TLS termination is an open question below.
- [delta-rs and Ballista may disagree on DataFusion patch versions] → from task 9.1 on, both are pinned in one `Cargo.lock` and CI fails loudly on a mismatch; until then delta-rs is not in the workspace and nothing checks it, so task group 9 starts with that check.
- [SQLite catalog is single-writer] → fine for one scheduler; the trait allows Postgres later.
- [Result traffic through the scheduler process] → acceptable at v1 scale; `ballista-result-service` is the documented scale-out path.
- [Web TUI bundle must be rebuilt per Ballista release] → built in CI from the pinned Ballista version; a stale bundle only affects the UI, not queries.
- [Implicit per-user HTTP sessions share `SET` state between a user's concurrent Basic-auth clients] → documented; clients needing isolation use `/v1/login` tokens.
- [Argon2id verification per Basic request is slow and a cheap DoS lever] → verified-credential cache and a verification semaphore (D6); the operations guide recommends tokens for services.
- [Per-executor metrics and history are our code, not Ballista's] → both are small, read-only consumers of data the scheduler already has (task status updates, event log); they add no new process and no new protocol.
- [HTTP result paging depends on how long executors keep result files] → config validation ties `http.statement_idle_timeout_secs` to `cluster.result_retention_secs`, the gateway releases results early, and the executor TTL sweep is a safety net (D7); a client slower than the retention loses the rest of its result, which the operations guide states.

## Migration Plan

Greenfield: no migration. Deployment is `docker compose up` on the reference stand. Rollback is re-deploying the previous image tag of scheduler and executor **together** (Ballista protocol version check enforces this).

## Open Questions

- TLS: terminate at a proxy in front of the client ports, or native TLS in the scheduler? Does not change specs or tasks for v1 (plaintext on the stand); decide before any non-local deployment.
- Whether pipelined mode becomes the default for short interactive queries once it leaves experimental status upstream; over HTTP that first needs a gateway that reads results while the query runs (D7).
- How Delta scans reach executors: task group 9 needs a delta-rs release built for DataFusion 56 (or, if the owner chooses, a git pin). delta-rs 1.1, the version examined, has no physical codec for `DeltaScanExec` (D8, delta-io/delta-rs#4171). Options: an upstream codec, carried as a local patch until released; a local patch only; or narrowing v1 to Delta tables without deletion vectors and column mapping, by unwrapping `DeltaScanExec` into its Parquet scan on the scheduler. An option that ships delta-rs's own scan leaves also has to solve the partition resolver for `DeltaScanMetaExec` (Context). The `DeltaScanExec`-unwrapping option brings back the `ListingTable`-style conversion that D8's *Alternative* rejects, and narrows the `delta-lake-source` requirement "Deletion vectors and column mapping" and task 9.3; any option that ships no Delta scan to executors would also narrow the requirement "Distributed Delta scans" and the Delta half of the `query-execution` reference-workload requirement. Such spec changes are made explicitly in this change when the owner decides. Deferred by the owner (2026-11-26) until task group 9 starts, to see what upstream ships by then.
- Direct result reads from executors: after v1, let clients fetch result partitions from executors directly to take result traffic off the scheduler. Needs client reachability of executors, ticket validation on the executor, and authentication there; `ballista-result-service` is the other scale-out path.
- Whether the Web TUI should learn the `/api/history` route (an upstream UI change) or a small history page of our own is preferable; v1 browses history through the API only.
