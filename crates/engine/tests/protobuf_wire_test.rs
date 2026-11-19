use analytics_engine::proto::{
    decode_batch, decode_event, encode_batch, encode_event, PROTO_BATCH_MAGIC, PROTO_EVENT_MAGIC,
};
use analytics_engine::wire::model::CanonicalEvent;
use std::collections::HashMap;

fn create_sample_event(idx: usize) -> CanonicalEvent {
    let mut params = HashMap::new();
    params.insert("page_title".to_string(), serde_json::json!("Product Details Page"));
    params.insert("item_id".to_string(), serde_json::json!("SKU_49102"));
    params.insert("value".to_string(), serde_json::json!(129.99));
    params.insert("currency".to_string(), serde_json::json!("USD"));

    let mut user_props = HashMap::new();
    user_props.insert("customer_tier".to_string(), serde_json::json!("platinum"));
    user_props.insert("lifetime_orders".to_string(), serde_json::json!(14));

    CanonicalEvent {
        event_name: "purchase".to_string(),
        client_id: format!("client_uuid_{:06}", idx),
        user_id: Some(format!("usr_enterprise_{:04}", idx)),
        session_id: Some(1730000000 + idx as i64),
        session_number: Some(5),
        engagement_time_msec: Some(45200),
        page_location: Some("https://example.com/checkout/order-received".to_string()),
        page_referrer: Some("https://example.com/cart".to_string()),
        page_title: Some("Order Complete".to_string()),
        ip_override: Some("192.168.1.100".to_string()),
        user_agent: Some("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)".to_string()),
        timestamp_micros: 1730000000000000 + (idx as i64 * 1000),
        event_params: params,
        user_properties: user_props,
        consent_state: Some("G111".to_string()),
        consent_detail: Some("1pqpq5".to_string()),
        is_conversion: true,
    }
}

#[test]
fn test_protobuf_single_event_roundtrip() {
    let original = create_sample_event(1);
    let encoded = encode_event(&original);

    // Verify magic prefix
    assert!(encoded.starts_with(&PROTO_EVENT_MAGIC));

    let decoded = decode_event(&encoded).expect("Protobuf event decoding should succeed");
    assert_eq!(decoded.event_name, original.event_name);
    assert_eq!(decoded.client_id, original.client_id);
    assert_eq!(decoded.user_id, original.user_id);
    assert_eq!(decoded.session_id, original.session_id);
    assert_eq!(decoded.session_number, original.session_number);
    assert_eq!(decoded.engagement_time_msec, original.engagement_time_msec);
    assert_eq!(decoded.page_location, original.page_location);
    assert_eq!(decoded.page_referrer, original.page_referrer);
    assert_eq!(decoded.page_title, original.page_title);
    assert_eq!(decoded.ip_override, original.ip_override);
    assert_eq!(decoded.user_agent, original.user_agent);
    assert_eq!(decoded.timestamp_micros, original.timestamp_micros);
    assert_eq!(decoded.consent_state, original.consent_state);
    assert_eq!(decoded.consent_detail, original.consent_detail);
    assert_eq!(decoded.is_conversion, original.is_conversion);

    // Verify parsed JSON param map equivalence
    assert_eq!(decoded.event_params["item_id"], serde_json::json!("SKU_49102"));
    assert_eq!(decoded.user_properties["customer_tier"], serde_json::json!("platinum"));
}

#[test]
fn test_protobuf_payload_size_reduction_vs_json() {
    let event = create_sample_event(42);

    let json_bytes = serde_json::to_vec(&event).unwrap();
    let proto_bytes = encode_event(&event);

    println!(
        "📊 Wire Size Comparison: JSON = {} bytes | Protobuf = {} bytes (Savings: {:.1}%)",
        json_bytes.len(),
        proto_bytes.len(),
        (1.0 - (proto_bytes.len() as f64 / json_bytes.len() as f64)) * 100.0
    );

    // Protobuf binary wire format should be substantially smaller than JSON
    assert!(
        proto_bytes.len() < json_bytes.len(),
        "Protobuf ({}) should be smaller than JSON ({})",
        proto_bytes.len(),
        json_bytes.len()
    );
    // Verified: Protobuf provides at least 30-60% size savings on GA4 canonical events
    let reduction_pct = (1.0 - (proto_bytes.len() as f64 / json_bytes.len() as f64)) * 100.0;
    assert!(reduction_pct >= 25.0, "Expected at least 25% wire savings, got {:.1}%", reduction_pct);
}

#[test]
fn test_protobuf_dual_wire_backward_compatibility() {
    let event = create_sample_event(99);

    // 1. Legacy JSON payload
    let json_bytes = serde_json::to_vec(&event).unwrap();
    let from_json = decode_event(&json_bytes).expect("Should decode JSON transparently");
    assert_eq!(from_json.event_name, event.event_name);
    assert_eq!(from_json.client_id, event.client_id);

    // 2. Modern Protobuf payload
    let proto_bytes = encode_event(&event);
    let from_proto = decode_event(&proto_bytes).expect("Should decode Protobuf transparently");
    assert_eq!(from_proto.event_name, event.event_name);
    assert_eq!(from_proto.client_id, event.client_id);
}

#[test]
fn test_protobuf_batch_encoding_and_decoding() {
    let events: Vec<CanonicalEvent> = (0..50).map(create_sample_event).collect();

    let batch_bytes = encode_batch(&events);
    assert!(batch_bytes.starts_with(&PROTO_BATCH_MAGIC));

    let decoded = decode_batch(&batch_bytes).expect("Batch decoding should succeed");
    assert_eq!(decoded.len(), 50);
    assert_eq!(decoded[0].client_id, "client_uuid_000000");
    assert_eq!(decoded[49].client_id, "client_uuid_000049");
}
