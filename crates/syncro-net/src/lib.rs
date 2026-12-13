//! Hybrid encrypted networking layer (`TCP_NODELAY` + AEAD UDP) with SSH-style TOFU handshake.

mod error;
mod tcp;

pub use error::NetError;
pub use tcp::EncryptedTcpChannel;
