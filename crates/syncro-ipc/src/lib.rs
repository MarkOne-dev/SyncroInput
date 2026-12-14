//! Local Unix Domain Socket IPC contract between `syncrod` and unprivileged UI/CLI clients.

use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use syncro_config::AppConfig;
use thiserror::Error;

/// Default filename for the daemon's local Unix Domain Socket.
pub const DEFAULT_SOCKET_NAME: &str = "syncroinput.sock";

/// Errors returned while serializing or deserializing IPC messages.
#[derive(Debug, Error)]
pub enum IpcError {
    /// Failed to encode or decode a JSON-line IPC message.
    #[error("IPC JSON codec error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Requests sent by unprivileged CLI, GUI, or session-agent clients to `syncrod`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    /// Query current daemon status, identity fingerprint, and active role.
    GetStatus,
    /// Fetch the full active configuration document for GUI editing.
    GetConfig,
    /// Validate, persist, and apply an updated configuration document.
    SaveConfig {
        /// Updated configuration payload.
        config: Box<AppConfig>,
    },
    /// List trusted peers recorded in `known_peers`.
    ListPeers,
    /// Query peers currently discovered on the local LAN radar.
    ListNearbyPeers,
    /// Query whether a peer handshake is waiting for SAS confirmation.
    GetPendingPairing,
    /// Approve or reject a pending SAS pairing request.
    RespondPairing {
        /// Node label of the peer awaiting confirmation.
        peer_id: String,
        /// `true` to trust and persist the peer key, `false` to reject.
        accept: bool,
    },
    /// Enable or disable broadcasting this node on the LAN radar.
    SetDiscoverable {
        /// Whether this node announces itself via LAN multicast beacons.
        enabled: bool,
    },
    /// Explicitly trust a peer's public key (SSH-style TOFU approval).
    TrustPeer {
        /// Node label identifying the peer.
        peer_id: String,
        /// Lowercase or uppercase hex-encoded 32-byte Ed25519 public key.
        public_key_hex: String,
    },
    /// Remove a peer from the trusted store.
    RemovePeer {
        /// Node label to remove.
        peer_id: String,
    },
    /// Request a control handoff toggle to the connected peer.
    SwitchControl,
    /// Unconditionally release local grab and/or remote virtual keys.
    ReleaseControl,
    /// Request graceful daemon shutdown.
    Shutdown,
}

/// Metadata describing a peer discovered on the local network radar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NearbyPeerInfo {
    /// Human-readable node label broadcast by the peer.
    pub node_name: String,
    /// IP address observed on the LAN beacon.
    pub address: String,
    /// TCP port where the peer listens for handshakes.
    pub tcp_port: u16,
    /// Short SHA-256 fingerprint prefix for visual identification.
    pub fingerprint_prefix: String,
}

/// Metadata describing a handshake waiting for user confirmation of a 6-digit SAS code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingPairingInfo {
    /// Node label reported by the connecting peer.
    pub peer_id: String,
    /// Hex-encoded 32-byte Ed25519 public key presented by the peer.
    pub public_key_hex: String,
    /// Symmetric 6-digit Short Authentication String formatted as `"123 456"`.
    pub sas_code: String,
    /// Remote socket address observed during handshake.
    pub address: String,
}

/// Responses sent by `syncrod` back to local IPC clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    /// Current runtime status snapshot.
    Status {
        /// Local node label.
        node_name: String,
        /// Current control state (`idle`, `sending`, or `receiving`).
        state: String,
        /// Currently connected peer name, if any.
        connected_peer: Option<String>,
        /// Bound TCP control port.
        tcp_port: u16,
        /// Bound UDP motion port.
        udp_port: u16,
        /// SHA-256 hex fingerprint of the local identity key.
        identity_fingerprint: String,
        /// Most recent actionable connection error, if any (cleared on connect).
        #[serde(default)]
        last_error: Option<String>,
    },
    /// Trusted peer entries serialized as `<peer_id> <hex_public_key>`.
    Peers {
        /// Known-peer entry lines.
        entries: Vec<String>,
    },
    /// Peers currently visible on the LAN multicast radar.
    NearbyPeers {
        /// Active nearby peers.
        peers: Vec<NearbyPeerInfo>,
        /// Whether this node is currently discoverable on the LAN.
        discoverable: bool,
    },
    /// Pending SAS pairing prompt awaiting user decision, if any.
    PendingPairing {
        /// Active pairing request, or `None` when idle.
        pairing: Option<PendingPairingInfo>,
    },
    /// Full active configuration document returned to GUI clients.
    Config {
        /// Active daemon configuration.
        config: Box<AppConfig>,
    },
    /// Generic success acknowledgement.
    Ok {
        /// Human-readable status message.
        message: String,
    },
    /// Structured error response.
    Error {
        /// Human-readable failure reason.
        message: String,
    },
}

/// Resolves the default distro-agnostic Unix Domain Socket path.
///
/// Uses `$XDG_RUNTIME_DIR/syncroinput.sock` when available, falling back to
/// `/run/syncroinput.sock`.
pub fn default_socket_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(runtime_dir).join(DEFAULT_SOCKET_NAME);
    }
    PathBuf::from("/run").join(DEFAULT_SOCKET_NAME)
}

/// Encodes a serializable IPC message as a newline-terminated JSON string.
pub fn encode_line<T: Serialize>(message: &T) -> Result<String, IpcError> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    Ok(line)
}

/// Decodes a single JSON-line IPC message (leading/trailing whitespace is trimmed).
pub fn decode_line<T: for<'de> Deserialize<'de>>(line: &str) -> Result<T, IpcError> {
    Ok(serde_json::from_str(line.trim())?)
}
