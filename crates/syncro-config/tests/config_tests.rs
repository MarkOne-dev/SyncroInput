//! Integration tests for `syncro-config` validation and TOML persistence.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
use syncro_config::{
    AppConfig, ConfigError, DEFAULT_PANIC_HOTKEY, DEFAULT_SWITCH_HOTKEY, DEFAULT_TCP_PORT,
    DEFAULT_UDP_PORT, PeerConfig, PeerPosition, load_from_file, load_from_str, save_to_file,
};

fn unique_temp_path(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock should be after unix epoch")
        .as_nanos();
    std::env::temp_dir()
        .join(format!("syncroinput-config-test-{label}-{nanos}"))
        .join("config.toml")
}

#[test]
fn default_config_is_valid_and_sets_expected_defaults() {
    let config = AppConfig::default();
    assert!(config.validate().is_ok());
    assert_eq!(config.network.tcp_port, DEFAULT_TCP_PORT);
    assert_eq!(config.network.udp_port, DEFAULT_UDP_PORT);
    assert_eq!(config.input.switch_hotkey, DEFAULT_SWITCH_HOTKEY);
    assert_eq!(config.input.panic_hotkey, DEFAULT_PANIC_HOTKEY);
    assert!(!config.security.trust_on_first_use);
    assert!(config.clipboard.enabled);
}

#[test]
fn load_from_str_should_apply_defaults_for_missing_sections() {
    let raw = r#"
node_name = "arch-workstation"

[[peers]]
name = "fedora-laptop"
address = "192.168.1.50"
"#;

    let config = load_from_str(raw).expect("minimal TOML should parse");
    assert_eq!(config.node_name, "arch-workstation");
    assert_eq!(config.network.tcp_port, DEFAULT_TCP_PORT);
    assert_eq!(config.peers.len(), 1);
    assert_eq!(config.peers[0].tcp_port, DEFAULT_TCP_PORT);
}

#[test]
fn validate_should_reject_identical_tcp_and_udp_ports() {
    let mut config = AppConfig::default();
    config.network.udp_port = config.network.tcp_port;

    let err = config.validate().expect_err("matching ports must fail");
    assert!(matches!(err, ConfigError::Validation(_)));
}

#[test]
fn validate_should_reject_timeout_not_exceeding_interval() {
    let mut config = AppConfig::default();
    config.network.heartbeat_timeout_ms = config.network.heartbeat_interval_ms;

    let err = config.validate().expect_err("invalid timeout must fail");
    assert!(matches!(err, ConfigError::Validation(_)));
}

#[test]
fn validate_should_reject_empty_peer_address() {
    let mut config = AppConfig::default();
    config.peers.push(PeerConfig {
        name: "laptop".to_owned(),
        address: "   ".to_owned(),
        tcp_port: DEFAULT_TCP_PORT,
        position: PeerPosition::Right,
    });

    let err = config.validate().expect_err("empty peer address must fail");
    assert!(matches!(err, ConfigError::Validation(_)));
}

#[test]
fn save_and_load_round_trip_persists_config() {
    let path = unique_temp_path("round-trip");
    let mut config = AppConfig {
        node_name: "desktop-main".to_owned(),
        ..AppConfig::default()
    };
    config.peers.push(PeerConfig {
        name: "laptop-dev".to_owned(),
        address: "192.168.0.22".to_owned(),
        tcp_port: 25000,
        position: PeerPosition::Left,
    });

    save_to_file(&path, &config).expect("saving config should succeed");
    let loaded = load_from_file(&path).expect("loading config should succeed");
    assert_eq!(loaded, config);
    assert_eq!(loaded.peers[0].position, PeerPosition::Left);
    assert_eq!(PeerPosition::Left.opposite(), PeerPosition::Right);

    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir_all(parent);
    }
}
