//! Integration tests for `syncro-protocol` framing, input events, and messages.

use syncro_protocol::{
    FRAME_HEADER_LEN, FrameHeader, InputEvent, KeyState, MAX_PAYLOAD_LEN, Message, MessageType,
    PROTOCOL_MAGIC, PROTOCOL_VERSION, PUBLIC_KEY_LEN, ProtocolError,
};

#[test]
fn header_round_trip_preserves_fields() {
    let header = FrameHeader::new(MessageType::Heartbeat, 42, 8);
    let encoded = header.encode().expect("header encoding should succeed");
    assert_eq!(encoded.len(), FRAME_HEADER_LEN);
    assert_eq!(&encoded[0..2], &PROTOCOL_MAGIC);
    assert_eq!(encoded[2], PROTOCOL_VERSION);

    let decoded = FrameHeader::decode(&encoded).expect("header decoding should succeed");
    assert_eq!(decoded, header);
}

#[test]
fn header_decode_should_fail_when_truncated() {
    let err = FrameHeader::decode(&[b'S', b'I', 1]).expect_err("truncated header must fail");
    assert_eq!(
        err,
        ProtocolError::UnexpectedEof {
            expected: FRAME_HEADER_LEN,
            actual: 3,
        }
    );
}

#[test]
fn header_decode_should_fail_when_magic_invalid() {
    let mut bytes = FrameHeader::new(MessageType::SwitchRequest, 1, 0)
        .encode()
        .expect("header encoding should succeed");
    bytes[0] = b'X';

    let err = FrameHeader::decode(&bytes).expect_err("invalid magic must fail");
    assert_eq!(err, ProtocolError::InvalidMagic { found: *b"XI" });
}

#[test]
fn header_decode_should_fail_when_version_unsupported() {
    let mut bytes = FrameHeader::new(MessageType::SwitchRequest, 1, 0)
        .encode()
        .expect("header encoding should succeed");
    bytes[2] = PROTOCOL_VERSION + 1;

    let err = FrameHeader::decode(&bytes).expect_err("unsupported version must fail");
    assert_eq!(
        err,
        ProtocolError::UnsupportedVersion {
            found: PROTOCOL_VERSION + 1,
        }
    );
}

#[test]
fn header_decode_should_fail_when_message_type_unknown() {
    let mut bytes = FrameHeader::new(MessageType::SwitchRequest, 1, 0)
        .encode()
        .expect("header encoding should succeed");
    bytes[3] = 0xFE;

    let err = FrameHeader::decode(&bytes).expect_err("unknown message type must fail");
    assert_eq!(err, ProtocolError::UnknownMessageType { found: 0xFE });
}

#[test]
fn header_encode_should_fail_when_payload_too_large() {
    let oversized = (MAX_PAYLOAD_LEN as u32) + 1;
    let header = FrameHeader::new(MessageType::ClipboardData, 7, oversized);

    let err = header.encode().expect_err("oversized payload must fail");
    assert_eq!(
        err,
        ProtocolError::PayloadTooLarge {
            len: oversized as usize,
            max: MAX_PAYLOAD_LEN,
        }
    );
}

#[test]
fn input_event_round_trip_and_wire_sizes() {
    let cases = vec![
        (
            InputEvent::Key {
                code: 30,
                state: KeyState::Pressed,
            },
            4,
        ),
        (
            InputEvent::MouseButton {
                code: 272,
                state: KeyState::Released,
            },
            4,
        ),
        (InputEvent::MouseMotion { dx: -12, dy: 25 }, 9),
        (
            InputEvent::Scroll {
                delta_x: 0,
                delta_y: -1,
            },
            9,
        ),
        (
            InputEvent::HighResScroll {
                delta_x: 120,
                delta_y: -240,
            },
            9,
        ),
        (InputEvent::Sync, 1),
    ];

    for (event, expected_len) in cases {
        let mut buf = Vec::new();
        event.encode(&mut buf);
        assert_eq!(buf.len(), expected_len);
        let decoded = InputEvent::decode(&buf).expect("input event decoding should succeed");
        assert_eq!(decoded, event);
    }
}

#[test]
fn only_mouse_motion_is_unreliable_eligible() {
    assert!(InputEvent::MouseMotion { dx: 1, dy: -1 }.is_unreliable_eligible());
    assert!(!InputEvent::Key {
        code: 1,
        state: KeyState::Pressed,
    }
    .is_unreliable_eligible());
    assert!(!InputEvent::MouseButton {
        code: 272,
        state: KeyState::Pressed,
    }
    .is_unreliable_eligible());
    assert!(!InputEvent::Scroll {
        delta_x: 0,
        delta_y: 1,
    }
    .is_unreliable_eligible());
    assert!(!InputEvent::Sync.is_unreliable_eligible());
}

#[test]
fn input_event_decode_should_fail_when_invalid_key_state() {
    let err = InputEvent::decode(&[0x01, 0x00, 0x1E, 0x09])
        .expect_err("invalid key state must fail");
    assert_eq!(err, ProtocolError::InvalidKeyState { found: 0x09 });
}

#[test]
fn input_event_decode_should_fail_when_trailing_bytes_present() {
    let err = InputEvent::decode(&[0x06, 0x00]).expect_err("trailing byte after sync must fail");
    assert_eq!(err, ProtocolError::TrailingBytes { count: 1 });
}

#[test]
fn message_frame_round_trip_covers_all_variants() {
    let key = [0xAB; PUBLIC_KEY_LEN];
    let messages = vec![
        Message::Hello {
            node_name: "workstation-a".to_owned(),
            public_key: key,
            udp_port: 41234,
        },
        Message::HelloAck {
            node_name: "laptop-b".to_owned(),
            public_key: [0xCD; PUBLIC_KEY_LEN],
            udp_port: 41235,
        },
        Message::SwitchRequest,
        Message::SwitchAck,
        Message::ReleaseControl,
        Message::Heartbeat {
            timestamp_ms: 1_700_000_000,
        },
        Message::HeartbeatAck {
            timestamp_ms: 1_700_000_000,
        },
        Message::Input(InputEvent::Key {
            code: 57,
            state: KeyState::Repeat,
        }),
        Message::ClipboardOffer {
            mime_type: "text/plain;charset=utf-8".to_owned(),
            byte_len: 12,
        },
        Message::ClipboardData {
            mime_type: "text/plain;charset=utf-8".to_owned(),
            data: b"hello world!".to_vec(),
        },
        Message::LayoutSync {
            peer_position: 1,
            sender_role: 1,
        },
        Message::ClipboardChunk {
            transfer_id: 42,
            offset: 64,
            total_len: 128,
            mime_type: "image/png".to_owned(),
            data: vec![0x89, 0x50, 0x4E, 0x47],
        },
        Message::Disconnect {
            reason: "shutting down".to_owned(),
        },
    ];

    for (idx, msg) in messages.into_iter().enumerate() {
        let seq = idx as u64 + 1;
        let frame = msg.encode_frame(seq).expect("frame encoding should succeed");
        let (header, decoded) = Message::decode_frame(&frame).expect("frame decoding should succeed");
        assert_eq!(header.sequence, seq);
        assert_eq!(header.message_type, msg.message_type());
        assert_eq!(decoded, msg);
    }
}

#[test]
fn message_decode_should_fail_when_frame_payload_truncated() {
    let msg = Message::Heartbeat { timestamp_ms: 99 };
    let mut frame = msg.encode_frame(1).expect("frame encoding should succeed");
    frame.pop();

    let err = Message::decode_frame(&frame).expect_err("truncated payload must fail");
    assert_eq!(
        err,
        ProtocolError::UnexpectedEof {
            expected: FRAME_HEADER_LEN + 8,
            actual: FRAME_HEADER_LEN + 7,
        }
    );
}

#[test]
fn message_decode_should_fail_when_string_is_invalid_utf8() {
    let payload = [0x00, 0x02, 0xFF, 0xFE];
    let err = Message::decode_payload(MessageType::Disconnect, &payload)
        .expect_err("invalid UTF-8 reason must fail");
    assert_eq!(err, ProtocolError::InvalidUtf8 { field: "reason" });
}
