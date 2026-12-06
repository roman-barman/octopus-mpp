//! Sections that the scheduler and the executor share: object storage and
//! logging, plus the small checks both processes' validation uses.

use serde::Deserialize;

use crate::{ConfigError, SecretString};

/// `[storage]`: where table data lives (design D5).
///
/// The scheduler and every executor must hold the same values, because the
/// scheduler plans against the store and the executors read from it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    /// `[storage.s3]`: an S3-compatible store such as MinIO. Without it only
    /// `file://` locations can be read.
    pub s3: Option<S3Config>,
}

/// `[storage.s3]`: one S3-compatible endpoint and its credentials.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3Config {
    /// The endpoint URL, e.g. `http://minio:9000`; `None` means AWS itself.
    pub endpoint: Option<String>,
    /// The region the endpoint expects; MinIO accepts any.
    #[serde(default = "default_region")]
    pub region: String,
    /// The access key id; `None` leaves credentials to the environment of
    /// the object store client.
    pub access_key_id: Option<String>,
    /// The secret access key, best given through
    /// `OCTOPUS_STORAGE_S3_SECRET_ACCESS_KEY` rather than the file.
    pub secret_access_key: Option<SecretString>,
    /// A session token for temporary credentials.
    pub session_token: Option<SecretString>,
    /// Address buckets as `endpoint/bucket` instead of `bucket.endpoint`;
    /// MinIO needs `true`.
    #[serde(default)]
    pub path_style: bool,
    /// Allow a plain `http://` endpoint.
    #[serde(default)]
    pub allow_http: bool,
}

fn default_region() -> String {
    "us-east-1".to_owned()
}

/// `[logging]`: how a process writes its log (`observability` spec).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoggingConfig {
    /// One JSON object per line, or human-readable key-value text.
    pub format: LogFormat,
    /// A filter in `tracing` directive syntax: `info`, or
    /// `info,octopus_gateway=debug` for a level per module.
    pub level: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            format: LogFormat::Text,
            level: "info".to_owned(),
        }
    }
}

/// The two log formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// One JSON object per line, for log collectors.
    Json,
    /// Key-value text, for people.
    Text,
}

impl StorageConfig {
    /// Rejects empty strings where a value is required to mean something.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let Some(s3) = &self.s3 else {
            return Ok(());
        };
        if let Some(endpoint) = &s3.endpoint {
            non_empty("storage.s3.endpoint", endpoint)?;
        }
        non_empty("storage.s3.region", &s3.region)
    }
}

impl LoggingConfig {
    /// Rejects an empty filter, which would silently log nothing.
    pub fn validate(&self) -> Result<(), ConfigError> {
        non_empty("logging.level", &self.level)
    }
}

/// Fails with the key when `value` is empty or only whitespace.
pub(crate) fn non_empty(key: &str, value: &str) -> Result<(), ConfigError> {
    if value.trim().is_empty() {
        return Err(invalid(&[key], "must not be empty"));
    }
    Ok(())
}

/// Fails with the key when `value` is zero.
pub(crate) fn positive(key: &str, value: u64) -> Result<(), ConfigError> {
    if value == 0 {
        return Err(invalid(&[key], "must be greater than 0"));
    }
    Ok(())
}

/// Builds a [`ConfigError::Invalid`].
pub(crate) fn invalid(keys: &[&str], message: impl Into<String>) -> ConfigError {
    ConfigError::Invalid {
        keys: keys.iter().map(|key| key.to_string()).collect(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests;
