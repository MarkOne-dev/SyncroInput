//! SSH-style identity keys, TOFU trust store, and AEAD session encryption for SyncroInput.

mod cipher;
mod error;
mod identity;
mod trust;

pub use cipher::{AEAD_TAG_LEN, ChannelTag, EphemeralKeypair, SessionCipher};
pub use error::CryptoError;
pub use identity::{IdentityKeypair, KEY_LEN, SIGNATURE_LEN, derive_sas_code, fingerprint_sha256};
pub use trust::{KnownPeers, TrustStatus};
