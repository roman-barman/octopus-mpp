//! Tests of file + environment layering on a small stand-in configuration.

use serde::Deserialize;

use super::{EnvKey, parse};
use crate::ConfigError;

/// A miniature process configuration with one key of each kind.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    cluster: Cluster,
    #[serde(default)]
    storage: Storage,
    #[serde(default)]
    users: Vec<User>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cluster {
    bind_port: u16,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Storage {
    endpoint: Option<String>,
    secret_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct User {
    name: String,
}

const KEYS: &[EnvKey] = &[
    EnvKey::toml("cluster.bind_port"),
    EnvKey::text("storage.endpoint"),
    EnvKey::text("storage.secret_key"),
    EnvKey::toml("users"),
];

const FILE: &str = r#"
[cluster]
bind_port = 50050

[storage]
endpoint = "http://a"
"#;

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(var, value)| (var.to_string(), value.to_string()))
        .collect()
}

fn load(text: &str, pairs: &[(&str, &str)]) -> Result<Sample, ConfigError> {
    parse(text, KEYS, env(pairs))
}

/// The error message, for assertions on the key it names.
fn error(text: &str, pairs: &[(&str, &str)]) -> String {
    match load(text, pairs) {
        Ok(sample) => panic!("expected an error, got {sample:?}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn file_values_are_read() {
    let sample = load(FILE, &[]).unwrap();
    assert_eq!(sample.cluster.bind_port, 50050);
    assert_eq!(sample.storage.endpoint.as_deref(), Some("http://a"));
}

#[test]
fn environment_wins_over_the_file() {
    let sample = load(FILE, &[("OCTOPUS_STORAGE_ENDPOINT", "http://b")]).unwrap();
    assert_eq!(sample.storage.endpoint.as_deref(), Some("http://b"));
}

#[test]
fn environment_adds_a_key_and_its_table() {
    let text = "[cluster]\nbind_port = 1\n";
    let sample = load(text, &[("OCTOPUS_STORAGE_SECRET_KEY", "s3cr3t")]).unwrap();
    assert_eq!(sample.storage.secret_key.as_deref(), Some("s3cr3t"));
}

#[test]
fn numbers_and_arrays_are_parsed_from_the_environment() {
    let sample = load(
        FILE,
        &[
            ("OCTOPUS_CLUSTER_BIND_PORT", "6000"),
            ("OCTOPUS_USERS", r#"[{ name = "ann" }, { name = "bob" }]"#),
        ],
    )
    .unwrap();
    assert_eq!(sample.cluster.bind_port, 6000);
    let names: Vec<&str> = sample.users.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, ["ann", "bob"]);
}

#[test]
fn a_text_key_keeps_a_value_that_looks_like_a_number() {
    let sample = load(FILE, &[("OCTOPUS_STORAGE_SECRET_KEY", "123")]).unwrap();
    assert_eq!(sample.storage.secret_key.as_deref(), Some("123"));
}

#[test]
fn variables_without_the_prefix_are_ignored() {
    assert!(load(FILE, &[("PATH", "/bin"), ("OCTOPUSX", "1")]).is_ok());
}

#[test]
fn an_unknown_variable_is_rejected_by_name() {
    let message = error(FILE, &[("OCTOPUS_STORAGE_ENDPOUNT", "http://b")]);
    assert!(message.contains("OCTOPUS_STORAGE_ENDPOUNT"), "{message}");
}

#[test]
fn an_invalid_toml_value_names_variable_and_key() {
    let message = error(FILE, &[("OCTOPUS_CLUSTER_BIND_PORT", "eighty")]);
    assert!(message.contains("OCTOPUS_CLUSTER_BIND_PORT"), "{message}");
    assert!(message.contains("`cluster.bind_port`"), "{message}");
}

#[test]
fn a_value_cannot_smuggle_in_a_second_key() {
    let message = error(FILE, &[("OCTOPUS_CLUSTER_BIND_PORT", "1\nother = 2")]);
    assert!(message.contains("exactly one value"), "{message}");
}

#[test]
fn a_wrong_type_from_the_environment_names_the_key() {
    let message = error(FILE, &[("OCTOPUS_CLUSTER_BIND_PORT", "true")]);
    assert!(message.contains("`cluster.bind_port`"), "{message}");
}

#[test]
fn an_unknown_key_in_the_file_is_named_with_its_table() {
    let message = error("[cluster]\nbind_port = 1\nbind_prot = 2\n", &[]);
    assert!(message.contains("`cluster.bind_prot`"), "{message}");
}

#[test]
fn an_unknown_table_in_the_file_is_named() {
    let message = error("[clutser]\n[cluster]\nbind_port = 1\n", &[]);
    assert!(message.contains("`clutser`"), "{message}");
}

#[test]
fn a_missing_key_is_named_with_its_table() {
    let message = error("[cluster]\n", &[]);
    assert!(message.contains("`cluster.bind_port`"), "{message}");
}

#[test]
fn the_environment_cannot_descend_into_a_non_table() {
    let message = error(
        "storage = 1\n[cluster]\nbind_port = 1\n",
        &[("OCTOPUS_STORAGE_ENDPOINT", "http://b")],
    );
    assert!(message.contains("`storage`"), "{message}");
}

#[test]
fn invalid_toml_is_reported() {
    let message = error("[cluster\n", &[]);
    assert!(message.contains("not valid TOML"), "{message}");
}

#[test]
fn a_missing_file_names_its_path() {
    let path = std::path::Path::new("/nonexistent/octopus.toml");
    let result: Result<Sample, _> = super::load(path, KEYS, Vec::new());
    let message = result.unwrap_err().to_string();
    assert!(message.contains("/nonexistent/octopus.toml"), "{message}");
}

#[test]
fn an_invalid_environment_value_is_not_echoed() {
    let message = error(FILE, &[("OCTOPUS_USERS", r#"[{ name = "hunter2 }]"#)]);
    assert!(!message.contains("hunter2"), "{message}");
}

#[test]
fn a_syntax_error_gives_the_position_without_the_line() {
    let message = error("[cluster]\nbind_port = 1\nsecret = \"hunter2\n", &[]);
    assert!(message.contains("line 3"), "{message}");
    assert!(!message.contains("hunter2"), "{message}");
}

#[test]
fn a_variable_in_the_wrong_case_is_rejected() {
    let message = error(FILE, &[("octopus_storage_endpoint", "http://b")]);
    assert!(message.contains("octopus_storage_endpoint"), "{message}");
}
