//! The scheduler's configuration (design D10): one TOML file, every key
//! overridable by an `OCTOPUS_*` variable.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::ConfigError;
use crate::auth::AuthConfig;
use crate::common::{
    LoggingConfig, SHARED_KEYS, StorageConfig, invalid, non_empty, non_empty_path, positive,
    seconds,
};
use crate::layering::{self, EnvKey};

/// Everything `octopus-scheduler` reads at start-up.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchedulerConfig {
    /// `[cluster]`: the executor-facing port and result retention.
    #[serde(default)]
    pub cluster: ClusterConfig,
    /// `[flight_sql]`: the Flight SQL client port.
    #[serde(default)]
    pub flight_sql: FlightSqlConfig,
    /// `[http]`: the HTTP gateway port and statement limits.
    #[serde(default)]
    pub http: HttpConfig,
    /// `[storage]`: the object store, the same as on every executor.
    #[serde(default)]
    pub storage: StorageConfig,
    /// `[catalog]`: where the table catalog is kept. Required.
    pub catalog: CatalogConfig,
    /// `[auth]`: users and session lifetime.
    #[serde(default)]
    pub auth: AuthConfig,
    /// `[history]`: the durable query history. Required.
    pub history: HistoryConfig,
    /// `[logging]`: log format and levels.
    #[serde(default)]
    pub logging: LoggingConfig,
}

/// `[cluster]`: the Ballista gRPC port that only executors talk to (D3).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClusterConfig {
    /// The address to listen on. Default: `"0.0.0.0"`.
    pub bind_host: String,
    /// The executor-facing port; never published outside the cluster. As
    /// for every port of the scheduler, 0 lets the operating system pick
    /// one (for tests). Default: `50050`.
    pub bind_port: u16,
    /// How long the results of a finished query stay retrievable (D7).
    /// Default: `1800`.
    pub result_retention_secs: u64,
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            bind_host: "0.0.0.0".to_owned(),
            bind_port: 50050,
            result_retention_secs: 1800,
        }
    }
}

/// `[flight_sql]`: the Arrow Flight SQL port for clients (D3).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FlightSqlConfig {
    /// The address to listen on. Default: `"0.0.0.0"`.
    pub bind_host: String,
    /// The Flight SQL port. Default: `50060`.
    pub bind_port: u16,
}

impl Default for FlightSqlConfig {
    fn default() -> Self {
        Self {
            bind_host: "0.0.0.0".to_owned(),
            bind_port: 50060,
        }
    }
}

/// `[http]`: the HTTP gateway (D3, D7).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HttpConfig {
    /// The address to listen on. Default: `"0.0.0.0"`.
    pub bind_host: String,
    /// The HTTP port: `/v1/*`, `/api/*`, `/metrics`, probes.
    /// Default: `8080`.
    pub bind_port: u16,
    /// A statement whose results are not fetched for this long is
    /// cancelled or, when finished, dropped with its results; must be
    /// below `cluster.result_retention_secs`.
    /// Default: `600`.
    pub statement_idle_timeout_secs: u64,
    /// The longest one page fetch from the executors may take.
    /// Default: `30`.
    pub page_fetch_timeout_secs: u64,
    /// Rows per result page, at most 1 000 000: the gateway holds one
    /// page per statement in memory (D7). Default: `10000`.
    pub page_rows: u64,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            bind_host: "0.0.0.0".to_owned(),
            bind_port: 8080,
            statement_idle_timeout_secs: 600,
            page_fetch_timeout_secs: 30,
            page_rows: 10_000,
        }
    }
}

/// `[catalog]`: the persistent table catalog (D4).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogConfig {
    /// The SQLite file of the catalog. Required.
    pub path: PathBuf,
}

/// `[history]`: the durable record of finished queries (D11).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryConfig {
    /// The directory of Ballista's event log. Required.
    pub event_log_dir: PathBuf,
    /// Records older than this are deleted; the default is 30 days.
    /// Default: `2592000`.
    #[serde(default = "default_history_retention")]
    pub retention_secs: u64,
}

fn default_history_retention() -> u64 {
    30 * 24 * 3600
}

/// Every key of the scheduler, for environment overrides.
pub fn keys() -> Vec<EnvKey> {
    let own = [
        EnvKey::text("cluster.bind_host"),
        EnvKey::toml("cluster.bind_port"),
        EnvKey::toml("cluster.result_retention_secs"),
        EnvKey::text("flight_sql.bind_host"),
        EnvKey::toml("flight_sql.bind_port"),
        EnvKey::text("http.bind_host"),
        EnvKey::toml("http.bind_port"),
        EnvKey::toml("http.statement_idle_timeout_secs"),
        EnvKey::toml("http.page_fetch_timeout_secs"),
        EnvKey::toml("http.page_rows"),
        EnvKey::text("catalog.path"),
        EnvKey::toml("auth.idle_timeout_secs"),
        EnvKey::toml("auth.users"),
        EnvKey::text("history.event_log_dir"),
        EnvKey::toml("history.retention_secs"),
    ];
    own.iter().chain(SHARED_KEYS).copied().collect()
}

impl SchedulerConfig {
    /// Loads the file at `path` with this process's environment and
    /// validates the result: what `octopus-scheduler` calls at start-up.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let config: Self = layering::load_from_process(path, &keys())?;
        config.validate()?;
        Ok(config)
    }

    /// Like [`SchedulerConfig::load`], from the file's text and a given
    /// environment.
    pub fn from_toml(
        text: &str,
        env: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Self, ConfigError> {
        let config: Self = layering::parse(text, &keys(), env)?;
        config.validate()?;
        Ok(config)
    }

    /// The checks a single key's type cannot express.
    pub fn validate(&self) -> Result<(), ConfigError> {
        non_empty("cluster.bind_host", &self.cluster.bind_host)?;
        non_empty("flight_sql.bind_host", &self.flight_sql.bind_host)?;
        non_empty("http.bind_host", &self.http.bind_host)?;
        seconds(
            "cluster.result_retention_secs",
            self.cluster.result_retention_secs,
        )?;
        seconds(
            "http.statement_idle_timeout_secs",
            self.http.statement_idle_timeout_secs,
        )?;
        seconds(
            "http.page_fetch_timeout_secs",
            self.http.page_fetch_timeout_secs,
        )?;
        positive("http.page_rows", self.http.page_rows, 1_000_000)?;
        seconds("history.retention_secs", self.history.retention_secs)?;
        self.validate_ports()?;
        // D7: the idle sweeper must drop a statement before its results
        // are removed, or a slow client would see files vanish first.
        if self.http.statement_idle_timeout_secs >= self.cluster.result_retention_secs {
            return Err(invalid(
                &[
                    "http.statement_idle_timeout_secs",
                    "cluster.result_retention_secs",
                ],
                "the statement idle timeout must be less than the result retention",
            ));
        }
        non_empty_path("catalog.path", &self.catalog.path)?;
        non_empty_path("history.event_log_dir", &self.history.event_log_dir)?;
        self.auth.validate()?;
        self.storage.validate()?;
        self.logging.validate()
    }

    /// The three listeners need three different ports; the same port on
    /// two of them would fail at bind time without naming a key.
    fn validate_ports(&self) -> Result<(), ConfigError> {
        let ports = [
            ("cluster.bind_port", self.cluster.bind_port),
            ("flight_sql.bind_port", self.flight_sql.bind_port),
            ("http.bind_port", self.http.bind_port),
        ];
        for (index, (first, port)) in ports.iter().enumerate() {
            for (second, other) in &ports[index + 1..] {
                if port == other && *port != 0 {
                    return Err(invalid(&[first, second], "must be different ports"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
