//! Integration tests for `syncro-ipc` JSON-line request/response serialization.

use syncro_config::AppConfig;
use syncro_ipc::{IpcRequest, IpcResponse, decode_line, encode_line};

#[test]
fn ipc_request_round_trip_preserves_variants() {
    let requests = vec![
        IpcRequest::GetStatus,
        IpcRequest::GetConfig,
        IpcRequest::SaveConfig {
            config: Box::new(AppConfig::default()),
        },
        IpcRequest::ListPeers,
        IpcRequest::TrustPeer {
            peer_id: "laptop-b".to_owned(),
            public_key_hex: "aa".repeat(32),
        },
        IpcRequest::RemovePeer {
            peer_id: "laptop-b".to_owned(),
        },
        IpcRequest::SwitchControl,
        IpcRequest::ReleaseControl,
        IpcRequest::Shutdown,
    ];

    for req in requests {
        let encoded = encode_line(&req).expect("encoding request should succeed");
        assert!(encoded.ends_with('\n'));
        let decoded: IpcRequest = decode_line(&encoded).expect("decoding request should succeed");
        assert_eq!(decoded, req);
    }
}

#[test]
fn ipc_response_round_trip_preserves_status_payload() {
    let resp = IpcResponse::Status {
        node_name: "workstation-a".to_owned(),
        state: "idle".to_owned(),
        connected_peer: Some("laptop-b".to_owned()),
        tcp_port: 24800,
        udp_port: 24801,
        identity_fingerprint: "deadbeef".to_owned(),
        last_error: Some("Key changed for 'laptop-b'".to_owned()),
    };

    let encoded = encode_line(&resp).expect("encoding response should succeed");
    let decoded: IpcResponse = decode_line(&encoded).expect("decoding response should succeed");
    assert_eq!(decoded, resp);
}

#[test]
fn ipc_config_response_round_trip_preserves_document() {
    let resp = IpcResponse::Config {
        config: Box::new(AppConfig::default()),
    };

    let encoded = encode_line(&resp).expect("encoding config response should succeed");
    let decoded: IpcResponse = decode_line(&encoded).expect("decoding config response should succeed");
    assert_eq!(decoded, resp);
}
