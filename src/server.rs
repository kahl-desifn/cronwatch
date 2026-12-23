//! HTTP surface: pings in, dashboard out.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;

use crate::alert;
use crate::check::{AlertBody, Check};
use crate::store::Store;

/// Shared state for the handlers.
pub struct AppState {
    /// The database.
    pub store: Mutex<Store>,
}

/// What a client sends to create a check.
#[derive(Debug, Deserialize)]
pub struct NewCheck {
    /// Id used in the ping URL.
    pub id: String,
    /// Human name.
    pub name: String,
    /// Expected interval, in seconds.
    pub period_seconds: i64,
    /// Slack before a job counts as late.
    #[serde(default)]
    pub grace_seconds: i64,
    /// Where alerts go.
    pub webhook: String,
}

/// Seconds since the epoch.
#[must_use]
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(0))
}

/// Build the router.
pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(dashboard))
        .route("/healthz", get(|| async { "ok" }))
        .route("/checks", get(list_checks).post(create_check))
        .route("/ping/{id}", get(ping).post(ping))
        .with_state(state)
}

async fn ping(State(state): State<Arc<AppState>>, Path(id): Path<String>) -> StatusCode {
    let store = state.store.lock().expect("store");
    match store.ping(&id, now()) {
        Ok(true) => StatusCode::OK,
        Ok(false) => StatusCode::NOT_FOUND,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

async fn list_checks(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let store = state.store.lock().expect("store");
    match store.all() {
        Ok(checks) => Json(serde_json::json!({ "checks": checks, "now": now() })).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

async fn create_check(
    State(state): State<Arc<AppState>>,
    Json(new): Json<NewCheck>,
) -> impl IntoResponse {
    if new.id.trim().is_empty() || new.period_seconds <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "id and a positive period_seconds are required" })),
        )
            .into_response();
    }
    if let Err(err) = alert::validate_webhook(&new.webhook) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err.to_string() })),
        )
            .into_response();
    }
    let check = Check {
        id: new.id,
        name: new.name,
        period_seconds: new.period_seconds,
        grace_seconds: new.grace_seconds.max(0),
        webhook: new.webhook,
        // A brand new check starts its clock now, so it is not instantly late.
        last_ping: Some(now()),
        last_alert: None,
    };
    let store = state.store.lock().expect("store");
    match store.upsert(&check) {
        Ok(()) => (StatusCode::CREATED, Json(serde_json::json!(check))).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

async fn dashboard(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let store = state.store.lock().expect("store");
    let checks = store.all().unwrap_or_default();
    let now = now();
    let mut rows = String::new();
    for check in &checks {
        let silence = check
            .silence_seconds(now)
            .map_or_else(|| "never".to_string(), |seconds| format!("{seconds}s ago"));
        let state_label = if check.is_late(now) { "LATE" } else { "ok" };
        let row = format!(
            "<tr class=\"{}\"><td>{}</td><td>{}</td><td>{}</td><td>{}s + {}s</td><td>{}</td></tr>",
            state_label.to_lowercase(),
            html_escape(&check.name),
            html_escape(&check.id),
            silence,
            check.period_seconds,
            check.grace_seconds,
            state_label
        );
        rows.push_str(&row);
    }
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>cronwatch</title>\
         <style>body{{font-family:system-ui,sans-serif;margin:2rem}}\
         table{{border-collapse:collapse}}td,th{{padding:.4rem .8rem;border-bottom:1px solid #ddd}}\
         tr.late{{background:#fde2e1}}th{{text-align:left}}</style></head><body>\
         <h1>cronwatch</h1><p>{count} job(s) watched, server time {now}</p>\
         <table><tr><th>name</th><th>id</th><th>last ping</th><th>period</th><th>state</th></tr>\
         {rows}</table>\
         <p>Ping a job with <code>curl -fsS http://HOST/ping/ID</code>.</p></body></html>",
        count = checks.len(),
        now = now,
        rows = rows
    );
    Html(body)
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The checks that owe an alert at `now`, read under the lock and nothing more.
///
/// # Panics
///
/// Panics if the store mutex was poisoned by a panicking handler, which would
/// mean the process is already in a bad state.
pub fn due_alerts(state: &AppState, now: i64) -> Vec<Check> {
    let store = state.store.lock().expect("store");
    store
        .all()
        .unwrap_or_default()
        .into_iter()
        .filter(|check| check.alert_due(now))
        .collect()
}

/// Record that an alert went out.
///
/// # Panics
///
/// Panics if the store mutex was poisoned.
pub fn mark_alerted(state: &AppState, id: &str, now: i64) {
    let store = state.store.lock().expect("store");
    let _ = store.mark_alerted(id, now);
}

/// The tick that turns silence into alerts.
///
/// The lock is deliberately not held while a webhook is called: a slow or dead
/// webhook must not stall the pings of every other job. A ping that waits four
/// seconds because another job's webhook is hanging is how a dead-man's switch
/// starts inventing outages.
///
/// # Panics
///
/// Panics if the store mutex was poisoned by a panicking handler, which would
/// mean the process is already in a bad state.
pub fn tick(state: &AppState, now: i64) -> Vec<String> {
    let due = due_alerts(state, now);
    let mut alerted = Vec::new();
    for check in due {
        let body = AlertBody::for_check(&check, now);
        alert::send_and_log(&check.webhook, &body);
        mark_alerted(state, &check.id, now);
        alerted.push(check.id);
    }
    alerted
}
