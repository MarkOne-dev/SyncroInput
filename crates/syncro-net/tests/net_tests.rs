//! Integration tests for `syncro-net` TOFU handshake, encrypted TCP, and AEAD UDP channels.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use syncro_crypto::{IdentityKeypair, KnownPeers};
use syncro_net::{
    DiscoveryBeacon, NearbyPeerRegistry, NetError, accept_handshake, initiate_handshake,
};
use syncro_protocol::{InputEvent, KeyState, Message};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

#[tokio::test]
async fn handshake_and_hybrid_tcp_udp_round_trip() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("TCP listener should bind");
    let tcp_addr = listener.local_addr().expect("listener addr should exist");

    let udp_a = UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("UDP socket A should bind");
    let udp_b = UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("UDP socket B should bind");
    let udp_a_port = udp_a.local_addr().expect("UDP A addr").port();
    let udp_b_port = udp_b.local_addr().expect("UDP B addr").port();

    let id_a = IdentityKeypair::generate().expect("identity A");
    let id_b = IdentityKeypair::generate().expect("identity B");

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept should succeed");
        let mut peers = KnownPeers::new();
        let mut session = accept_handshake(stream, "node-b", &id_b, udp_b_port, &mut peers, true)
            .await
            .expect("responder handshake should succeed");

        let udp = session.attach_udp_socket(udp_b);

        let (_, incoming) = session.tcp.recv().await.expect("TCP recv should succeed");
        assert_eq!(
            incoming,
            Message::Input(InputEvent::Key {
                code: 30,
                state: KeyState::Pressed,
            })
        );

        session
            .tcp
            .send(&Message::SwitchAck)
            .await
            .expect("TCP send should succeed");

        let (seq, motion) = udp.recv_motion().await.expect("UDP recv should succeed");
        assert_eq!(seq, 1);
        assert_eq!(motion, InputEvent::MouseMotion { dx: 14, dy: -6 });
    });

    let stream = TcpStream::connect(tcp_addr)
        .await
        .expect("connect should succeed");
    let mut peers = KnownPeers::new();
    let mut session = initiate_handshake(stream, "node-a", &id_a, udp_a_port, &mut peers, true)
        .await
        .expect("initiator handshake should succeed");

    let mut udp = session.attach_udp_socket(udp_a);

    session
        .tcp
        .send(&Message::Input(InputEvent::Key {
            code: 30,
            state: KeyState::Pressed,
        }))
        .await
        .expect("TCP send should succeed");

    let (_, ack) = session.tcp.recv().await.expect("TCP recv should succeed");
    assert_eq!(ack, Message::SwitchAck);

    let err = udp
        .send_motion(InputEvent::Key {
            code: 30,
            state: KeyState::Pressed,
        })
        .await
        .expect_err("discrete key event must be rejected on UDP");
    assert!(matches!(err, NetError::UnexpectedUdpEvent));

    udp.send_motion(InputEvent::MouseMotion { dx: 14, dy: -6 })
        .await
        .expect("UDP motion send should succeed");

    server_task.await.expect("server task should finish cleanly");
}

#[tokio::test]
async fn handshake_rejects_untrusted_peer_when_auto_trust_disabled() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("TCP listener should bind");
    let tcp_addr = listener.local_addr().expect("listener addr should exist");

    let id_a = IdentityKeypair::generate().expect("identity A");
    let id_b = IdentityKeypair::generate().expect("identity B");

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept should succeed");
        let mut peers = KnownPeers::new();
        accept_handshake(stream, "node-b", &id_b, 40002, &mut peers, false).await
    });

    let stream = TcpStream::connect(tcp_addr)
        .await
        .expect("connect should succeed");
    let mut peers = KnownPeers::new();
    let _ = initiate_handshake(stream, "node-a", &id_a, 40001, &mut peers, false).await;

    let server_res = server_task.await.expect("server task should join");
    assert!(matches!(server_res, Err(NetError::UntrustedPeer { .. })));
}

#[tokio::test]
async fn handshake_rejects_peer_key_mismatch() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("TCP listener should bind");
    let tcp_addr = listener.local_addr().expect("listener addr should exist");

    let expected_id_a = IdentityKeypair::generate().expect("expected identity A");
    let imposter_id_a = IdentityKeypair::generate().expect("imposter identity A");
    let id_b = IdentityKeypair::generate().expect("identity B");

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept should succeed");
        let mut peers = KnownPeers::new();
        peers.trust("node-a", expected_id_a.public_key_bytes());
        accept_handshake(stream, "node-b", &id_b, 40002, &mut peers, true).await
    });

    let stream = TcpStream::connect(tcp_addr)
        .await
        .expect("connect should succeed");
    let mut peers = KnownPeers::new();
    let _ = initiate_handshake(stream, "node-a", &imposter_id_a, 40001, &mut peers, true).await;

    let server_res = server_task.await.expect("server task should join");
    assert!(matches!(server_res, Err(NetError::KeyMismatch { .. })));
}

#[test]
fn discovery_beacon_round_trip_and_registry_expiry() {
    let beacon = DiscoveryBeacon {
        node_name: "fedora-laptop".to_owned(),
        tcp_port: 24800,
        fingerprint_prefix: "a1b2c3d4e5f6".to_owned(),
    };
    let encoded = beacon.encode();
    let decoded = DiscoveryBeacon::decode(&encoded).expect("beacon should decode");
    assert_eq!(decoded, beacon);

    let mut registry = NearbyPeerRegistry::new();
    let t0 = Instant::now();
    registry.upsert(decoded, IpAddr::from([192, 168, 1, 42]), t0);
    assert_eq!(registry.snapshot().len(), 1);

    registry.prune_expired(t0 + Duration::from_secs(5), Duration::from_secs(10));
    assert_eq!(registry.snapshot().len(), 1);

    registry.prune_expired(t0 + Duration::from_secs(15), Duration::from_secs(10));
    assert!(registry.snapshot().is_empty());
}
