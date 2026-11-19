use analytics_engine::archival::{
    ArchivalConfig, ArchivalJob, ParquetEncoder, S3ArchiveClient,
};
use analytics_engine::wire::model::CanonicalEvent;

async fn get_test_s3() -> Option<S3ArchiveClient> {
    let cfg = ArchivalConfig {
        endpoint: "http://127.0.0.1:9002".to_string(),
        bucket: "analytics-archive".to_string(),
        access_key: "minioadmin".to_string(),
        secret_key: "miniopassword".to_string(),
        region: "us-east-1".to_string(),
        retention_days: 30,
    };
    let client = S3ArchiveClient::new(cfg).ok()?;
    client.ping().await.ok()?;
    let _ = client.ensure_bucket().await;
    Some(client)
}

#[tokio::test]
async fn test_parquet_encoding_and_magic_headers() {
    let mut ev1 = CanonicalEvent::default();
    ev1.client_id = "test_arc_u1".into();
    ev1.event_name = "page_view".into();
    ev1.timestamp_micros = 1700000000000000;

    let mut ev2 = CanonicalEvent::default();
    ev2.client_id = "test_arc_u2".into();
    ev2.event_name = "purchase".into();
    ev2.is_conversion = true;
    ev2.timestamp_micros = 1700000000001000;

    let parquet_bytes = ParquetEncoder::encode_events_to_parquet(&[ev1, ev2]);

    // Parquet file format invariant: must start and end with PAR1 (0x50 0x41 0x52 0x31)
    assert!(parquet_bytes.len() >= 8);
    assert_eq!(&parquet_bytes[0..4], b"PAR1");
    let len = parquet_bytes.len();
    assert_eq!(&parquet_bytes[len - 4..len], b"PAR1");
}

#[tokio::test]
async fn test_s3_minio_archival_upload_and_download() {
    let Some(s3) = get_test_s3().await else {
        println!("⚠️ Skipping MinIO test: local MinIO not reachable");
        return;
    };

    let mut ev = CanonicalEvent::default();
    ev.client_id = "u_minio_1".into();
    ev.event_name = "checkout_progress".into();
    ev.timestamp_micros = chrono::Utc::now().timestamp_micros();

    let prop = "prop_arc_test";
    let summary = ArchivalJob::archive_events(&s3, prop, &[ev]).await.unwrap();

    assert!(summary.success);
    assert_eq!(summary.bucket, "analytics-archive");
    assert!(summary.bytes_written > 8);

    // Verify file can be read back from MinIO
    let fetched = s3.get_object(&summary.key).await.unwrap();
    assert_eq!(&fetched[0..4], b"PAR1");
    let fetched_len = fetched.len();
    assert_eq!(&fetched[fetched_len - 4..fetched_len], b"PAR1");

    // Clean up test object as requested by user
    let _ = s3.delete_object(&summary.key).await;
}
