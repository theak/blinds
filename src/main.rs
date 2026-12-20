//! Blinds — a tiny phone remote for Home Assistant covers.
//!
//! Serves a home-screen web app (baked into the binary) and a two-route API:
//! `GET /api/state` reads the configured windows' positions from HA, and
//! `POST /api/windows/{id}/{open|close|stop}` sends that one command to that window's
//! blinds (`/api/windows/{id}/sections/{n}/…` to just one of them). Nothing else in Home Assistant is reachable through it, and the HA token never
//! leaves the server.

mod config;
mod handlers;
#[cfg(test)]
mod tests;

use axum::{
    Router,
    routing::{get, post},
};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

pub struct Config {
    pub ha_url: Option<String>,
    pub ha_token: Option<String>,
    pub windows: Vec<config::Window>,
}

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub client: reqwest::Client,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/", get(handlers::index))
        .route("/manifest.webmanifest", get(handlers::manifest))
        .route("/static/{*path}", get(handlers::asset))
        .route("/favicon.ico", get(handlers::favicon))
        .route("/api/state", get(handlers::api_state))
        .route("/api/windows/{id}/{action}", post(handlers::api_action))
        .route("/api/windows/{id}/sections/{index}/{action}", post(handlers::api_section_action))
        .with_state(state)
}

fn port() -> u16 {
    std::env::var("PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(42790)
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|s| !s.is_empty())
}

#[tokio::main]
async fn main() {
    // `healthcheck`: TCP-connect to our own port (the scratch image has no curl).
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        let ok = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::TcpStream::connect(("127.0.0.1", port())),
        )
        .await
        .is_ok_and(|r| r.is_ok());
        std::process::exit(if ok { 0 } else { 1 });
    }

    let text = match var("BLINDS_CONFIG") {
        Some(path) => std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("blinds: cannot read BLINDS_CONFIG {path}: {e}")),
        None => config::EXAMPLE.to_string(),
    };
    let windows = config::parse(&text).unwrap_or_else(|e| panic!("blinds: bad window list: {e}"));

    let cfg = Config {
        ha_url: var("HA_URL").map(|u| u.trim_end_matches('/').to_string()),
        ha_token: var("HA_TOKEN"),
        windows,
    };
    if cfg.ha_url.is_none() || cfg.ha_token.is_none() {
        eprintln!("blinds: WARNING: HA_URL/HA_TOKEN not set; the API will answer 502");
    }
    eprintln!("blinds: {} windows configured", cfg.windows.len());

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .expect("failed to build HTTP client");
    let state = AppState { cfg: Arc::new(cfg), client };

    let addr = SocketAddr::from(([0, 0, 0, 0], port()));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| panic!("failed to bind {addr}: {e}"));
    eprintln!("blinds: listening on http://{addr}");
    axum::serve(listener, build_router(state)).await.expect("server error");
}
