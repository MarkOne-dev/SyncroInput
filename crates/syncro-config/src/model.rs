use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use crate::error::ConfigError;

/// Default TCP port used for control, handshake, and reliable input events.
pub const DEFAULT_TCP_PORT: u16 = 24800;

/// Default UDP port used for encrypted low-latency pointer motion events.
pub const DEFAULT_UDP_PORT: u16 = 24801;

/// Default heartbeat interval in milliseconds.
pub const DEFAULT_HEARTBEAT_INTERVAL_MS: u64 = 500;

/// Default heartbeat timeout in milliseconds before triggering failsafe release.
pub const DEFAULT_HEARTBEAT_TIMEOUT_MS: u64 = 2000;

/// Default hotkey used to toggle control between local and remote peers.
pub const DEFAULT_SWITCH_HOTKEY: &str = "Ctrl+Alt+S";

/// Default emergency hotkey that unconditionally releases `EVIOCGRAB`.
pub const DEFAULT_PANIC_HOTKEY: &str = "Ctrl+Alt+Shift+Escape";

/// Default maximum clipboard payload size in bytes (16 MiB).
pub const DEFAULT_MAX_CLIPBOARD_BYTES: usize = 16 * 1024 * 1024;

/// Root configuration document for a SyncroInput node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Human-readable label identifying this node to peers.
    pub node_name: String,
    /// Control role for this machine (`auto`, `primary`, or `secondary`).
    #[serde(default)]
    pub role: NodeRole,
    /// Network transport and liveness settings.
    pub network: NetworkConfig,
    /// Input capture and hotkey settings.
    pub input: InputConfig,
    /// Identity key and TOFU trust-store settings.
    pub security: SecurityConfig,
    /// Clipboard synchronization settings.
    pub clipboard: ClipboardConfig,
    /// Statically configured peers.
    #[serde(default)]
    pub peers: Vec<PeerConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            node_name: default_node_name(),
            role: NodeRole::default(),
            network: NetworkConfig::default(),
            input: InputConfig::default(),
            security: SecurityConfig::default(),
            clipboard: ClipboardConfig::default(),
            peers: Vec::new(),
        }
    }
}

impl AppConfig {
    /// Validates semantic constraints across all configuration sections.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.node_name.trim().is_empty() {
            return Err(ConfigError::Validation(
                "node_name must not be empty".to_owned(),
            ));
        }

        if self.network.tcp_port == 0 || self.network.udp_port == 0 {
            return Err(ConfigError::Validation(
                "network ports must be greater than 0".to_owned(),
            ));
        }

        if self.network.tcp_port == self.network.udp_port {
            return Err(ConfigError::Validation(
                "network.tcp_port and network.udp_port must differ".to_owned(),
            ));
        }

        if self.network.heartbeat_interval_ms == 0 {
            return Err(ConfigError::Validation(
                "network.heartbeat_interval_ms must be greater than 0".to_owned(),
            ));
        }

        if self.network.heartbeat_timeout_ms <= self.network.heartbeat_interval_ms {
            return Err(ConfigError::Validation(
                "network.heartbeat_timeout_ms must exceed network.heartbeat_interval_ms".to_owned(),
            ));
        }

        if self.input.switch_hotkey.trim().is_empty() {
            return Err(ConfigError::Validation(
                "input.switch_hotkey must not be empty".to_owned(),
            ));
        }

        if self.input.panic_hotkey.trim().is_empty() {
            return Err(ConfigError::Validation(
                "input.panic_hotkey must not be empty".to_owned(),
            ));
        }

        if self.clipboard.enabled && self.clipboard.max_bytes == 0 {
            return Err(ConfigError::Validation(
                "clipboard.max_bytes must be greater than 0 when clipboard is enabled".to_owned(),
            ));
        }

        for peer in &self.peers {
            if peer.name.trim().is_empty() {
                return Err(ConfigError::Validation(
                    "peer name must not be empty".to_owned(),
                ));
            }
            if peer.address.trim().is_empty() {
                return Err(ConfigError::Validation(format!(
                    "peer '{}' address must not be empty",
                    peer.name
                )));
            }
            if peer.tcp_port == 0 {
                return Err(ConfigError::Validation(format!(
                    "peer '{}' tcp_port must be greater than 0",
                    peer.name
                )));
            }
        }

        Ok(())
    }
}

/// Network binding and liveness settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    /// Local interface address to bind for TCP and UDP listeners.
    pub bind_address: String,
    /// TCP port for handshake, control, and reliable input events.
    pub tcp_port: u16,
    /// UDP port for encrypted low-latency pointer motion events.
    pub udp_port: u16,
    /// Interval between liveness heartbeats in milliseconds.
    pub heartbeat_interval_ms: u64,
    /// Timeout before releasing input control on missing heartbeats.
    pub heartbeat_timeout_ms: u64,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            bind_address: "0.0.0.0".to_owned(),
            tcp_port: DEFAULT_TCP_PORT,
            udp_port: DEFAULT_UDP_PORT,
            heartbeat_interval_ms: DEFAULT_HEARTBEAT_INTERVAL_MS,
            heartbeat_timeout_ms: DEFAULT_HEARTBEAT_TIMEOUT_MS,
        }
    }
}

/// Input switching and failsafe hotkey configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    /// Hotkey combination to switch control between peers.
    pub switch_hotkey: String,
    /// Local emergency hotkey to immediately release `EVIOCGRAB`.
    pub panic_hotkey: String,
    /// Cooldown in milliseconds after switching control to prevent bounce loops.
    pub switch_cooldown_ms: u64,
    /// Enables automatic control handoff when the pointer touches a configured screen edge.
    pub edge_switch_enabled: bool,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            switch_hotkey: DEFAULT_SWITCH_HOTKEY.to_owned(),
            panic_hotkey: DEFAULT_PANIC_HOTKEY.to_owned(),
            switch_cooldown_ms: 80,
            edge_switch_enabled: true,
        }
    }
}

/// Security and SSH-style TOFU persistence configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityConfig {
    /// Optional custom path for the local Ed25519 identity key file.
    pub identity_key_path: Option<PathBuf>,
    /// Optional custom path for the TOFU known-peers file.
    pub known_peers_path: Option<PathBuf>,
    /// Automatically trust previously unseen peers on first connection.
    ///
    /// Defaults to `false` so users explicitly confirm peer fingerprints.
    pub trust_on_first_use: bool,
}

/// Clipboard synchronization settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Enables clipboard synchronization across paired peers.
    pub enabled: bool,
    /// Maximum allowed clipboard payload size in bytes.
    pub max_bytes: usize,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_bytes: DEFAULT_MAX_CLIPBOARD_BYTES,
        }
    }
}

/// Physical placement of a remote peer's screen relative to this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeerPosition {
    /// Remote screen is to the left of this machine.
    Left,
    /// Remote screen is to the right of this machine.
    #[default]
    Right,
    /// Remote screen is above this machine.
    Top,
    /// Remote screen is below this machine.
    Bottom,
}

impl PeerPosition {
    /// All selectable screen placement positions.
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Top, Self::Bottom];

    /// Human-readable label for UI display.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }

    /// Returns the opposite edge (used to return control back to the sender).
    pub const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }

    /// Encodes this position as a compact protocol wire byte.
    pub const fn to_wire_byte(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Top => 2,
            Self::Bottom => 3,
        }
    }

    /// Decodes a position from a protocol wire byte, returning `None` if unknown.
    pub const fn from_wire_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Left),
            1 => Some(Self::Right),
            2 => Some(Self::Top),
            3 => Some(Self::Bottom),
            _ => None,
        }
    }
}

/// Control role of this node in a paired session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeRole {
    /// Either peer may initiate control switching by edge or hotkey.
    #[default]
    Auto,
    /// This machine owns the main keyboard and mouse and drives edge switching.
    Primary,
    /// This machine receives control and will not trigger edge switching on its own.
    Secondary,
}

impl NodeRole {
    /// Human-readable label for UI display.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Primary => "Primary",
            Self::Secondary => "Secondary",
        }
    }

    /// Returns the mirrored role for the connected peer.
    pub const fn opposite(self) -> Self {
        match self {
            Self::Auto => Self::Auto,
            Self::Primary => Self::Secondary,
            Self::Secondary => Self::Primary,
        }
    }

    /// Encodes this role as a compact protocol wire byte.
    pub const fn to_wire_byte(self) -> u8 {
        match self {
            Self::Auto => 0,
            Self::Primary => 1,
            Self::Secondary => 2,
        }
    }

    /// Decodes a role from a protocol wire byte, returning `None` if unknown.
    pub const fn from_wire_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Auto),
            1 => Some(Self::Primary),
            2 => Some(Self::Secondary),
            _ => None,
        }
    }
}

/// Static peer entry configured by the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerConfig {
    /// Friendly name of the remote peer.
    pub name: String,
    /// IP address or hostname of the remote peer.
    pub address: String,
    /// TCP control port of the remote peer.
    #[serde(default = "default_tcp_port")]
    pub tcp_port: u16,
    /// Physical position of this peer's screen relative to the local screen.
    #[serde(default)]
    pub position: PeerPosition,
}

fn default_tcp_port() -> u16 {
    DEFAULT_TCP_PORT
}

fn default_node_name() -> String {
    if let Ok(hostname) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = hostname.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    std::env::var("HOSTNAME")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "syncro-node".to_owned())
}
