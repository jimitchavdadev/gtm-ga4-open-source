pub mod codec;
pub mod model;

pub use codec::{
    decode_batch, decode_event, encode_batch, encode_event, PROTO_BATCH_MAGIC, PROTO_EVENT_MAGIC,
};
pub use model::{ProtoCanonicalEvent, ProtoEventBatch};
