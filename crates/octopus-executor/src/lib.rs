//! The parts of the octopus-mpp executor process.
//!
//! One job: prepare what Ballista's executor is started with. The binary
//! (`main.rs`) puts the parts together; they are a library so that each can be
//! tested without a process.
//!
//! - [`health`] answers the probes of the orchestrator;
//! - [`logging`] turns `[logging]` into log output;
//! - [`settings`] turns the configuration into the settings of Ballista's
//!   executor;
//! - [`spill`] prepares the directory of the spill files and measures the
//!   space they may use;
//! - [`runtime`] builds the one DataFusion runtime that all sessions share.

pub mod health;
pub mod logging;
pub mod runtime;
pub mod settings;
pub mod spill;
