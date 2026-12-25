//! Sections that the scheduler and the executor share: object storage and
//! logging, plus the small checks both processes' validation uses.

use std::path::Path;

use serde::Deserialize;

use crate::layering::EnvKey;
use crate::{ConfigError, ExposeSecret, SecretString};

/// `[storage]`: where table data lives (design D5).
///
/// The scheduler and every executor must hold the same values, because the
/// scheduler plans against the store and the executors read from it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    /// `[storage.s3]`: an S3-compatible store such as SeaweedFS. Without it
    /// only `file://` locations can be read.
    pub s3: Option<S3Config>,
}

/// `[storage.s3]`: one S3-compatible endpoint and its credentials. Without
/// this section only `file://` locations can be read.
///
/// The credentials of this section win. Without them the standard `AWS_*`
/// credential variables of the process are used, the first of these that is
/// set: static keys, web identity, container credentials. Last comes the
/// instance metadata service, only against AWS itself, never with an
/// `endpoint`. No other `AWS_*` variable is read, so the environment cannot
/// change the endpoint or the region (design D5).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3Config {
    /// The endpoint URL, e.g. `http://seaweedfs:8333`; without it, AWS
    /// itself. It is not treated as a secret, so it must not contain a user
    /// or password.
    pub endpoint: Option<String>,
    /// The region the endpoint expects. Default: `"us-east-1"`.
    #[serde(default = "default_region")]
    pub region: String,
    /// The access key id, set together with `secret_access_key`; without
    /// them the credentials come from the environment, as described above.
    pub access_key_id: Option<String>,
    /// The secret access key, best given through
    /// `OCTOPUS_STORAGE_S3_SECRET_ACCESS_KEY` rather than the file.
    pub secret_access_key: Option<SecretString>,
    /// A session token for temporary credentials; needs both keys.
    pub session_token: Option<SecretString>,
    /// Address buckets as `endpoint/bucket` instead of `bucket.endpoint`;
    /// a self-hosted server such as SeaweedFS usually needs `true`.
    /// Default: `false`.
    #[serde(default)]
    pub path_style: bool,
    /// Allow a plain `http://` endpoint. Default: `false`.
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
    /// `json` for one JSON object per line, `text` for human-readable
    /// key-value text. Default: `"text"`.
    pub format: LogFormat,
    /// A filter in `tracing` directive syntax: `info`, or
    /// `info,octopus_gateway=debug` for a level per module. The levels are
    /// `off`, `error`, `warn`, `info`, `debug`, and `trace`. One of them must
    /// stand alone: it applies to all other modules. No spaces, and a module
    /// always with its level. Default: `"info"`.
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

/// The keys of [`StorageConfig`] and [`LoggingConfig`], for a process's
/// key table.
pub(crate) const SHARED_KEYS: &[EnvKey] = &[
    EnvKey::text("storage.s3.endpoint"),
    EnvKey::text("storage.s3.region"),
    EnvKey::text("storage.s3.access_key_id"),
    EnvKey::text("storage.s3.secret_access_key"),
    EnvKey::text("storage.s3.session_token"),
    EnvKey::toml("storage.s3.path_style"),
    EnvKey::toml("storage.s3.allow_http"),
    EnvKey::text("logging.format"),
    EnvKey::text("logging.level"),
];

impl StorageConfig {
    /// Rejects what would only fail at the first scan: an empty or
    /// scheme-less endpoint, an empty region or credential, half a pair of
    /// static credentials, a session token without them, and a plain
    /// `http://` endpoint without `allow_http`. Also rejects a user or
    /// password in the endpoint, which `Debug` output would show, and a
    /// region, key id, or session token that no request header can hold.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let Some(s3) = &self.s3 else {
            return Ok(());
        };
        if let Some(endpoint) = &s3.endpoint {
            non_empty("storage.s3.endpoint", endpoint)?;
            // Any `@`, not only one where a URL parser sees a user: no real
            // endpoint has one, and a password with a `/` in it would hide
            // its `@` from the parser.
            if endpoint.contains('@') {
                let message = "must not contain a user or password (no `@`); credentials \
                               belong in storage.s3.access_key_id and \
                               storage.s3.secret_access_key";
                return Err(invalid(&["storage.s3.endpoint"], message));
            }
            let scheme = |prefix: &str| {
                let start = endpoint.get(..prefix.len());
                start.is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            };
            if !scheme("http://") && !scheme("https://") {
                let message = "must start with http:// or https://";
                return Err(invalid(&["storage.s3.endpoint"], message));
            }
            if scheme("http://") && !s3.allow_http {
                return Err(invalid(
                    &["storage.s3.endpoint", "storage.s3.allow_http"],
                    "a plain http:// endpoint needs allow_http = true",
                ));
            }
        }
        in_header("storage.s3.region", &s3.region)?;
        if let Some(id) = &s3.access_key_id {
            in_header("storage.s3.access_key_id", id)?;
        }
        if let Some(token) = &s3.session_token {
            in_header("storage.s3.session_token", token.expose_secret())?;
        }
        // Only signs the request and is never sent, so any character works.
        if let Some(secret) = &s3.secret_access_key {
            non_empty("storage.s3.secret_access_key", secret.expose_secret())?;
        }
        let keys = ["storage.s3.access_key_id", "storage.s3.secret_access_key"];
        if s3.access_key_id.is_some() != s3.secret_access_key.is_some() {
            return Err(invalid(&keys, "set both or neither"));
        }
        if s3.session_token.is_some() && s3.access_key_id.is_none() {
            let keys = ["storage.s3.session_token", keys[0], keys[1]];
            return Err(invalid(&keys, "a session token needs both keys"));
        }
        Ok(())
    }
}

impl LoggingConfig {
    /// Rejects a filter that would silently log almost nothing. `EnvFilter`
    /// takes a word that is not a level (`inof`, or `info` after a space) for
    /// the name of a module, and without a level that stands alone (`info=`,
    /// `info;a=debug`, `a=debug`) it drops the events of all modules that are
    /// not named. `off,a=debug` says so openly and is accepted. The rest of
    /// the syntax is not checked here:
    /// whoever installs the log subscriber parses it with
    /// `EnvFilter::try_new` and fails at start-up.
    pub fn validate(&self) -> Result<(), ConfigError> {
        const KEY: &str = "logging.level";
        const LEVELS: [&str; 6] = ["off", "error", "warn", "info", "debug", "trace"];
        non_empty(KEY, &self.level)?;
        if self.level.contains(char::is_whitespace) {
            return Err(invalid(&[KEY], "must not contain spaces"));
        }
        let is_level = |word: &str| LEVELS.iter().any(|level| level.eq_ignore_ascii_case(word));
        for part in self.level.split(',') {
            if part.ends_with('=') || !part.contains('=') && !is_level(part) {
                let message = format!("`{part}` is not a level; a module needs one: `module=info`");
                return Err(invalid(&[KEY], message));
            }
        }
        if !self.level.split(',').any(is_level) {
            let message = "needs a level for all other modules, as in `info,module=debug`";
            return Err(invalid(&[KEY], message));
        }
        Ok(())
    }
}

/// Fails with the key when `value` is empty or starts or ends with
/// whitespace: a stray space from an environment variable would otherwise
/// turn into a name or address that matches nothing. The error does not
/// echo the value, which may be a secret.
pub(crate) fn non_empty(key: &str, value: &str) -> Result<(), ConfigError> {
    if value.is_empty() || value.trim() != value {
        let message = "must not be empty or start or end with whitespace";
        return Err(invalid(&[key], message));
    }
    Ok(())
}

/// Like [`non_empty`], for a value that `object_store` puts into a header of
/// every signed request: it panics on a character a header cannot hold.
fn in_header(key: &str, value: &str) -> Result<(), ConfigError> {
    non_empty(key, value)?;
    if !value.bytes().all(|byte| matches!(byte, b' '..=b'~')) {
        let message = "must contain only printable ASCII characters";
        return Err(invalid(&[key], message));
    }
    Ok(())
}

/// The longest duration a `_secs` key accepts, and `octopus.query_timeout`
/// with it: 100 years. Far beyond any sensible setting, and small enough that
/// adding a few of them to an `Instant` or to each other cannot overflow.
pub const MAX_SECS: u64 = 100 * 365 * 24 * 3600;

/// Fails with the key unless `value` is a duration of 1 s to [`MAX_SECS`].
pub(crate) fn seconds(key: &str, value: u64) -> Result<(), ConfigError> {
    if value == 0 || value > MAX_SECS {
        return Err(invalid(
            &[key],
            format!("must be from 1 to {MAX_SECS} seconds"),
        ));
    }
    Ok(())
}

/// Like [`non_empty`], for a path.
pub(crate) fn non_empty_path(key: &str, path: &Path) -> Result<(), ConfigError> {
    non_empty(key, &path.to_string_lossy())
}

/// Fails with the key unless `value` is from 1 to `max`.
pub(crate) fn positive(key: &str, value: u64, max: u64) -> Result<(), ConfigError> {
    if value == 0 || value > max {
        return Err(invalid(&[key], format!("must be from 1 to {max}")));
    }
    Ok(())
}

/// Fails with both keys when two listeners of a process have the same port.
/// Two ports 0 are not the same: the operating system picks each.
pub(crate) fn distinct_ports(ports: &[(&str, u16)]) -> Result<(), ConfigError> {
    for (index, (first, port)) in ports.iter().enumerate() {
        for (second, other) in &ports[index + 1..] {
            if port == other && *port != 0 {
                return Err(invalid(&[first, second], "must be different ports"));
            }
        }
    }
    Ok(())
}

/// Builds a [`ConfigError::Invalid`].
pub(crate) fn invalid(keys: &[&str], message: impl Into<String>) -> ConfigError {
    debug_assert!(!keys.is_empty(), "every configuration error names a key");
    ConfigError::Invalid {
        keys: keys.iter().map(|key| key.to_string()).collect(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests;
