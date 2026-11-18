use crate::server::state::AppState;
use crate::wire::mp_validator::MpValidator;
use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use std::sync::Arc;

pub async fn handle_mp_collect(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    let client_id = payload
        .get("client_id")
        .and_then(|v| v.as_str())
        .unwrap_or("anonymous");

    if let Some(events) = payload.get("events").and_then(|e| e.as_array()) {
        let mut parsed_events = Vec::with_capacity(events.len());
        for ev_obj in events {
            let event_name = ev_obj.get("name").and_then(|v| v.as_str()).unwrap_or("unknown");
            let mut event = crate::wire::model::CanonicalEvent::default();
            event.event_name = event_name.to_string();
            event.client_id = client_id.to_string();
            event.is_conversion = event_name == "purchase";

            if let Some(params) = ev_obj.get("params").and_then(|p| p.as_object()) {
                for (k, v) in params {
                    event.event_params.insert(k.clone(), v.clone());
                }
            }

            parsed_events.push(event);
        }

        if let Some(ref tracker) = state.redis_realtime {
            let t = tracker.clone();
            let batch_clone = parsed_events.clone();
            tokio::spawn(async move {
                let _ = t.record_batch("default_prop", &batch_clone).await;
            });
        }

        if let Some(ref ch) = state.clickhouse {
            let ch_clone = ch.clone();
            let batch_clone = parsed_events.clone();
            tokio::spawn(async move {
                let _ = ch_clone.insert_events_batch(&batch_clone).await;
            });
        }

        if let Some(ref producer) = state.kafka_producer {
            let _ = producer.send_batch(&parsed_events).await;
        } else {
            let _ = crate::db::sea::event_repo::SeaEventRepo::insert_batch(
                &state.sea_db,
                "default_prop",
                None,
                &parsed_events,
            )
            .await;
        }
    }

    StatusCode::NO_CONTENT
}

pub async fn handle_debug_mp_collect(
    Json(payload): Json<serde_json::Value>,
) -> impl IntoResponse {
    Json(MpValidator::validate(&payload))
}
