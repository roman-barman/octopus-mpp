use axum::body::Body;
use axum::http::Request;
use tower::ServiceExt;

use super::*;

/// The status codes of `/healthz` and `/readyz`.
async fn probe(health: &ExecutorHealth) -> (u16, u16) {
    let mut codes = Vec::new();
    for path in ["/healthz", "/readyz"] {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let response = router(health.clone()).oneshot(request).await.unwrap();
        codes.push(response.status().as_u16());
    }
    (codes[0], codes[1])
}

#[tokio::test]
async fn ready_follows_the_last_heartbeat_and_healthy_does_not() {
    let health = ExecutorHealth::new();
    assert_eq!(probe(&health).await, (200, 503), "before any heartbeat");
    health.mark_heartbeat_ok();
    assert_eq!(probe(&health).await, (200, 200), "after a heartbeat");
    health.mark_heartbeat_failed();
    assert_eq!(probe(&health).await, (200, 503), "after a failed one");
}
