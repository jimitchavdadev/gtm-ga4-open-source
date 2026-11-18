use std::env;

#[derive(Clone, Debug)]
pub struct ClickHouseConfig {
    pub url: String,
    pub database: String,
    pub user: String,
    pub password: String,
    pub timeout_secs: u64,
}

impl ClickHouseConfig {
    pub fn from_env() -> Option<Self> {
        let url = env::var("CLICKHOUSE_URL")
            .or_else(|_| env::var("CLICKHOUSE_URI"))
            .ok()?;

        if url.trim().is_empty() {
            return None;
        }

        let database = env::var("CLICKHOUSE_DATABASE")
            .unwrap_or_else(|_| "analytics_olap".to_string());

        let user = env::var("CLICKHOUSE_USER")
            .unwrap_or_else(|_| "default".to_string());

        let password = env::var("CLICKHOUSE_PASSWORD")
            .unwrap_or_default();

        let timeout_secs = env::var("CLICKHOUSE_TIMEOUT_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);

        Some(Self {
            url: url.trim_end_matches('/').to_string(),
            database,
            user,
            password,
            timeout_secs,
        })
    }
}
