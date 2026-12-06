//! Tests of the executor configuration, `work_dir`/`spill_dir` included.

use std::path::Path;

use super::{ExecutorConfig, keys};
use crate::ExposeSecret;
use crate::layering::key_table_conflict;
use crate::test_support::{assert_keys_match, env};

/// Every key, both memory keys included: a key list, not a valid config.
const FULL: &str = include_str!("full.toml");

const MINIMAL: &str = r#"
[cluster]
scheduler_url = "http://scheduler:50050"

[data]
work_dir = "/data/work"
spill_dir = "/data/spill"
"#;

fn error(text: &str, pairs: &[(&str, &str)]) -> String {
    match ExecutorConfig::from_toml(text, env(pairs)) {
        Ok(config) => panic!("expected an error, got {config:?}"),
        Err(error) => error.to_string(),
    }
}

fn with_dirs(work: &Path, spill: &Path) -> Result<ExecutorConfig, String> {
    let (work, spill) = (work.to_string_lossy(), spill.to_string_lossy());
    let pairs = [
        ("OCTOPUS_DATA_WORK_DIR", &*work),
        ("OCTOPUS_DATA_SPILL_DIR", &*spill),
    ];
    ExecutorConfig::from_toml(MINIMAL, env(&pairs)).map_err(|error| error.to_string())
}

#[test]
fn the_key_table_matches_the_full_file_without_conflict() {
    assert_keys_match(&keys(), FULL);
    assert_eq!(key_table_conflict(&keys()), None);
}

#[test]
fn the_full_file_is_read() {
    let text = FULL.replace("memory_pool_fraction = 0.5\n", "");
    let config = ExecutorConfig::from_toml(&text, Vec::new()).unwrap();
    assert_eq!(config.id.as_deref(), Some("exec-1"));
    assert_eq!(config.resources.vcores, Some(4));
    assert_eq!(config.resources.memory_pool_size, Some(2_147_483_648));
    assert_eq!(config.data.job_data_ttl_secs, 43_200);
    let s3 = config.storage.s3.unwrap();
    assert_eq!(s3.secret_access_key.unwrap().expose_secret(), "s3cr3t");
}

#[test]
fn defaults_fill_a_minimal_file() {
    let config = ExecutorConfig::from_toml(MINIMAL, Vec::new()).unwrap();
    assert_eq!(config.id, None);
    assert_eq!(config.cluster.bind_port, 50051);
    assert_eq!(config.resources.vcores, None);
    assert_eq!(config.resources.memory_pool_fraction, None);
    assert_eq!(config.data.job_data_ttl_secs, 86_400);
    assert_eq!(config.data.job_data_cleanup_interval_secs, 3600);
}

#[test]
fn the_environment_overrides_the_file() {
    let pairs = [("OCTOPUS_RESOURCES_VCORES", "2"), ("OCTOPUS_ID", "exec-9")];
    let config = ExecutorConfig::from_toml(MINIMAL, env(&pairs)).unwrap();
    assert_eq!(config.resources.vcores, Some(2));
    assert_eq!(config.id.as_deref(), Some("exec-9"));
}

/// Each case sets one key through its variable; the error must name it.
#[test]
fn bad_values_are_rejected_by_key() {
    let cases = [
        ("id", " exec-1"),
        ("cluster.scheduler_url", "scheduler:50050"),
        ("resources.vcores", "0"),
        ("resources.memory_pool_fraction", "0.0"),
        ("resources.memory_pool_fraction", "1.5"),
        ("resources.memory_pool_size", "0"),
        ("data.job_data_ttl_secs", "0"),
        ("data.job_data_cleanup_interval_secs", "0"),
        ("data.work_dir", ""),
    ];
    for (key, value) in cases {
        let var = format!("OCTOPUS_{}", key.replace('.', "_").to_uppercase());
        let message = error(MINIMAL, &[(&var, value)]);
        let prefix = format!("configuration key `{key}`:");
        assert!(message.starts_with(&prefix), "{var}={value}: {message}");
    }
}

#[test]
fn both_memory_keys_are_rejected_together() {
    let pairs = [
        ("OCTOPUS_RESOURCES_MEMORY_POOL_FRACTION", "0.5"),
        ("OCTOPUS_RESOURCES_MEMORY_POOL_SIZE", "1024"),
    ];
    let message = error(MINIMAL, &pairs);
    let both = "keys `resources.memory_pool_fraction`, `resources.memory_pool_size`";
    assert!(message.contains(both), "{message}");
}

#[test]
fn overlapping_directories_name_both_keys() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let cases = [
        (work.clone(), work.clone()),
        (work.clone(), work.join("spill")),
        (work.join("results"), work.clone()),
        (work.clone(), dir.path().join("work/")),
        (work.clone(), dir.path().join("x/../work/.")),
    ];
    for (work, spill) in cases {
        let message = with_dirs(&work, &spill).unwrap_err();
        let both = "keys `data.spill_dir`, `data.work_dir`";
        assert!(message.contains(both), "{work:?} {spill:?}: {message}");
    }
}

#[test]
fn sibling_directories_are_disjoint_even_with_a_shared_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let result = with_dirs(&dir.path().join("spill"), &dir.path().join("spill2"));
    assert!(result.is_ok(), "{result:?}");
}

#[cfg(unix)]
#[test]
fn a_symlink_cannot_hide_an_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&work, &link).unwrap();
    let message = with_dirs(&work, &link.join("spill")).unwrap_err();
    assert!(message.contains("`data.spill_dir`"), "{message}");
}
