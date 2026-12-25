use std::num::NonZeroU64;

use ballista_executor::runtime_cache::{
    DefaultSessionRuntimeCache, MemoryPoolPolicy, SessionRuntimeCache,
};
use datafusion::execution::memory_pool::GreedyMemoryPool;
use datafusion::execution::runtime_env::RuntimeEnv;
use datafusion::prelude::SessionConfig;
use octopus_codec::OctopusOptions;
use octopus_config::StorageConfig;
use octopus_storage::StorageRegistry;
use tempfile::TempDir;

use super::*;

fn producer(spill_dir: &TempDir) -> RuntimeProducer {
    let stores = StorageRegistry::new(&StorageConfig::default()).unwrap();
    shared_runtime_producer(Arc::new(stores), spill_dir.path()).unwrap()
}

/// The configuration of a session with this `octopus.query_timeout`.
fn session(timeout_secs: u64) -> SessionConfig {
    SessionConfig::new().with_option_extension(OctopusOptions {
        query_timeout_secs: NonZeroU64::new(timeout_secs),
        ..Default::default()
    })
}

fn assert_shared(one: &RuntimeEnv, other: &RuntimeEnv) {
    assert!(Arc::ptr_eq(
        &one.cache_manager.get_file_metadata_cache(),
        &other.cache_manager.get_file_metadata_cache()
    ));
    assert!(Arc::ptr_eq(&one.disk_manager, &other.disk_manager));
    assert!(Arc::ptr_eq(
        &one.object_store_registry,
        &other.object_store_registry
    ));
}

/// The path on which Ballista decodes the tasks that the scheduler pushes.
#[test]
fn the_producer_gives_every_session_the_same_runtime() {
    let spill_dir = tempfile::tempdir().unwrap();
    let producer = producer(&spill_dir);
    assert_shared(
        &producer(&session(30)).unwrap(),
        &producer(&session(60)).unwrap(),
    );
}

/// The path on which Ballista runs a task: through its cache of session
/// runtimes, with a new memory pool on top, as its executor process does.
#[test]
fn sessions_share_the_runtime_through_ballistas_cache_but_not_the_memory() {
    let spill_dir = tempfile::tempdir().unwrap();
    let new_pool: MemoryPoolPolicy = Arc::new(|base, _session, _vcores| {
        RuntimeEnvBuilder::from_runtime_env(&base)
            .with_memory_pool(Arc::new(GreedyMemoryPool::new(1024)))
            .build_arc()
    });
    let cache = DefaultSessionRuntimeCache::new(producer(&spill_dir), new_pool, 16);
    let one = cache.produce_runtime("a", &session(30), 1).unwrap();
    let other = cache.produce_runtime("b", &session(60), 1).unwrap();
    assert_shared(&one, &other);
    assert!(!Arc::ptr_eq(&one.memory_pool, &other.memory_pool));
}

#[test]
fn spill_files_go_to_the_given_directory() {
    let spill_dir = tempfile::tempdir().unwrap();
    let runtime = producer(&spill_dir)(&session(30)).unwrap();
    // The disk manager creates its directories with the first file.
    let _file = runtime.disk_manager.create_tmp_file("test").unwrap();
    let dirs = runtime.disk_manager.temp_dir_paths();
    assert_eq!(dirs.len(), 1);
    assert_eq!(dirs[0].parent(), Some(spill_dir.path()));
}
