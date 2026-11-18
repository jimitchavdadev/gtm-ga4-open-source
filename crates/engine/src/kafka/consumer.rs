use super::config::KafkaConfig;
use crate::db::sea::event_repo::SeaEventRepo;
use crate::wire::model::CanonicalEvent;
use rdkafka::config::ClientConfig;
use rdkafka::consumer::{CommitMode, Consumer, StreamConsumer};
use rdkafka::message::Message;
use sea_orm::DatabaseConnection;
use std::time::Duration;

pub struct KafkaConsumerWorker {
    consumer: StreamConsumer,
    sea_db: DatabaseConnection,
}

impl KafkaConsumerWorker {
    pub fn new(
        config: &KafkaConfig,
        sea_db: DatabaseConnection,
    ) -> Result<Self, rdkafka::error::KafkaError> {
        let consumer: StreamConsumer = ClientConfig::new()
            .set("bootstrap.servers", &config.brokers)
            .set("group.id", &config.group_id)
            .set("enable.auto.commit", "false")
            .set("auto.offset.reset", "earliest")
            .set("session.timeout.ms", "30000")
            .set("fetch.min.bytes", "1048576")
            .set("fetch.wait.max.ms", "50")
            .create()?;

        consumer.subscribe(&[&config.topic])?;

        Ok(Self { consumer, sea_db })
    }

    pub fn spawn(self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut buffer: Vec<CanonicalEvent> = Vec::with_capacity(3000);
            let flush_interval = Duration::from_millis(50);

            loop {
                match tokio::time::timeout(flush_interval, self.consumer.recv()).await {
                    Ok(Ok(m)) => {
                        if let Some(payload) = m.payload() {
                            if let Ok(ev) = serde_json::from_slice::<CanonicalEvent>(payload) {
                                buffer.push(ev);
                            }
                        }
                        if buffer.len() >= 3000 {
                            let _ = SeaEventRepo::insert_batch(
                                &self.sea_db,
                                "default_prop",
                                None,
                                &buffer,
                            )
                            .await;
                            let _ = self.consumer.commit_message(&m, CommitMode::Async);
                            buffer.clear();
                        }
                    }
                    Ok(Err(e)) => {
                        eprintln!("Kafka consumer recv error: {}", e);
                    }
                    Err(_) => {
                        // Flush timeout reached
                        if !buffer.is_empty() {
                            let _ = SeaEventRepo::insert_batch(
                                &self.sea_db,
                                "default_prop",
                                None,
                                &buffer,
                            )
                            .await;
                            let _ = self.consumer.commit_consumer_state(CommitMode::Async);
                            buffer.clear();
                        }
                    }
                }
            }
        })
    }
}
