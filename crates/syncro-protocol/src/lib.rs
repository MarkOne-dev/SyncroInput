//! Binary wire protocol definitions and codecs for SyncroInput.
//!
//! This crate is intentionally OS- and runtime-agnostic so every layer of the
//! workspace can share a single, deterministic wire format.

mod error;
mod event;
mod frame;
mod message;

pub use error::ProtocolError;
pub use event::{InputEvent, KeyState};
pub use frame::{
    FRAME_HEADER_LEN, FrameHeader, MAX_PAYLOAD_LEN, MessageType, PROTOCOL_MAGIC, PROTOCOL_VERSION,
};
pub use message::{Message, PUBLIC_KEY_LEN};
