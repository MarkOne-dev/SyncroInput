use std::fs;
use std::path::Path;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use crate::error::CryptoError;

/// Fixed length of an Ed25519 public or secret seed key in bytes.
pub const KEY_LEN: usize = 32;

/// Fixed length of an Ed25519 signature in bytes.
pub const SIGNATURE_LEN: usize = 64;

/// Persistent Ed25519 identity keypair identifying a SyncroInput node.
#[derive(Debug, Clone)]
pub struct IdentityKeypair {
    signing_key: SigningKey,
}

impl IdentityKeypair {
    /// Generates a new random Ed25519 identity keypair using the OS CSPRNG.
    pub fn generate() -> Result<Self, CryptoError> {
        let mut seed = [0u8; KEY_LEN];
        getrandom::fill(&mut seed).map_err(|err| CryptoError::RandomFailure(err.to_string()))?;
        Ok(Self::from_seed(seed))
    }

    /// Reconstructs an identity keypair from a raw 32-byte secret seed.
    pub fn from_seed(seed: [u8; KEY_LEN]) -> Self {
        Self {
            signing_key: SigningKey::from_bytes(&seed),
        }
    }

    /// Returns the raw 32-byte public key.
    pub fn public_key_bytes(&self) -> [u8; KEY_LEN] {
        self.signing_key.verifying_key().to_bytes()
    }

    /// Returns the colon-free lowercase SHA-256 hex fingerprint of the public key.
    pub fn fingerprint(&self) -> String {
        fingerprint_sha256(&self.public_key_bytes())
    }

    /// Signs `message` using this node's identity key.
    pub fn sign(&self, message: &[u8]) -> [u8; SIGNATURE_LEN] {
        self.signing_key.sign(message).to_bytes()
    }

    /// Verifies a signature produced by `public_key` over `message`.
    pub fn verify(
        public_key: &[u8; KEY_LEN],
        message: &[u8],
        signature: &[u8; SIGNATURE_LEN],
    ) -> Result<(), CryptoError> {
        let verifying_key = VerifyingKey::from_bytes(public_key)
            .map_err(|err| CryptoError::InvalidKey(err.to_string()))?;
        let sig = Signature::from_bytes(signature);
        verifying_key
            .verify(message, &sig)
            .map_err(|_| CryptoError::InvalidSignature)
    }

    /// Saves the private seed as hex to `path` with owner-only permissions on Unix.
    pub fn save_to_file(&self, path: &Path) -> Result<(), CryptoError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|source| CryptoError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let encoded = encode_hex(&self.signing_key.to_bytes());
        fs::write(path, encoded).map_err(|source| CryptoError::Io {
            path: path.to_path_buf(),
            source,
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = fs::Permissions::from_mode(0o600);
            fs::set_permissions(path, perms).map_err(|source| CryptoError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        }

        Ok(())
    }

    /// Loads an identity keypair from a hex-encoded seed file.
    pub fn load_from_file(path: &Path) -> Result<Self, CryptoError> {
        let raw = fs::read_to_string(path).map_err(|source| CryptoError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let bytes = decode_hex(raw.trim())?;
        let seed: [u8; KEY_LEN] = bytes
            .try_into()
            .map_err(|_| CryptoError::InvalidKey(format!("expected {KEY_LEN}-byte seed")))?;
        Ok(Self::from_seed(seed))
    }

    /// Loads an existing identity key from `path`, or generates and persists a new one.
    pub fn load_or_generate(path: &Path) -> Result<Self, CryptoError> {
        if path.exists() {
            Self::load_from_file(path)
        } else {
            let keypair = Self::generate()?;
            keypair.save_to_file(path)?;
            Ok(keypair)
        }
    }
}

/// Computes the lowercase SHA-256 hex fingerprint of a peer's public key.
pub fn fingerprint_sha256(public_key: &[u8; KEY_LEN]) -> String {
    let digest = Sha256::digest(public_key);
    encode_hex(&digest)
}

/// Derives a symmetric 6-digit Short Authentication String (SAS) formatted as `"123 456"`.
///
/// The two public keys are sorted lexicographically before hashing so both peers
/// always display the identical verification code during pairing.
pub fn derive_sas_code(key_a: &[u8; KEY_LEN], key_b: &[u8; KEY_LEN]) -> String {
    let (first, second) = if key_a <= key_b {
        (key_a, key_b)
    } else {
        (key_b, key_a)
    };
    let mut hasher = Sha256::new();
    hasher.update(b"syncroinput-sas-v1");
    hasher.update(first);
    hasher.update(second);
    let digest = hasher.finalize();
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{:03} {:03}", value / 1_000, value % 1_000)
}

/// Encodes raw bytes as lowercase hexadecimal.
pub(crate) fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

/// Decodes a hexadecimal string into raw bytes.
pub(crate) fn decode_hex(input: &str) -> Result<Vec<u8>, CryptoError> {
    if !input.len().is_multiple_of(2) {
        return Err(CryptoError::InvalidKey(
            "hex string length must be even".to_owned(),
        ));
    }

    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let hi = decode_nibble(pair[0])?;
        let lo = decode_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn decode_nibble(byte: u8) -> Result<u8, CryptoError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(CryptoError::InvalidKey(format!(
            "invalid hex character: {:?}",
            byte as char
        ))),
    }
}
