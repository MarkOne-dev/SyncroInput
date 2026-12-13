use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use crate::error::CryptoError;
use crate::identity::{KEY_LEN, decode_hex, encode_hex, fingerprint_sha256};

/// Outcome of verifying a peer's public key against the local TOFU store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustStatus {
    /// The peer is already known and its public key matches the stored record.
    Trusted,
    /// The peer has not been seen before and requires trust approval.
    Unknown {
        /// SHA-256 hex fingerprint of the presented public key.
        fingerprint: String,
    },
    /// The peer is known, but its presented key differs from the stored key.
    Mismatch {
        /// Fingerprint stored locally for this peer.
        expected_fingerprint: String,
        /// Fingerprint presented by the connecting peer.
        presented_fingerprint: String,
    },
}

/// SSH-style `known_peers` store mapping peer identifiers to trusted public keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownPeers {
    entries: BTreeMap<String, [u8; KEY_LEN]>,
}

impl KnownPeers {
    /// Creates an empty trust store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks whether `public_key` matches the locally stored key for `peer_id`.
    pub fn verify(&self, peer_id: &str, public_key: &[u8; KEY_LEN]) -> TrustStatus {
        let presented_fingerprint = fingerprint_sha256(public_key);
        match self.entries.get(peer_id) {
            None => TrustStatus::Unknown {
                fingerprint: presented_fingerprint,
            },
            Some(stored) if stored == public_key => TrustStatus::Trusted,
            Some(stored) => TrustStatus::Mismatch {
                expected_fingerprint: fingerprint_sha256(stored),
                presented_fingerprint,
            },
        }
    }

    /// Records or updates `peer_id` as trusted with `public_key`.
    pub fn trust(&mut self, peer_id: &str, public_key: [u8; KEY_LEN]) {
        self.entries.insert(peer_id.to_owned(), public_key);
    }

    /// Removes `peer_id` from the trust store, returning `true` if it existed.
    pub fn remove(&mut self, peer_id: &str) -> bool {
        self.entries.remove(peer_id).is_some()
    }

    /// Returns the number of trusted peers in the store.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no peers are currently trusted.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parses a `known_peers` document (`<peer_id> <hex_public_key>` per line).
    pub fn parse(raw: &str) -> Result<Self, CryptoError> {
        let mut entries = BTreeMap::new();
        for (idx, line) in raw.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            let Some(peer_id) = parts.next() else {
                continue;
            };
            let Some(key_hex) = parts.next() else {
                return Err(CryptoError::InvalidKnownPeerEntry {
                    line: idx + 1,
                    reason: "missing public key column".to_owned(),
                });
            };
            let key_bytes =
                decode_hex(key_hex).map_err(|err| CryptoError::InvalidKnownPeerEntry {
                    line: idx + 1,
                    reason: err.to_string(),
                })?;
            let public_key: [u8; KEY_LEN] =
                key_bytes
                    .try_into()
                    .map_err(|_| CryptoError::InvalidKnownPeerEntry {
                        line: idx + 1,
                        reason: format!("expected {KEY_LEN}-byte public key"),
                    })?;
            entries.insert(peer_id.to_owned(), public_key);
        }
        Ok(Self { entries })
    }

    /// Serializes the trust store into a line-oriented text format.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (peer_id, key) in &self.entries {
            out.push_str(peer_id);
            out.push(' ');
            out.push_str(&encode_hex(key));
            out.push('\n');
        }
        out
    }

    /// Loads the trust store from `path`. Returns an empty store if the file does not exist.
    pub fn load_from_file(path: &Path) -> Result<Self, CryptoError> {
        if !path.exists() {
            return Ok(Self::new());
        }
        let raw = fs::read_to_string(path).map_err(|source| CryptoError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&raw)
    }

    /// Persists the trust store to `path`, creating parent directories if needed.
    pub fn save_to_file(&self, path: &Path) -> Result<(), CryptoError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|source| CryptoError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::write(path, self.to_text()).map_err(|source| CryptoError::Io {
            path: path.to_path_buf(),
            source,
        })
    }
}
