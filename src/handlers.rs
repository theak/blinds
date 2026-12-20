//! Routes: the app shell and assets, the PWA manifest, and the two API calls.

use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::{AppState, config::Window};

const INDEX_HTML: &str = include_str!("../static/index.html");
const APP_JS: &str = include_str!("../static/app.js");
const STYLE_CSS: &str = include_str!("../static/style.css");
const FONT_400: &[u8] = include_bytes!("../static/fonts/atkinson-400.woff2");
const FONT_700: &[u8] = include_bytes!("../static/fonts/atkinson-700.woff2");
const ICON_180: &[u8] = include_bytes!("../static/icons/apple-touch-icon.png");
const ICON_192: &[u8] = include_bytes!("../static/icons/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../static/icons/icon-512.png");
const ICON_MASK: &[u8] = include_bytes!("../static/icons/icon-maskable-512.png");
const FAVICON: &[u8] = include_bytes!("../static/icons/favicon.png");

fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

pub async fn index() -> Response {
    ([(header::CACHE_CONTROL, "no-cache")], Html(INDEX_HTML)).into_response()
}

pub async fn asset(Path(path): Path<String>) -> Response {
    let (ct, body): (&str, &[u8]) = match path.as_str() {
        "app.js" => ("application/javascript; charset=utf-8", APP_JS.as_bytes()),
        "style.css" => ("text/css; charset=utf-8", STYLE_CSS.as_bytes()),
        "fonts/atkinson-400.woff2" => ("font/woff2", FONT_400),
        "fonts/atkinson-700.woff2" => ("font/woff2", FONT_700),
        "icons/apple-touch-icon.png" => ("image/png", ICON_180),
        "icons/icon-192.png" => ("image/png", ICON_192),
        "icons/icon-512.png" => ("image/png", ICON_512),
        "icons/icon-maskable-512.png" => ("image/png", ICON_MASK),
        "icons/favicon.png" => ("image/png", FAVICON),
        _ => return (StatusCode::NOT_FOUND, "not found").into_response(),
    };
    // no-cache = revalidate each load, so a new image version shows up without reinstalling.
    ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "no-cache")], body).into_response()
}

pub async fn favicon() -> Response {
    ([(header::CONTENT_TYPE, "image/png")], FAVICON).into_response()
}

pub async fn manifest() -> Response {
    let m = json!({
        "name": "Blinds",
        "short_name": "Blinds",
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "background_color": "#F5F2EC",
        "theme_color": "#F5F2EC",
        "icons": [
            {"src": "/static/icons/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
            {"src": "/static/icons/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
            {"src": "/static/icons/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"}
        ]
    });
    ([(header::CONTENT_TYPE, "application/manifest+json")], m.to_string()).into_response()
}

/// One blind's position, if it is reporting one.
fn blind_position(states: &HashMap<String, Value>, entity: &str) -> Option<f64> {
    let s = states.get(entity)?;
    if matches!(s["state"].as_str(), Some("unavailable" | "unknown") | None) {
        return None;
    }
    s["attributes"]["current_position"].as_f64()
}

/// One window's position from its blinds' states: the mean of those reporting a position,
/// rounded; `available` only when every blind reports. Positions are 0 (closed) – 100 (open).
pub(crate) fn summarize(w: &Window, states: &HashMap<String, Value>) -> (Option<u8>, bool) {
    let positions: Vec<f64> = w.entities.iter().filter_map(|e| blind_position(states, e)).collect();
    if positions.is_empty() {
        return (None, false);
    }
    let mean = positions.iter().sum::<f64>() / positions.len() as f64;
    (Some(mean.round().clamp(0.0, 100.0) as u8), positions.len() == w.entities.len())
}

fn ha(state: &AppState) -> Option<(&str, &str)> {
    Some((state.cfg.ha_url.as_deref()?, state.cfg.ha_token.as_deref()?))
}

/// GET /api/state → `{"windows":[{id, room, name, shape, secs, position, available,
/// sections: [{name, position}]}]}`, sections left to right, one per blind.
pub async fn api_state(State(state): State<AppState>) -> Response {
    let Some((url, token)) = ha(&state) else {
        return error(StatusCode::BAD_GATEWAY, "Home Assistant is not configured");
    };
    let resp = state.client.get(format!("{url}/api/states")).bearer_auth(token).send().await;
    let list: Vec<Value> = match resp.and_then(|r| r.error_for_status()) {
        Ok(r) => match r.json().await {
            Ok(v) => v,
            Err(_) => return error(StatusCode::BAD_GATEWAY, "Unexpected reply from Home Assistant"),
        },
        Err(_) => return error(StatusCode::BAD_GATEWAY, "Cannot reach Home Assistant"),
    };
    let states: HashMap<String, Value> = list
        .into_iter()
        .filter_map(|s| Some((s["entity_id"].as_str()?.to_string(), s)))
        .collect();
    let windows: Vec<Value> = state
        .cfg
        .windows
        .iter()
        .map(|w| {
            let (position, available) = summarize(w, &states);
            let sections: Vec<Value> = w
                .entities
                .iter()
                .zip(w.section_labels())
                .map(|(e, name)| {
                    let p = blind_position(&states, e).map(|p| p.round().clamp(0.0, 100.0) as u8);
                    json!({ "name": name, "position": p })
                })
                .collect();
            json!({
                "id": w.id, "room": w.room, "name": w.name, "shape": w.shape(), "secs": w.secs,
                "position": position, "available": available, "sections": sections
            })
        })
        .collect();
    ([(header::CACHE_CONTROL, "no-store")], Json(json!({ "windows": windows }))).into_response()
}

/// POST /api/windows/{id}/{open|close|stop} → the matching cover service on that window's blinds.
pub async fn api_action(
    State(state): State<AppState>,
    Path((id, action)): Path<(String, String)>,
) -> Response {
    command(&state, &id, None, &action).await
}

/// POST /api/windows/{id}/sections/{index}/{open|close|stop} → the same, on one blind (0 = leftmost).
pub async fn api_section_action(
    State(state): State<AppState>,
    Path((id, index, action)): Path<(String, String, String)>,
) -> Response {
    let Ok(index) = index.parse::<usize>() else {
        return error(StatusCode::NOT_FOUND, "Unknown section");
    };
    command(&state, &id, Some(index), &action).await
}

async fn command(state: &AppState, id: &str, section: Option<usize>, action: &str) -> Response {
    let service = match action {
        "open" => "open_cover",
        "close" => "close_cover",
        "stop" => "stop_cover",
        _ => return error(StatusCode::BAD_REQUEST, "Unknown action"),
    };
    let Some(window) = state.cfg.windows.iter().find(|w| w.id == id) else {
        return error(StatusCode::NOT_FOUND, "Unknown window");
    };
    let entities: Vec<&String> = match section {
        None => window.entities.iter().collect(),
        Some(i) => match window.entities.get(i) {
            Some(e) => vec![e],
            None => return error(StatusCode::NOT_FOUND, "Unknown section"),
        },
    };
    let Some((url, token)) = ha(state) else {
        return error(StatusCode::BAD_GATEWAY, "Home Assistant is not configured");
    };
    let result = state
        .client
        .post(format!("{url}/api/services/cover/{service}"))
        .bearer_auth(token)
        .json(&json!({ "entity_id": entities }))
        .send()
        .await
        .and_then(|r| r.error_for_status());
    match result {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(_) => error(StatusCode::BAD_GATEWAY, "Home Assistant did not accept the command"),
    }
}
