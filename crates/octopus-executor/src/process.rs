//! The executor process: our parts, wired into Ballista's executor.

use std::fs;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ballista_core::error::BallistaError;
use ballista_core::ids::new_instance_id;
use ballista_core::utils::shutdown_signal;
use ballista_executor::executor_process::{raise_open_file_limit, start_executor_process};
use ballista_executor::health::ExecutorHealth;
use datafusion::error::DataFusionError;
use octopus_config::ExecutorConfig;
use octopus_storage::StorageRegistry;
use tokio::net::TcpListener;
use tracing::{info, warn};

use crate::health;
use crate::settings::{SettingsError, ballista_config, bind_address};
use crate::spill::{SpillError, SpillSpace, free_space, other_directories};

/// Why the executor did not start, or stopped with an error.
#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    /// The configuration does not fit Ballista.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    /// `[storage]` cannot be used, for example without credentials.
    #[error("storage: {0}")]
    Storage(DataFusionError),
    /// `data.work_dir` cannot be created.
    #[error("configuration key `data.work_dir`: cannot use `{}`: {cause}", path.display())]
    WorkDir {
        /// The configured directory.
        path: PathBuf,
        /// What is wrong with it.
        cause: io::Error,
    },
    /// The spill directory cannot be prepared.
    #[error(transparent)]
    Spill(#[from] SpillError),
    /// The port of the probes is taken or not allowed.
    #[error("configuration key `cluster.bind_health_port`: cannot listen on {0}: {1}")]
    HealthPort(SocketAddr, io::Error),
    /// Ballista's executor failed, for example because the scheduler could
    /// not be reached.
    #[error(transparent)]
    Ballista(#[from] BallistaError),
    /// The executor was registered and stopped without a signal.
    #[error("the executor stopped without being told to; the log says why")]
    Stopped,
}

/// Runs the executor until SIGTERM or Ctrl+C. Any other end is an error, also
/// a stop that the scheduler asks for: it does that when it has given up on
/// this executor, which should then start again. The storage registry comes
/// first, before any port is opened (design D5).
pub async fn run(config: &ExecutorConfig) -> Result<(), ProcessError> {
    // A task of its own, so that a signal during the steps below is not lost:
    // the listener exists only once something polls it.
    let signal = tokio::spawn(shutdown_signal());
    let host = bind_address(config)?;
    let stores = StorageRegistry::new(&config.storage).map_err(ProcessError::Storage)?;
    let id = config.id.clone().unwrap_or_else(new_instance_id);

    // Before the directories: a second process with this configuration stops
    // here, and not after it has deleted the files of the first one.
    let address = SocketAddr::new(host, config.cluster.bind_health_port);
    let listener = TcpListener::bind(address)
        .await
        .map_err(|error| ProcessError::HealthPort(address, error))?;

    let work_dir = &config.data.work_dir;
    fs::create_dir_all(work_dir).map_err(|cause| work_dir_error(config, cause))?;
    let spill_dir = &config.data.spill_dir;
    let spill = SpillSpace::prepare(spill_dir, &id, free_space)?;
    log_other_directories(config, &id);

    let ballista = ballista_config(config, &id, stores, &spill)?;
    let probes = axum::serve(listener, health::router(ballista.health.clone()));
    let probes = tokio::spawn(async move { probes.await });

    raise_open_file_limit();
    info!(executor_id = %id, spill_limit = spill.limit, "starting the executor");
    let health = ballista.health.clone();
    let executor = start_executor_process(Arc::new(ballista));
    let end = run_until_stopped(executor, signal, health).await;

    // The directory goes before the port of the probes, which keeps a second
    // process with this configuration out of it. If the scheduler never
    // accepted this executor, the id may belong to another one that runs, and
    // so may the files; then only an empty directory is removed.
    let removed = if end.registered {
        fs::remove_dir_all(&spill.dir)
    } else {
        fs::remove_dir(&spill.dir)
    };
    if let Err(error) = removed {
        warn!(dir = %spill.dir.display(), %error, "the spill directory stays");
    }
    probes.abort();
    end.result
}

/// How the executor ended.
struct End {
    /// Whether the scheduler had accepted it.
    registered: bool,
    result: Result<(), ProcessError>,
}

/// Runs Ballista's executor and tells a stop that was asked for from one that
/// was not. Ballista returns `Ok` for both once the executor is registered,
/// for example when `cluster.bind_port` is taken or the scheduler is gone;
/// an exit status of 0 would then keep a restart policy from restarting it.
async fn run_until_stopped<S>(
    executor: impl Future<Output = Result<(), BallistaError>>,
    signal: impl Future<Output = S>,
    health: ExecutorHealth,
) -> End {
    tokio::pin!(executor, signal);
    // The health state says how the last heartbeat went, so it turns false
    // again when the scheduler is away. That it was true once is kept here.
    let mut registered = false;
    let mut look = tokio::time::interval(Duration::from_millis(100));
    loop {
        // `biased`: on a signal Ballista starts to stop as well, and the
        // signal must be seen first.
        tokio::select! {
            biased;
            _ = &mut signal => break,
            result = &mut executor => return End {
                registered: registered || result.is_ok(),
                result: Err(result.map_or_else(ProcessError::from, |()| ProcessError::Stopped)),
            },
            _ = look.tick() => registered |= health.is_ready(),
        }
    }
    registered |= health.is_ready();
    // Ballista listens for signals only when it is registered. Before that
    // there is nothing to finish. A signal between the registration and the
    // first heartbeat also ends here, without a clean stop.
    let result = if registered { executor.await } else { Ok(()) };
    End {
        registered,
        result: result.map_err(ProcessError::from),
    }
}

fn work_dir_error(config: &ExecutorConfig, cause: io::Error) -> ProcessError {
    let path = config.data.work_dir.clone();
    ProcessError::WorkDir { path, cause }
}

/// Tells the operator what else is in `spill_dir` (design D7). Failing to
/// read it is no reason to stop.
fn log_other_directories(config: &ExecutorConfig, id: &str) {
    match other_directories(&config.data.spill_dir, id) {
        Ok(dirs) if dirs.is_empty() => {}
        Ok(dirs) => info!(
            ?dirs,
            "other directories in data.spill_dir: other executors use them, or a crash left them"
        ),
        Err(error) => warn!(%error, "cannot list data.spill_dir"),
    }
}

#[cfg(test)]
mod tests;
