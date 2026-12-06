//! File plus environment: how a configuration is assembled before it is typed.
//!
//! Loading happens in three steps, each in its own function:
//!
//! 1. the TOML file is parsed into an untyped [`toml::Table`];
//! 2. every `OCTOPUS_*` environment variable replaces (or adds) one key of
//!    that table, so the environment wins over the file (`apply_env`);
//! 3. the table is deserialized into the process's struct, whose
//!    `#[serde(deny_unknown_fields)]` rejects unknown keys
//!    (`deserialize`).
//!
//! An environment variable name cannot be turned back into a key by splitting
//! on `_`, because keys contain `_` themselves (`OCTOPUS_CLUSTER_BIND_PORT`
//! is `cluster.bind_port`, not `cluster.bind.port`). So each process lists
//! its keys explicitly in an [`EnvKey`] table, and the variable name is
//! derived from the key, never the other way round.

use std::ffi::OsString;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::ConfigError;

/// The prefix of every environment variable that overrides a key.
pub const ENV_PREFIX: &str = "OCTOPUS_";

/// How the text of an environment variable becomes a TOML value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvKind {
    /// Taken verbatim as a string: `OCTOPUS_STORAGE_S3_ENDPOINT=http://b`.
    /// Used for every string key, so a secret that happens to look like a
    /// number stays a string.
    Text,
    /// Parsed as a TOML value: `8080`, `true`, `["a", "b"]`, or an array of
    /// inline tables for keys such as `auth.users`.
    Toml,
}

/// One configuration key that an environment variable may override.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvKey {
    /// The dotted path of the key, as written in TOML: `cluster.bind_port`.
    pub path: &'static str,
    /// How the variable's text is turned into a value.
    pub kind: EnvKind,
}

impl EnvKey {
    /// A string key, taken verbatim from the environment.
    pub const fn text(path: &'static str) -> Self {
        Self {
            path,
            kind: EnvKind::Text,
        }
    }

    /// A key of any other type, parsed as a TOML value.
    pub const fn toml(path: &'static str) -> Self {
        Self {
            path,
            kind: EnvKind::Toml,
        }
    }

    /// The environment variable for this key: `OCTOPUS_` followed by the
    /// path in upper case with `.` replaced by `_`.
    pub fn var_name(&self) -> String {
        format!("{ENV_PREFIX}{}", self.path.replace('.', "_").to_uppercase())
    }
}

/// What the binaries call: [`load`] with this process's own environment,
/// read through [`process_env`] so that a foreign variable that is not
/// Unicode cannot panic the process.
pub fn load_from_process<T: DeserializeOwned>(
    path: &Path,
    keys: &[EnvKey],
) -> Result<T, ConfigError> {
    load(path, keys, process_env(std::env::vars_os())?)
}

/// Reads the file at `path`, applies the environment, and deserializes.
pub fn load<T: DeserializeOwned>(
    path: &Path,
    keys: &[EnvKey],
    env: impl IntoIterator<Item = (String, String)>,
) -> Result<T, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|cause| ConfigError::Read {
        path: path.display().to_string(),
        cause,
    })?;
    parse(&text, keys, env)
}

/// Like [`load`], from the text of the file. `env` is passed in so that
/// tests need not change the process environment. A key table with a
/// conflict ([`key_table_conflict`]) is refused before anything is read.
pub fn parse<T: DeserializeOwned>(
    text: &str,
    keys: &[EnvKey],
    env: impl IntoIterator<Item = (String, String)>,
) -> Result<T, ConfigError> {
    if let Some(conflict) = key_table_conflict(keys) {
        return Err(ConfigError::KeyTable { conflict });
    }
    let mut table: toml::Table = toml::from_str(text).map_err(|error| syntax(text, &error))?;
    apply_env(&mut table, keys, env)?;
    deserialize(table)
}

/// Keeps the variables whose name starts with `OCTOPUS_` in any case.
///
/// `std::env::vars()` panics on a name or value that is not valid Unicode,
/// even for a variable that has nothing to do with us; this function skips
/// those and fails only when one of ours is affected.
pub fn process_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<Vec<(String, String)>, ConfigError> {
    let mut ours = Vec::new();
    for (name, value) in vars {
        let lossy = name.to_string_lossy();
        if !has_prefix(&lossy) {
            continue;
        }
        let not_unicode = || ConfigError::EnvNotUnicode {
            var: lossy.to_string(),
        };
        let name = name.to_str().ok_or_else(not_unicode)?.to_owned();
        let value = value.into_string().map_err(|_| not_unicode())?;
        ours.push((name, value));
    }
    Ok(ours)
}

/// Describes the first conflict in a process's key table, if any.
///
/// Two keys conflict when they share a variable name (`a.b_c` and `a_b.c`
/// are both `OCTOPUS_A_B_C`, so the variable would set only one of them), or
/// when one is a table that contains the other (`storage` and
/// `storage.endpoint`: the result would depend on the order of the
/// environment). [`parse`], the only way in, refuses such a table, and every process's key
/// table gets a unit test with it, so a conflict fails in CI, not in production.
pub fn key_table_conflict(keys: &[EnvKey]) -> Option<String> {
    for (index, first) in keys.iter().enumerate() {
        for second in &keys[index + 1..] {
            let (a, b) = (first.path, second.path);
            if first.var_name() == second.var_name() {
                return Some(format!("`{a}` and `{b}` share {}", first.var_name()));
            }
            if b.starts_with(&format!("{a}.")) || a.starts_with(&format!("{b}.")) {
                return Some(format!("`{a}` and `{b}` overlap"));
            }
        }
    }
    None
}

/// Whether `var` carries our prefix, ignoring case, so that a lower-case
/// `octopus_cluster_bind_port` is reported instead of silently ignored.
fn has_prefix(var: &str) -> bool {
    var.get(..ENV_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(ENV_PREFIX))
}

/// Builds a [`ConfigError::Syntax`] from the position of `error` in `text`.
fn syntax(text: &str, error: &toml::de::Error) -> ConfigError {
    let offset = error.span().map_or(0, |span| span.start);
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |index| index + 1);
    let column = before[line_start..].chars().count() + 1;
    ConfigError::Syntax {
        line,
        column,
        message: error.message().trim_end().to_owned(),
    }
}

/// Writes every `OCTOPUS_*` variable of `env` into `table` at its key.
///
/// A variable without the prefix is ignored; a variable with the prefix in
/// any case that matches no key in `keys` exactly is an error.
fn apply_env(
    table: &mut toml::Table,
    keys: &[EnvKey],
    env: impl IntoIterator<Item = (String, String)>,
) -> Result<(), ConfigError> {
    for (var, text) in env {
        if !has_prefix(&var) {
            continue;
        }
        let Some(key) = keys.iter().find(|key| key.var_name() == var) else {
            return Err(ConfigError::UnknownEnvVar { var });
        };
        let value = env_value(&var, key, text)?;
        insert(table, key.path, value)?;
    }
    Ok(())
}

/// Turns the text of `var` into the value for `key`.
fn env_value(var: &str, key: &EnvKey, text: String) -> Result<toml::Value, ConfigError> {
    if key.kind == EnvKind::Text {
        return Ok(toml::Value::String(text));
    }
    let invalid = |message: String| ConfigError::EnvValue {
        var: var.to_owned(),
        key: key.path.to_owned(),
        message,
    };
    // A TOML value cannot be parsed on its own, only as the right-hand side
    // of a key; anything that adds a second key (a newline followed by
    // `x = 1`) is rejected rather than silently dropped.
    // Only the parser's message is kept: its full text quotes the value,
    // which may be a secret.
    let mut parsed: toml::Table = toml::from_str(&format!("value = {text}"))
        .map_err(|error| invalid(error.message().trim_end().to_owned()))?;
    match (parsed.remove("value"), parsed.is_empty()) {
        (Some(value), true) => Ok(value),
        _ => Err(invalid("expected exactly one value".to_owned())),
    }
}

/// Sets `table[path] = value`, creating the intermediate tables.
fn insert(table: &mut toml::Table, path: &str, value: toml::Value) -> Result<(), ConfigError> {
    let mut segments: Vec<&str> = path.split('.').collect();
    let Some(last) = segments.pop() else {
        return Ok(());
    };
    let mut current = table;
    for (depth, segment) in segments.iter().enumerate() {
        let entry = current
            .entry(segment.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let toml::Value::Table(next) = entry else {
            return Err(ConfigError::Key {
                key: segments[..=depth].join("."),
                message: "expected a table, so the environment cannot set a key inside it"
                    .to_owned(),
            });
        };
        current = next;
    }
    current.insert(last.to_owned(), value);
    Ok(())
}

/// Deserializes the assembled table into `T`, naming the key on error.
///
/// `serde_path_to_error` records where deserialization stopped. For an
/// unknown key or a wrong type that is the key itself; for a missing key it
/// is the table that lacks it, so the missing field's name is appended. A
/// message is kept whole only for an unknown, missing, or duplicate field,
/// which quotes key names alone. Any other (wrong type, unknown enum variant)
/// may quote the value before `, expected `, so only the text after it is
/// kept, or nothing when there is no such text. A custom deserializer whose
/// message puts the value after `, expected ` would defeat this; the crate's
/// own types have none.
fn deserialize<T: DeserializeOwned>(table: toml::Table) -> Result<T, ConfigError> {
    serde_path_to_error::deserialize(toml::Value::Table(table)).map_err(|error| {
        let path = error.path().to_string();
        let full = error.inner().message();
        let names_only = ["unknown field", "missing field", "duplicate field"]
            .iter()
            .any(|prefix| full.starts_with(prefix));
        let message = match full.rsplit_once(", expected ") {
            _ if names_only => full.to_owned(),
            Some((_, expected)) => format!("wrong type or value, expected {expected}"),
            None => "invalid (details withheld: they may quote the value)".to_owned(),
        };
        let missing = message
            .strip_prefix("missing field `")
            .and_then(|rest| rest.strip_suffix('`'));
        let key = match (missing, path.as_str()) {
            (Some(field), ".") => field.to_owned(),
            (Some(field), table) => format!("{table}.{field}"),
            (None, key) => key.to_owned(),
        };
        ConfigError::Key { key, message }
    })
}

#[cfg(test)]
mod tests;
