use std::env;

#[derive(Clone, Debug)]
pub struct KafkaConfig {
    pub brokers: String,
    pub topic: String,
    pub group_id: String,
    pub client_id: String,
}

impl KafkaConfig {
    pub fn from_env() -> Option<Self> {
        let brokers = env::var("KAFKA_BROKERS").ok()?;
        if brokers.trim().is_empty() {
            return None;
        }

        let topic = env::var("KAFKA_TOPIC")
            .unwrap_or_else(|_| "analytics_events".to_string());
        let group_id = env::var("KAFKA_GROUP_ID")
            .unwrap_or_else(|_| "analytics_consumer_group".to_string());
        let client_id = env::var("KAFKA_CLIENT_ID")
            .unwrap_or_else(|_| "analytics_producer".to_string());

        Some(Self {
            brokers,
            topic,
            group_id,
            client_id,
        })
    }
}
