//! Tests of the `octopus-executor` binary as a process.

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ballista_scheduler::cluster::BallistaCluster;
use ballista_scheduler::config::SchedulerConfig;
use ballista_scheduler::scheduler_process::{create_scheduler, start_grpc_service};
use datafusion_proto::protobuf::{LogicalPlanNode, PhysicalPlanNode};
use rustix::process::{Pid, Signal, kill_process};

/// The binary with a configuration file in `dir` and an empty environment, so
/// that no `AWS_*` or `OCTOPUS_*` variable of the caller reaches it.
fn executor(dir: &Path, cluster: &str, rest: &str) -> Command {
    let file = dir.join("executor.toml");
    let text = format!(
        "id = 'exec-1'\n[cluster]\n{cluster}\n[data]\nwork_dir = '{0}/work'\n\
         spill_dir = '{0}/spill'\n{rest}\n",
        dir.display()
    );
    fs::write(&file, text).expect("the configuration is written");
    let mut command = Command::new(env!("CARGO_BIN_EXE_octopus-executor"));
    command.env_clear().arg("--config").arg(file);
    command
}

#[test]
fn a_custom_endpoint_without_credentials_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let cluster = "scheduler_url = 'http://127.0.0.1:50050'";
    let storage = "[storage.s3]\nendpoint = 'http://127.0.0.1:8333'\nallow_http = true";
    let output = executor(dir.path(), cluster, storage).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("storage.s3"), "{error}");
    assert!(!dir.path().join("spill").exists(), "it stopped too late");
}

/// The status line of `GET path`, or nothing while nobody listens.
fn probe(address: SocketAddr, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect(address).ok()?;
    write!(stream, "GET {path} HTTP/1.0\r\n\r\n").ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    answer.lines().next().map(str::to_owned)
}

/// Waits until `path` answers 200.
async fn wait_for(path: &str, child: &mut Child) {
    let health: SocketAddr = "127.0.0.1:50060".parse().expect("an address");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !probe(health, path).is_some_and(|line| line.contains("200")) {
        assert!(Instant::now() < deadline, "{path} does not answer 200");
        let exited = child.try_wait().expect("the state of the child");
        assert_eq!(exited, None, "the executor exited");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The exit code, without blocking the scheduler in this process.
async fn exit_code(mut child: Child) -> Option<i32> {
    let wait = tokio::task::spawn_blocking(move || child.wait());
    let status = wait.await.expect("the wait does not panic");
    status.expect("the exit status").code()
}

/// Against a plain Ballista scheduler. One test, because every part needs the
/// same ports.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens the fixed ports 50050, 50060, 8080, and 8333"]
async fn the_executor_registers_and_its_exit_code_tells_how_it_ended() {
    let dir = tempfile::tempdir().unwrap();
    let command = || {
        let cluster = "scheduler_url = 'http://127.0.0.1:50050'\nbind_host = '127.0.0.1'\n\
                       bind_port = 8080\nbind_grpc_port = 8333\nbind_health_port = 50060";
        executor(dir.path(), cluster, "[resources]\nvcores = 3")
    };
    let start = || command().spawn().unwrap();
    let stop = |child: &Child| kill_process(Pid::from_child(child), Signal::TERM).unwrap();
    let spill = dir.path().join("spill/exec-1");

    // Stopped while it still looks for the scheduler.
    let mut child = start();
    wait_for("/healthz", &mut child).await;
    stop(&child);
    assert_eq!(exit_code(child).await, Some(0));
    assert!(!spill.exists());

    let config = Arc::new(SchedulerConfig::default());
    let cluster = BallistaCluster::new_from_config(&config).await.unwrap();
    let scheduler = create_scheduler::<LogicalPlanNode, PhysicalPlanNode>(cluster, config)
        .await
        .unwrap();
    let address = "127.0.0.1:50050".parse().unwrap();
    let server = tokio::spawn(start_grpc_service(address, scheduler.clone()));

    // Registered, and then stopped.
    let mut child = start();
    wait_for("/readyz", &mut child).await;
    let manager = &scheduler.state.executor_manager;
    let registered = manager.get_executor_metadata("exec-1").await.unwrap();
    assert_eq!((registered.port, registered.grpc_port), (8080, 8333));
    assert_eq!(registered.specification.vcores, 3);
    stop(&child);
    assert_eq!(exit_code(child).await, Some(0));
    assert!(!spill.exists());

    // Registered, but the port for shuffle data is taken.
    let _taken = TcpListener::bind("127.0.0.1:8080").unwrap();
    let mut last = command();
    let output = tokio::task::spawn_blocking(move || last.output()).await;
    let output = output.unwrap().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("without being told to"), "{error}");
    assert!(!spill.exists());
    server.abort();
}
