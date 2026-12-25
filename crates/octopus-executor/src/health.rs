//! The probes `/healthz` and `/readyz` (design D11).
//!
//! Ballista keeps the state, [`ExecutorHealth`], and updates it with every
//! heartbeat. It also has a server for the two routes, but only behind its
//! `build-binary` feature, which brings its command line and log files along.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use ballista_executor::health::ExecutorHealth;

/// The routes of `cluster.bind_health_port`, both without authentication.
///
/// - `/healthz` is 200 as long as the process answers. It does not depend on
///   the scheduler: restarting this executor would not bring that one back.
/// - `/readyz` is 200 if the last heartbeat reached the scheduler, and 503
///   otherwise, so also before the first one.
///
/// `health` must be a clone of the handle in Ballista's
/// `ExecutorProcessConfig`; the clones share their state.
pub fn router(health: ExecutorHealth) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok\n" }))
        .route("/readyz", get(readyz))
        .with_state(health)
}

async fn readyz(State(health): State<ExecutorHealth>) -> (StatusCode, &'static str) {
    if health.is_ready() {
        (StatusCode::OK, "ready\n")
    } else {
        let reason = "not ready: the last heartbeat failed or none was sent yet\n";
        (StatusCode::SERVICE_UNAVAILABLE, reason)
    }
}

#[cfg(test)]
mod tests;
