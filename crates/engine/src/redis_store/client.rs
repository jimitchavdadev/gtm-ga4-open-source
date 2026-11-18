use crate::redis_store::config::RedisConfig;
use redis::aio::ConnectionManager;
use redis::{Client, RedisError};

#[derive(Clone)]
pub struct RedisClient {
    pub config: RedisConfig,
    pub manager: ConnectionManager,
}

impl RedisClient {
    pub async fn new(config: RedisConfig) -> Result<Self, RedisError> {
        let client = Client::open(config.url.as_str())?;
        let manager = ConnectionManager::new(client).await?;
        Ok(Self { config, manager })
    }

    pub async fn ping(&self) -> Result<(), RedisError> {
        let mut conn = self.manager.clone();
        redis::cmd("PING").query_async::<String>(&mut conn).await?;
        Ok(())
    }

    pub fn get_connection(&self) -> ConnectionManager {
        self.manager.clone()
    }
}
