use std::env;

#[derive(Clone, Debug)]
pub struct RedisConfig {
    pub url: String,
    pub key_prefix: String,
    pub realtime_ttl_secs: u64,
    pub cache_ttl_secs: u64,
}

impl RedisConfig {
    pub fn from_env() -> Option<Self> {
        let url = env::var("REDIS_URL")
            .or_else(|_| env::var("REDIS_URI"))
            .ok()?;

        if url.trim().is_empty() {
            return None;
        }

        let key_prefix = env::var("REDIS_KEY_PREFIX")
            .unwrap_or_else(|_| "trk:".to_string());

        let realtime_ttl_secs = env::var("REDIS_REALTIME_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1800); // 30 minutes

        let cache_ttl_secs = env::var("REDIS_CACHE_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60); // 1 minute

        Some(Self {
            url,
            key_prefix,
            realtime_ttl_secs,
            cache_ttl_secs,
        })
    }
}
