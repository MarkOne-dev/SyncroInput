use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use crate::error::CryptoError;
use crate::identity::KEY_LEN;

/// Authentication tag overhead added by ChaCha20-Poly1305 in bytes.
pub const AEAD_TAG_LEN: usize = 16;

/// Domain tag distinguishing encrypted channels sharing a session key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ChannelTag {
    /// Reliable TCP control and discrete input channel (initiator -> responder).
    TcpInitiatorToResponder = 0x01,
    /// Reliable TCP control and discrete input channel (responder -> initiator).
    TcpResponderToInitiator = 0x02,
    /// Low-latency UDP motion channel (initiator -> responder).
    UdpInitiatorToResponder = 0x03,
    /// Low-latency UDP motion channel (responder -> initiator).
    UdpResponderToInitiator = 0x04,
}

/// Ephemeral X25519 keypair used during handshake to derive a forward-secret session key.
pub struct EphemeralKeypair {
    secret: StaticSecret,
}

impl EphemeralKeypair {
    /// Generates a new random ephemeral X25519 keypair using the OS CSPRNG.
    pub fn generate() -> Result<Self, CryptoError> {
        let mut secret_bytes = [0u8; KEY_LEN];
        getrandom::fill(&mut secret_bytes)
            .map_err(|err| CryptoError::RandomFailure(err.to_string()))?;
        Ok(Self {
            secret: StaticSecret::from(secret_bytes),
        })
    }

    /// Returns the raw 32-byte ephemeral public key to send in the handshake.
    pub fn public_key_bytes(&self) -> [u8; KEY_LEN] {
        PublicKey::from(&self.secret).to_bytes()
    }

    /// Performs Diffie-Hellman agreement with the peer's public key and derives a [`SessionCipher`].
    pub fn derive_session_cipher(self, peer_public_key: &[u8; KEY_LEN]) -> SessionCipher {
        let peer_pub = PublicKey::from(*peer_public_key);
        let shared = self.secret.diffie_hellman(&peer_pub);
        let mut hasher = Sha256::new();
        hasher.update(b"syncroinput-session-v1");
        hasher.update(shared.as_bytes());
        let derived: [u8; KEY_LEN] = hasher.finalize().into();
        SessionCipher::from_key(derived)
    }
}

/// AEAD cipher encrypting and authenticating frames across TCP and UDP channels.
pub struct SessionCipher {
    cipher: ChaCha20Poly1305,
}

impl SessionCipher {
    /// Constructs a session cipher from a 32-byte symmetric key.
    pub fn from_key(key: [u8; KEY_LEN]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new(&Key::from(key)),
        }
    }

    /// Encrypts `plaintext` with a deterministic nonce derived from `(channel, sequence)`.
    pub fn encrypt(
        &self,
        channel: ChannelTag,
        sequence: u64,
        plaintext: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let nonce = build_nonce(channel, sequence);
        self.cipher
            .encrypt(&Nonce::from(nonce), plaintext)
            .map_err(|_| CryptoError::EncryptionFailed)
    }

    /// Decrypts and authenticates `ciphertext` using `(channel, sequence)`.
    pub fn decrypt(
        &self,
        channel: ChannelTag,
        sequence: u64,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let nonce = build_nonce(channel, sequence);
        self.cipher
            .decrypt(&Nonce::from(nonce), ciphertext)
            .map_err(|_| CryptoError::DecryptionFailed)
    }
}

/// Builds a 96-bit ChaCha20-Poly1305 nonce: `[channel, 0, 0, 0, seq_be (8 bytes)]`.
fn build_nonce(channel: ChannelTag, sequence: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[0] = channel as u8;
    nonce[4..12].copy_from_slice(&sequence.to_be_bytes());
    nonce
}
