# octopus-config

Typed configuration for the two octopus-mpp processes.

**Single responsibility:** read one TOML file per process, apply `OCTOPUS_*`
environment overrides (environment wins), reject unknown keys and missing
required fields with an error that names the key, and keep secrets out of
`Debug` output and logs.

Every other crate in the workspace depends on this one; it depends on nothing
else in the workspace.

The doc comments of the structs are the source of the configuration
reference: every key says what it does and ends with "Required." or
"Default: `<TOML value>`.", unless it is optional. `tests/reference.rs` checks
that, and that the stated defaults are the real ones. It also generates the
tables of [`docs/operations.md`](../../docs/operations.md) and fails when they
are out of date; `UPDATE_DOCS=1 cargo test -p octopus-config --test reference`
rewrites them.
