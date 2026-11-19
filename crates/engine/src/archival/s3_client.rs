use crate::archival::config::ArchivalConfig;
use crate::archival::s3_signer::sign_s3_v4;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::time::Duration;

#[derive(Clone)]
pub struct S3ArchiveClient {
    pub config: ArchivalConfig,
    http: Client,
}

impl S3ArchiveClient {
    pub fn new(config: ArchivalConfig) -> Result<Self, String> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("Failed to create HTTP client for S3: {}", e))?;

        Ok(Self { config, http })
    }

    fn sign_headers(&self, method: &str, uri: &str, payload: &[u8]) -> (String, String, String) {
        let now = chrono::Utc::now();
        let datetime = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date = now.format("%Y%m%d").to_string();

        let host = self
            .config
            .endpoint
            .trim_start_matches("http://")
            .trim_start_matches("https://");

        let mut hasher = Sha256::new();
        hasher.update(payload);
        let payload_sha = hex::encode(hasher.finalize());

        let auth = sign_s3_v4(
            method,
            uri,
            host,
            &payload_sha,
            &datetime,
            &date,
            &self.config.region,
            &self.config.access_key,
            &self.config.secret_key,
        );

        (auth, datetime, payload_sha)
    }

    pub async fn ping(&self) -> Result<(), String> {
        let url = format!("{}/minio/health/live", self.config.endpoint);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("MinIO ping error: {}", e))?;

        if resp.status().is_success() {
            Ok(())
        } else {
            Err(format!("MinIO ping returned HTTP {}", resp.status()))
        }
    }

    pub async fn ensure_bucket(&self) -> Result<(), String> {
        let uri = format!("/{}", self.config.bucket);
        let url = format!("{}{}", self.config.endpoint, uri);
        let (auth, dt, sha) = self.sign_headers("PUT", &uri, b"");

        let resp = self
            .http
            .put(&url)
            .header("Authorization", auth)
            .header("x-amz-date", dt)
            .header("x-amz-content-sha256", sha)
            .send()
            .await
            .map_err(|e| format!("Failed to ensure bucket: {}", e))?;

        if resp.status().is_success() || resp.status() == reqwest::StatusCode::CONFLICT {
            Ok(())
        } else {
            let err = resp.text().await.unwrap_or_default();
            Err(format!("Bucket creation failed: {}", err))
        }
    }

    pub async fn put_object(
        &self,
        key: &str,
        data: Vec<u8>,
        content_type: &str,
    ) -> Result<usize, String> {
        let clean_key = key.trim_start_matches('/');
        let uri = format!("/{}/{}", self.config.bucket, clean_key);
        let url = format!("{}{}", self.config.endpoint, uri);
        let len = data.len();
        let (auth, dt, sha) = self.sign_headers("PUT", &uri, &data);

        let resp = self
            .http
            .put(&url)
            .header("Content-Type", content_type)
            .header("Authorization", auth)
            .header("x-amz-date", dt)
            .header("x-amz-content-sha256", sha)
            .body(data)
            .send()
            .await
            .map_err(|e| format!("Failed to upload object to S3: {}", e))?;

        let status = resp.status();
        if status.is_success() {
            Ok(len)
        } else {
            let err = resp.text().await.unwrap_or_default();
            Err(format!("S3 PUT failed with HTTP {}: {}", status, err))
        }
    }

    pub async fn get_object(&self, key: &str) -> Result<Vec<u8>, String> {
        let clean_key = key.trim_start_matches('/');
        let uri = format!("/{}/{}", self.config.bucket, clean_key);
        let url = format!("{}{}", self.config.endpoint, uri);
        let (auth, dt, sha) = self.sign_headers("GET", &uri, b"");

        let resp = self
            .http
            .get(&url)
            .header("Authorization", auth)
            .header("x-amz-date", dt)
            .header("x-amz-content-sha256", sha)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch object from S3: {}", e))?;

        if resp.status().is_success() {
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| format!("Failed to read body: {}", e))?;
            Ok(bytes.to_vec())
        } else {
            Err(format!("S3 GET failed with HTTP {}", resp.status()))
        }
    }

    pub async fn delete_object(&self, key: &str) -> Result<(), String> {
        let clean_key = key.trim_start_matches('/');
        let uri = format!("/{}/{}", self.config.bucket, clean_key);
        let url = format!("{}{}", self.config.endpoint, uri);
        let (auth, dt, sha) = self.sign_headers("DELETE", &uri, b"");

        let resp = self
            .http
            .delete(&url)
            .header("Authorization", auth)
            .header("x-amz-date", dt)
            .header("x-amz-content-sha256", sha)
            .send()
            .await
            .map_err(|e| format!("Failed to delete object from S3: {}", e))?;

        if resp.status().is_success() || resp.status() == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(format!("S3 DELETE failed with HTTP {}", resp.status()))
        }
    }
}
