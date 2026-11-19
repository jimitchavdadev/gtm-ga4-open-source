use std::env;

#[derive(Clone, Debug)]
pub struct ArchivalConfig {
    pub endpoint: String,
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
    pub retention_days: u32,
}

impl ArchivalConfig {
    pub fn from_env() -> Option<Self> {
        let endpoint = env::var("MINIO_ENDPOINT")
            .or_else(|_| env::var("S3_ENDPOINT"))
            .or_else(|_| env::var("ARCHIVAL_ENDPOINT"))
            .ok()?;

        if endpoint.trim().is_empty() {
            return None;
        }

        let bucket = env::var("ARCHIVAL_BUCKET")
            .unwrap_or_else(|_| "analytics-archive".to_string());

        let access_key = env::var("MINIO_ROOT_USER")
            .or_else(|_| env::var("AWS_ACCESS_KEY_ID"))
            .unwrap_or_else(|_| "minioadmin".to_string());

        let secret_key = env::var("MINIO_ROOT_PASSWORD")
            .or_else(|_| env::var("AWS_SECRET_ACCESS_KEY"))
            .unwrap_or_else(|_| "miniopassword".to_string());

        let region = env::var("AWS_REGION")
            .unwrap_or_else(|_| "us-east-1".to_string());

        let retention_days = env::var("ARCHIVAL_RETENTION_DAYS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);

        Some(Self {
            endpoint: endpoint.trim_end_matches('/').to_string(),
            bucket,
            access_key,
            secret_key,
            region,
            retention_days,
        })
    }
}
