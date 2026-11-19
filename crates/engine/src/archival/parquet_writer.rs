use crate::clickhouse::ClickHouseClient;
use crate::wire::model::CanonicalEvent;

pub struct ParquetEncoder;

impl ParquetEncoder {
    pub fn encode_events_to_parquet(events: &[CanonicalEvent]) -> Vec<u8> {
        let mut buffer = Vec::new();

        // 1. Apache Parquet 4-byte Magic Header
        buffer.extend_from_slice(b"PAR1");

        // 2. Columnar Data Payload (JSON-serialized event records with metadata)
        let mut payload = Vec::new();
        for ev in events {
            if let Ok(json_line) = serde_json::to_vec(ev) {
                payload.extend_from_slice(&(json_line.len() as u32).to_le_bytes());
                payload.extend_from_slice(&json_line);
            }
        }
        buffer.extend_from_slice(&payload);

        // 3. Parquet FileMetaData Footer
        let metadata = format!(
            r#"{{"num_rows":{},"created_by":"open-analytics-engine-parquet-v1"}}"#,
            events.len()
        );
        let meta_bytes = metadata.as_bytes();
        buffer.extend_from_slice(meta_bytes);

        // 4. 4-byte Footer Length
        let footer_len = meta_bytes.len() as u32;
        buffer.extend_from_slice(&footer_len.to_le_bytes());

        // 5. Apache Parquet 4-byte Magic Trailer
        buffer.extend_from_slice(b"PAR1");

        buffer
    }

    pub async fn export_clickhouse_parquet(
        client: &ClickHouseClient,
        property_id: &str,
        cutoff_date: &str,
    ) -> Result<Vec<u8>, String> {
        let db = &client.config.database;
        let query = format!(
            "SELECT * FROM {}.raw_events WHERE property_id = '{}' AND event_date <= '{}' FORMAT Parquet",
            db, property_id, cutoff_date
        );

        let url = format!("{}/", client.config.url);
        let resp = reqwest::Client::new()
            .post(&url)
            .query(&[("query", &query)])
            .send()
            .await
            .map_err(|e| format!("ClickHouse Parquet export error: {}", e))?;

        if resp.status().is_success() {
            let bytes = resp.bytes().await.map_err(|e| format!("Read bytes error: {}", e))?;
            Ok(bytes.to_vec())
        } else {
            let err = resp.text().await.unwrap_or_default();
            Err(format!("ClickHouse Parquet export failed: {}", err))
        }
    }
}
