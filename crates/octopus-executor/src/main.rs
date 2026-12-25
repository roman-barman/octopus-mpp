//! The octopus-mpp executor process: `octopus-executor --config <file>`.
//!
//! Everything it does is in the library of this crate; see
//! [`octopus_executor::process`].

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use octopus_config::ExecutorConfig;
use octopus_executor::{logging, process};

/// The octopus-mpp executor: runs the tasks that the scheduler sends it.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// The TOML configuration file; `OCTOPUS_*` variables override it.
    #[arg(long)]
    config: PathBuf,
}

fn main() -> ExitCode {
    match start(&Args::parse().config) {
        Ok(()) => ExitCode::SUCCESS,
        // Not a log event: the error may be about the logging itself.
        Err(error) => {
            eprintln!("octopus-executor: {error}");
            ExitCode::FAILURE
        }
    }
}

fn start(path: &Path) -> Result<(), Box<dyn Error>> {
    let config = ExecutorConfig::load(path)?;
    logging::init(&config.logging)?;
    // Secrets are redacted by their type.
    tracing::info!(?config, "configuration loaded");
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(process::run(&config))?;
    Ok(())
}
