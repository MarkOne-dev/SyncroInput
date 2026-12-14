use std::net::SocketAddr;
use std::sync::Arc;
use syncro_crypto::{
    ChannelTag, EphemeralKeypair, IdentityKeypair, KEY_LEN, KnownPeers, SIGNATURE_LEN,
    SessionCipher, TrustStatus,
};
use syncro_protocol::Message;
use tokio::net::{TcpStream, UdpSocket};
use crate::error::NetError;
use crate::tcp::{EncryptedTcpChannel, read_exact, read_raw_frame, write_exact, write_raw_frame};
use crate::udp::EncryptedUdpChannel;

/// Size of the signed ephemeral X25519 key packet: `[ephem_pub: 32][ed25519_sig: 64]`.
const SIGNED_EPHEMERAL_LEN: usize = KEY_LEN + SIGNATURE_LEN;

/// Direction role assigned during connection establishment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionRole {
    /// Peer that initiated the TCP connection.
    Initiator,
    /// Peer that accepted the TCP connection.
    Responder,
}

impl SessionRole {
    /// Returns the pair of `(send_channel, recv_channel)` tags for encrypted TCP traffic.
    pub const fn tcp_channels(self) -> (ChannelTag, ChannelTag) {
        match self {
            Self::Initiator => (
                ChannelTag::TcpInitiatorToResponder,
                ChannelTag::TcpResponderToInitiator,
            ),
            Self::Responder => (
                ChannelTag::TcpResponderToInitiator,
                ChannelTag::TcpInitiatorToResponder,
            ),
        }
    }

    /// Returns the pair of `(send_channel, recv_channel)` tags for encrypted UDP motion traffic.
    pub const fn udp_channels(self) -> (ChannelTag, ChannelTag) {
        match self {
            Self::Initiator => (
                ChannelTag::UdpInitiatorToResponder,
                ChannelTag::UdpResponderToInitiator,
            ),
            Self::Responder => (
                ChannelTag::UdpResponderToInitiator,
                ChannelTag::UdpInitiatorToResponder,
            ),
        }
    }
}

/// Verified identity metadata for a connected remote peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    /// Human-readable node label reported by the peer.
    pub node_name: String,
    /// Verified Ed25519 public key.
    pub public_key: [u8; KEY_LEN],
    /// Remote UDP socket address for encrypted motion packets.
    pub udp_addr: SocketAddr,
}

/// Fully authenticated and encrypted session ready for TCP control and UDP motion traffic.
pub struct EstablishedSession {
    /// Role played by this node during the handshake.
    pub role: SessionRole,
    /// Verified identity of the connected peer.
    pub peer: PeerIdentity,
    /// Reliable encrypted `TCP_NODELAY` channel for discrete input and control messages.
    pub tcp: EncryptedTcpChannel,
    /// Shared forward-secret AEAD session cipher.
    pub cipher: Arc<SessionCipher>,
}

impl EstablishedSession {
    /// Binds an [`EncryptedUdpChannel`] sharing this session's derived AEAD cipher.
    pub fn attach_udp_socket(&self, socket: UdpSocket) -> EncryptedUdpChannel {
        let (send_ch, recv_ch) = self.role.udp_channels();
        EncryptedUdpChannel::new(
            socket,
            self.peer.udp_addr,
            Arc::clone(&self.cipher),
            send_ch,
            recv_ch,
        )
    }
}

/// Performs the initiator side of the authenticated TOFU handshake over `stream`.
pub async fn initiate_handshake(
    mut stream: TcpStream,
    local_node_name: &str,
    local_identity: &IdentityKeypair,
    local_udp_port: u16,
    known_peers: &mut KnownPeers,
    auto_trust: bool,
) -> Result<EstablishedSession, NetError> {
    stream.set_nodelay(true)?;
    let peer_tcp_addr = stream.peer_addr()?;

    let hello = Message::Hello {
        node_name: local_node_name.to_owned(),
        public_key: local_identity.public_key_bytes(),
        udp_port: local_udp_port,
    };
    write_raw_frame(&mut stream, 0, &hello).await?;

    let ephem = EphemeralKeypair::generate()?;
    let signed_ephem = build_signed_ephemeral(
        local_identity,
        SessionRole::Initiator,
        local_node_name,
        local_udp_port,
        &ephem.public_key_bytes(),
    );
    write_exact(&mut stream, &signed_ephem).await?;

    let (_, reply) = read_raw_frame(&mut stream).await?;
    let Message::HelloAck {
        node_name: peer_name,
        public_key: peer_pub,
        udp_port: peer_udp_port,
    } = reply
    else {
        return Err(NetError::InvalidHandshake("expected HelloAck".to_owned()));
    };

    let peer_ephem_pub = read_and_verify_ephemeral(
        &mut stream,
        &peer_pub,
        SessionRole::Responder,
        &peer_name,
        peer_udp_port,
    )
    .await?;
    verify_tofu(&peer_name, &peer_pub, known_peers, auto_trust)?;

    let cipher = Arc::new(ephem.derive_session_cipher(&peer_ephem_pub));
    let (send_ch, recv_ch) = SessionRole::Initiator.tcp_channels();
    let tcp = EncryptedTcpChannel::new(stream, peer_tcp_addr, Arc::clone(&cipher), send_ch, recv_ch)?;

    Ok(EstablishedSession {
        role: SessionRole::Initiator,
        peer: PeerIdentity {
            node_name: peer_name,
            public_key: peer_pub,
            udp_addr: SocketAddr::new(peer_tcp_addr.ip(), peer_udp_port),
        },
        tcp,
        cipher,
    })
}

/// Performs the responder side of the authenticated TOFU handshake over `stream`.
pub async fn accept_handshake(
    mut stream: TcpStream,
    local_node_name: &str,
    local_identity: &IdentityKeypair,
    local_udp_port: u16,
    known_peers: &mut KnownPeers,
    auto_trust: bool,
) -> Result<EstablishedSession, NetError> {
    stream.set_nodelay(true)?;
    let peer_tcp_addr = stream.peer_addr()?;

    let (_, initial) = read_raw_frame(&mut stream).await?;
    let Message::Hello {
        node_name: peer_name,
        public_key: peer_pub,
        udp_port: peer_udp_port,
    } = initial
    else {
        return Err(NetError::InvalidHandshake("expected Hello".to_owned()));
    };

    let peer_ephem_pub = read_and_verify_ephemeral(
        &mut stream,
        &peer_pub,
        SessionRole::Initiator,
        &peer_name,
        peer_udp_port,
    )
    .await?;
    verify_tofu(&peer_name, &peer_pub, known_peers, auto_trust)?;

    let ack = Message::HelloAck {
        node_name: local_node_name.to_owned(),
        public_key: local_identity.public_key_bytes(),
        udp_port: local_udp_port,
    };
    write_raw_frame(&mut stream, 0, &ack).await?;

    let ephem = EphemeralKeypair::generate()?;
    let signed_ephem = build_signed_ephemeral(
        local_identity,
        SessionRole::Responder,
        local_node_name,
        local_udp_port,
        &ephem.public_key_bytes(),
    );
    write_exact(&mut stream, &signed_ephem).await?;

    let cipher = Arc::new(ephem.derive_session_cipher(&peer_ephem_pub));
    let (send_ch, recv_ch) = SessionRole::Responder.tcp_channels();
    let tcp = EncryptedTcpChannel::new(stream, peer_tcp_addr, Arc::clone(&cipher), send_ch, recv_ch)?;

    Ok(EstablishedSession {
        role: SessionRole::Responder,
        peer: PeerIdentity {
            node_name: peer_name,
            public_key: peer_pub,
            udp_addr: SocketAddr::new(peer_tcp_addr.ip(), peer_udp_port),
        },
        tcp,
        cipher,
    })
}

fn build_transcript(
    role: SessionRole,
    node_name: &str,
    udp_port: u16,
    ephem_pub: &[u8; KEY_LEN],
) -> Vec<u8> {
    let role_byte = match role {
        SessionRole::Initiator => 0x01u8,
        SessionRole::Responder => 0x02u8,
    };
    let name_bytes = node_name.as_bytes();
    let name_len = name_bytes.len().min(u16::MAX as usize) as u16;
    let mut transcript = Vec::with_capacity(1 + 2 + name_len as usize + 2 + KEY_LEN);
    transcript.push(role_byte);
    transcript.extend_from_slice(&name_len.to_be_bytes());
    transcript.extend_from_slice(&name_bytes[..name_len as usize]);
    transcript.extend_from_slice(&udp_port.to_be_bytes());
    transcript.extend_from_slice(ephem_pub);
    transcript
}

fn build_signed_ephemeral(
    identity: &IdentityKeypair,
    role: SessionRole,
    node_name: &str,
    udp_port: u16,
    ephem_pub: &[u8; KEY_LEN],
) -> [u8; SIGNED_EPHEMERAL_LEN] {
    let transcript = build_transcript(role, node_name, udp_port, ephem_pub);
    let signature = identity.sign(&transcript);
    let mut packet = [0u8; SIGNED_EPHEMERAL_LEN];
    packet[..KEY_LEN].copy_from_slice(ephem_pub);
    packet[KEY_LEN..].copy_from_slice(&signature);
    packet
}

async fn read_and_verify_ephemeral(
    stream: &mut TcpStream,
    peer_identity_pub: &[u8; KEY_LEN],
    peer_role: SessionRole,
    peer_node_name: &str,
    peer_udp_port: u16,
) -> Result<[u8; KEY_LEN], NetError> {
    let mut packet = [0u8; SIGNED_EPHEMERAL_LEN];
    read_exact(stream, &mut packet).await?;

    let mut ephem_pub = [0u8; KEY_LEN];
    ephem_pub.copy_from_slice(&packet[..KEY_LEN]);
    let mut signature = [0u8; SIGNATURE_LEN];
    signature.copy_from_slice(&packet[KEY_LEN..]);

    let transcript = build_transcript(peer_role, peer_node_name, peer_udp_port, &ephem_pub);
    IdentityKeypair::verify(peer_identity_pub, &transcript, &signature)?;
    Ok(ephem_pub)
}

fn verify_tofu(
    peer_id: &str,
    peer_pub: &[u8; KEY_LEN],
    known_peers: &mut KnownPeers,
    auto_trust: bool,
) -> Result<(), NetError> {
    match known_peers.verify(peer_id, peer_pub) {
        TrustStatus::Trusted => Ok(()),
        TrustStatus::Unknown { fingerprint } => {
            if auto_trust {
                known_peers.trust(peer_id, *peer_pub);
                Ok(())
            } else {
                Err(NetError::UntrustedPeer {
                    peer_id: peer_id.to_owned(),
                    public_key: *peer_pub,
                    fingerprint,
                })
            }
        }
        TrustStatus::Mismatch {
            expected_fingerprint,
            presented_fingerprint,
        } => Err(NetError::KeyMismatch {
            peer_id: peer_id.to_owned(),
            expected_fingerprint,
            presented_fingerprint,
        }),
    }
}
