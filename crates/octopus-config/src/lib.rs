//! Configuration types for the octopus-mpp processes.
//!
//! This crate has one job: turn a TOML file plus `OCTOPUS_*` environment
//! overrides into validated, typed configuration structs for
//! `octopus-scheduler` and `octopus-executor`, with secrets redacted in
//! `Debug` output.
//!
//! - [`layering`] assembles file and environment and deserializes the result;
//! - [`SecretString`] (re-exported from `secrecy`) holds a secret value:
//!   `Debug` prints `[REDACTED]`, there is no `Display` or `Serialize`, the
//!   value is read with [`ExposeSecret::expose_secret`], and its memory is
//!   wiped on drop. Only that final value is wiped: the copies made while
//!   loading (file text, TOML table, environment strings) are not. It has
//!   no `==`: comparing a credential a client sent needs a constant-time
//!   check;
//! - [`ConfigError`] says what is wrong, always naming the key.
//!
//! [`SchedulerConfig`] combines its own sections with those shared by both
//! processes ([`StorageConfig`], [`LoggingConfig`]) and with [`AuthConfig`];
//! [`ExecutorConfig`] does the same for the executor.

mod auth;
mod common;
mod error;
pub mod executor;
pub mod layering;
pub mod scheduler;
#[cfg(test)]
mod test_support;

pub use auth::{AuthConfig, Role, UnknownRole, UserConfig};
pub use common::{LogFormat, LoggingConfig, MAX_SECS, S3Config, StorageConfig};
pub use error::ConfigError;
pub use executor::ExecutorConfig;
pub use scheduler::SchedulerConfig;
pub use secrecy::{ExposeSecret, SecretString};
