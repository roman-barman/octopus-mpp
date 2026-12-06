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
//! The sections shared by both processes ([`StorageConfig`],
//! [`LoggingConfig`]) and the scheduler's [`AuthConfig`] are here; the
//! process structs that combine them follow.

mod auth;
mod common;
mod error;
pub mod layering;

pub use auth::{AuthConfig, Role, UserConfig};
pub use common::{LogFormat, LoggingConfig, S3Config, StorageConfig};
pub use error::ConfigError;
pub use secrecy::{ExposeSecret, SecretString};
