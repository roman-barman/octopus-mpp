use super::*;

const CONFIG: &str = r#"
[cluster]
scheduler_url = "http://scheduler:50050"
connect_timeout_secs = 7
bind_host = "127.0.0.1"
bind_port = 1
bind_grpc_port = 2
bind_health_port = 3

[resources]
vcores = 4
memory_pool_size = 1024

[data]
work_dir = "/work"
spill_dir = "/spill"
job_data_ttl_secs = 5
job_data_cleanup_interval_secs = 6
"#;

fn wire(text: &str) -> Result<ExecutorProcessConfig, SettingsError> {
    let config = ExecutorConfig::from_toml(text, Vec::new()).unwrap();
    let stores = StorageRegistry::new(&config.storage).unwrap();
    let spill = SpillSpace {
        dir: "/spill/exec-1".into(),
        limit: 99,
    };
    ballista_config(&config, "exec-1", stores, &spill)
}

#[test]
fn every_setting_reaches_ballista() {
    let ballista = wire(CONFIG).unwrap();
    assert_eq!(ballista.executor_id, "exec-1");
    assert_eq!(ballista.bind_host, "127.0.0.1");
    assert_eq!(ballista.external_host.as_deref(), Some("127.0.0.1"));
    assert_eq!((ballista.port, ballista.grpc_port), (1, 2));
    assert_eq!(ballista.scheduler_host, "scheduler");
    assert_eq!(ballista.scheduler_port, 50050);
    assert_eq!(ballista.scheduler_connect_timeout_seconds, 7);
    assert_eq!(ballista.vcores, 4);
    assert_eq!(ballista.memory_pool_size, Some(1024));
    let policy = ballista.task_scheduling_policy;
    assert!(matches!(policy, TaskSchedulingPolicy::PushStaged));
    assert_eq!(ballista.work_dir.as_deref(), Some("/work"));
    assert_eq!(ballista.job_data_ttl_seconds, 5);
    assert_eq!(ballista.job_data_clean_up_interval_seconds, 6);
    assert_eq!(ballista.max_temp_directory_size, Some(99));
    assert!(ballista.override_runtime_producer.is_some());
    assert!(ballista.override_logical_codec.is_some());
    assert!(ballista.override_physical_codec.is_some());
}

#[test]
fn a_memory_fraction_reaches_ballista() {
    let text = CONFIG.replace("memory_pool_size = 1024", "memory_pool_fraction = 0.5");
    let ballista = wire(&text).unwrap();
    assert_eq!(ballista.memory_pool_size, None);
    assert_eq!(ballista.memory_pool_fraction, 0.5);
}

#[test]
fn a_session_knows_the_octopus_options() {
    let producer = wire(CONFIG).unwrap().override_config_producer.unwrap();
    let mut config = producer();
    let options = config.options_mut();
    options.set("octopus.query_timeout", "30s").unwrap();
}

#[test]
fn one_ipv6_address_gets_brackets_and_a_name_or_all_are_refused() {
    let with_host = |host: &str| wire(&CONFIG.replace("127.0.0.1", host));
    let ballista = with_host("::1").unwrap();
    assert_eq!(ballista.bind_host, "[::1]");
    assert_eq!(ballista.external_host.as_deref(), Some("[::1]"));
    assert_eq!(with_host("0.0.0.0").unwrap().external_host, None);
    for host in ["localhost", "::"] {
        let error = with_host(host).err().unwrap().to_string();
        assert!(error.contains("`cluster.bind_host`"), "{error}");
    }
}
