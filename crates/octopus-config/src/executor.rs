//! The executor's configuration (design D7, D10): one TOML file, every key
//! overridable by an `OCTOPUS_*` variable, laid out in sections by topic
//! (owner decision 2026-12-06).

use std::net::Ipv6Addr;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::ConfigError;
use crate::common::{
    LoggingConfig, SHARED_KEYS, StorageConfig, distinct_ports, invalid, non_empty, non_empty_path,
    positive, seconds,
};
use crate::layering::{self, EnvKey};

/// Everything `octopus-executor` reads at start-up.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutorConfig {
    /// A stable identifier shown in the monitoring API, logs, and metrics
    /// (`observability` spec); without it Ballista generates one per start.
    /// Two running executors must never share an id. What each choice means
    /// after a crash is in "When an executor crashes" of the operations
    /// guide. Letters, digits, `-`, and `_` only, because it names a
    /// directory.
    pub id: Option<String>,
    /// `[cluster]`: how to reach the scheduler and where to listen.
    pub cluster: ClusterConfig,
    /// `[resources]`: CPU and memory for tasks.
    #[serde(default)]
    pub resources: ResourcesConfig,
    /// `[data]`: the local directories and their clean-up. Required.
    pub data: DataConfig,
    /// `[storage]`: the object store, the same as on the scheduler.
    #[serde(default)]
    pub storage: StorageConfig,
    /// `[logging]`: log format and levels.
    #[serde(default)]
    pub logging: LoggingConfig,
}

/// `[cluster]`: the link to the scheduler and the executor's own ports,
/// which must be three different ones. None is published outside the
/// cluster: Ballista serves the first two without authentication (D3).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterConfig {
    /// The scheduler's cluster port as `http://host:port`, e.g.
    /// `http://scheduler:50050`. The connection is not encrypted, so
    /// `https://` is refused, as are a missing port and a path. Required.
    pub scheduler_url: String,
    /// How long a starting executor keeps trying to connect to the scheduler
    /// before it exits, from 1 to 65535. No effect once it is connected.
    /// Default: `60`.
    #[serde(default = "default_connect_timeout")]
    pub connect_timeout_secs: u16,
    /// The IP address to listen on, not a name. A specific one is also the
    /// address that the scheduler and the other executors connect to, so they
    /// must be able to reach it. With `0.0.0.0` they use the one from which
    /// this executor reaches the scheduler, which must be IPv4: in an IPv6
    /// network set the executor's own IPv6 address. `::` is refused.
    /// Default: `"0.0.0.0"`.
    #[serde(default = "default_bind_host")]
    pub bind_host: String,
    /// The port that serves shuffle and result data (Arrow Flight) to the
    /// cluster; never published outside it. Default: `50051`.
    #[serde(default = "default_bind_port")]
    pub bind_port: u16,
    /// The port on which the scheduler hands this executor its tasks
    /// (Ballista gRPC); never published outside the cluster.
    /// Default: `50052`.
    #[serde(default = "default_bind_grpc_port")]
    pub bind_grpc_port: u16,
    /// The HTTP port of the probes `/healthz` and `/readyz`.
    /// Default: `50053`.
    #[serde(default = "default_bind_health_port")]
    pub bind_health_port: u16,
}

fn default_connect_timeout() -> u16 {
    60
}

fn default_bind_host() -> String {
    "0.0.0.0".to_owned()
}

fn default_bind_port() -> u16 {
    50051
}

fn default_bind_grpc_port() -> u16 {
    50052
}

fn default_bind_health_port() -> u16 {
    50053
}

/// `[resources]`: what tasks may use (`query-execution` spec).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResourcesConfig {
    /// Task slots; without it, one per CPU.
    pub vcores: Option<u32>,
    /// The memory pool as a fraction of the machine's memory, above 0 and at
    /// most 1. Set this or `memory_pool_size`; with neither, 0.7.
    pub memory_pool_fraction: Option<f64>,
    /// The memory pool in bytes. Set this or `memory_pool_fraction`.
    pub memory_pool_size: Option<u64>,
}

/// `[data]`: the executor's local directories (D7).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataConfig {
    /// The directory of shuffle and result files. It must belong to this
    /// executor alone and hold nothing else: every directory in it is
    /// deleted at shutdown, and earlier once unchanged for
    /// `job_data_ttl_secs`. Required.
    pub work_dir: PathBuf,
    /// The directory of spill files of sort and aggregation, which go to
    /// `spill_dir/<executor id>/`; that subdirectory is emptied at
    /// start-up, and no other is touched. Without an `id` the files of a
    /// crashed executor stay here until someone deletes them. Must not
    /// overlap `work_dir`. Required.
    pub spill_dir: PathBuf,
    /// A job's data is removed from `work_dir` when this executor has not
    /// written to it for this long, even while the query still runs.
    /// Must exceed the longest query plus the scheduler's
    /// `cluster.result_retention_secs`, which the executor cannot check.
    /// Default: `86400`.
    #[serde(default = "default_job_data_ttl")]
    pub job_data_ttl_secs: u64,
    /// How often the sweep runs; data may outlive the TTL by up to one
    /// interval. Default: `3600`.
    #[serde(default = "default_cleanup_interval")]
    pub job_data_cleanup_interval_secs: u64,
}

fn default_job_data_ttl() -> u64 {
    86_400
}

fn default_cleanup_interval() -> u64 {
    3600
}

impl ClusterConfig {
    /// The host and the port of `scheduler_url`, as Ballista takes them. It
    /// always connects with `http://`, so any other scheme, and a path, would
    /// be dropped without a word; they are errors here (D10).
    pub fn scheduler_address(&self) -> Result<(String, u16), ConfigError> {
        host_and_port(&self.scheduler_url).ok_or_else(|| {
            let message = "must be http://host:port, without https:// or a path";
            invalid(&["cluster.scheduler_url"], message)
        })
    }
}

/// Splits `http://host:port`. The host is a name, an IPv4 address, or an IPv6
/// address in brackets, which stay in the result: Ballista builds a URL of it.
fn host_and_port(url: &str) -> Option<(String, u16)> {
    let (host, port) = url.strip_prefix("http://")?.rsplit_once(':')?;
    let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let valid = match host.strip_prefix('[') {
        Some(rest) => rest.strip_suffix(']')?.parse::<Ipv6Addr>().is_ok(),
        None => !host.is_empty() && host.chars().all(name),
    };
    // `parse` alone would accept `+50050`.
    let digits = port.chars().all(|c| c.is_ascii_digit());
    let port = port.parse().ok().filter(|port| *port != 0)?;
    (valid && digits).then(|| (host.to_owned(), port))
}

/// Every key of the executor, for environment overrides.
pub fn keys() -> Vec<EnvKey> {
    let own = [
        EnvKey::text("id"),
        EnvKey::text("cluster.scheduler_url"),
        EnvKey::toml("cluster.connect_timeout_secs"),
        EnvKey::text("cluster.bind_host"),
        EnvKey::toml("cluster.bind_port"),
        EnvKey::toml("cluster.bind_grpc_port"),
        EnvKey::toml("cluster.bind_health_port"),
        EnvKey::toml("resources.vcores"),
        EnvKey::toml("resources.memory_pool_fraction"),
        EnvKey::toml("resources.memory_pool_size"),
        EnvKey::text("data.work_dir"),
        EnvKey::text("data.spill_dir"),
        EnvKey::toml("data.job_data_ttl_secs"),
        EnvKey::toml("data.job_data_cleanup_interval_secs"),
    ];
    own.iter().chain(SHARED_KEYS).copied().collect()
}

impl ExecutorConfig {
    /// Loads the file at `path` with this process's environment and
    /// validates the result: what `octopus-executor` calls at start-up.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let config: Self = layering::load_from_process(path, &keys())?;
        config.validate()?;
        Ok(config)
    }

    /// Like [`ExecutorConfig::load`], from the file's text and a given
    /// environment. Like `load`, it reads the file system to resolve the two
    /// directories, so its result depends on the host.
    pub fn from_toml(
        text: &str,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        let config: Self = layering::parse(text, &keys(), env)?;
        config.validate()?;
        Ok(config)
    }

    /// The checks a single key's type cannot express. Reads the file
    /// system to resolve the two directories.
    pub fn validate(&self) -> Result<(), ConfigError> {
        // The id names the spill subdirectory that is emptied at start-up,
        // so `..` or a `/` in it would empty a directory outside spill_dir.
        if let Some(id) = &self.id {
            let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            if id.is_empty() || !id.chars().all(allowed) {
                let message = "must be letters, digits, `-`, or `_`: it names a directory";
                return Err(invalid(&["id"], message));
            }
        }
        self.cluster.scheduler_address()?;
        let timeout = self.cluster.connect_timeout_secs;
        let max = u64::from(u16::MAX);
        positive("cluster.connect_timeout_secs", timeout.into(), max)?;
        non_empty("cluster.bind_host", &self.cluster.bind_host)?;
        self.validate_ports()?;
        self.validate_resources()?;
        seconds("data.job_data_ttl_secs", self.data.job_data_ttl_secs)?;
        let interval = self.data.job_data_cleanup_interval_secs;
        seconds("data.job_data_cleanup_interval_secs", interval)?;
        non_empty_path("data.work_dir", &self.data.work_dir)?;
        non_empty_path("data.spill_dir", &self.data.spill_dir)?;
        self.validate_directories()?;
        self.storage.validate()?;
        self.logging.validate()
    }

    /// Three different ports, none of them 0: the executor tells the
    /// scheduler its configured ports, so one that the operating system picks
    /// would be announced as 0. The health port follows the same rule, since
    /// nobody could find it either.
    fn validate_ports(&self) -> Result<(), ConfigError> {
        let ports = [
            ("cluster.bind_port", self.cluster.bind_port),
            ("cluster.bind_grpc_port", self.cluster.bind_grpc_port),
            ("cluster.bind_health_port", self.cluster.bind_health_port),
        ];
        for (key, port) in ports {
            if port == 0 {
                return Err(invalid(&[key], "must not be 0"));
            }
        }
        distinct_ports(&ports)
    }

    /// At most one way to size the memory pool, and a sensible value.
    fn validate_resources(&self) -> Result<(), ConfigError> {
        let resources = &self.resources;
        if resources.vcores == Some(0) {
            return Err(invalid(&["resources.vcores"], "must be greater than 0"));
        }
        match (resources.memory_pool_fraction, resources.memory_pool_size) {
            (Some(_), Some(_)) => Err(invalid(
                &[
                    "resources.memory_pool_fraction",
                    "resources.memory_pool_size",
                ],
                "set one of the two, not both",
            )),
            (Some(fraction), None) if !(fraction > 0.0 && fraction <= 1.0) => Err(invalid(
                &["resources.memory_pool_fraction"],
                "must be above 0 and at most 1",
            )),
            (None, Some(0)) => Err(invalid(
                &["resources.memory_pool_size"],
                "must be greater than 0",
            )),
            _ => Ok(()),
        }
    }

    /// `spill_dir` and `work_dir` must be disjoint: the executor empties one
    /// and sweeps the other (D7). They are compared by component after
    /// [`resolve`], so a symlink, `..`, or a trailing slash cannot hide an
    /// overlap. This runs when the configuration loads; a link created
    /// later is not seen.
    fn validate_directories(&self) -> Result<(), ConfigError> {
        let work = resolve("data.work_dir", &self.data.work_dir)?;
        let spill = resolve("data.spill_dir", &self.data.spill_dir)?;
        if work.starts_with(&spill) || spill.starts_with(&work) {
            let message = format!(
                "must not be equal or inside each other; they resolve to `{}` and `{}`",
                spill.display(),
                work.display(),
            );
            return Err(invalid(&["data.spill_dir", "data.work_dir"], message));
        }
        Ok(())
    }
}

/// The path the operating system will use for `path`, which may not exist
/// yet. The absolute path is walked one component at a time, as the
/// operating system does: a component that exists is canonicalized at
/// once, so a symlink is followed before any later `..` applies to it, and
/// a `..` drops the last component of the path resolved so far. A component
/// that does not exist yet is kept as written; the executor creates it as
/// a plain directory. A component that exists but cannot be resolved (a
/// symlink whose target is missing, a loop, no access) is an error: the
/// directory it will point to cannot be known.
///
/// Exact on Linux and other Unix systems, which v1 targets. On Windows
/// `std::path::absolute` folds `..` before links are followed, and on a
/// case-insensitive file system the parts that do not exist yet are still
/// compared by case.
fn resolve(key: &str, path: &Path) -> Result<PathBuf, ConfigError> {
    let absolute = std::path::absolute(path)
        .map_err(|error| invalid(&[key], format!("cannot be made absolute: {error}")))?;
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => continue,
            Component::ParentDir => {
                resolved.pop();
                continue;
            }
            other => resolved.push(other),
        }
        if resolved.symlink_metadata().is_err() {
            continue;
        }
        resolved = resolved.canonicalize().map_err(|error| {
            let message = format!(
                "`{}` exists but cannot be resolved: {error}",
                resolved.display()
            );
            invalid(&[key], message)
        })?;
    }
    Ok(resolved)
}

#[cfg(test)]
mod tests;
