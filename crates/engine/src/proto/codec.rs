use super::model::{ProtoCanonicalEvent, ProtoEventBatch};
use crate::wire::model::CanonicalEvent;
use prost::Message;

pub const PROTO_EVENT_MAGIC: [u8; 3] = [0x50, 0x42, 0x01]; // "PB\x01"
pub const PROTO_BATCH_MAGIC: [u8; 3] = [0x50, 0x42, 0x02]; // "PB\x02"

/// Serializes a CanonicalEvent into compact Protobuf wire format with magic prefix
pub fn encode_event(event: &CanonicalEvent) -> Vec<u8> {
    let proto = ProtoCanonicalEvent::from(event);
    let mut buf = Vec::with_capacity(PROTO_EVENT_MAGIC.len() + proto.encoded_len());
    buf.extend_from_slice(&PROTO_EVENT_MAGIC);
    proto.encode(&mut buf).expect("Protobuf encoding must succeed");
    buf
}

/// Serializes multiple CanonicalEvents into a single Protobuf batch payload
pub fn encode_batch(events: &[CanonicalEvent]) -> Vec<u8> {
    let proto_events: Vec<ProtoCanonicalEvent> = events.iter().map(ProtoCanonicalEvent::from).collect();
    let batch = ProtoEventBatch { events: proto_events };
    let mut buf = Vec::with_capacity(PROTO_BATCH_MAGIC.len() + batch.encoded_len());
    buf.extend_from_slice(&PROTO_BATCH_MAGIC);
    batch.encode(&mut buf).expect("Protobuf batch encoding must succeed");
    buf
}

/// Decodes payload with transparent Protobuf vs JSON dual-wire auto-detection
pub fn decode_event(bytes: &[u8]) -> Result<CanonicalEvent, String> {
    if bytes.starts_with(&PROTO_EVENT_MAGIC) {
        let proto = ProtoCanonicalEvent::decode(&bytes[PROTO_EVENT_MAGIC.len()..])
            .map_err(|e| format!("Protobuf decode error: {}", e))?;
        Ok(CanonicalEvent::from(proto))
    } else if bytes.starts_with(b"{") || bytes.starts_with(b"[") {
        // Transparent fallback to legacy JSON
        serde_json::from_slice::<CanonicalEvent>(bytes)
            .map_err(|e| format!("JSON decode error: {}", e))
    } else {
        // Try decoding as bare Protobuf without header
        if let Ok(proto) = ProtoCanonicalEvent::decode(bytes) {
            return Ok(CanonicalEvent::from(proto));
        }
        Err("Unrecognized wire format: neither Protobuf nor JSON".to_string())
    }
}

/// Decodes a batch payload, supporting Protobuf batch, Protobuf single, or JSON
pub fn decode_batch(bytes: &[u8]) -> Result<Vec<CanonicalEvent>, String> {
    if bytes.starts_with(&PROTO_BATCH_MAGIC) {
        let batch = ProtoEventBatch::decode(&bytes[PROTO_BATCH_MAGIC.len()..])
            .map_err(|e| format!("Protobuf batch decode error: {}", e))?;
        Ok(batch.events.into_iter().map(CanonicalEvent::from).collect())
    } else if bytes.starts_with(&PROTO_EVENT_MAGIC) {
        let single = decode_event(bytes)?;
        Ok(vec![single])
    } else if bytes.starts_with(b"[") {
        serde_json::from_slice::<Vec<CanonicalEvent>>(bytes)
            .map_err(|e| format!("JSON batch decode error: {}", e))
    } else if bytes.starts_with(b"{") {
        let single = serde_json::from_slice::<CanonicalEvent>(bytes)
            .map_err(|e| format!("JSON single decode error: {}", e))?;
        Ok(vec![single])
    } else {
        Err("Unrecognized wire batch format".to_string())
    }
}
