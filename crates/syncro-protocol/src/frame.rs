use crate::error::ProtocolError;

/// Two-byte magic prefix identifying SyncroInput protocol frames (`"SI"`).
pub const PROTOCOL_MAGIC: [u8; 2] = *b"SI";

/// Current wire protocol version.
pub const PROTOCOL_VERSION: u8 = 1;

/// Fixed size of an encoded [`FrameHeader`] in bytes.
///
/// Layout (big-endian):
/// - bytes `0..2`: magic (`"SI"`)
/// - byte `2`: version (`u8`)
/// - byte `3`: message type (`u8`)
/// - bytes `4..12`: sequence number (`u64`)
/// - bytes `12..16`: payload length (`u32`)
pub const FRAME_HEADER_LEN: usize = 16;

/// Maximum permitted payload length per frame (1 MiB).
pub const MAX_PAYLOAD_LEN: usize = 1024 * 1024;

/// Discriminant identifying the kind of payload carried by a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MessageType {
    /// Initial handshake message carrying peer identity metadata.
    Hello = 0x01,
    /// Response confirming handshake acceptance.
    HelloAck = 0x02,
    /// Request to hand off input control to the remote peer.
    SwitchRequest = 0x03,
    /// Acknowledgement of a control switch request.
    SwitchAck = 0x04,
    /// Notification that input control is being released.
    ReleaseControl = 0x05,
    /// Liveness ping sent over the reliable control channel.
    Heartbeat = 0x06,
    /// Liveness pong sent in response to a heartbeat.
    HeartbeatAck = 0x07,
    /// Compact hardware input event payload.
    InputEvent = 0x10,
    /// Metadata announcing updated clipboard content.
    ClipboardOffer = 0x20,
    /// Raw clipboard payload data.
    ClipboardData = 0x21,
    /// Synchronized screen layout and primary/secondary role metadata.
    LayoutSync = 0x22,
    /// Chunked clipboard payload frame for large items such as images.
    ClipboardChunk = 0x23,
    /// Graceful session termination notification.
    Disconnect = 0x7F,
}

impl TryFrom<u8> for MessageType {
    type Error = ProtocolError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0x01 => Ok(Self::Hello),
            0x02 => Ok(Self::HelloAck),
            0x03 => Ok(Self::SwitchRequest),
            0x04 => Ok(Self::SwitchAck),
            0x05 => Ok(Self::ReleaseControl),
            0x06 => Ok(Self::Heartbeat),
            0x07 => Ok(Self::HeartbeatAck),
            0x10 => Ok(Self::InputEvent),
            0x20 => Ok(Self::ClipboardOffer),
            0x21 => Ok(Self::ClipboardData),
            0x22 => Ok(Self::LayoutSync),
            0x23 => Ok(Self::ClipboardChunk),
            0x7F => Ok(Self::Disconnect),
            found => Err(ProtocolError::UnknownMessageType { found }),
        }
    }
}

/// Fixed-size binary header prepended to every protocol frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    /// Protocol version for the frame.
    pub version: u8,
    /// Payload discriminant.
    pub message_type: MessageType,
    /// Monotonically increasing sequence number per direction/channel.
    pub sequence: u64,
    /// Exact length of the following payload in bytes.
    pub payload_len: u32,
}

impl FrameHeader {
    /// Creates a new header using [`PROTOCOL_VERSION`].
    pub const fn new(message_type: MessageType, sequence: u64, payload_len: u32) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            message_type,
            sequence,
            payload_len,
        }
    }

    /// Encodes the header into a fixed 16-byte array in network byte order.
    pub fn encode(&self) -> Result<[u8; FRAME_HEADER_LEN], ProtocolError> {
        let len = self.payload_len as usize;
        if len > MAX_PAYLOAD_LEN {
            return Err(ProtocolError::PayloadTooLarge {
                len,
                max: MAX_PAYLOAD_LEN,
            });
        }

        let mut buf = [0u8; FRAME_HEADER_LEN];
        buf[0..2].copy_from_slice(&PROTOCOL_MAGIC);
        buf[2] = self.version;
        buf[3] = self.message_type as u8;
        buf[4..12].copy_from_slice(&self.sequence.to_be_bytes());
        buf[12..16].copy_from_slice(&self.payload_len.to_be_bytes());
        Ok(buf)
    }

    /// Decodes a header from the first [`FRAME_HEADER_LEN`] bytes of `src`.
    pub fn decode(src: &[u8]) -> Result<Self, ProtocolError> {
        if src.len() < FRAME_HEADER_LEN {
            return Err(ProtocolError::UnexpectedEof {
                expected: FRAME_HEADER_LEN,
                actual: src.len(),
            });
        }

        let magic = [src[0], src[1]];
        if magic != PROTOCOL_MAGIC {
            return Err(ProtocolError::InvalidMagic { found: magic });
        }

        let version = src[2];
        if version != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedVersion { found: version });
        }

        let message_type = MessageType::try_from(src[3])?;
        let mut seq_bytes = [0u8; 8];
        seq_bytes.copy_from_slice(&src[4..12]);
        let sequence = u64::from_be_bytes(seq_bytes);

        let mut len_bytes = [0u8; 4];
        len_bytes.copy_from_slice(&src[12..16]);
        let payload_len = u32::from_be_bytes(len_bytes);

        if payload_len as usize > MAX_PAYLOAD_LEN {
            return Err(ProtocolError::PayloadTooLarge {
                len: payload_len as usize,
                max: MAX_PAYLOAD_LEN,
            });
        }

        Ok(Self {
            version,
            message_type,
            sequence,
            payload_len,
        })
    }
}
