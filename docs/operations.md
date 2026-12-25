# Operations guide

How to configure and run octopus-mpp. The executor runs with
`octopus-executor --config executor.toml`; the scheduler's binary is still a
stub until task 3.2 of the OpenSpec change `v1-read-only-engine`, and task 3.7
adds how to run the reference stand. Until then the behavior of the scheduler
below is the design of v1. Marks such as "D7"
name a decision in `design.md` of that change.

## Configuration

Each process reads one TOML file, given with `--config`. Every value can be
overridden by an environment variable, and the environment wins. The name of
the variable is `OCTOPUS_` plus the full key in upper case with `_` for each
`.`: `cluster.bind_port` is `OCTOPUS_CLUSTER_BIND_PORT`. Strings are written
as they are, without quotes; every other value is written as in TOML. The
users are one variable, `OCTOPUS_AUTH_USERS`, with an array of inline tables.

A process refuses to start on an unknown key, an unknown `OCTOPUS_*` variable,
a missing required key, or an invalid value, and the error names the key or
the variable. The three ports of the scheduler must differ. All durations are
whole seconds.

Give secrets through the environment rather than the file. They are redacted
when the configuration is logged.

### Example files

These are small working files. The secret key is not in them; both processes
get it from `OCTOPUS_STORAGE_S3_SECRET_ACCESS_KEY`. The `[storage.s3]` section
must be the same on the scheduler and on every executor.

The scheduler starts without any user, but then nobody can log in. Add at least
one under `[[auth.users]]` or in `OCTOPUS_AUTH_USERS`; the
[reference](#scheduler-reference) lists the keys of a user.

```toml
# scheduler.toml
[catalog]
path = "/var/lib/octopus/catalog.sqlite"

[history]
event_log_dir = "/var/lib/octopus/events"

[storage.s3]
endpoint = "http://seaweedfs:8333"
access_key_id = "octopus"
path_style = true
allow_http = true
```

```toml
# executor.toml
[cluster]
scheduler_url = "http://scheduler:50050"

[data]
work_dir = "/var/lib/octopus/work"
spill_dir = "/var/lib/octopus/spill"

[storage.s3]
endpoint = "http://seaweedfs:8333"
access_key_id = "octopus"
path_style = true
allow_http = true
```

### How long results live

The result of a query stays in files on the executors. Over HTTP they are
removed as soon as the last page is read; otherwise three settings limit how
long they stay, and the software checks only the first of these rules:

1. `http.statement_idle_timeout_secs` (scheduler, default 600) is how long an
   HTTP client may pause between two pages. It must be less than
   `cluster.result_retention_secs`; the scheduler does not start otherwise.
2. `cluster.result_retention_secs` (scheduler, default 1800) is the upper
   bound for a finished query, however actively the client reads.
3. `data.job_data_ttl_secs` (executor, default 86400) **must exceed** the
   scheduler's `cluster.result_retention_secs` **plus the running time of the
   longest query**. The executor counts from its own last write to the job's
   files, and the query may run long after that, there or on other executors. It
   cannot see the scheduler's configuration, so nothing checks this. With a smaller
   value it may delete files that a running query or a client still needs. The
   scheduler itself keeps the files for two `http.page_fetch_timeout_secs`
   longer than the retention, so leave room for that too.

What a client sees:

- **An HTTP client that pauses too long loses its result.** After
  `http.statement_idle_timeout_secs` without a request the statement is dropped
  and its files are removed, even if the retention has not ended. Raise this
  timeout for clients that pause.
- **A client slower than the retention loses the rest of its result.** Over
  HTTP, a page that was not served before the retention ended answers 410 Gone
  with a message about the retention; only a retry of the current page still
  works. Raise `cluster.result_retention_secs`, and the executors'
  `data.job_data_ttl_secs` with it, when clients read large results slowly.
- **Over Flight SQL the same case is a fetch error, not a retention message.**
  The scheduler keeps no statement for a Flight SQL query in v1, so the client
  only learns that the files are gone.
- **A result does not outlive its executors.** An executor that shuts down
  empties its `work_dir`, and a page that needs it fails with an error naming
  the executor.

### When an executor crashes

A clean stop leaves nothing behind: the executor deletes its spill files and
tells the scheduler. After a crash (`kill -9`, out of memory, power loss)
neither happens, and the executor's `id` decides what follows.

| | Without `id` (the default) | With `id` |
|---|---|---|
| Spill files of the crash | stay in `spill_dir` until someone deletes them | deleted at the next start with the same `id` |
| Back in the cluster | at once, under a new id | when the scheduler has dropped the old entry, up to about 195 seconds; until then every start ends with an error |
| Load after the return | at the same address the scheduler counts the executor twice for up to about 195 seconds, and may give it up to twice its tasks and so about twice its memory pool | as before |

- **Without `id`**, watch the free space of `spill_dir`. The limit for spill
  files is the space that is free when the executor starts, so leftovers lower
  it. A `spill_dir` that is empty after every restart of the container, such as
  a tmpfs mount, collects none, but a tmpfs keeps the files in memory. A
  Kubernetes `emptyDir` survives a container that restarts in its pod.
- **With `id`**, the restart policy must keep trying for longer than those 195
  seconds. The id must stay the same across restarts: set `OCTOPUS_ID` for each
  Compose service, or use the pod name of a Kubernetes StatefulSet. Two running
  executors must never share an id: with a common `spill_dir` the second one
  deletes the spill files of the first before the scheduler refuses it.
- **Deleting a leftover directory.** At start-up the executor logs the other
  directories in `spill_dir`; it deletes none, since they may belong to other
  executors. Delete one only while no executor that uses this `spill_dir` is
  running or starting. The scheduler's list of executors is not enough to tell:
  an executor creates its directory before it registers.

### Scheduler reference

The tables are generated from the doc comments in `crates/octopus-config`; do
not edit them here. `UPDATE_DOCS=1 cargo test -p octopus-config --test reference`
rewrites them.

<!-- begin generated: scheduler -->

#### `[cluster]`

`[cluster]`: the Ballista gRPC port that only executors talk to (D3).

| Key | Default | Description |
|---|---|---|
| `bind_host` | `"0.0.0.0"` | The address to listen on. |
| `bind_port` | `50050` | The executor-facing port; never published outside the cluster. As for every port of the scheduler, 0 lets the operating system pick one (for tests). |
| `result_retention_secs` | `1800` | How long the results of a finished query stay retrievable (D7). |

#### `[flight_sql]`

`[flight_sql]`: the Arrow Flight SQL port for clients (D3).

| Key | Default | Description |
|---|---|---|
| `bind_host` | `"0.0.0.0"` | The address to listen on. |
| `bind_port` | `50060` | The Flight SQL port. |

#### `[http]`

`[http]`: the HTTP gateway (D3, D7).

| Key | Default | Description |
|---|---|---|
| `bind_host` | `"0.0.0.0"` | The address to listen on. |
| `bind_port` | `8080` | The HTTP port: `/v1/*`, `/api/*`, `/metrics`, probes. |
| `statement_idle_timeout_secs` | `600` | A statement whose results are not fetched for this long is cancelled or, when finished, dropped with its results; must be below `cluster.result_retention_secs`. |
| `page_fetch_timeout_secs` | `30` | The longest one page fetch from the executors may take. |
| `page_rows` | `10000` | Rows per result page, at most 1 000 000: the gateway holds one page per statement in memory (D7). |

#### `[storage.s3]`

`[storage.s3]`: one S3-compatible endpoint and its credentials. Without
this section only `file://` locations can be read.

The credentials of this section win. Without them the standard `AWS_*`
credential variables of the process are used, the first of these that is
set: static keys, web identity, container credentials. Last comes the
instance metadata service, only against AWS itself, never with an
`endpoint`. No other `AWS_*` variable is read, so the environment cannot
change the endpoint or the region (design D5).

| Key | Default | Description |
|---|---|---|
| `endpoint` | not set | The endpoint URL, e.g. `http://seaweedfs:8333`; without it, AWS itself. It is not treated as a secret, so it must not contain a user or password. |
| `region` | `"us-east-1"` | The region the endpoint expects. |
| `access_key_id` | not set | The access key id, set together with `secret_access_key`; without them the credentials come from the environment, as described above. |
| `secret_access_key` | not set | The secret access key, best given through `OCTOPUS_STORAGE_S3_SECRET_ACCESS_KEY` rather than the file. |
| `session_token` | not set | A session token for temporary credentials; needs both keys. |
| `path_style` | `false` | Address buckets as `endpoint/bucket` instead of `bucket.endpoint`; a self-hosted server such as SeaweedFS usually needs `true`. |
| `allow_http` | `false` | Allow a plain `http://` endpoint. |

#### `[catalog]`

`[catalog]`: the persistent table catalog (D4).

| Key | Default | Description |
|---|---|---|
| `path` | required | The SQLite file of the catalog. |

#### `[auth]`

`[auth]`: who may connect (D6).

| Key | Default | Description |
|---|---|---|
| `idle_timeout_secs` | `3600` | A session not used for this long expires, and its token with it. |
| `users` | `[]` | `[[auth.users]]`: the users; in the environment, a TOML array of inline tables in `OCTOPUS_AUTH_USERS`. |

#### `[[auth.users]]`

One entry of `[[auth.users]]`.

| Key | Default | Description |
|---|---|---|
| `name` | required | The login name, unique among the users. |
| `password_hash` | required | The Argon2id hash of the password (`$argon2id$...`); a plain-text password is refused (`access-control` spec). Only the prefix is checked here; `octopus-auth` parses the whole hash when the scheduler starts. |
| `role` | required | `admin` may run DDL and use the monitoring API, `reader` may only read. |

#### `[history]`

`[history]`: the durable record of finished queries (D11).

| Key | Default | Description |
|---|---|---|
| `event_log_dir` | required | The directory of Ballista's event log. |
| `retention_secs` | `2592000` | Records older than this are deleted; the default is 30 days. |

#### `[logging]`

`[logging]`: how a process writes its log (`observability` spec).

| Key | Default | Description |
|---|---|---|
| `format` | `"text"` | `json` for one JSON object per line, `text` for human-readable key-value text. |
| `level` | `"info"` | A filter in `tracing` directive syntax: `info`, or `info,octopus_gateway=debug` for a level per module. The levels are `off`, `error`, `warn`, `info`, `debug`, and `trace`. One of them must stand alone: it applies to all other modules. No spaces, and a module always with its level. |

<!-- end generated: scheduler -->

### Executor reference

Generated like the scheduler's.

<!-- begin generated: executor -->

#### Top level

| Key | Default | Description |
|---|---|---|
| `id` | not set | A stable identifier shown in the monitoring API, logs, and metrics (`observability` spec); without it Ballista generates one per start. Two running executors must never share an id. What each choice means after a crash is in "When an executor crashes" of the operations guide. Letters, digits, `-`, and `_` only, because it names a directory. |

#### `[cluster]`

`[cluster]`: the link to the scheduler and the executor's own ports,
which must be three different ones. None is published outside the
cluster: Ballista serves the first two without authentication (D3).

| Key | Default | Description |
|---|---|---|
| `scheduler_url` | required | The scheduler's cluster port as `http://host:port`, e.g. `http://scheduler:50050`. The connection is not encrypted, so `https://` is refused, as are a missing port and a path. |
| `connect_timeout_secs` | `60` | How long a starting executor keeps trying to connect to the scheduler before it exits, from 1 to 65535. No effect once it is connected. |
| `bind_host` | `"0.0.0.0"` | The IP address to listen on, not a name. A specific one is also the address that the scheduler and the other executors connect to, so they must be able to reach it. With `0.0.0.0` they use the one from which this executor reaches the scheduler, which must be IPv4: in an IPv6 network set the executor's own IPv6 address. `::` is refused. |
| `bind_port` | `50051` | The port that serves shuffle and result data (Arrow Flight) to the cluster; never published outside it. |
| `bind_grpc_port` | `50052` | The port on which the scheduler hands this executor its tasks (Ballista gRPC); never published outside the cluster. |
| `bind_health_port` | `50053` | The HTTP port of the probes `/healthz` and `/readyz`. |

#### `[resources]`

`[resources]`: what tasks may use (`query-execution` spec).

| Key | Default | Description |
|---|---|---|
| `vcores` | not set | Task slots; without it, one per CPU. |
| `memory_pool_fraction` | not set | The memory pool as a fraction of the machine's memory, above 0 and at most 1. Set this or `memory_pool_size`; with neither, 0.7. |
| `memory_pool_size` | not set | The memory pool in bytes. Set this or `memory_pool_fraction`. |

#### `[data]`

`[data]`: the executor's local directories (D7).

| Key | Default | Description |
|---|---|---|
| `work_dir` | required | The directory of shuffle and result files. It must belong to this executor alone and hold nothing else: every directory in it is deleted at shutdown, and earlier once unchanged for `job_data_ttl_secs`. |
| `spill_dir` | required | The directory of spill files of sort and aggregation, which go to `spill_dir/<executor id>/`; that subdirectory is emptied at start-up, and no other is touched. Without an `id` the files of a crashed executor stay here until someone deletes them. Must not overlap `work_dir`. |
| `job_data_ttl_secs` | `86400` | A job's data is removed from `work_dir` when this executor has not written to it for this long, even while the query still runs. Must exceed the longest query plus the scheduler's `cluster.result_retention_secs`, which the executor cannot check. |
| `job_data_cleanup_interval_secs` | `3600` | How often the sweep runs; data may outlive the TTL by up to one interval. |

#### `[storage.s3]`

`[storage.s3]`: one S3-compatible endpoint and its credentials. Without
this section only `file://` locations can be read.

The credentials of this section win. Without them the standard `AWS_*`
credential variables of the process are used, the first of these that is
set: static keys, web identity, container credentials. Last comes the
instance metadata service, only against AWS itself, never with an
`endpoint`. No other `AWS_*` variable is read, so the environment cannot
change the endpoint or the region (design D5).

| Key | Default | Description |
|---|---|---|
| `endpoint` | not set | The endpoint URL, e.g. `http://seaweedfs:8333`; without it, AWS itself. It is not treated as a secret, so it must not contain a user or password. |
| `region` | `"us-east-1"` | The region the endpoint expects. |
| `access_key_id` | not set | The access key id, set together with `secret_access_key`; without them the credentials come from the environment, as described above. |
| `secret_access_key` | not set | The secret access key, best given through `OCTOPUS_STORAGE_S3_SECRET_ACCESS_KEY` rather than the file. |
| `session_token` | not set | A session token for temporary credentials; needs both keys. |
| `path_style` | `false` | Address buckets as `endpoint/bucket` instead of `bucket.endpoint`; a self-hosted server such as SeaweedFS usually needs `true`. |
| `allow_http` | `false` | Allow a plain `http://` endpoint. |

#### `[logging]`

`[logging]`: how a process writes its log (`observability` spec).

| Key | Default | Description |
|---|---|---|
| `format` | `"text"` | `json` for one JSON object per line, `text` for human-readable key-value text. |
| `level` | `"info"` | A filter in `tracing` directive syntax: `info`, or `info,octopus_gateway=debug` for a level per module. The levels are `off`, `error`, `warn`, `info`, `debug`, and `trace`. One of them must stand alone: it applies to all other modules. No spaces, and a module always with its level. |

<!-- end generated: executor -->
