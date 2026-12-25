//! The DataFusion runtime of the executor (design D7).

use std::path::Path;
use std::sync::Arc;

use ballista_core::RuntimeProducer;
use datafusion::common::Result;
use datafusion::execution::object_store::ObjectStoreRegistry;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;

/// Builds the runtime of the process and returns the producer that hands it to
/// Ballista: the same runtime on every call, for every session.
///
/// Ballista asks the producer in two places. It decodes each request with new
/// tasks with a runtime straight from the producer, and a Parquet scan keeps
/// the footer cache of that runtime; a new runtime per call would mean an
/// empty cache per request. For running a task it asks through its session
/// cache, which would build one runtime per session and set of `octopus.*`
/// options. Sharing is safe because the object stores belong to the process
/// and not to a session (design D5). Ballista still gives every task a memory
/// pool of its own.
///
/// The spill limit is not set here: Ballista sets it on each runtime it gets,
/// from `max_temp_directory_size`.
pub fn shared_runtime_producer(
    stores: Arc<dyn ObjectStoreRegistry>,
    spill_dir: &Path,
) -> Result<RuntimeProducer> {
    let runtime = RuntimeEnvBuilder::new()
        .with_object_store_registry(stores)
        .with_temp_file_path(spill_dir)
        .build_arc()?;
    Ok(Arc::new(move |_session| Ok(Arc::clone(&runtime))))
}

#[cfg(test)]
mod tests;
