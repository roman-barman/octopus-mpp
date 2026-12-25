use super::*;

/// An executor that registers, loses a heartbeat, and needs until 400 ms to
/// finish its tasks, with a signal at 250 ms.
#[tokio::test]
async fn a_lost_heartbeat_does_not_cut_the_stop_short() {
    let health = ExecutorHealth::new();
    let sleep = |ms| tokio::time::sleep(Duration::from_millis(ms));
    let state = health.clone();
    let mut finished = false;
    let executor = async {
        state.mark_heartbeat_ok();
        sleep(200).await;
        state.mark_heartbeat_failed();
        sleep(200).await;
        finished = true;
        Ok(())
    };
    let end = run_until_stopped(executor, sleep(250), health).await;
    assert!(end.registered);
    end.result.unwrap();
    assert!(finished);
}

#[tokio::test]
async fn an_end_without_a_signal_is_an_error() {
    let health = ExecutorHealth::new();
    let end = run_until_stopped(async { Ok(()) }, std::future::pending::<()>(), health).await;
    assert!(end.registered);
    assert!(matches!(end.result, Err(ProcessError::Stopped)));
}
