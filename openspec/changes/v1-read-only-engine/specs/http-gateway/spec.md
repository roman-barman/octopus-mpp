# Spec Delta

## Purpose

Defines the HTTP/JSON API through which browsers, scripts, and services without an Arrow client submit queries, fetch results, cancel queries, and manage the catalog.

## ADDED Requirements

### Requirement: HTTP API on a dedicated port
The scheduler SHALL serve the HTTP API on a configured port separate from the Flight SQL and cluster-internal ports, with all `/v1/*` routes requiring authentication as defined in `access-control`.

#### Scenario: Unauthenticated request
- **WHEN** a request to `/v1/statement` carries no credentials
- **THEN** the response is HTTP 401 with a JSON error body

### Requirement: Login and sessions
`POST /v1/login` with Basic credentials SHALL return a bearer token bound to a new private session. A request carrying Basic credentials instead of a token SHALL be served from an implicit session that is shared by all Basic-authenticated requests of that user and expires like any session.

#### Scenario: Token login
- **WHEN** a client posts to `/v1/login` with valid Basic credentials
- **THEN** the response is HTTP 200 with `{ "token", "expires_in" }`, where `expires_in` is the session idle timeout in seconds, and the token is accepted as `Authorization: Bearer` on every `/v1` route

#### Scenario: Basic-only client
- **WHEN** a client submits a statement with Basic credentials and fetches `nextUri` with the same credentials from a different connection
- **THEN** the fetch succeeds

Statement ownership (owner from any session, admins, HTTP 403 for others) is defined once in `access-control` and applies to every `/v1/statement*` route.

### Requirement: Submit a statement
`POST /v1/statement` with a JSON body `{ "sql": "...", "session": {...optional settings...} }` SHALL parse the SQL synchronously, then create a query and return HTTP 202 with `{ "id", "state", "nextUri" }` without waiting for planning or execution to finish; planning errors SHALL be reported as state `FAILED` on the first fetch.

#### Scenario: Submit returns handle
- **WHEN** a client posts a long-running query over a large table
- **THEN** the response arrives within one second with state `QUEUED` or `RUNNING` and a `nextUri`, even if planning that query takes longer

#### Scenario: Syntax error
- **WHEN** the SQL does not parse
- **THEN** the response is HTTP 400 with `{ "error": { "message", "code" } }` and no query is created

#### Scenario: Planning error
- **WHEN** the SQL parses but names an unknown table
- **THEN** the response is HTTP 202 and the first fetch returns state `FAILED` with the planning error and no `nextUri`

### Requirement: Staged execution only
The HTTP API SHALL run queries in staged mode only. When a query is posted and the execution mode in effect for it, from its session or from the `session` object of the request, is not staged, `POST /v1/statement` SHALL return HTTP 400 with an error that names the setting `ballista.execution.mode`, and SHALL NOT create a query. An accepted query SHALL run with the settings in effect when it was posted.

#### Scenario: Session in pipelined mode
- **WHEN** a session has set `ballista.execution.mode = 'pipelined'` and a client posts a query in it over HTTP
- **THEN** the response is HTTP 400 with an error naming `ballista.execution.mode`, and no query is created

#### Scenario: Staged mode for one statement
- **WHEN** a client of a pipelined session posts a query whose `session` object sets `ballista.execution.mode` to `staged`
- **THEN** the query is accepted and runs in staged mode, and the session itself stays in pipelined mode

#### Scenario: Mode changed after submission
- **WHEN** a query is accepted in staged mode and its session is set to pipelined mode before the query is planned
- **THEN** the query still runs in staged mode and returns its complete result

### Requirement: Session statements
Session statements (`SET`, `SET SCHEMA`, `USE`, `SHOW`, `DESCRIBE`) and catalog DDL SHALL be accepted over HTTP in any execution mode, because they do not run on the cluster; every other statement is a query. `SET`, `SET SCHEMA`, and `USE` SHALL take effect before the response is sent, so that the next request sees them. One that fails SHALL leave the session unchanged and be reported like a planning error, as state `FAILED` on the first fetch.

#### Scenario: Returning to staged mode
- **WHEN** a client of a pipelined session posts `SET ballista.execution.mode = 'staged'` and, as soon as the response arrives, a query
- **THEN** both statements are accepted and the query runs in staged mode

#### Scenario: Failing session statement
- **WHEN** a client posts `USE` with a schema that does not exist
- **THEN** the response is HTTP 202, the first fetch returns state `FAILED` with the error, and the current schema is unchanged

### Requirement: Protected settings in a request
The `session` object of `POST /v1/statement` SHALL be subject to the same restrictions as `SET`: an entry that sets `octopus.user`, `octopus.role`, or a storage credential SHALL be answered with HTTP 400 naming the key, and SHALL NOT create a query.

#### Scenario: Reader claims the admin role
- **WHEN** a reader posts a `DROP TABLE` statement whose `session` object sets `octopus.role` to `admin`
- **THEN** the response is HTTP 400 naming `octopus.role`, and the table still exists

### Requirement: Fetch results in pages
`GET /v1/statement/{id}/{page}` SHALL return the query state, column metadata, a page of rows, and `nextUri` while more pages exist; while the query is still running the page SHALL carry no rows and a `nextUri` pointing at the same page; the final page SHALL omit `nextUri` and include execution statistics.

#### Scenario: Paging through results
- **WHEN** a client follows `nextUri` until it is absent
- **THEN** the concatenated pages contain exactly the query's rows in result order, each page at most the configured page size

#### Scenario: Retrying the current page
- **WHEN** a client re-requests the page it most recently received
- **THEN** the same rows are returned and the cursor does not advance

#### Scenario: Requesting an earlier page
- **WHEN** a client requests a page older than the one most recently served
- **THEN** the response is HTTP 410 Gone

#### Scenario: Query failed
- **WHEN** the query fails during execution
- **THEN** the next fetch returns state `FAILED` with the error and no `nextUri`

### Requirement: Arrow IPC results
When a fetch request carries `Accept: application/vnd.apache.arrow.stream`, the gateway SHALL return the page as an Arrow IPC stream instead of JSON rows, with the same paging semantics carried in a `Link: <nextUri>; rel="next"` response header (absent on the final page) and the query state in an `X-Octopus-State` header.

#### Scenario: Arrow page
- **WHEN** a client fetches a page with the Arrow accept header
- **THEN** the body is a valid Arrow IPC stream whose schema matches the query result

### Requirement: JSON type mapping
JSON results SHALL encode Arrow values deterministically: integers and floats as JSON numbers (64-bit integers as strings when they exceed 2^53), decimals as strings, dates and timestamps as ISO 8601 strings, binary as base64, nested structs and lists as JSON objects and arrays, and nulls as `null`; the column metadata SHALL state the Arrow type of each column.

#### Scenario: Mixed types
- **WHEN** a query returns `DECIMAL`, `TIMESTAMP WITH TIME ZONE`, and a `LIST<INT>` column
- **THEN** the JSON page encodes each as specified and column metadata names the types

### Requirement: Cancel a statement
`DELETE /v1/statement/{id}` SHALL cancel the query and return HTTP 204; subsequent fetches SHALL report state `CANCELLED`.

#### Scenario: Cancel running query
- **WHEN** a client deletes a running statement
- **THEN** cluster tasks stop within five seconds and the state is `CANCELLED`

### Requirement: Abandoned statements expire
A statement whose results are not fetched within a configured idle timeout SHALL be cancelled and its results released.

#### Scenario: Client never fetches
- **WHEN** a client submits a query and makes no further request for the idle timeout
- **THEN** the query is cancelled if running and its result pages are no longer retrievable

### Requirement: Result retention
The results of a finished statement SHALL remain retrievable for the configured result retention after the query finishes, unless the statement expires, is deleted, or is read to its last page first; after that they SHALL be released. A result lives no longer than the executors that hold its partitions: a page that needs a partition on an executor that has stopped or been lost SHALL fail with an error naming that executor.

#### Scenario: Read within retention
- **WHEN** a client fetches every page of a finished statement within the result retention
- **THEN** all rows of the result are returned

#### Scenario: Retention elapsed
- **WHEN** a client requests a page that has not been served yet after the result retention has elapsed
- **THEN** the request fails with HTTP 410, a message naming the result retention, and no rows

#### Scenario: Executor holding the result stopped
- **WHEN** an executor holding a partition of a finished statement stops and the client then requests a page from that partition
- **THEN** the request fails within `http.page_fetch_timeout_secs` with an error naming the executor, and does not hang

#### Scenario: Retry of the current page after retention
- **WHEN** the result retention elapses after a page was served and the client fetches that same page again
- **THEN** the same page is returned

### Requirement: Catalog endpoints
The gateway SHALL expose `GET|POST /v1/catalog/schemas`, `DELETE /v1/catalog/schemas/{schema}[?cascade=true]`, `GET|POST /v1/catalog/schemas/{schema}/tables`, and `GET|DELETE /v1/catalog/schemas/{schema}/tables/{table}` plus `POST .../tables/{table}/refresh`, with the same semantics and role checks as the SQL DDL.

#### Scenario: Register table over HTTP
- **WHEN** an admin posts `{ "name": "orders", "format": "parquet", "location": "s3://data/tpch/orders/", "partitioned_by": [{ "name": "o_orderdate", "type": "DATE" }] }`
- **THEN** the response is HTTP 201 with the inferred schema and the table is queryable

#### Scenario: Describe table over HTTP
- **WHEN** a client gets `/v1/catalog/schemas/{schema}/tables/{table}`
- **THEN** the body contains the format, location, options, partition columns, and Arrow schema of the table

#### Scenario: Drop non-empty schema over HTTP
- **WHEN** an admin deletes a schema that contains tables without `cascade=true`
- **THEN** the response is HTTP 409 and the schema is unchanged

#### Scenario: Reader cannot register
- **WHEN** a reader posts to the tables endpoint
- **THEN** the response is HTTP 403

### Requirement: Query listing for the caller
`GET /v1/statements` SHALL list the caller's recent statements with state and timing; admins SHALL see all users' statements.

#### Scenario: Reader sees own queries only
- **WHEN** a reader lists statements
- **THEN** only statements submitted by that user are returned

### Requirement: OpenAPI description
The gateway SHALL serve an OpenAPI 3 document at `/v1/openapi.json` describing every `/v1` route.

#### Scenario: Spec is valid
- **WHEN** the document is fetched and validated with a standard OpenAPI validator
- **THEN** it validates without errors and lists all routes above

### Requirement: Monitoring API passthrough
The gateway SHALL expose the scheduler monitoring REST API (`/api/*`, as defined in `observability`) on the same port, restricted to users with the `admin` role.

#### Scenario: Jobs list via gateway
- **WHEN** an admin requests `/api/jobs`
- **THEN** the job list is returned

#### Scenario: Reader denied
- **WHEN** a reader requests any `/api/*` route
- **THEN** the response is HTTP 403

### Requirement: Monitoring UI served by the gateway
The gateway SHALL serve the monitoring web UI at `/ui` on the same origin as `/api`, so that the UI authenticates with the same credentials.

#### Scenario: UI loads behind auth
- **WHEN** an admin opens `/ui` in a browser and enters credentials at the browser prompt
- **THEN** the UI loads and displays executors and queries fetched from `/api`
