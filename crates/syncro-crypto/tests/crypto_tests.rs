//! Integration tests for `syncro-crypto` identity keys, TOFU trust store, and AEAD encryption.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
use syncro_crypto::{
    AEAD_TAG_LEN, ChannelTag, CryptoError, EphemeralKeypair, IdentityKeypair, KnownPeers,
    TrustStatus, derive_sas_code, fingerprint_sha256,
};

fn unique_temp_path(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock should be after unix epoch")
        .as_nanos();
    std::env::temp_dir()
        .join(format!("syncroinput-crypto-test-{label}-{nanos}"))
        .join("state")
}

#[test]
fn identity_sign_and_verify_round_trip() {
    let identity = IdentityKeypair::generate().expect("identity generation should succeed");
    let payload = b"syncroinput handshake challenge";
    let signature = identity.sign(payload);

    assert!(IdentityKeypair::verify(&identity.public_key_bytes(), payload, &signature).is_ok());

    let err = IdentityKeypair::verify(&identity.public_key_bytes(), b"tampered", &signature)
        .expect_err("tampered payload must fail verification");
    assert!(matches!(err, CryptoError::InvalidSignature));
}

#[test]
fn identity_load_or_generate_persists_same_key() {
    let path = unique_temp_path("identity");
    let first = IdentityKeypair::load_or_generate(&path).expect("initial generation should succeed");
    let second = IdentityKeypair::load_or_generate(&path).expect("reloading should succeed");
    assert_eq!(first.public_key_bytes(), second.public_key_bytes());
    assert_eq!(first.fingerprint(), second.fingerprint());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path)
            .expect("metadata should be readable")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir_all(parent);
    }
}

#[test]
fn known_peers_reports_unknown_trusted_and_mismatch() {
    let alice = IdentityKeypair::generate().expect("alice identity generation should succeed");
    let mallory = IdentityKeypair::generate().expect("mallory identity generation should succeed");
    let mut store = KnownPeers::new();

    assert_eq!(
        store.verify("alice", &alice.public_key_bytes()),
        TrustStatus::Unknown {
            fingerprint: alice.fingerprint(),
        }
    );

    store.trust("alice", alice.public_key_bytes());
    assert_eq!(
        store.verify("alice", &alice.public_key_bytes()),
        TrustStatus::Trusted
    );

    assert_eq!(
        store.verify("alice", &mallory.public_key_bytes()),
        TrustStatus::Mismatch {
            expected_fingerprint: fingerprint_sha256(&alice.public_key_bytes()),
            presented_fingerprint: fingerprint_sha256(&mallory.public_key_bytes()),
        }
    );
}

#[test]
fn known_peers_save_and_load_round_trip() {
    let path = unique_temp_path("known-peers");
    let peer_key = IdentityKeypair::generate()
        .expect("peer identity generation should succeed")
        .public_key_bytes();
    let mut store = KnownPeers::new();
    store.trust("workstation-b", peer_key);

    store.save_to_file(&path).expect("saving known_peers should succeed");
    let loaded = KnownPeers::load_from_file(&path).expect("loading known_peers should succeed");
    assert_eq!(loaded, store);

    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir_all(parent);
    }
}

#[test]
fn session_cipher_encrypts_and_authenticates_both_directions() {
    let alice = EphemeralKeypair::generate().expect("alice ephemeral generation should succeed");
    let bob = EphemeralKeypair::generate().expect("bob ephemeral generation should succeed");
    let alice_pub = alice.public_key_bytes();
    let bob_pub = bob.public_key_bytes();

    let alice_cipher = alice.derive_session_cipher(&bob_pub);
    let bob_cipher = bob.derive_session_cipher(&alice_pub);

    let plaintext = b"mouse motion delta";
    let ciphertext = alice_cipher
        .encrypt(ChannelTag::UdpInitiatorToResponder, 42, plaintext)
        .expect("encryption should succeed");
    assert_eq!(ciphertext.len(), plaintext.len() + AEAD_TAG_LEN);

    let decrypted = bob_cipher
        .decrypt(ChannelTag::UdpInitiatorToResponder, 42, &ciphertext)
        .expect("decryption should succeed");
    assert_eq!(decrypted, plaintext);

    let wrong_channel = bob_cipher
        .decrypt(ChannelTag::TcpInitiatorToResponder, 42, &ciphertext)
        .expect_err("wrong channel tag must fail authentication");
    assert!(matches!(wrong_channel, CryptoError::DecryptionFailed));

    let wrong_seq = bob_cipher
        .decrypt(ChannelTag::UdpInitiatorToResponder, 43, &ciphertext)
        .expect_err("wrong sequence must fail authentication");
    assert!(matches!(wrong_seq, CryptoError::DecryptionFailed));
}

#[test]
fn derive_sas_code_is_symmetric_and_six_digits() {
    let alice = IdentityKeypair::generate().expect("alice identity").public_key_bytes();
    let bob = IdentityKeypair::generate().expect("bob identity").public_key_bytes();

    let code_ab = derive_sas_code(&alice, &bob);
    let code_ba = derive_sas_code(&bob, &alice);

    assert_eq!(code_ab, code_ba);
    assert_eq!(code_ab.len(), 7);
    assert_eq!(&code_ab[3..4], " ");
    assert!(code_ab.chars().all(|c| c.is_ascii_digit() || c == ' '));
}
