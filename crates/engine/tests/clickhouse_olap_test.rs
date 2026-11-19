use analytics_engine::clickhouse::{
    bootstrap_clickhouse_schema, ClickHouseAnalytics, ClickHouseClient, ClickHouseConfig,
};
use analytics_engine::db::event_repo::EventRepository;
use analytics_engine::db::pool::DatabasePool;
use analytics_engine::server::handlers_collect::AppState;
use analytics_engine::server::routes::build_router;
use analytics_engine::wire::model::CanonicalEvent;
use axum::body::Body;
use axum::http::Request;
use std::sync::Arc;
use tower::ServiceExt;

async fn get_test_clickhouse() -> Option<ClickHouseClient> {
    let cfg = ClickHouseConfig {
        url: "http://127.0.0.1:8123".to_string(),
        database: "analytics_olap".to_string(),
        user: "default".to_string(),
        password: "clickhouse_pass".to_string(),
        timeout_secs: 5,
    };
    let client = ClickHouseClient::new(cfg).ok()?;
    client.ping().await.ok()?;
    let _ = bootstrap_clickhouse_schema(&client, None).await;
    Some(client)
}

#[tokio::test]
async fn test_clickhouse_olap_ingestion_and_kpi_aggregation() {
    let Some(client) = get_test_clickhouse().await else {
        println!("⚠️ Skipping ClickHouse test: local ClickHouse not reachable");
        return;
    };

    let prop = "prop_ch_kpi_test";

    // 1. Prepare batch events
    let mut ev1 = CanonicalEvent::default();
    ev1.client_id = "u_ch_1".into();
    ev1.event_name = "page_view".into();
    ev1.event_params.insert("tid".into(), prop.into());
    ev1.timestamp_micros = chrono::Utc::now().timestamp_micros();

    let mut ev2 = CanonicalEvent::default();
    ev2.client_id = "u_ch_2".into();
    ev2.event_name = "page_view".into();
    ev2.event_params.insert("tid".into(), prop.into());
    ev2.timestamp_micros = chrono::Utc::now().timestamp_micros() + 10;

    let mut ev3 = CanonicalEvent::default();
    ev3.client_id = "u_ch_1".into();
    ev3.event_name = "purchase".into();
    ev3.is_conversion = true;
    ev3.event_params.insert("tid".into(), prop.into());
    ev3.timestamp_micros = chrono::Utc::now().timestamp_micros() + 20;

    client.insert_events_batch(&[ev1, ev2, ev3]).await.unwrap();

    // 2. Query KPIs
    let kpis = ClickHouseAnalytics::get_property_kpis(&client, prop)
        .await
        .unwrap();

    assert_eq!(kpis.total_users, 2);
    assert_eq!(kpis.event_count, 3);
    assert_eq!(kpis.conversions, 1);

    // 3. Query Top Events
    let top = ClickHouseAnalytics::get_top_events(&client, prop, 5)
        .await
        .unwrap();
    assert!(!top.is_empty());
    assert_eq!(top[0].event_name, "page_view");
    assert_eq!(top[0].count, 2);

    // 4. Test HTTP standard report integration
    let pool = DatabasePool::new_in_memory().unwrap();
    let repo = EventRepository::new(pool.clone());
    let sea_db = analytics_engine::db::sea::connect_sea_database("sqlite::memory:").await.unwrap();
    let state = Arc::new(AppState {
        repo,
        pool: Arc::new(pool),
        sea_db,
        kafka_producer: None,
        redis_realtime: None,
        redis_cache: None,
        clickhouse: Some(Arc::new(client.clone())),
        archival: None,
    });
    let app = build_router(state);

    let req = Request::builder()
        .method("GET")
        .uri(format!("/api/v1/analytics/properties/{}/reports/standard", prop))
        .body(Body::empty())
        .unwrap();

    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);

    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let body_json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body_json["propertyId"], prop);
    assert_eq!(body_json["source"], "clickhouse_olap");
    assert_eq!(body_json["kpis"]["totalUsers"], 2);
    assert_eq!(body_json["kpis"]["conversions"], 1);

    // 5. Clean up test table as requested by user
    let _ = client.execute("TRUNCATE TABLE analytics_olap.raw_events").await;
}
