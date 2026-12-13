use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use syncro_config::AppConfig;
use syncro_ipc::{
    IpcRequest, IpcResponse, NearbyPeerInfo, PendingPairingInfo, decode_line, encode_line,
};

const IPC_TIMEOUT: Duration = Duration::from_secs(3);
const DAEMON_START_TIMEOUT: Duration = Duration::from_secs(2);

/// Attempts to start `syncrod` if the IPC socket is not currently accepting connections.
///
/// Tries `systemctl --user start syncroinput.service` first and falls back to spawning
/// `syncrod` detached in the background so systems without systemd also work.
pub fn ensure_daemon_running(socket_path: &Path) {
    if UnixStream::connect(socket_path).is_ok() {
        return;
    }

    let started_via_systemd = Command::new("systemctl")
        .args(["--user", "start", "syncroinput.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !started_via_systemd {
        let _ = Command::new("syncrod")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    let deadline = Instant::now() + DAEMON_START_TIMEOUT;
    while Instant::now() < deadline {
        if UnixStream::connect(socket_path).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Sends a single JSON-line IPC request to `syncrod` and returns the decoded response.
pub fn send_request(socket_path: &Path, request: &IpcRequest) -> Result<IpcResponse, String> {
    let mut stream = UnixStream::connect(socket_path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound
            || err.kind() == std::io::ErrorKind::ConnectionRefused
        {
            "SyncroInput daemon (syncrod) is not running. Click Refresh to try starting it again."
                .to_owned()
        } else {
            format!(
                "Could not connect to syncrod at '{}': {err}",
                socket_path.display()
            )
        }
    })?;
    let _ = stream.set_read_timeout(Some(IPC_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IPC_TIMEOUT));

    let payload = encode_line(request).map_err(|err| err.to_string())?;
    stream
        .write_all(payload.as_bytes())
        .map_err(|err| format!("Failed sending IPC request: {err}"))?;
    stream
        .flush()
        .map_err(|err| format!("Failed flushing IPC request: {err}"))?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let bytes = reader
        .read_line(&mut line)
        .map_err(|err| format!("Failed reading IPC response: {err}"))?;
    if bytes == 0 {
        return Err("Daemon closed IPC connection without responding".to_owned());
    }

    decode_line::<IpcResponse>(&line).map_err(|err| err.to_string())
}

/// Snapshot loaded from `syncrod` in a single refresh cycle.
#[derive(Debug, Clone)]
pub struct DaemonSnapshot {
    /// Current daemon status response.
    pub status: IpcResponse,
    /// Active configuration document.
    pub config: AppConfig,
    /// Trusted peer entries from `known_peers`.
    pub trusted_peers: Vec<String>,
    /// Peers currently visible on the LAN multicast radar.
    pub nearby_peers: Vec<NearbyPeerInfo>,
    /// Whether this node is currently discoverable on the LAN radar.
    pub discoverable: bool,
    /// Pending SAS pairing confirmation awaiting user action, if any.
    pub pending_pairing: Option<PendingPairingInfo>,
}

/// Fetches status, configuration, and trusted peers from `syncrod`.
pub fn fetch_snapshot(socket_path: &Path) -> Result<DaemonSnapshot, String> {
    let status = send_request(socket_path, &IpcRequest::GetStatus)?;
    let config = match send_request(socket_path, &IpcRequest::GetConfig)? {
        IpcResponse::Config { config } => *config,
        IpcResponse::Error { message } => return Err(message),
        other => return Err(format!("Unexpected config response: {other:?}")),
    };
    let trusted_peers = match send_request(socket_path, &IpcRequest::ListPeers)? {
        IpcResponse::Peers { entries } => entries,
        IpcResponse::Error { message } => return Err(message),
        other => return Err(format!("Unexpected peers response: {other:?}")),
    };
    let (nearby_peers, discoverable) = match send_request(socket_path, &IpcRequest::ListNearbyPeers)? {
        IpcResponse::NearbyPeers { peers, discoverable } => (peers, discoverable),
        IpcResponse::Error { message } => return Err(message),
        other => return Err(format!("Unexpected nearby peers response: {other:?}")),
    };
    let pending_pairing = match send_request(socket_path, &IpcRequest::GetPendingPairing)? {
        IpcResponse::PendingPairing { pairing } => pairing,
        IpcResponse::Error { message } => return Err(message),
        other => return Err(format!("Unexpected pairing response: {other:?}")),
    };
    Ok(DaemonSnapshot {
        status,
        config,
        trusted_peers,
        nearby_peers,
        discoverable,
        pending_pairing,
    })
}
