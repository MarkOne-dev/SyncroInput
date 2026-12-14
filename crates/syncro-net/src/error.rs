use thiserror::Error;
use syncro_crypto::{CryptoError, KEY_LEN};
use syncro_protocol::ProtocolError;

/// Errors returned by SyncroInput's hybrid TCP/UDP networking layer.
#[derive(Debug, Error)]
pub enum NetError {
    /// Underlying socket or I/O failure.
    #[error("network I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Wire protocol encoding or decoding failure.
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    /// Cryptographic or authentication failure.
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    /// Remote peer is not in the trusted `known_peers` store and auto-trust is disabled.
    #[error("untrusted peer '{peer_id}' (fingerprint: {fingerprint})")]
    UntrustedPeer {
        /// Node label reported by the peer.
        peer_id: String,
        /// Presented raw Ed25519 public key.
        public_key: [u8; KEY_LEN],
        /// Presented SHA-256 hex fingerprint.
        fingerprint: String,
    },
    /// Remote peer's key does not match the previously trusted fingerprint.
    #[error(
        "peer key mismatch for '{peer_id}': expected {expected_fingerprint}, got {presented_fingerprint}"
    )]
    KeyMismatch {
        /// Node label reported by the peer.
        peer_id: String,
        /// Previously trusted fingerprint.
        expected_fingerprint: String,
        /// Presented fingerprint.
        presented_fingerprint: String,
    },
    /// Handshake message arrived out of sequence or carried invalid data.
    #[error("invalid handshake: {0}")]
    InvalidHandshake(String),
    /// Caller attempted to send a discrete event over the unreliable UDP channel.
    #[error("event type is not eligible for the unreliable UDP channel")]
    UnexpectedUdpEvent,
    /// Received UDP datagram was shorter than the minimum required header length.
    #[error("truncated UDP datagram: expected at least {expected} bytes, got {actual}")]
    TruncatedDatagram {
        /// Minimum required bytes.
        expected: usize,
        /// Actual datagram length.
        actual: usize,
    },
    /// Received UDP datagram carried a duplicate or stale sequence number.
    #[error("replayed or stale UDP datagram (sequence {seq})")]
    ReplayDetected {
        /// Rejected sequence number.
        seq: u64,
    },
    /// Remote peer closed the TCP stream cleanly.
    #[error("connection closed by peer")]
    ConnectionClosed,
}
