//! Configuration types for the octopus-mpp processes.
//!
//! This crate has one job: turn a TOML file plus `OCTOPUS_*` environment
//! overrides into validated, typed configuration structs for
//! `octopus-scheduler` and `octopus-executor`, with secrets redacted in
//! `Debug` output.
//!
//! - [`layering`] assembles file and environment and deserializes the result;
//! - [`ConfigError`] says what is wrong, always naming the key.
//!
//! The process structs (scheduler, executor), the `SecretString` type, and
//! the cross-field validation build on these pieces.

mod error;
pub mod layering;

pub use error::ConfigError;
