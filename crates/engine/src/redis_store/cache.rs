use crate::redis_store::client::RedisClient;
use redis::{AsyncCommands, RedisError};

#[derive(Clone)]
pub struct ReportCache {
    client: RedisClient,
}

impl ReportCache {
    pub fn new(client: RedisClient) -> Self {
        Self { client }
    }

    fn cache_key(&self, subkey: &str) -> String {
        format!("{}cache:{}", self.client.config.key_prefix, subkey)
    }

    pub async fn get_cached_report(&self, subkey: &str) -> Option<String> {
        let mut conn = self.client.get_connection();
        let key = self.cache_key(subkey);
        conn.get(&key).await.ok()
    }

    pub async fn set_cached_report(
        &self,
        subkey: &str,
        data: &str,
        ttl_secs: Option<u64>,
    ) -> Result<(), RedisError> {
        let mut conn = self.client.get_connection();
        let key = self.cache_key(subkey);
        let ttl = ttl_secs.unwrap_or(self.client.config.cache_ttl_secs);
        conn.set_ex(&key, data, ttl).await
    }

    pub async fn invalidate(&self, subkey: &str) -> Result<(), RedisError> {
        let mut conn = self.client.get_connection();
        let key = self.cache_key(subkey);
        conn.del(&key).await
    }
}
