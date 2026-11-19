use crate::wire::model::CanonicalEvent;
use prost::Message;
use std::collections::HashMap;

/// Protobuf wire format for single canonical event
#[derive(Clone, PartialEq, Message)]
pub struct ProtoCanonicalEvent {
    #[prost(string, tag = "1")]
    pub event_name: String,

    #[prost(string, tag = "2")]
    pub client_id: String,

    #[prost(string, optional, tag = "3")]
    pub user_id: Option<String>,

    #[prost(int64, optional, tag = "4")]
    pub session_id: Option<i64>,

    #[prost(int64, optional, tag = "5")]
    pub session_number: Option<i64>,

    #[prost(int64, optional, tag = "6")]
    pub engagement_time_msec: Option<i64>,

    #[prost(string, optional, tag = "7")]
    pub page_location: Option<String>,

    #[prost(string, optional, tag = "8")]
    pub page_referrer: Option<String>,

    #[prost(string, optional, tag = "9")]
    pub page_title: Option<String>,

    #[prost(string, optional, tag = "10")]
    pub ip_override: Option<String>,

    #[prost(string, optional, tag = "11")]
    pub user_agent: Option<String>,

    #[prost(int64, tag = "12")]
    pub timestamp_micros: i64,

    #[prost(string, tag = "13")]
    pub event_params_json: String,

    #[prost(string, tag = "14")]
    pub user_properties_json: String,

    #[prost(string, optional, tag = "15")]
    pub consent_state: Option<String>,

    #[prost(string, optional, tag = "16")]
    pub consent_detail: Option<String>,

    #[prost(bool, tag = "17")]
    pub is_conversion: bool,
}

/// Protobuf wire format for bulk micro-batches
#[derive(Clone, PartialEq, Message)]
pub struct ProtoEventBatch {
    #[prost(message, repeated, tag = "1")]
    pub events: Vec<ProtoCanonicalEvent>,
}

impl From<&CanonicalEvent> for ProtoCanonicalEvent {
    fn from(ev: &CanonicalEvent) -> Self {
        let event_params_json = if ev.event_params.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&ev.event_params).unwrap_or_default()
        };

        let user_properties_json = if ev.user_properties.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&ev.user_properties).unwrap_or_default()
        };

        Self {
            event_name: ev.event_name.clone(),
            client_id: ev.client_id.clone(),
            user_id: ev.user_id.clone(),
            session_id: ev.session_id,
            session_number: ev.session_number,
            engagement_time_msec: ev.engagement_time_msec,
            page_location: ev.page_location.clone(),
            page_referrer: ev.page_referrer.clone(),
            page_title: ev.page_title.clone(),
            ip_override: ev.ip_override.clone(),
            user_agent: ev.user_agent.clone(),
            timestamp_micros: ev.timestamp_micros,
            event_params_json,
            user_properties_json,
            consent_state: ev.consent_state.clone(),
            consent_detail: ev.consent_detail.clone(),
            is_conversion: ev.is_conversion,
        }
    }
}

impl From<ProtoCanonicalEvent> for CanonicalEvent {
    fn from(proto: ProtoCanonicalEvent) -> Self {
        let event_params: HashMap<String, serde_json::Value> = if proto.event_params_json.is_empty() {
            HashMap::new()
        } else {
            serde_json::from_str(&proto.event_params_json).unwrap_or_default()
        };

        let user_properties: HashMap<String, serde_json::Value> = if proto.user_properties_json.is_empty() {
            HashMap::new()
        } else {
            serde_json::from_str(&proto.user_properties_json).unwrap_or_default()
        };

        Self {
            event_name: proto.event_name,
            client_id: proto.client_id,
            user_id: proto.user_id,
            session_id: proto.session_id,
            session_number: proto.session_number,
            engagement_time_msec: proto.engagement_time_msec,
            page_location: proto.page_location,
            page_referrer: proto.page_referrer,
            page_title: proto.page_title,
            ip_override: proto.ip_override,
            user_agent: proto.user_agent,
            timestamp_micros: proto.timestamp_micros,
            event_params,
            user_properties,
            consent_state: proto.consent_state,
            consent_detail: proto.consent_detail,
            is_conversion: proto.is_conversion,
        }
    }
}
