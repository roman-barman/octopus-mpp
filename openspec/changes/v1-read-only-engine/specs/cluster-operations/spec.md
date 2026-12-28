# Spec Delta

## Purpose

Defines how the scheduler and executor processes are configured, started, probed, stopped, and run together, so that an operator can bring up a working cluster from configuration alone.

## ADDED Requirements

### Requirement: Scheduler process
The system SHALL provide a `octopus-scheduler` executable that plans queries, coordinates executors, and serves all client-facing endpoints (Flight SQL, HTTP gateway, monitoring).

#### Scenario: Scheduler starts with a configuration file
- **WHEN** `octopus-scheduler --config scheduler.toml` is started with a valid configuration
- **THEN** the process listens on the configured cluster-internal port, Flight SQL port, and HTTP port, and logs the resolved configuration with secrets redacted

#### Scenario: Scheduler rejects invalid configuration
- **WHEN** the configuration file is missing a required field or contains an unknown key
- **THEN** the process exits with a non-zero status and an error naming the offending key before binding any port

#### Scenario: Address for the executors is required
- **WHEN** a scheduler configuration does not set `cluster.external_host`, or sets it to anything but a host name, an IPv4 address, or an IPv6 address in brackets (so also to a value with a scheme, a port, a path, or whitespace), or to an unspecified address (`0.0.0.0`, `[::]`)
- **THEN** the scheduler exits with a non-zero status before binding any port, with an error naming the key

#### Scenario: Executors report to the configured address
- **WHEN** the scheduler sends a task to an executor
- **THEN** the executor reports the status of the task to `cluster.external_host` of that scheduler and the port that it listens on, also when `cluster.bind_port` is 0

#### Scenario: No REST API on the cluster port
- **WHEN** a request for a path under `/api` arrives on the cluster port
- **THEN** it is answered with HTTP 404, while `/healthz` and `/readyz` are served there

#### Scenario: Unsupported bind address rejected
- **WHEN** `cluster.bind_host` of the scheduler is `::` or not an IP address
- **THEN** the scheduler exits with a non-zero status before binding any port, with an error naming the key

#### Scenario: Inconsistent timeouts rejected
- **WHEN** `http.statement_idle_timeout_secs` is not less than `cluster.result_retention_secs`
- **THEN** the scheduler exits with a non-zero status before binding any port, with an error naming both keys

### Requirement: Executor process
The system SHALL provide a `octopus-executor` executable that registers with a scheduler, executes assigned tasks, and serves shuffle and result data to the cluster.

#### Scenario: Executor registers with the scheduler
- **WHEN** `octopus-executor --config executor.toml` starts and the scheduler is reachable
- **THEN** the executor appears in the scheduler's executor list within one heartbeat interval with its configured vcores and memory pool

#### Scenario: Scheduler unreachable at startup
- **WHEN** the executor starts and the scheduler is not reachable
- **THEN** the executor retries the connection for `cluster.connect_timeout_secs` and exits with a non-zero status and an error naming the scheduler's address if the timeout elapses

#### Scenario: Connect timeout default and lower bound
- **WHEN** an executor configuration does not set `cluster.connect_timeout_secs`, or sets it to 0
- **THEN** the timeout is 60 seconds in the first case, and in the second the executor exits with a non-zero status before binding any port, with an error naming the key

#### Scenario: Other directories in the spill directory
- **WHEN** an executor starts and `spill_dir` contains directories other than its own
- **THEN** it logs them and deletes none of them

#### Scenario: Unsupported scheduler address rejected
- **WHEN** `cluster.scheduler_url` uses `https://`, has no port, or has a path
- **THEN** the executor exits with a non-zero status before binding any port, with an error naming `cluster.scheduler_url` and the accepted form `http://host:port`

#### Scenario: Overlapping executor directories rejected
- **WHEN** an executor configuration sets `spill_dir` equal to `work_dir`, or one inside the other
- **THEN** the executor exits with a non-zero status before registering, with an error naming both keys

#### Scenario: Spill directory cannot be measured
- **WHEN** an executor starts and the free space of the filesystem that holds `spill_dir` cannot be read
- **THEN** the executor exits with a non-zero status before registering, with an error naming `spill_dir`

### Requirement: Configuration sources
Each process SHALL read a single TOML configuration file and SHALL allow any value to be overridden by an environment variable, with environment variables taking precedence.

#### Scenario: Environment variable overrides a file value
- **WHEN** `scheduler.toml` sets `storage.s3.endpoint = "http://a"` and `OCTOPUS_STORAGE_S3_ENDPOINT=http://b` is set
- **THEN** the effective endpoint is `http://b`

#### Scenario: Secrets provided only through environment
- **WHEN** the S3 secret key is given via environment variable and omitted from the file
- **THEN** the process starts and the secret never appears in logs or in any API response

### Requirement: Health and readiness probes
Each process SHALL expose HTTP `/healthz` (liveness) and `/readyz` (readiness) endpoints without authentication: the scheduler on its HTTP port, the executor on its configured health port.

#### Scenario: Scheduler readiness depends on executors
- **WHEN** the scheduler is running and fewer than the configured minimum number of executors are registered
- **THEN** `/readyz` returns HTTP 503 and `/healthz` returns HTTP 200

#### Scenario: Scheduler becomes ready
- **WHEN** at least the configured minimum number of executors are registered
- **THEN** `/readyz` returns HTTP 200

#### Scenario: Minimum number of executors
- **WHEN** a scheduler configuration does not set `cluster.min_ready_executors`, or sets it to 0
- **THEN** the minimum is 1 in the first case, and in the second the scheduler exits with a non-zero status before binding any port, with an error naming the key

### Requirement: Graceful shutdown
Each process SHALL stop accepting new work on SIGTERM, finish or cancel in-flight work within a configured grace period, and then exit.

#### Scenario: Executor drains on SIGTERM
- **WHEN** an executor receives SIGTERM while running tasks
- **THEN** it reports itself as stopping to the scheduler, finishes tasks that complete within the grace period, and exits with status 0

#### Scenario: Executor stops cleanly right after its registration
- **WHEN** an executor receives SIGTERM after the scheduler has accepted its registration and before its first successful heartbeat
- **THEN** it stops like any registered executor: it reports itself as stopping to the scheduler, finishes tasks that complete within the grace period, and exits with status 0

#### Scenario: Scheduler cancels queries on SIGTERM
- **WHEN** the scheduler receives SIGTERM with queries running
- **THEN** `/readyz` returns 503 immediately, running queries are cancelled with an error delivered to their clients, and the process exits within the grace period

### Requirement: Executor loss handling
The scheduler SHALL detect an executor that stops sending heartbeats and SHALL remove it from scheduling after the configured timeout.

#### Scenario: Executor killed without notice
- **WHEN** an executor process is killed with SIGKILL
- **THEN** the scheduler marks it dead after the heartbeat timeout, excludes it from new task placement, and handles its running tasks as described in `query-execution`

### Requirement: Reference Docker Compose stand
The repository SHALL provide a Docker Compose definition that starts an S3-compatible storage server (SeaweedFS), one scheduler, and two executors as separate containers on a shared network, with a bucket for test data already created. The storage server's S3 port SHALL require credentials.

#### Scenario: Stand comes up from scratch
- **WHEN** `docker compose up` is run in the `deploy/compose` directory on a clean machine with Docker installed
- **THEN** within two minutes the scheduler's `/readyz` returns 200, two executors are listed, and the test bucket exists

#### Scenario: Storage server checks credentials
- **WHEN** a request to the S3 port of the stand's storage server is unsigned or signed with a wrong key
- **THEN** the server refuses it

#### Scenario: Smoke query on the stand
- **WHEN** a Parquet file is uploaded to the bucket and a client runs `SELECT count(*)` over it through Flight SQL
- **THEN** the correct row count is returned and the job appears as completed in the monitoring API

### Requirement: Standalone mode for development
The system SHALL provide a way to run scheduler and executor inside a single process for local development and unit tests.

#### Scenario: Standalone process answers queries
- **WHEN** `octopus-scheduler --standalone --config dev.toml` is started
- **THEN** it accepts Flight SQL and HTTP queries without any separate executor process

### Requirement: Version compatibility check
The scheduler SHALL refuse to register an executor whose Ballista protocol version differs from its own, and SHALL report both versions in the error.

#### Scenario: Mismatched executor
- **WHEN** an executor built against a different Ballista major version registers
- **THEN** registration is rejected, the scheduler logs both versions, and the executor exits with a non-zero status
