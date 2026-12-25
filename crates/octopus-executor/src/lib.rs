//! The parts of the octopus-mpp executor process.
//!
//! One job: start Ballista's executor with our storage, options, and codecs.
//! The binary (`main.rs`) only reads the command line and the configuration;
//! the parts are a library so that each can be tested without a process.
//!
//! - [`process`] puts the parts together and runs the executor;
//! - [`health`] answers the probes of the orchestrator;
//! - [`logging`] turns `[logging]` into log output;
//! - [`settings`] turns the configuration into the settings of Ballista's
//!   executor;
//! - [`spill`] prepares the directory of the spill files and measures the
//!   space they may use;
//! - [`runtime`] builds the one DataFusion runtime that all sessions share.

pub mod health;
pub mod logging;
pub mod process;
pub mod runtime;
pub mod settings;
pub mod spill;
