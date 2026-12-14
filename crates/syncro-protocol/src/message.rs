use crate::error::ProtocolError;
use crate::event::InputEvent;
use crate::frame::{FRAME_HEADER_LEN, FrameHeader, MAX_PAYLOAD_LEN, MessageType};

/// Fixed length of a peer's raw Ed25519/X25519 public key in bytes.
pub const PUBLIC_KEY_LEN: usize = 32;

/// High-level protocol message exchanged between SyncroInput peers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Initial handshake identifying a peer and its UDP motion port.
    Hello {
        /// Human-readable hostname or configured node label.
        node_name: String,
        /// Peer identity public key (used for SSH-style TOFU verification).
        public_key: [u8; PUBLIC_KEY_LEN],
        /// UDP port on which this peer listens for encrypted motion frames.
        udp_port: u16,
    },
    /// Handshake acknowledgement confirming the peer's UDP port.
    HelloAck {
        /// Human-readable hostname or configured node label.
        node_name: String,
        /// Peer identity public key.
        public_key: [u8; PUBLIC_KEY_LEN],
        /// UDP port on which this peer listens for encrypted motion frames.
        udp_port: u16,
    },
    /// Request to transfer input control to the receiving peer.
    SwitchRequest,
    /// Acceptance of a control switch request.
    SwitchAck,
    /// Notification that the sender is releasing input control.
    ReleaseControl,
    /// Periodic keep-alive ping sent on the reliable channel.
    Heartbeat {
        /// Monotonic sender timestamp in milliseconds.
        timestamp_ms: u64,
    },
    /// Reply echoing the timestamp from a [`Message::Heartbeat`].
    HeartbeatAck {
        /// Echoed timestamp from the corresponding heartbeat.
        timestamp_ms: u64,
    },
    /// Hardware input event payload.
    Input(InputEvent),
    /// Metadata announcing a new clipboard entry available for sync.
    ClipboardOffer {
        /// MIME type of the clipboard content (e.g., `text/plain;charset=utf-8`).
        mime_type: String,
        /// Total byte length of the clipboard content.
        byte_len: u32,
    },
    /// Raw clipboard payload corresponding to a preceding offer.
    ClipboardData {
        /// MIME type of the clipboard content.
        mime_type: String,
        /// Raw content bytes.
        data: Vec<u8>,
    },
    /// Synchronizes physical screen layout and primary/secondary role between peers.
    LayoutSync {
        /// Position of the remote peer relative to the sender (`0=Left, 1=Right, 2=Top, 3=Bottom`).
        peer_position: u8,
        /// Sender node role (`0=Auto, 1=Primary, 2=Secondary`).
        sender_role: u8,
    },
    /// Chunk of a large clipboard payload (e.g., PNG/JPEG/WebP images).
    ClipboardChunk {
        /// Monotonically increasing transfer identifier.
        transfer_id: u32,
        /// Byte offset of `data` within the full payload.
        offset: u32,
        /// Total expected length of the full payload in bytes.
        total_len: u32,
        /// MIME type of the clipboard content.
        mime_type: String,
        /// Raw chunk bytes.
        data: Vec<u8>,
    },
    /// Graceful session termination signal.
    Disconnect {
        /// Optional human-readable disconnect reason.
        reason: String,
    },
}

impl Message {
    /// Returns the wire [`MessageType`] discriminant for this message.
    pub const fn message_type(&self) -> MessageType {
        match self {
            Self::Hello { .. } => MessageType::Hello,
            Self::HelloAck { .. } => MessageType::HelloAck,
            Self::SwitchRequest => MessageType::SwitchRequest,
            Self::SwitchAck => MessageType::SwitchAck,
            Self::ReleaseControl => MessageType::ReleaseControl,
            Self::Heartbeat { .. } => MessageType::Heartbeat,
            Self::HeartbeatAck { .. } => MessageType::HeartbeatAck,
            Self::Input(_) => MessageType::InputEvent,
            Self::ClipboardOffer { .. } => MessageType::ClipboardOffer,
            Self::ClipboardData { .. } => MessageType::ClipboardData,
            Self::LayoutSync { .. } => MessageType::LayoutSync,
            Self::ClipboardChunk { .. } => MessageType::ClipboardChunk,
            Self::Disconnect { .. } => MessageType::Disconnect,
        }
    }

    /// Encodes this message as a complete frame (header + payload).
    pub fn encode_frame(&self, sequence: u64) -> Result<Vec<u8>, ProtocolError> {
        let mut payload = Vec::new();
        self.encode_payload(&mut payload)?;

        let payload_len = u32::try_from(payload.len()).map_err(|_| ProtocolError::PayloadTooLarge {
            len: payload.len(),
            max: MAX_PAYLOAD_LEN,
        })?;
        let header = FrameHeader::new(self.message_type(), sequence, payload_len);
        let header_bytes = header.encode()?;

        let mut frame = Vec::with_capacity(FRAME_HEADER_LEN + payload.len());
        frame.extend_from_slice(&header_bytes);
        frame.extend_from_slice(&payload);
        Ok(frame)
    }

    /// Decodes a complete frame (header + payload), returning `(header, message)`.
    pub fn decode_frame(src: &[u8]) -> Result<(FrameHeader, Self), ProtocolError> {
        let header = FrameHeader::decode(src)?;
        let expected_total = FRAME_HEADER_LEN + header.payload_len as usize;
        if src.len() < expected_total {
            return Err(ProtocolError::UnexpectedEof {
                expected: expected_total,
                actual: src.len(),
            });
        }
        let payload = &src[FRAME_HEADER_LEN..expected_total];
        let message = Self::decode_payload(header.message_type, payload)?;
        Ok((header, message))
    }

    /// Encodes only the message payload bytes (without the frame header).
    pub fn encode_payload(&self, out: &mut Vec<u8>) -> Result<(), ProtocolError> {
        match self {
            Self::Hello {
                node_name,
                public_key,
                udp_port,
            }
            | Self::HelloAck {
                node_name,
                public_key,
                udp_port,
            } => {
                encode_str_u16(out, node_name)?;
                out.extend_from_slice(public_key);
                out.extend_from_slice(&udp_port.to_be_bytes());
            }
            Self::SwitchRequest | Self::SwitchAck | Self::ReleaseControl => {}
            Self::Heartbeat { timestamp_ms } | Self::HeartbeatAck { timestamp_ms } => {
                out.extend_from_slice(&timestamp_ms.to_be_bytes());
            }
            Self::Input(event) => {
                event.encode(out);
            }
            Self::ClipboardOffer {
                mime_type,
                byte_len,
            } => {
                encode_str_u16(out, mime_type)?;
                out.extend_from_slice(&byte_len.to_be_bytes());
            }
            Self::ClipboardData { mime_type, data } => {
                encode_str_u16(out, mime_type)?;
                let len = u32::try_from(data.len()).map_err(|_| ProtocolError::PayloadTooLarge {
                    len: data.len(),
                    max: MAX_PAYLOAD_LEN,
                })?;
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(data);
            }
            Self::LayoutSync {
                peer_position,
                sender_role,
            } => {
                out.push(*peer_position);
                out.push(*sender_role);
            }
            Self::ClipboardChunk {
                transfer_id,
                offset,
                total_len,
                mime_type,
                data,
            } => {
                out.extend_from_slice(&transfer_id.to_be_bytes());
                out.extend_from_slice(&offset.to_be_bytes());
                out.extend_from_slice(&total_len.to_be_bytes());
                encode_str_u16(out, mime_type)?;
                let len = u32::try_from(data.len()).map_err(|_| ProtocolError::PayloadTooLarge {
                    len: data.len(),
                    max: MAX_PAYLOAD_LEN,
                })?;
                out.extend_from_slice(&len.to_be_bytes());
                out.extend_from_slice(data);
            }
            Self::Disconnect { reason } => {
                encode_str_u16(out, reason)?;
            }
        }

        if out.len() > MAX_PAYLOAD_LEN {
            return Err(ProtocolError::PayloadTooLarge {
                len: out.len(),
                max: MAX_PAYLOAD_LEN,
            });
        }
        Ok(())
    }

    /// Decodes a message payload given its [`MessageType`] from the frame header.
    pub fn decode_payload(
        message_type: MessageType,
        payload: &[u8],
    ) -> Result<Self, ProtocolError> {
        match message_type {
            MessageType::Hello => {
                let (node_name, public_key, udp_port) = decode_hello(payload)?;
                Ok(Self::Hello {
                    node_name,
                    public_key,
                    udp_port,
                })
            }
            MessageType::HelloAck => {
                let (node_name, public_key, udp_port) = decode_hello(payload)?;
                Ok(Self::HelloAck {
                    node_name,
                    public_key,
                    udp_port,
                })
            }
            MessageType::SwitchRequest => {
                ensure_empty(payload)?;
                Ok(Self::SwitchRequest)
            }
            MessageType::SwitchAck => {
                ensure_empty(payload)?;
                Ok(Self::SwitchAck)
            }
            MessageType::ReleaseControl => {
                ensure_empty(payload)?;
                Ok(Self::ReleaseControl)
            }
            MessageType::Heartbeat => Ok(Self::Heartbeat {
                timestamp_ms: decode_u64_exact(payload)?,
            }),
            MessageType::HeartbeatAck => Ok(Self::HeartbeatAck {
                timestamp_ms: decode_u64_exact(payload)?,
            }),
            MessageType::InputEvent => Ok(Self::Input(InputEvent::decode(payload)?)),
            MessageType::ClipboardOffer => {
                let (mime_type, rest) = decode_str_u16(payload, "mime_type")?;
                let byte_len = decode_u32_exact(rest)?;
                Ok(Self::ClipboardOffer {
                    mime_type,
                    byte_len,
                })
            }
            MessageType::ClipboardData => {
                let (mime_type, rest) = decode_str_u16(payload, "mime_type")?;
                if rest.len() < 4 {
                    return Err(ProtocolError::UnexpectedEof {
                        expected: 4,
                        actual: rest.len(),
                    });
                }
                let data_len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
                let data_bytes = &rest[4..];
                if data_bytes.len() < data_len {
                    return Err(ProtocolError::UnexpectedEof {
                        expected: data_len,
                        actual: data_bytes.len(),
                    });
                }
                if data_bytes.len() > data_len {
                    return Err(ProtocolError::TrailingBytes {
                        count: data_bytes.len() - data_len,
                    });
                }
                Ok(Self::ClipboardData {
                    mime_type,
                    data: data_bytes.to_vec(),
                })
            }
            MessageType::LayoutSync => {
                if payload.len() < 2 {
                    return Err(ProtocolError::UnexpectedEof {
                        expected: 2,
                        actual: payload.len(),
                    });
                }
                ensure_empty(&payload[2..])?;
                Ok(Self::LayoutSync {
                    peer_position: payload[0],
                    sender_role: payload[1],
                })
            }
            MessageType::ClipboardChunk => {
                if payload.len() < 12 {
                    return Err(ProtocolError::UnexpectedEof {
                        expected: 12,
                        actual: payload.len(),
                    });
                }
                let transfer_id = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                let offset = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let total_len = u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]);
                let (mime_type, rest) = decode_str_u16(&payload[12..], "mime_type")?;
                if rest.len() < 4 {
                    return Err(ProtocolError::UnexpectedEof {
                        expected: 4,
                        actual: rest.len(),
                    });
                }
                let data_len = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
                let data_bytes = &rest[4..];
                if data_bytes.len() < data_len {
                    return Err(ProtocolError::UnexpectedEof {
                        expected: data_len,
                        actual: data_bytes.len(),
                    });
                }
                if data_bytes.len() > data_len {
                    return Err(ProtocolError::TrailingBytes {
                        count: data_bytes.len() - data_len,
                    });
                }
                Ok(Self::ClipboardChunk {
                    transfer_id,
                    offset,
                    total_len,
                    mime_type,
                    data: data_bytes.to_vec(),
                })
            }
            MessageType::Disconnect => {
                let (reason, rest) = decode_str_u16(payload, "reason")?;
                ensure_empty(rest)?;
                Ok(Self::Disconnect { reason })
            }
        }
    }
}

fn ensure_empty(rest: &[u8]) -> Result<(), ProtocolError> {
    if rest.is_empty() {
        Ok(())
    } else {
        Err(ProtocolError::TrailingBytes { count: rest.len() })
    }
}

fn encode_str_u16(out: &mut Vec<u8>, value: &str) -> Result<(), ProtocolError> {
    let bytes = value.as_bytes();
    let len = u16::try_from(bytes.len()).map_err(|_| ProtocolError::PayloadTooLarge {
        len: bytes.len(),
        max: u16::MAX as usize,
    })?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}

fn decode_str_u16<'a>(src: &'a [u8], field: &'static str) -> Result<(String, &'a [u8]), ProtocolError> {
    if src.len() < 2 {
        return Err(ProtocolError::UnexpectedEof {
            expected: 2,
            actual: src.len(),
        });
    }
    let len = u16::from_be_bytes([src[0], src[1]]) as usize;
    let body = &src[2..];
    if body.len() < len {
        return Err(ProtocolError::UnexpectedEof {
            expected: len,
            actual: body.len(),
        });
    }
    let text = std::str::from_utf8(&body[..len])
        .map_err(|_| ProtocolError::InvalidUtf8 { field })?
        .to_owned();
    Ok((text, &body[len..]))
}

fn decode_hello(payload: &[u8]) -> Result<(String, [u8; PUBLIC_KEY_LEN], u16), ProtocolError> {
    let (node_name, rest) = decode_str_u16(payload, "node_name")?;
    let required = PUBLIC_KEY_LEN + 2;
    if rest.len() < required {
        return Err(ProtocolError::UnexpectedEof {
            expected: required,
            actual: rest.len(),
        });
    }
    if rest.len() > required {
        return Err(ProtocolError::TrailingBytes {
            count: rest.len() - required,
        });
    }
    let mut public_key = [0u8; PUBLIC_KEY_LEN];
    public_key.copy_from_slice(&rest[..PUBLIC_KEY_LEN]);
    let udp_port = u16::from_be_bytes([rest[PUBLIC_KEY_LEN], rest[PUBLIC_KEY_LEN + 1]]);
    Ok((node_name, public_key, udp_port))
}

fn decode_u64_exact(src: &[u8]) -> Result<u64, ProtocolError> {
    if src.len() < 8 {
        return Err(ProtocolError::UnexpectedEof {
            expected: 8,
            actual: src.len(),
        });
    }
    if src.len() > 8 {
        return Err(ProtocolError::TrailingBytes {
            count: src.len() - 8,
        });
    }
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(src);
    Ok(u64::from_be_bytes(bytes))
}

fn decode_u32_exact(src: &[u8]) -> Result<u32, ProtocolError> {
    if src.len() < 4 {
        return Err(ProtocolError::UnexpectedEof {
            expected: 4,
            actual: src.len(),
        });
    }
    if src.len() > 4 {
        return Err(ProtocolError::TrailingBytes {
            count: src.len() - 4,
        });
    }
    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(src);
    Ok(u32::from_be_bytes(bytes))
}
