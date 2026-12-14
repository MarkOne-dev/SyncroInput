use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncro_config::{AppConfig, save_to_file};
use syncro_core::ControlState;
use syncro_crypto::{IdentityKeypair, KEY_LEN, KnownPeers};
use syncro_ipc::{
    IpcRequest, IpcResponse, NearbyPeerInfo, PendingPairingInfo, decode_line, encode_line,
};
use syncro_net::NearbyPeerRegistry;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, mpsc, watch};

/// Commands sent from local IPC clients (`syncro-gui`) into the active session loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    /// Toggle control handoff with the currently connected peer.
    SwitchControl,
    /// Unconditionally release local grab and/or remote virtual keys.
    ReleaseControl,
}

/// Maximum lifetime of an unanswered SAS pairing prompt.
pub const PAIRING_TTL: Duration = Duration::from_secs(30);

/// Shared daemon state visible to both the IPC server and the session runtime.
pub struct DaemonState {
    pub config: AppConfig,
    pub config_path: PathBuf,
    pub identity: IdentityKeypair,
    pub known_peers: KnownPeers,
    pub known_peers_path: PathBuf,
    pub control_state: ControlState,
    pub connected_peer: Option<String>,
    pub last_error: Option<String>,
    pub discoverable: bool,
    pub nearby_peers: NearbyPeerRegistry,
    pub pending_pairing: Option<(PendingPairingInfo, Instant)>,
    pub command_tx: mpsc::Sender<SessionCommand>,
    pub config_changed_tx: watch::Sender<u64>,
}

impl DaemonState {
    fn state_label(&self) -> &'static str {
        match self.control_state {
            ControlState::Idle => "idle",
            ControlState::Sending => "sending",
            ControlState::Receiving => "receiving",
        }
    }

    fn status_response(&self) -> IpcResponse {
        IpcResponse::Status {
            node_name: self.config.node_name.clone(),
            state: self.state_label().to_owned(),
            connected_peer: self.connected_peer.clone(),
            tcp_port: self.config.network.tcp_port,
            udp_port: self.config.network.udp_port,
            identity_fingerprint: self.identity.fingerprint(),
            last_error: self.last_error.clone(),
        }
    }
}

/// Binds the local Unix Domain Socket with owner-only (`0600`) permissions on Unix.
pub fn bind_ipc_socket(path: &Path) -> Result<UnixListener, String> {
    if path.exists() {
        fs::remove_file(path)
            .map_err(|err| format!("failed removing stale socket '{}': {err}", path.display()))?;
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed creating socket dir '{}': {err}", parent.display()))?;
    }
    let listener = UnixListener::bind(path)
        .map_err(|err| format!("failed binding IPC socket '{}': {err}", path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|err| {
            format!("failed setting permissions on '{}': {err}", path.display())
        })?;
    }

    Ok(listener)
}

/// Serves newline-delimited JSON IPC requests for a single connected client.
pub async fn handle_ipc_client(
    stream: UnixStream,
    state: Arc<Mutex<DaemonState>>,
    shutdown_tx: watch::Sender<bool>,
) -> Result<(), String> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|err| format!("failed reading IPC line: {err}"))?
    {
        let response = match decode_line::<IpcRequest>(&line) {
            Ok(req) => process_ipc_request(req, &state, &shutdown_tx).await,
            Err(err) => IpcResponse::Error {
                message: err.to_string(),
            },
        };
        let encoded = encode_line(&response)
            .map_err(|err| format!("failed encoding IPC response: {err}"))?;
        writer
            .write_all(encoded.as_bytes())
            .await
            .map_err(|err| format!("failed writing IPC response: {err}"))?;
        writer
            .flush()
            .await
            .map_err(|err| format!("failed flushing IPC response: {err}"))?;
    }
    Ok(())
}

async fn process_ipc_request(
    request: IpcRequest,
    state: &Arc<Mutex<DaemonState>>,
    shutdown_tx: &watch::Sender<bool>,
) -> IpcResponse {
    match request {
        IpcRequest::GetStatus => state.lock().await.status_response(),
        IpcRequest::GetConfig => {
            let guard = state.lock().await;
            IpcResponse::Config {
                config: Box::new(guard.config.clone()),
            }
        }
        IpcRequest::SaveConfig { config } => {
            if let Err(err) = config.validate() {
                return IpcResponse::Error {
                    message: err.to_string(),
                };
            }
            let mut guard = state.lock().await;
            if let Err(err) = save_to_file(&guard.config_path, &config) {
                return IpcResponse::Error {
                    message: format!("failed to save config: {err}"),
                };
            }
            guard.config = *config;
            let next_rev = guard.config_changed_tx.borrow().wrapping_add(1);
            let _ = guard.config_changed_tx.send(next_rev);
            IpcResponse::Ok {
                message: "configuration saved".to_owned(),
            }
        }
        IpcRequest::ListPeers => {
            let guard = state.lock().await;
            let entries = guard
                .known_peers
                .to_text()
                .lines()
                .map(str::to_owned)
                .collect();
            IpcResponse::Peers { entries }
        }
        IpcRequest::ListNearbyPeers => {
            let guard = state.lock().await;
            let peers = guard
                .nearby_peers
                .snapshot()
                .into_iter()
                .map(|peer| NearbyPeerInfo {
                    node_name: peer.node_name,
                    address: peer.address.to_string(),
                    tcp_port: peer.tcp_port,
                    fingerprint_prefix: peer.fingerprint_prefix,
                })
                .collect();
            IpcResponse::NearbyPeers {
                peers,
                discoverable: guard.discoverable,
            }
        }
        IpcRequest::GetPendingPairing => {
            let mut guard = state.lock().await;
            if let Some((_, created_at)) = &guard.pending_pairing
                && created_at.elapsed() > PAIRING_TTL
            {
                guard.pending_pairing = None;
            }
            let pairing = guard.pending_pairing.as_ref().map(|(info, _)| info.clone());
            IpcResponse::PendingPairing { pairing }
        }
        IpcRequest::RespondPairing { peer_id, accept } => {
            let mut guard = state.lock().await;
            let Some((info, created_at)) = guard.pending_pairing.take() else {
                return IpcResponse::Error {
                    message: "no pending pairing request".to_owned(),
                };
            };
            if info.peer_id != peer_id || created_at.elapsed() > PAIRING_TTL {
                return IpcResponse::Error {
                    message: "pairing request expired or does not match peer".to_owned(),
                };
            }
            if !accept {
                return IpcResponse::Ok {
                    message: format!("rejected pairing with '{peer_id}'"),
                };
            }
            match decode_public_key_hex(&info.public_key_hex) {
                Ok(key) => {
                    guard.known_peers.trust(&peer_id, key);
                    if let Err(err) = guard.known_peers.save_to_file(&guard.known_peers_path) {
                        return IpcResponse::Error {
                            message: format!("failed to persist known_peers: {err}"),
                        };
                    }
                    let next_rev = guard.config_changed_tx.borrow().wrapping_add(1);
                    let _ = guard.config_changed_tx.send(next_rev);
                    IpcResponse::Ok {
                        message: format!("paired with '{peer_id}'"),
                    }
                }
                Err(message) => IpcResponse::Error { message },
            }
        }
        IpcRequest::SetDiscoverable { enabled } => {
            state.lock().await.discoverable = enabled;
            let msg = if enabled {
                "LAN discovery enabled"
            } else {
                "LAN discovery disabled"
            };
            IpcResponse::Ok {
                message: msg.to_owned(),
            }
        }
        IpcRequest::TrustPeer {
            peer_id,
            public_key_hex,
        } => match decode_public_key_hex(&public_key_hex) {
            Ok(key) => {
                let mut guard = state.lock().await;
                guard.known_peers.trust(&peer_id, key);
                if let Err(err) = guard.known_peers.save_to_file(&guard.known_peers_path) {
                    return IpcResponse::Error {
                        message: format!("failed to persist known_peers: {err}"),
                    };
                }
                IpcResponse::Ok {
                    message: format!("trusted peer '{peer_id}'"),
                }
            }
            Err(message) => IpcResponse::Error { message },
        },
        IpcRequest::RemovePeer { peer_id } => {
            let mut guard = state.lock().await;
            if guard.known_peers.remove(&peer_id) {
                if let Err(err) = guard.known_peers.save_to_file(&guard.known_peers_path) {
                    return IpcResponse::Error {
                        message: format!("failed to persist known_peers: {err}"),
                    };
                }
                IpcResponse::Ok {
                    message: format!("removed peer '{peer_id}'"),
                }
            } else {
                IpcResponse::Error {
                    message: format!("peer '{peer_id}' not found"),
                }
            }
        }
        IpcRequest::SwitchControl => {
            let tx = state.lock().await.command_tx.clone();
            if tx
                .send_timeout(SessionCommand::SwitchControl, Duration::from_millis(200))
                .await
                .is_err()
            {
                return IpcResponse::Error {
                    message: "failed to deliver switch command".to_owned(),
                };
            }
            state.lock().await.status_response()
        }
        IpcRequest::ReleaseControl => {
            let tx = state.lock().await.command_tx.clone();
            let _ = tx
                .send_timeout(SessionCommand::ReleaseControl, Duration::from_millis(200))
                .await;
            IpcResponse::Ok {
                message: "control released".to_owned(),
            }
        }
        IpcRequest::Shutdown => {
            let _ = shutdown_tx.send(true);
            IpcResponse::Ok {
                message: "shutting down".to_owned(),
            }
        }
    }
}

fn decode_public_key_hex(input: &str) -> Result<[u8; KEY_LEN], String> {
    let trimmed = input.trim();
    if trimmed.len() != KEY_LEN * 2 {
        return Err(format!(
            "expected {} hex characters for public key",
            KEY_LEN * 2
        ));
    }
    let mut out = [0u8; KEY_LEN];
    for (idx, chunk) in trimmed.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let hi = decode_nibble(chunk[0])?;
        let lo = decode_nibble(chunk[1])?;
        out[idx] = (hi << 4) | lo;
    }
    Ok(out)
}

fn decode_nibble(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(format!("invalid hex character {:?}", byte as char)),
    }
}
