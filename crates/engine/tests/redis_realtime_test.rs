use analytics_engine::db::event_repo::EventRepository;
use analytics_engine::db::pool::DatabasePool;
use analytics_engine::redis_store::{
    RedisClient, RedisConfig, RealtimeTracker, ReportCache,
};
use analytics_engine::server::handlers_collect::AppState;
use analytics_engine::server::routes::build_router;
use axum::body::Body;
use axum::http::Request;
use std::sync::Arc;
use tower::ServiceExt;

async fn get_test_redis() -> Option<RedisClient> {
    let cfg = RedisConfig {
        url: "redis://127.0.0.1:6379".to_string(),
        key_prefix: "test_trk:".to_string(),
        realtime_ttl_secs: 60,
        cache_ttl_secs: 60,
    };
    let client = RedisClient::new(cfg).await.ok()?;
    client.ping().await.ok()?;
    Some(client)
}

#[tokio::test]
async fn test_redis_hyperloglog_realtime_tracking() {
    let Some(client) = get_test_redis().await else {
        println!("⚠️ Skipping Redis test: local redis not reachable");
        return;
    };

    let tracker = RealtimeTracker::new(client);
    let property_id = "test_prop_hll_1";

    // 1. Record hits for 3 distinct users
    let payload = serde_json::json!({ "page": "/home" });
    tracker.record_event(property_id, "user_A", "page_view", &payload).await.unwrap();
    tracker.record_event(property_id, "user_B", "page_view", &payload).await.unwrap();
    tracker.record_event(property_id, "user_C", "purchase", &payload).await.unwrap();

    // Duplicate hits for user_A should not increase HyperLogLog unique count
    tracker.record_event(property_id, "user_A", "scroll", &payload).await.unwrap();
    tracker.record_event(property_id, "user_A", "click", &payload).await.unwrap();

    let stats = tracker.get_realtime_stats(property_id).await.unwrap();
    assert_eq!(stats.property_id, property_id);
    assert_eq!(stats.active_users_last_30_min, 3);
    assert!(stats.top_events.iter().any(|e| e.name == "page_view" && e.count >= 2));
    assert!(!stats.recent_events.is_empty());
}

#[tokio::test]
async fn test_redis_report_cache() {
    let Some(client) = get_test_redis().await else {
        println!("⚠️ Skipping Redis test: local redis not reachable");
        return;
    };

    let cache = ReportCache::new(client);
    let subkey = "std_report_test_prop";
    let data = r#"{"propertyId":"test_prop","kpis":{"totalUsers":42}}"#;

    cache.set_cached_report(subkey, data, Some(10)).await.unwrap();
    let retrieved = cache.get_cached_report(subkey).await;
    assert_eq!(retrieved.as_deref(), Some(data));

    cache.invalidate(subkey).await.unwrap();
    let after_delete = cache.get_cached_report(subkey).await;
    assert!(after_delete.is_none());
}

#[tokio::test]
async fn test_http_realtime_with_redis_integration() {
    let Some(client) = get_test_redis().await else {
        println!("⚠️ Skipping Redis test: local redis not reachable");
        return;
    };

    let pool = DatabasePool::new_in_memory().unwrap();
    let repo = EventRepository::new(pool.clone());
    let sea_db = analytics_engine::db::sea::connect_sea_database("sqlite::memory:").await.unwrap();
    let tracker = Arc::new(RealtimeTracker::new(client.clone()));
    let cache = Arc::new(ReportCache::new(client));

    let state = Arc::new(AppState {
        repo,
        pool: Arc::new(pool),
        sea_db,
        kafka_producer: None,
        redis_realtime: Some(tracker.clone()),
        redis_cache: Some(cache),
        clickhouse: None,
        archival: None,
    });
    let app = build_router(state);

    let prop = "redis_http_prop";
    tracker.record_event(prop, "u100", "page_view", &serde_json::json!({"hit":1})).await.unwrap();

    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/analytics/properties/{}/realtime", prop))
        .body(Body::empty())
        .unwrap();

    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);

    let body_bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let body_json: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(body_json["propertyId"], prop);
    assert_eq!(body_json["source"], "redis_hyperloglog");
    assert!(body_json["activeUsersLast30Min"].as_u64().unwrap() >= 1);
}
