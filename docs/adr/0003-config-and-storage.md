# ADR-0003: Configuration and storage

- Status: accepted
- Date: 2026-12-24
- Source: design D5 and D10 of the OpenSpec change `v1-read-only-engine` (`openspec/changes/v1-read-only-engine/design.md` until the change is archived, then under `openspec/changes/archive/`)

## Context

The scheduler plans against the same object store that the executors read, and
both need its credentials. Ballista can take storage settings from SQL `SET`
statements, per session. `object_store` and delta-rs can fill in whatever is
missing from `AWS_*` variables or the cloud's metadata service, without saying
so.

## Decision

- **One TOML file per process**, read into typed structs in `octopus-config`.
  An `OCTOPUS_*` variable overrides any key. An unknown key or variable, or an
  invalid value, stops the process with an error that names it. The layering is
  our own code, and each process lists its keys, because a variable name cannot
  be split back into a key.
- **Secrets are `SecretString`**: redacted in `Debug`, never repeated in an
  error.
- **Storage is configured per process, never through SQL.** `octopus-storage`
  builds one `ObjectStoreRegistry` from `[storage.s3]`, once, before the
  process opens a port, and every session and task shares it.
- **The credential source is chosen once, at start** (owner decision,
  2026-12-18): the keys of `[storage.s3]`, then a complete set of `AWS_*`
  credential variables, then the instance metadata service, only against AWS
  itself. An incomplete set, or a custom endpoint without credentials, stops
  the process. No other `AWS_*` variable is read.
- **The reference is generated.** `docs/operations.md` takes its tables from
  the doc comments of the structs, and a test fails when they differ.

## Consequences

- An invalid setting, or a custom endpoint without credentials, stops the
  process at start. Other mistakes still show only at the first request to a
  bucket, for example a wrong endpoint or key, AWS itself without an instance
  role, an endpoint that needs `path_style`, or no `[storage.s3]` section.
- The same `[storage.s3]` must reach the scheduler and every executor; nothing
  compares them.
- All tables of a cluster share one endpoint and one set of credentials.
- An instance role does not work together with a custom endpoint, not even one
  that belongs to AWS.
- A new key needs its field, its entry in the key table, and a doc comment with
  its default; the tests name what is missing.

## Alternatives considered

- **Ballista's `CustomObjectStoreRegistry`, driven by `SET`.** Rejected:
  credentials in SQL are a security and auditing problem, and they would belong
  to a session, not to the cluster.
- **`AmazonS3Builder::from_env`.** Rejected: it also takes the endpoint and
  other settings from variables that our configuration does not mention.
