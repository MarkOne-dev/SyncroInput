//! Hybrid encrypted networking layer (`TCP_NODELAY` + AEAD UDP) with SSH-style TOFU handshake.

mod error;
mod handshake;
mod tcp;
mod udp;

pub use error::NetError;
pub use handshake::{
    EstablishedSession, PeerIdentity, SessionRole, accept_handshake, initiate_handshake,
};
pub use tcp::EncryptedTcpChannel;
pub use udp::{EncryptedUdpChannel, UDP_SEQUENCE_LEN};
