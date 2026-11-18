use crate::clickhouse::client::ClickHouseClient;

pub async fn bootstrap_clickhouse_schema(
    client: &ClickHouseClient,
    kafka_brokers: Option<&str>,
) -> Result<(), String> {
    let db = &client.config.database;

    // 1. Create Analytics OLAP Database
    let create_db = format!("CREATE DATABASE IF NOT EXISTS {}", db);
    client.execute(&create_db).await?;

    // 2. Create raw_events MergeTree Table (Columnar & Compressed)
    let create_raw_table = format!(
        r#"CREATE TABLE IF NOT EXISTS {}.raw_events (
            event_id String,
            property_id LowCardinality(String),
            event_name LowCardinality(String),
            client_id String,
            user_id Nullable(String),
            session_id Nullable(String),
            session_number Nullable(Int64),
            timestamp_micros Int64,
            event_date Date DEFAULT toDate(timestamp_micros / 1000000),
            parameters String,
            is_conversion UInt8
        ) ENGINE = MergeTree()
        PARTITION BY toYYYYMM(event_date)
        ORDER BY (property_id, event_name, timestamp_micros)"#,
        db
    );
    client.execute(&create_raw_table).await?;

    // 3. Create Aggregated Rollups Table (SummingMergeTree)
    let create_rollups_table = format!(
        r#"CREATE TABLE IF NOT EXISTS {}.daily_event_rollups (
            property_id LowCardinality(String),
            event_date Date,
            event_name LowCardinality(String),
            event_count UInt64,
            conversion_count UInt64
        ) ENGINE = SummingMergeTree()
        PRIMARY KEY (property_id, event_date, event_name)
        ORDER BY (property_id, event_date, event_name)"#,
        db
    );
    client.execute(&create_rollups_table).await?;

    // 4. Create Materialized View to Feed Rollups
    let create_rollups_mv = format!(
        r#"CREATE MATERIALIZED VIEW IF NOT EXISTS {}.daily_event_rollups_mv
        TO {}.daily_event_rollups AS
        SELECT
            property_id,
            event_date,
            event_name,
            count() as event_count,
            sum(is_conversion) as conversion_count
        FROM {}.raw_events
        GROUP BY property_id, event_date, event_name"#,
        db, db, db
    );
    client.execute(&create_rollups_mv).await?;

    // 5. Native Kafka Engine Integration (if brokers provided)
    if let Some(brokers) = kafka_brokers {
        let topic = std::env::var("KAFKA_TOPIC").unwrap_or_else(|_| "analytics_events".to_string());
        let create_kafka_table = format!(
            r#"CREATE TABLE IF NOT EXISTS {}.kafka_events_queue (
                event_name String,
                client_id String,
                timestamp_micros Int64,
                is_conversion UInt8
            ) ENGINE = Kafka
            SETTINGS kafka_broker_list = '{}',
                     kafka_topic_list = '{}',
                     kafka_group_name = 'clickhouse_olap_consumer',
                     kafka_format = 'JSONEachRow'"#,
            db, brokers, topic
        );
        let _ = client.execute(&create_kafka_table).await;
    }

    Ok(())
}
