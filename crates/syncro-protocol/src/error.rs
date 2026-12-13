use std::error::Error;
use std::fmt;

/// Errors returned while encoding or decoding SyncroInput protocol frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// The input buffer ended before all required bytes were available.
    UnexpectedEof {
        /// Number of bytes required to decode the current field or frame.
        expected: usize,
        /// Number of bytes actually remaining in the buffer.
        actual: usize,
    },
    /// The frame magic bytes did not match [`crate::PROTOCOL_MAGIC`].
    InvalidMagic {
        /// The magic bytes observed in the header.
        found: [u8; 2],
    },
    /// The peer sent an unsupported protocol version.
    UnsupportedVersion {
        /// The protocol version observed in the header.
        found: u8,
    },
    /// The message type discriminant is not recognized.
    UnknownMessageType {
        /// The raw message type byte observed in the header.
        found: u8,
    },
    /// The input event kind discriminant is not recognized.
    UnknownInputEventKind {
        /// The raw input event kind byte observed in the payload.
        found: u8,
    },
    /// The key or button state byte is not a valid state discriminant.
    InvalidKeyState {
        /// The raw key state byte observed in the payload.
        found: u8,
    },
    /// The payload exceeds the maximum allowed wire size.
    PayloadTooLarge {
        /// Actual payload length in bytes.
        len: usize,
        /// Maximum allowed payload length in bytes.
        max: usize,
    },
    /// A UTF-8 string field contained invalid UTF-8 bytes.
    InvalidUtf8 {
        /// Human-readable name of the field that failed validation.
        field: &'static str,
    },
    /// Trailing bytes remained after decoding a fixed-layout payload.
    TrailingBytes {
        /// Number of unconsumed bytes left in the payload buffer.
        count: usize,
    },
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof { expected, actual } => {
                write!(f, "unexpected EOF: expected {expected} bytes, got {actual}")
            }
            Self::InvalidMagic { found } => {
                write!(f, "invalid frame magic: [{:#04x}, {:#04x}]", found[0], found[1])
            }
            Self::UnsupportedVersion { found } => {
                write!(f, "unsupported protocol version: {found}")
            }
            Self::UnknownMessageType { found } => {
                write!(f, "unknown message type: {found:#04x}")
            }
            Self::UnknownInputEventKind { found } => {
                write!(f, "unknown input event kind: {found:#04x}")
            }
            Self::InvalidKeyState { found } => {
                write!(f, "invalid key state: {found:#04x}")
            }
            Self::PayloadTooLarge { len, max } => {
                write!(f, "payload length {len} exceeds maximum {max}")
            }
            Self::InvalidUtf8 { field } => {
                write!(f, "field '{field}' contains invalid UTF-8")
            }
            Self::TrailingBytes { count } => {
                write!(f, "payload contains {count} unexpected trailing bytes")
            }
        }
    }
}

impl Error for ProtocolError {}
