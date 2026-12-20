//! Router tests against a fake Home Assistant on a local port.

use crate::{AppState, Config, build_router, config, handlers::summarize};
use axum::{
    Json, Router,
    body::Body,
    extract::Path,
    http::{Request, StatusCode},
    routing::{get, post},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// A fake HA: fixed states, and records every service call.
async fn fake_ha() -> (String, Calls) {
    let calls: Calls = Arc::default();
    let c = calls.clone();
    let app = Router::new()
        .route(
            "/api/states",
            get(|| async {
                let s = |id: &str, st: &str, pos: Option<u8>| {
                    json!({"entity_id": id, "state": st, "attributes": {"current_position": pos}})
                };
                Json(json!([
                    s("cover.master_d1", "open", Some(100)),
                    s("cover.living_f1a", "open", Some(100)),
                    s("cover.living_f1b", "open", Some(100)),
                    s("cover.living_f1c", "closed", Some(0)),
                    s("cover.living_f1d", "open", Some(50)),
                    s("cover.media_d1a", "closed", Some(0)),
                    s("cover.media_d1b", "unavailable", None),
                    s("cover.media_w1", "open", Some(100)),
                    s("light.kitchen", "on", None)
                ]))
            }),
        )
        .route(
            "/api/services/cover/{svc}",
            post(move |Path(svc): Path<String>, Json(body): Json<Value>| {
                let c = c.clone();
                async move {
                    c.lock().unwrap().push((svc, body));
                    Json(json!([]))
                }
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (format!("http://{addr}"), calls)
}

fn app(ha_url: Option<String>) -> Router {
    build_router(AppState {
        cfg: Arc::new(Config {
            ha_url,
            ha_token: Some("t".into()),
            windows: config::parse(config::EXAMPLE).unwrap(),
        }),
        client: reqwest::Client::new(),
    })
}

async fn send(app: Router, method: &str, uri: &str) -> (StatusCode, Value) {
    let res = app
        .oneshot(Request::builder().method(method).uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn state_groups_blinds_into_windows_in_order() {
    let (url, _) = fake_ha().await;
    let (status, body) = send(app(Some(url)), "GET", "/api/state").await;
    assert_eq!(status, StatusCode::OK);
    let w = body["windows"].as_array().unwrap();
    let ids: Vec<_> = w.iter().map(|w| w["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["master", "living", "media-patio", "media-window", "tv-window"]);
    assert_eq!(w[0]["position"], 100);
    assert_eq!(w[1]["position"], 63); // (100+100+0+50)/4 = 62.5 → 63
    assert_eq!(w[1]["available"], true);
    assert_eq!(w[2]["position"], 0); // one of two blinds unavailable
    assert_eq!(w[2]["available"], false);
    assert_eq!(w[2]["sections"], json!([{"name": "Left", "position": 0}, {"name": "Right", "position": null}]));
    assert_eq!(w[1]["sections"][3], json!({"name": "4", "position": 50}));
    assert_eq!(w[4]["position"], Value::Null); // missing from HA entirely
    assert_eq!(w[4]["available"], false);
}

#[tokio::test]
async fn action_calls_one_service_on_all_of_a_windows_blinds() {
    let (url, calls) = fake_ha().await;
    let (status, _) = send(app(Some(url)), "POST", "/api/windows/living/close").await;
    assert_eq!(status, StatusCode::OK);
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "close_cover");
    assert_eq!(
        calls[0].1,
        json!({"entity_id": ["cover.living_f1a", "cover.living_f1b", "cover.living_f1c", "cover.living_f1d"]})
    );
}

#[tokio::test]
async fn section_action_moves_only_that_blind() {
    let (url, calls) = fake_ha().await;
    let a = app(Some(url));
    assert_eq!(send(a.clone(), "POST", "/api/windows/media-patio/sections/0/open").await.0, StatusCode::OK);
    assert_eq!(send(a.clone(), "POST", "/api/windows/media-patio/sections/2/open").await.0, StatusCode::NOT_FOUND);
    assert_eq!(send(a.clone(), "POST", "/api/windows/media-patio/sections/x/open").await.0, StatusCode::NOT_FOUND);
    assert_eq!(send(a, "POST", "/api/windows/media-patio/sections/1/tilt").await.0, StatusCode::BAD_REQUEST);
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0], ("open_cover".to_string(), json!({"entity_id": ["cover.media_d1a"]})));
}

#[tokio::test]
async fn only_known_windows_and_actions_are_allowed() {
    let (url, calls) = fake_ha().await;
    let a = app(Some(url));
    assert_eq!(send(a.clone(), "POST", "/api/windows/garage/open").await.0, StatusCode::NOT_FOUND);
    assert_eq!(send(a.clone(), "POST", "/api/windows/living/set_position").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(send(a.clone(), "GET", "/api/windows/living/open").await.0, StatusCode::METHOD_NOT_ALLOWED);
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn ha_down_is_a_502() {
    let a = app(Some("http://127.0.0.1:9".into()));
    assert_eq!(send(a.clone(), "GET", "/api/state").await.0, StatusCode::BAD_GATEWAY);
    assert_eq!(send(a, "POST", "/api/windows/master/open").await.0, StatusCode::BAD_GATEWAY);
    assert_eq!(send(app(None), "GET", "/api/state").await.0, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn shell_manifest_and_assets_are_served() {
    let a = app(None);
    let res = a.clone().oneshot(Request::get("/").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let (s, m) = send(a.clone(), "GET", "/manifest.webmanifest").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(m["name"], "Blinds");
    for p in ["app.js", "style.css", "icons/apple-touch-icon.png", "fonts/atkinson-700.woff2"] {
        let res = a.clone().oneshot(Request::get(format!("/static/{p}")).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{p}");
    }
    let res = a.oneshot(Request::get("/static/../Cargo.toml").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[test]
fn summarize_needs_every_blind_for_available() {
    let w = &config::parse(config::EXAMPLE).unwrap()[0];
    let none: HashMap<String, Value> = HashMap::new();
    assert_eq!(summarize(w, &none), (None, false));
}
