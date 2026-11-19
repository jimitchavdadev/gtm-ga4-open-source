use crate::db::event_repo::EventRepository;
use crate::db::pool::DbPool;
use crate::kafka::KafkaProducerClient;
use crate::redis_store::{RealtimeTracker, ReportCache};
use sea_orm::DatabaseConnection;
use std::sync::Arc;

pub struct AppState {
    pub repo: EventRepository,
    pub pool: Arc<DbPool>,
    pub sea_db: DatabaseConnection,
    pub kafka_producer: Option<Arc<KafkaProducerClient>>,
    pub redis_realtime: Option<Arc<RealtimeTracker>>,
    pub redis_cache: Option<Arc<ReportCache>>,
    pub clickhouse: Option<Arc<crate::clickhouse::ClickHouseClient>>,
    pub archival: Option<Arc<crate::archival::S3ArchiveClient>>,
}
