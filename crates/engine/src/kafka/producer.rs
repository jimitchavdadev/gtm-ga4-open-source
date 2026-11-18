use super::config::KafkaConfig;
use crate::wire::model::CanonicalEvent;
use rdkafka::config::ClientConfig;
use rdkafka::producer::{FutureProducer, FutureRecord};
use std::time::Duration;

pub struct KafkaProducerClient {
    producer: FutureProducer,
    topic: String,
}

impl KafkaProducerClient {
    pub fn new(config: &KafkaConfig) -> Result<Self, rdkafka::error::KafkaError> {
        let producer: FutureProducer = ClientConfig::new()
            .set("bootstrap.servers", &config.brokers)
            .set("client.id", &config.client_id)
            .set("message.timeout.ms", "10000")
            .set("queue.buffering.max.messages", "1000000")
            .set("queue.buffering.max.kbytes", "524288")
            .set("queue.buffering.max.ms", "5")
            .set("batch.num.messages", "10000")
            .set("compression.type", "lz4")
            .set("acks", "1")
            .create()?;

        Ok(Self {
            producer,
            topic: config.topic.clone(),
        })
    }

    pub async fn send_event(&self, event: &CanonicalEvent) -> Result<(), String> {
        let payload = serde_json::to_string(event).map_err(|e| e.to_string())?;
        let record = FutureRecord::to(&self.topic)
            .payload(&payload)
            .key(&event.client_id);

        self.producer
            .send(record, Duration::from_secs(5))
            .await
            .map_err(|(err, _)| err.to_string())?;

        Ok(())
    }

    pub async fn send_batch(&self, events: &[CanonicalEvent]) -> Result<usize, String> {
        if events.is_empty() {
            return Ok(0);
        }

        let mut delivery_futures = Vec::with_capacity(events.len());
        for ev in events {
            if let Ok(payload) = serde_json::to_string(ev) {
                let record = FutureRecord::to(&self.topic)
                    .payload(&payload)
                    .key(&ev.client_id);

                match self.producer.send_result(record) {
                    Ok(delivery_future) => delivery_futures.push(delivery_future),
                    Err((err, _)) => {
                        eprintln!("Kafka send_result error: {}", err);
                    }
                }
            }
        }

        let sent_count = delivery_futures.len();
        // Await delivery acknowledgments in parallel across broker connections
        let _ = futures::future::join_all(delivery_futures).await;

        Ok(sent_count)
    }
}
