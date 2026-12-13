//! Hybrid encrypted networking layer (`TCP_NODELAY` + AEAD UDP) with SSH-style TOFU handshake.

mod discovery;
mod error;
mod handshake;
mod tcp;
mod udp;

pub use discovery::{
    DEFAULT_PEER_TTL, DISCOVERY_MULTICAST_ADDR, DISCOVERY_PORT, DiscoveryBeacon, NearbyPeer,
    NearbyPeerRegistry, bind_discovery_socket, send_beacon,
};
pub use error::NetError;
pub use handshake::{
    EstablishedSession, PeerIdentity, SessionRole, accept_handshake, initiate_handshake,
};
pub use tcp::EncryptedTcpChannel;
pub use udp::{EncryptedUdpChannel, UDP_SEQUENCE_LEN};
