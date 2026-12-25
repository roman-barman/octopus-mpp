//! The settings that Ballista's executor is started with.

use std::net::{IpAddr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::Arc;

use ballista_core::config::TaskSchedulingPolicy;
use ballista_core::extension::SessionConfigExt;
use ballista_executor::executor_process::ExecutorProcessConfig;
use datafusion::error::DataFusionError;
use datafusion::prelude::SessionConfig;
use octopus_codec::{OctopusLogicalCodec, OctopusOptions, OctopusPhysicalCodec};
use octopus_config::{ConfigError, ExecutorConfig};
use octopus_storage::StorageRegistry;

use crate::runtime::shared_runtime_producer;
use crate::spill::SpillSpace;

/// Why the configuration cannot be turned into Ballista's settings.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// A value that `octopus-config` could not refuse by itself.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// Ballista binds to an address and does not resolve names.
    #[error("configuration key `cluster.bind_host`: must be an IP address, not `{0}`")]
    BindHost(String),
    /// The scheduler would take the source address of the registration, and
    /// Ballista puts an IPv6 one into a URL without the brackets it needs.
    #[error("configuration key `cluster.bind_host`: `::` does not work; use one IPv6 address")]
    AllIpv6,
    /// Ballista takes the path as a string.
    #[error("configuration key `data.work_dir`: `{}` is not UTF-8", .0.display())]
    WorkDir(PathBuf),
    /// The DataFusion runtime cannot be built.
    #[error("cannot build the DataFusion runtime: {0}")]
    Runtime(DataFusionError),
}

/// What Ballista's executor is started with. Fields that are not set here
/// keep Ballista's defaults.
pub fn ballista_config(
    config: &ExecutorConfig,
    id: &str,
    stores: StorageRegistry,
    spill: &SpillSpace,
) -> Result<ExecutorProcessConfig, SettingsError> {
    let (scheduler_host, scheduler_port) = config.cluster.scheduler_address()?;
    let work_dir = &config.data.work_dir;
    let not_utf8 = || SettingsError::WorkDir(work_dir.clone());
    let work_dir = work_dir.to_str().ok_or_else(not_utf8)?;
    let runtime =
        shared_runtime_producer(Arc::new(stores), &spill.dir).map_err(SettingsError::Runtime)?;
    let address = bind_address(config)?;
    let host = match address {
        // Ballista and the scheduler append `:port` to it.
        IpAddr::V6(address) => format!("[{address}]"),
        IpAddr::V4(address) => address.to_string(),
    };
    let defaults = ExecutorProcessConfig::default();
    Ok(ExecutorProcessConfig {
        executor_id: id.to_owned(),
        // The address that the cluster connects to. Without it the scheduler
        // takes the one that the registration comes from, which is right only
        // for `0.0.0.0` in an IPv4 network.
        external_host: (!address.is_unspecified()).then(|| host.clone()),
        bind_host: host,
        port: config.cluster.bind_port,
        grpc_port: config.cluster.bind_grpc_port,
        scheduler_host,
        scheduler_port,
        scheduler_connect_timeout_seconds: config.cluster.connect_timeout_secs,
        // The mode that design D9 builds on.
        task_scheduling_policy: TaskSchedulingPolicy::PushStaged,
        // Ballista reads 0 as "one per CPU".
        vcores: config.resources.vcores.unwrap_or(0) as usize,
        memory_pool_size: config.resources.memory_pool_size,
        memory_pool_fraction: config
            .resources
            .memory_pool_fraction
            .unwrap_or(defaults.memory_pool_fraction),
        work_dir: Some(work_dir.to_owned()),
        job_data_ttl_seconds: config.data.job_data_ttl_secs,
        job_data_clean_up_interval_seconds: config.data.job_data_cleanup_interval_secs,
        max_temp_directory_size: Some(spill.limit),
        override_runtime_producer: Some(runtime),
        override_config_producer: Some(Arc::new(session_config)),
        override_logical_codec: Some(Arc::new(OctopusLogicalCodec::new(&config.storage))),
        override_physical_codec: Some(Arc::new(OctopusPhysicalCodec::new(&config.storage))),
        ..defaults
    })
}

/// The empty session configuration into which Ballista decodes the options of
/// a task. It keeps only namespaces that are registered here.
fn session_config() -> SessionConfig {
    SessionConfig::new_with_ballista().with_option_extension(OctopusOptions::default())
}

/// The address that all ports of the executor are opened on.
pub(crate) fn bind_address(config: &ExecutorConfig) -> Result<IpAddr, SettingsError> {
    let host = &config.cluster.bind_host;
    let refused = |_| SettingsError::BindHost(host.clone());
    let address: IpAddr = host.parse().map_err(refused)?;
    if address == IpAddr::V6(Ipv6Addr::UNSPECIFIED) {
        return Err(SettingsError::AllIpv6);
    }
    Ok(address)
}

#[cfg(test)]
mod tests;
