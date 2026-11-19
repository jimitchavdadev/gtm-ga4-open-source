use crate::archival::parquet_writer::ParquetEncoder;
use crate::archival::s3_client::S3ArchiveClient;
use crate::clickhouse::ClickHouseClient;
use crate::wire::model::CanonicalEvent;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchivalSummary {
    pub bucket: String,
    pub key: String,
    pub bytes_written: usize,
    pub records_archived: usize,
    pub success: bool,
}

pub struct ArchivalJob;

impl ArchivalJob {
    pub async fn archive_events(
        s3: &S3ArchiveClient,
        property_id: &str,
        events: &[CanonicalEvent],
    ) -> Result<ArchivalSummary, String> {
        if events.is_empty() {
            return Err("No events to archive".to_string());
        }

        s3.ensure_bucket().await?;

        let parquet_bytes = ParquetEncoder::encode_events_to_parquet(events);
        let date_str = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let key = format!("events/{}/{}.parquet", property_id, date_str);

        let bytes_written = s3
            .put_object(&key, parquet_bytes, "application/vnd.apache.parquet")
            .await?;

        Ok(ArchivalSummary {
            bucket: s3.config.bucket.clone(),
            key,
            bytes_written,
            records_archived: events.len(),
            success: true,
        })
    }

    pub async fn archive_clickhouse(
        s3: &S3ArchiveClient,
        ch: &ClickHouseClient,
        property_id: &str,
        cutoff_date: &str,
    ) -> Result<ArchivalSummary, String> {
        s3.ensure_bucket().await?;

        let parquet_bytes = ParquetEncoder::export_clickhouse_parquet(ch, property_id, cutoff_date).await?;
        let bytes_len = parquet_bytes.len();
        let key = format!("clickhouse_archive/{}/{}.parquet", property_id, cutoff_date);

        let bytes_written = s3
            .put_object(&key, parquet_bytes, "application/vnd.apache.parquet")
            .await?;

        Ok(ArchivalSummary {
            bucket: s3.config.bucket.clone(),
            key,
            bytes_written,
            records_archived: if bytes_len > 8 { 1 } else { 0 },
            success: true,
        })
    }
}
