use std::path::PathBuf;
use thiserror::Error;

/// Errors returned by identity, TOFU verification, and session encryption operations.
#[derive(Debug, Error)]
pub enum CryptoError {
    /// Failed to read or write cryptographic state on disk.
    #[error("failed to access crypto file '{path}': {source}")]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying OS I/O error.
        source: std::io::Error,
    },
    /// A key or signature byte slice had an unexpected length or encoding.
    #[error("invalid key material: {0}")]
    InvalidKey(String),
    /// A known-peers entry could not be parsed.
    #[error("invalid known_peers entry on line {line}: {reason}")]
    InvalidKnownPeerEntry {
        /// 1-based line number in the file.
        line: usize,
        /// Human-readable parse failure reason.
        reason: String,
    },
    /// Signature verification failed.
    #[error("signature verification failed")]
    InvalidSignature,
    /// AEAD encryption failed.
    #[error("failed to encrypt payload")]
    EncryptionFailed,
    /// AEAD decryption or authentication tag verification failed.
    #[error("failed to decrypt or authenticate payload")]
    DecryptionFailed,
    /// OS random number generator failed while creating key material.
    #[error("failed to obtain OS entropy: {0}")]
    RandomFailure(String),
}
