use crate::clickhouse::config::ClickHouseConfig;
use crate::wire::model::CanonicalEvent;
use reqwest::Client;
use serde::de::DeserializeOwned;
use std::time::Duration;

#[derive(Clone)]
pub struct ClickHouseClient {
    pub config: ClickHouseConfig,
    http: Client,
}

impl ClickHouseClient {
    pub fn new(config: ClickHouseConfig) -> Result<Self, String> {
        let http = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .map_err(|e| format!("Failed to create HTTP client for ClickHouse: {}", e))?;

        Ok(Self { config, http })
    }

    pub async fn ping(&self) -> Result<(), String> {
        let url = format!("{}/ping", self.config.url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("ClickHouse ping error: {}", e))?;

        if resp.status().is_success() {
            Ok(())
        } else {
            Err(format!("ClickHouse ping returned HTTP {}", resp.status()))
        }
    }

    pub async fn execute(&self, query: &str) -> Result<(), String> {
        let url = format!("{}/", self.config.url);
        let mut req = self.http.post(&url).body(query.to_string());

        if !self.config.user.is_empty() {
            req = req.header("X-ClickHouse-User", &self.config.user);
        }
        if !self.config.password.is_empty() {
            req = req.header("X-ClickHouse-Key", &self.config.password);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("ClickHouse execute error: {}", e))?;

        if resp.status().is_success() {
            Ok(())
        } else {
            let body = resp.text().await.unwrap_or_default();
            Err(format!("ClickHouse query failed: {}", body))
        }
    }

    pub async fn query_json<T: DeserializeOwned>(&self, query: &str) -> Result<Vec<T>, String> {
        let full_query = format!("{} FORMAT JSONEachRow", query.trim_end_matches(';'));
        let url = format!("{}/", self.config.url);
        let mut req = self.http.post(&url).body(full_query);

        if !self.config.user.is_empty() {
            req = req.header("X-ClickHouse-User", &self.config.user);
        }
        if !self.config.password.is_empty() {
            req = req.header("X-ClickHouse-Key", &self.config.password);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("ClickHouse query error: {}", e))?;

        if !resp.status().is_success() {
            let err = resp.text().await.unwrap_or_default();
            return Err(format!("ClickHouse query failed: {}", err));
        }

        let text = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read ClickHouse response: {}", e))?;

        let mut results = Vec::new();
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            if let Ok(item) = serde_json::from_str::<T>(line) {
                results.push(item);
            }
        }

        Ok(results)
    }

    pub async fn insert_events_batch(&self, events: &[CanonicalEvent]) -> Result<(), String> {
        if events.is_empty() {
            return Ok(());
        }

        let mut ndjson = String::new();
        for ev in events {
            let event_id = format!("{}_{}", ev.client_id, ev.timestamp_micros);
            let row = serde_json::json!({
                "event_id": event_id,
                "property_id": ev.event_params.get("tid").and_then(|v| v.as_str()).unwrap_or("default_prop"),
                "event_name": ev.event_name,
                "client_id": ev.client_id,
                "user_id": ev.user_id,
                "session_id": ev.session_id,
                "session_number": ev.session_number,
                "timestamp_micros": ev.timestamp_micros,
                "parameters": serde_json::to_string(&ev.event_params).unwrap_or_default(),
                "is_conversion": if ev.is_conversion { 1 } else { 0 },
            });
            if let Ok(line) = serde_json::to_string(&row) {
                ndjson.push_str(&line);
                ndjson.push('\n');
            }
        }

        let query = format!(
            "INSERT INTO {}.raw_events FORMAT JSONEachRow",
            self.config.database
        );
        let url = format!("{}/", self.config.url);
        let mut req = self
            .http
            .post(&url)
            .query(&[("query", &query)])
            .body(ndjson);

        if !self.config.user.is_empty() {
            req = req.header("X-ClickHouse-User", &self.config.user);
        }
        if !self.config.password.is_empty() {
            req = req.header("X-ClickHouse-Key", &self.config.password);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Failed to insert batch into ClickHouse: {}", e))?;

        if resp.status().is_success() {
            Ok(())
        } else {
            let err = resp.text().await.unwrap_or_default();
            Err(format!("ClickHouse batch insert error: {}", err))
        }
    }
}
