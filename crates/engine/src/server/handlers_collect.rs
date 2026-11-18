use crate::anti_adblock::{CookieArmor, PayloadArmor, TransportResilience};
use crate::redaction::email::redact_emails;
use crate::wire::parser::WireParser;
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{
        header::{CONTENT_TYPE, SET_COOKIE},
        HeaderMap, HeaderValue, StatusCode,
    },
    response::IntoResponse,
};
use std::collections::HashMap;
use std::sync::Arc;

pub use crate::server::state::AppState;

fn extract_payload_string(body: &Bytes, params: &HashMap<String, String>) -> String {
    let body_str = String::from_utf8_lossy(body);
    if !body_str.trim().is_empty() {
        body_str.to_string()
    } else {
        params
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join("&")
    }
}

fn process_raw_hit(state: &AppState, mut raw: String) {
    if PayloadArmor::is_armored_query(&raw) {
        raw = PayloadArmor::extract_and_unpack(&raw, 0x5a);
    }
    let sanitized = redact_emails(&raw);
    let events = WireParser::parse_query_hit(&sanitized);
    for ev in events {
        let property_id = ev
            .event_params
            .get("tid")
            .and_then(|v| v.as_str())
            .unwrap_or("default_prop")
            .to_string();
        let _ = state.repo.insert_event(&property_id, None, &ev);
        if let Some(ref tracker) = state.redis_realtime {
            let t = tracker.clone();
            let pid = property_id.clone();
            let cid = ev.client_id.clone();
            let ename = ev.event_name.clone();
            let eval = serde_json::to_value(&ev).unwrap_or_default();
            tokio::spawn(async move {
                let _ = t.record_event(&pid, &cid, &ename, &eval).await;
            });
        }

        if let Some(ref ch) = state.clickhouse {
            let ch_clone = ch.clone();
            let ev_clone = ev.clone();
            tokio::spawn(async move {
                let _ = ch_clone.insert_events_batch(&[ev_clone]).await;
            });
        }

        if let Some(ref producer) = state.kafka_producer {
            let p = producer.clone();
            tokio::spawn(async move {
                let _ = p.send_event(&ev).await;
            });
        } else {
            let sea_db = state.sea_db.clone();
            tokio::spawn(async move {
                let _ = crate::db::sea::event_repo::SeaEventRepo::insert_event(
                    &sea_db,
                    &property_id,
                    None,
                    &ev,
                )
                .await;
            });
        }
    }
}

fn make_pixel_response(params: &HashMap<String, String>) -> impl IntoResponse {
    let fpid = params.get("cid").cloned().unwrap_or_else(|| {
        format!("{}.{}", chrono::Utc::now().timestamp_millis(), 100000000)
    });
    let cookie_val = CookieArmor::generate_set_cookie_header("_fpid", &fpid, None);
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/gif"));
    if let Ok(hv) = HeaderValue::from_str(&cookie_val) {
        headers.insert(SET_COOKIE, hv);
    }
    (StatusCode::OK, headers, TransportResilience::transparent_gif_bytes())
}

pub async fn handle_g_collect(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    process_raw_hit(&state, extract_payload_string(&body, &params));
    StatusCode::NO_CONTENT.into_response()
}

pub async fn handle_cloaked_ingest(
    State(state): State<Arc<AppState>>,
    Path((_token, action)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    process_raw_hit(&state, extract_payload_string(&body, &params));
    if action.ends_with(".gif") || params.get("fmt").map(|s| s.as_str()) == Some("gif") {
        make_pixel_response(&params).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    }
}

pub async fn handle_custom_ingest(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    process_raw_hit(&state, extract_payload_string(&body, &params));
    if params.get("fmt").map(|s| s.as_str()) == Some("gif") {
        make_pixel_response(&params).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    }
}

pub async fn handle_cloaked_collect(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    handle_cloaked_ingest(State(state), Path((token, "collect".into())), Query(params), body).await
}

pub async fn handle_pixel_gif(
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    make_pixel_response(&params)
}

pub use super::handlers_mp::{handle_debug_mp_collect, handle_mp_collect};
