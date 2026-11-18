use crate::redis_store::client::RedisClient;
use crate::wire::model::CanonicalEvent;
use redis::{pipe, AsyncCommands, RedisError};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventMetric {
    pub name: String,
    pub count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RealtimeStats {
    pub property_id: String,
    pub active_users_last_30_min: u64,
    pub active_users_last_5_min: u64,
    pub top_events: Vec<EventMetric>,
    pub recent_events: Vec<serde_json::Value>,
}

#[derive(Clone)]
pub struct RealtimeTracker {
    client: RedisClient,
}

impl RealtimeTracker {
    pub fn new(client: RedisClient) -> Self {
        Self { client }
    }

    fn key(&self, suffix: &str) -> String {
        format!("{}{}", self.client.config.key_prefix, suffix)
    }

    pub async fn record_event(
        &self,
        property_id: &str,
        client_id: &str,
        event_name: &str,
        event_val: &serde_json::Value,
    ) -> Result<(), RedisError> {
        let mut conn = self.client.get_connection();
        let ttl = self.client.config.realtime_ttl_secs;
        let now_sec = chrono::Utc::now().timestamp();
        let bucket_5m = now_sec / 300;

        let k_users_30m = self.key(&format!("realtime:users:{}", property_id));
        let k_users_5m = self.key(&format!("realtime:users_5m:{}:{}", property_id, bucket_5m));
        let k_events = self.key(&format!("realtime:events:{}", property_id));
        let k_recent = self.key(&format!("realtime:recent:{}", property_id));

        let json_str = serde_json::to_string(event_val).unwrap_or_default();

        let mut p = pipe();
        p.cmd("PFADD").arg(&k_users_30m).arg(client_id);
        p.cmd("EXPIRE").arg(&k_users_30m).arg(ttl);
        p.cmd("PFADD").arg(&k_users_5m).arg(client_id);
        p.cmd("EXPIRE").arg(&k_users_5m).arg(360);
        p.cmd("ZINCRBY").arg(&k_events).arg(1).arg(event_name);
        p.cmd("EXPIRE").arg(&k_events).arg(ttl);
        if !json_str.is_empty() {
            p.cmd("LPUSH").arg(&k_recent).arg(&json_str);
            p.cmd("LTRIM").arg(&k_recent).arg(0).arg(49);
            p.cmd("EXPIRE").arg(&k_recent).arg(ttl);
        }

        p.query_async(&mut conn).await
    }

    pub async fn record_batch(
        &self,
        property_id: &str,
        events: &[CanonicalEvent],
    ) -> Result<(), RedisError> {
        if events.is_empty() {
            return Ok(());
        }
        let mut conn = self.client.get_connection();
        let ttl = self.client.config.realtime_ttl_secs;
        let now_sec = chrono::Utc::now().timestamp();
        let bucket_5m = now_sec / 300;

        let k_users_30m = self.key(&format!("realtime:users:{}", property_id));
        let k_users_5m = self.key(&format!("realtime:users_5m:{}:{}", property_id, bucket_5m));
        let k_events = self.key(&format!("realtime:events:{}", property_id));
        let k_recent = self.key(&format!("realtime:recent:{}", property_id));

        let mut p = pipe();
        for ev in events {
            let cid = if ev.client_id.is_empty() { "anon" } else { &ev.client_id };
            p.cmd("PFADD").arg(&k_users_30m).arg(cid);
            p.cmd("PFADD").arg(&k_users_5m).arg(cid);
            p.cmd("ZINCRBY").arg(&k_events).arg(1).arg(&ev.event_name);

            if let Ok(ev_json) = serde_json::to_string(ev) {
                p.cmd("LPUSH").arg(&k_recent).arg(&ev_json);
            }
        }

        p.cmd("EXPIRE").arg(&k_users_30m).arg(ttl);
        p.cmd("EXPIRE").arg(&k_users_5m).arg(360);
        p.cmd("EXPIRE").arg(&k_events).arg(ttl);
        p.cmd("LTRIM").arg(&k_recent).arg(0).arg(49);
        p.cmd("EXPIRE").arg(&k_recent).arg(ttl);

        p.query_async(&mut conn).await
    }

    pub async fn get_realtime_stats(
        &self,
        property_id: &str,
    ) -> Result<RealtimeStats, RedisError> {
        let mut conn = self.client.get_connection();
        let now_sec = chrono::Utc::now().timestamp();
        let bucket_5m = now_sec / 300;

        let k_users_30m = self.key(&format!("realtime:users:{}", property_id));
        let k_users_5m = self.key(&format!("realtime:users_5m:{}:{}", property_id, bucket_5m));
        let k_events = self.key(&format!("realtime:events:{}", property_id));
        let k_recent = self.key(&format!("realtime:recent:{}", property_id));

        let users_30m: u64 = conn.pfcount(&k_users_30m).await.unwrap_or(0);
        let users_5m: u64 = conn.pfcount(&k_users_5m).await.unwrap_or(0);

        let top_raw: Vec<(String, u64)> = redis::cmd("ZREVRANGE")
            .arg(&k_events)
            .arg(0)
            .arg(9)
            .arg("WITHSCORES")
            .query_async(&mut conn)
            .await
            .unwrap_or_default();

        let top_events = top_raw
            .into_iter()
            .map(|(name, count)| EventMetric { name, count })
            .collect();

        let recent_raw: Vec<String> = conn.lrange(&k_recent, 0, 19).await.unwrap_or_default();
        let recent_events = recent_raw
            .into_iter()
            .filter_map(|s| serde_json::from_str(&s).ok())
            .collect();

        Ok(RealtimeStats {
            property_id: property_id.to_string(),
            active_users_last_30_min: users_30m.max(1),
            active_users_last_5_min: users_5m,
            top_events,
            recent_events,
        })
    }
}
