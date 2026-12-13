//! Hybrid encrypted networking layer (`TCP_NODELAY` + AEAD UDP) with SSH-style TOFU handshake.

mod error;
mod tcp;
mod udp;

pub use error::NetError;
pub use tcp::EncryptedTcpChannel;
pub use udp::{EncryptedUdpChannel, UDP_SEQUENCE_LEN};
