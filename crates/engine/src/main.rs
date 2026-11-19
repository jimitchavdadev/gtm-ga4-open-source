use analytics_engine::db::event_repo::EventRepository;
use analytics_engine::db::pool::DatabasePool;
use analytics_engine::db::sea::connect_sea_database;
use analytics_engine::server::handlers_collect::AppState;
use analytics_engine::server::routes::build_router;
use std::net::SocketAddr;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let raw_db = std::env::var("DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_PATH"))
        .unwrap_or_else(|_| "analytics.db".to_string());

    let sea_url = if raw_db == ":memory:" {
        "sqlite::memory:".to_string()
    } else if raw_db.starts_with("sqlite:")
        || raw_db.starts_with("postgres:")
        || raw_db.starts_with("postgresql:")
        || raw_db.starts_with("mysql:")
    {
        raw_db.clone()
    } else {
        format!("sqlite://{}?mode=rwc", raw_db)
    };

    let sea_db = connect_sea_database(&sea_url).await?;
    let pool = if sea_url.starts_with("postgres:")
        || sea_url.starts_with("postgresql:")
        || sea_url.starts_with("mysql:")
        || sea_url == "sqlite::memory:"
    {
        DatabasePool::new_in_memory()?
    } else {
        let path = sea_url
            .trim_start_matches("sqlite://")
            .split('?')
            .next()
            .unwrap_or("analytics.db");
        DatabasePool::new_file(path)?
    };
    let repo = EventRepository::new(pool.clone());

    let kafka_config = analytics_engine::kafka::KafkaConfig::from_env();
    let kafka_producer = if let Some(ref kcfg) = kafka_config {
        match analytics_engine::kafka::KafkaProducerClient::new(kcfg) {
            Ok(client) => {
                println!("⚡ Kafka Producer initialized on topic '{}' at {}", kcfg.topic, kcfg.brokers);
                if let Ok(consumer_worker) = analytics_engine::kafka::KafkaConsumerWorker::new(kcfg, sea_db.clone()) {
                    consumer_worker.spawn();
                    println!("📥 Kafka Background Consumer Worker spawned for PostgreSQL streaming persistence");
                }
                Some(Arc::new(client))
            }
            Err(e) => {
                eprintln!("⚠️ Failed to initialize Kafka producer: {}, falling back to direct DB", e);
                None
            }
        }
    } else {
        None
    };

    let redis_config = analytics_engine::redis_store::RedisConfig::from_env();
    let (redis_realtime, redis_cache) = if let Some(rcfg) = redis_config {
        match analytics_engine::redis_store::RedisClient::new(rcfg).await {
            Ok(client) => {
                if client.ping().await.is_ok() {
                    println!("⚡ Redis Connected: Realtime HyperLogLog & Report Cache active");
                }
                (
                    Some(Arc::new(analytics_engine::redis_store::RealtimeTracker::new(client.clone()))),
                    Some(Arc::new(analytics_engine::redis_store::ReportCache::new(client))),
                )
            }
            Err(e) => {
                eprintln!("⚠️ Failed to connect to Redis: {}, falling back to direct DB", e);
                (None, None)
            }
        }
    } else {
        (None, None)
    };

    let ch_config = analytics_engine::clickhouse::ClickHouseConfig::from_env();
    let clickhouse = if let Some(ch_cfg) = ch_config {
        match analytics_engine::clickhouse::ClickHouseClient::new(ch_cfg) {
            Ok(client) => {
                if client.ping().await.is_ok() {
                    let k_brokers = kafka_config.as_ref().map(|k| k.brokers.as_str());
                    if let Err(e) = analytics_engine::clickhouse::bootstrap_clickhouse_schema(&client, k_brokers).await {
                        eprintln!("⚠️ ClickHouse schema bootstrap warning: {}", e);
                    } else {
                        println!("⚡ ClickHouse Connected: OLAP MergeTree & Rollup Views initialized");
                    }
                }
                Some(Arc::new(client))
            }
            Err(e) => {
                eprintln!("⚠️ Failed to connect to ClickHouse: {}", e);
                None
            }
        }
    } else {
        None
    };

    let archival_config = analytics_engine::archival::ArchivalConfig::from_env();
    let archival = if let Some(arc_cfg) = archival_config {
        match analytics_engine::archival::S3ArchiveClient::new(arc_cfg) {
            Ok(client) => {
                if client.ping().await.is_ok() {
                    let _ = client.ensure_bucket().await;
                    println!("⚡ MinIO / S3 Archival Tier Connected: Bucket active");
                }
                Some(Arc::new(client))
            }
            Err(e) => {
                eprintln!("⚠️ Failed to connect to S3/MinIO archival: {}", e);
                None
            }
        }
    } else {
        None
    };

    let state = Arc::new(AppState {
        repo,
        pool: Arc::new(pool),
        sea_db,
        kafka_producer,
        redis_realtime,
        redis_cache,
        clickhouse,
        archival,
    });

    let app = build_router(state);

    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "8080".to_string())
        .parse()
        .unwrap_or(8080);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("🚀 Rust High-Performance Analytics Core running on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
