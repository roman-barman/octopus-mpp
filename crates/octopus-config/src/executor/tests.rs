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
    assert_eq!(config.cluster.connect_timeout_secs, 120);
    assert_eq!(config.cluster.bind_port, 50061);
    assert_eq!(config.cluster.bind_grpc_port, 50062);
    assert_eq!(config.cluster.bind_health_port, 50063);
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
    assert_eq!(config.cluster.connect_timeout_secs, 60);
    assert_eq!(config.cluster.bind_port, 50051);
    assert_eq!(config.cluster.bind_grpc_port, 50052);
    assert_eq!(config.cluster.bind_health_port, 50053);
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
        ("id", ".."),
        ("id", "a/b"),
        ("cluster.scheduler_url", "scheduler:50050"),
        ("cluster.scheduler_url", "http://"),
        ("cluster.scheduler_url", "http://:50050"),
        ("cluster.scheduler_url", "https://scheduler:50050"),
        ("cluster.scheduler_url", "http://scheduler"),
        ("cluster.scheduler_url", "http://scheduler:"),
        ("cluster.scheduler_url", "http://scheduler:0"),
        ("cluster.scheduler_url", "http://scheduler:+50050"),
        ("cluster.scheduler_url", "http://scheduler:50050/cluster"),
        ("cluster.scheduler_url", "http://scheduler/x:50050"),
        ("cluster.scheduler_url", "http://ann@scheduler:50050"),
        ("cluster.scheduler_url", "http://::1:50050"),
        ("cluster.connect_timeout_secs", "0"),
        ("cluster.connect_timeout_secs", "65536"),
        ("cluster.bind_port", "0"),
        ("cluster.bind_grpc_port", "0"),
        ("cluster.bind_health_port", "0"),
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
fn the_scheduler_address_is_split_into_host_and_port() {
    for host in ["scheduler", "10.0.0.1", "s_1.cluster-2.local", "[::1]"] {
        let url = format!("http://{host}:50050");
        let pairs = [("OCTOPUS_CLUSTER_SCHEDULER_URL", url.as_str())];
        let config = ExecutorConfig::from_toml(MINIMAL, env(&pairs)).unwrap();
        let address = config.cluster.scheduler_address().unwrap();
        assert_eq!(address, (host.to_owned(), 50050));
    }
}

/// Each case moves one port onto another one's default.
#[test]
fn two_equal_ports_name_both_keys() {
    let cases = [
        ("BIND_PORT", "50052", "bind_port`, `cluster.bind_grpc_port"),
        (
            "BIND_PORT",
            "50053",
            "bind_port`, `cluster.bind_health_port",
        ),
        (
            "BIND_GRPC_PORT",
            "50053",
            "bind_grpc_port`, `cluster.bind_health_port",
        ),
    ];
    for (var, port, both) in cases {
        let message = error(MINIMAL, &[(&format!("OCTOPUS_CLUSTER_{var}"), port)]);
        let both = format!("keys `cluster.{both}`");
        assert!(message.contains(&both), "{var}={port}: {message}");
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

const BOTH: &str = "keys `data.spill_dir`, `data.work_dir`";

#[test]
fn overlapping_directories_name_both_keys() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let cases = [
        (work.clone(), work.clone()),
        (work.clone(), work.join("spill")),
        (work.join("results"), work.clone()),
        // Guards against comparing the paths as text.
        (work.clone(), dir.path().join("work/")),
        (work.clone(), dir.path().join("x/../work/.")),
    ];
    for (work, spill) in cases {
        let message = with_dirs(&work, &spill).unwrap_err();
        assert!(message.contains(BOTH), "{work:?} {spill:?}: {message}");
    }
}

#[test]
fn sibling_directories_are_disjoint_even_with_a_shared_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let result = with_dirs(&dir.path().join("spill"), &dir.path().join("spill2"));
    assert!(result.is_ok(), "{result:?}");
}

#[cfg(unix)]
mod symlinks {
    use std::os::unix::fs::symlink;

    use super::{BOTH, with_dirs};

    #[test]
    fn a_link_into_work_dir_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        symlink(&work, dir.path().join("link")).unwrap();
        let message = with_dirs(&work, &dir.path().join("link/spill")).unwrap_err();
        assert!(message.contains(BOTH), "{message}");
    }

    /// `link/..` is the parent of the link's target, not `dir`: a lexical
    /// fold would see `dir/work/spill` and miss the overlap.
    #[test]
    fn dot_dot_after_a_link_applies_to_its_target() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        symlink(dir.path().join("a/b"), dir.path().join("link")).unwrap();
        let work = dir.path().join("a/work");
        let message = with_dirs(&work, &dir.path().join("link/../work/spill")).unwrap_err();
        assert!(message.contains(BOTH), "{message}");
    }

    /// After `missing/..` the walk is back in `dir`, where `link` exists
    /// and must still be followed.
    #[test]
    fn a_link_after_a_missing_dot_dot_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        symlink(&work, dir.path().join("link")).unwrap();
        let spill = dir.path().join("missing/../link/spill");
        let message = with_dirs(&work, &spill).unwrap_err();
        assert!(message.contains(BOTH), "{message}");
    }

    #[test]
    fn a_link_to_a_missing_target_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let spill = dir.path().join("spill");
        symlink(dir.path().join("work/spill"), &spill).unwrap();
        let message = with_dirs(&dir.path().join("work"), &spill).unwrap_err();
        assert!(
            message.starts_with("configuration key `data.spill_dir`"),
            "{message}"
        );
    }
}
