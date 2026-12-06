//! Tests of the scheduler configuration: the key table, defaults,
//! environment overrides, and cross-field validation.

use super::{SchedulerConfig, keys};
use crate::ExposeSecret;
use crate::auth::Role;
use crate::common::{LogFormat, MAX_SECS};
use crate::layering::key_table_conflict;

/// A file that sets every key.
const FULL: &str = include_str!("full.toml");

/// The smallest valid file: only the two required sections.
const MINIMAL: &str = r#"
[catalog]
path = "/data/catalog.sqlite"

[history]
event_log_dir = "/data/events"
"#;

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(var, value)| (var.to_string(), value.to_string()))
        .collect()
}

/// The error message of loading `text` with `pairs`.
fn error(text: &str, pairs: &[(&str, &str)]) -> String {
    match SchedulerConfig::from_toml(text, env(pairs)) {
        Ok(config) => panic!("expected an error, got {config:?}"),
        Err(error) => error.to_string(),
    }
}

/// The dotted paths of the leaf keys of a TOML table; an array counts as a
/// leaf, like `auth.users` in the key table.
fn leaf_keys(table: &toml::Table, prefix: &str, out: &mut Vec<String>) {
    for (name, value) in table {
        let path = format!("{prefix}{name}");
        match value {
            toml::Value::Table(inner) => leaf_keys(inner, &format!("{path}."), out),
            _ => out.push(path),
        }
    }
}

#[test]
fn the_key_table_has_no_conflict() {
    assert_eq!(key_table_conflict(&keys()), None);
}

#[test]
fn the_key_table_lists_exactly_the_keys_of_the_full_file() {
    let table: toml::Table = toml::from_str(FULL).unwrap();
    let mut in_file = Vec::new();
    leaf_keys(&table, "", &mut in_file);
    in_file.sort();
    let mut in_table: Vec<String> = keys().iter().map(|key| key.path.to_owned()).collect();
    in_table.sort();
    assert_eq!(in_file, in_table);
}

#[test]
fn the_full_file_is_read() {
    let config = SchedulerConfig::from_toml(FULL, Vec::new()).unwrap();
    assert_eq!(config.cluster.bind_port, 50051);
    assert_eq!(config.http.page_rows, 500);
    let s3 = config.storage.s3.unwrap();
    assert_eq!(s3.secret_access_key.unwrap().expose_secret(), "s3cr3t");
    assert_eq!(config.auth.users[0].role, Role::Admin);
    assert_eq!(config.logging.format, LogFormat::Json);
}

#[test]
fn defaults_fill_a_minimal_file() {
    let config = SchedulerConfig::from_toml(MINIMAL, Vec::new()).unwrap();
    assert_eq!(config.cluster.bind_port, 50050);
    assert_eq!(config.flight_sql.bind_port, 50060);
    assert_eq!(config.http.bind_port, 8080);
    assert_eq!(config.cluster.result_retention_secs, 1800);
    assert_eq!(config.http.page_fetch_timeout_secs, 30);
    assert!(config.storage.s3.is_none());
    assert!(config.auth.users.is_empty());
}

#[test]
fn the_environment_overrides_the_file() {
    let config = SchedulerConfig::from_toml(
        FULL,
        env(&[
            ("OCTOPUS_STORAGE_S3_ENDPOINT", "http://b"),
            ("OCTOPUS_HTTP_PAGE_ROWS", "7"),
        ]),
    )
    .unwrap();
    assert_eq!(
        config.storage.s3.unwrap().endpoint.as_deref(),
        Some("http://b")
    );
    assert_eq!(config.http.page_rows, 7);
}

#[test]
fn a_secret_given_only_by_the_environment_is_never_printed() {
    let config = SchedulerConfig::from_toml(
        MINIMAL,
        env(&[
            ("OCTOPUS_STORAGE_S3_ACCESS_KEY_ID", "octopus"),
            ("OCTOPUS_STORAGE_S3_SECRET_ACCESS_KEY", "hunter2"),
        ]),
    )
    .unwrap();
    let printed = format!("{config:?}");
    assert!(!printed.contains("hunter2"), "{printed}");
    let s3 = config.storage.s3.unwrap();
    assert_eq!(s3.secret_access_key.unwrap().expose_secret(), "hunter2");
}

#[test]
fn an_idle_timeout_not_below_the_retention_names_both_keys() {
    let pairs = [
        ("OCTOPUS_HTTP_STATEMENT_IDLE_TIMEOUT_SECS", "1800"),
        ("OCTOPUS_CLUSTER_RESULT_RETENTION_SECS", "1800"),
    ];
    let message = error(MINIMAL, &pairs);
    assert!(
        message.contains("`http.statement_idle_timeout_secs`"),
        "{message}"
    );
    assert!(
        message.contains("`cluster.result_retention_secs`"),
        "{message}"
    );
}

/// Each case sets one key through its variable; the error must name it.
#[test]
fn bad_values_are_rejected_by_key() {
    let past_max = (MAX_SECS + 1).to_string();
    let cases = [
        ("http.page_fetch_timeout_secs", "0"),
        ("cluster.result_retention_secs", "0"),
        ("cluster.result_retention_secs", past_max.as_str()),
        ("http.page_rows", "1000001"),
        ("catalog.path", ""),
        ("history.event_log_dir", " /data/events"),
        ("http.bind_host", " "),
    ];
    for (key, value) in cases {
        let var = format!("OCTOPUS_{}", key.replace('.', "_").to_uppercase());
        let message = error(MINIMAL, &[(&var, value)]);
        let prefix = format!("configuration key `{key}`:");
        assert!(message.starts_with(&prefix), "{var}={value}: {message}");
    }
    let message = error(MINIMAL, &[("OCTOPUS_HTTP_BIND_PORT", "50060")]);
    let both = "keys `flight_sql.bind_port`, `http.bind_port`";
    assert!(message.contains(both), "{message}");
}

#[test]
fn port_zero_may_repeat() {
    let pairs = [
        ("OCTOPUS_HTTP_BIND_PORT", "0"),
        ("OCTOPUS_FLIGHT_SQL_BIND_PORT", "0"),
    ];
    assert!(SchedulerConfig::from_toml(MINIMAL, env(&pairs)).is_ok());
}
