//! SyncroInput background daemon (`syncrod`).
//!
//! Coordinates configuration, SSH-style identity keys, encrypted hybrid networking
//! (`TCP_NODELAY` + AEAD UDP), and local Unix Domain Socket IPC for CLI/GUI clients.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncro_config::{AppConfig, default_config_dir, default_config_path, load_from_file, save_to_file};
use syncro_core::{ControlState, SessionStateMachine, StateEvent};
use syncro_crypto::{IdentityKeypair, KEY_LEN, KnownPeers};
use syncro_ipc::{IpcRequest, IpcResponse, decode_line, default_socket_path, encode_line};
use syncro_net::accept_handshake;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, UdpSocket, UnixListener, UnixStream};
use tokio::sync::{Mutex, watch};

struct DaemonArgs {
    config_path: PathBuf,
    socket_path: PathBuf,
    print_identity: bool,
    show_help: bool,
}

struct DaemonState {
    config: AppConfig,
    config_path: PathBuf,
    identity: IdentityKeypair,
    known_peers: KnownPeers,
    known_peers_path: PathBuf,
    state_machine: SessionStateMachine,
    connected_peer: Option<String>,
    started_at: Instant,
}

impl DaemonState {
    fn state_label(&self) -> &'static str {
        match self.state_machine.state() {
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
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("syncrod error: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let args = parse_args(std::env::args().skip(1))?;
    if args.show_help {
        print_help();
        return Ok(());
    }

    let config = load_or_create_config(&args.config_path)?;
    let config_dir = args
        .config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_dir);

    let identity_path = config
        .security
        .identity_key_path
        .clone()
        .unwrap_or_else(|| config_dir.join("identity.key"));
    let known_peers_path = config
        .security
        .known_peers_path
        .clone()
        .unwrap_or_else(|| config_dir.join("known_peers"));

    let identity = IdentityKeypair::load_or_generate(&identity_path)
        .map_err(|err| format!("failed to load identity key: {err}"))?;

    if args.print_identity {
        println!("node_name: {}", config.node_name);
        println!("fingerprint: {}", identity.fingerprint());
        println!("identity_path: {}", identity_path.display());
        return Ok(());
    }

    let known_peers = KnownPeers::load_from_file(&known_peers_path)
        .map_err(|err| format!("failed to load known_peers: {err}"))?;

    let tcp_bind = format!("{}:{}", config.network.bind_address, config.network.tcp_port);
    let udp_bind = format!("{}:{}", config.network.bind_address, config.network.udp_port);

    let tcp_listener = TcpListener::bind(&tcp_bind)
        .await
        .map_err(|err| format!("failed to bind TCP listener on {tcp_bind}: {err}"))?;
    let udp_socket = UdpSocket::bind(&udp_bind)
        .await
        .map_err(|err| format!("failed to bind UDP socket on {udp_bind}: {err}"))?;
    let local_udp_port = udp_socket
        .local_addr()
        .map_err(|err| format!("failed to query UDP address: {err}"))?
        .port();

    let ipc_listener = bind_ipc_socket(&args.socket_path)?;
    let state_machine = SessionStateMachine::new(
        Duration::from_millis(config.input.switch_cooldown_ms),
        Duration::from_millis(config.network.heartbeat_timeout_ms),
    );

    println!(
        "syncrod listening (node={}, tcp={}, udp={}, ipc={}, fingerprint={})",
        config.node_name,
        tcp_bind,
        udp_bind,
        args.socket_path.display(),
        identity.fingerprint()
    );

    let state = Arc::new(Mutex::new(DaemonState {
        config,
        config_path: args.config_path.clone(),
        identity,
        known_peers,
        known_peers_path,
        state_machine,
        connected_peer: None,
        started_at: Instant::now(),
    }));

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    loop {
        tokio::select! {
            ctrl_c = tokio::signal::ctrl_c() => {
                if let Err(err) = ctrl_c {
                    eprintln!("failed to listen for Ctrl+C: {err}");
                }
                break;
            }
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            accepted_ipc = ipc_listener.accept() => {
                match accepted_ipc {
                    Ok((stream, _)) => {
                        let shared = Arc::clone(&state);
                        let tx = shutdown_tx.clone();
                        tokio::spawn(async move {
                            if let Err(err) = handle_ipc_client(stream, shared, tx).await {
                                eprintln!("IPC client error: {err}");
                            }
                        });
                    }
                    Err(err) => {
                        eprintln!("IPC accept error: {err}");
                    }
                }
            }
            accepted_tcp = tcp_listener.accept() => {
                match accepted_tcp {
                    Ok((stream, addr)) => {
                        let (node_name, identity, mut known_peers, auto_trust) = {
                            let guard = state.lock().await;
                            (
                                guard.config.node_name.clone(),
                                guard.identity.clone(),
                                guard.known_peers.clone(),
                                guard.config.security.trust_on_first_use,
                            )
                        };
                        match accept_handshake(
                            stream,
                            &node_name,
                            &identity,
                            local_udp_port,
                            &mut known_peers,
                            auto_trust,
                        )
                        .await
                        {
                            Ok(session) => {
                                println!("accepted authenticated peer '{}' from {addr}", session.peer.node_name);
                                let mut guard = state.lock().await;
                                guard.known_peers = known_peers;
                                if let Err(err) = guard.known_peers.save_to_file(&guard.known_peers_path) {
                                    eprintln!("failed to persist known_peers: {err}");
                                }
                                guard.connected_peer = Some(session.peer.node_name.clone());
                            }
                            Err(err) => {
                                eprintln!("rejected peer from {addr}: {err}");
                            }
                        }
                    }
                    Err(err) => {
                        eprintln!("TCP accept error: {err}");
                    }
                }
            }
        }
    }

    let _ = fs::remove_file(&args.socket_path);
    println!("syncrod stopped cleanly");
    Ok(())
}

async fn handle_ipc_client(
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
    let mut guard = state.lock().await;
    match request {
        IpcRequest::GetStatus => guard.status_response(),
        IpcRequest::GetConfig => IpcResponse::Config {
            config: Box::new(guard.config.clone()),
        },
        IpcRequest::SaveConfig { config } => {
            if let Err(err) = config.validate() {
                return IpcResponse::Error {
                    message: err.to_string(),
                };
            }
            if let Err(err) = save_to_file(&guard.config_path, &config) {
                return IpcResponse::Error {
                    message: format!("failed to save config: {err}"),
                };
            }
            guard.state_machine = SessionStateMachine::new(
                Duration::from_millis(config.input.switch_cooldown_ms),
                Duration::from_millis(config.network.heartbeat_timeout_ms),
            );
            guard.config = *config;
            IpcResponse::Ok {
                message: "configuration saved".to_owned(),
            }
        }
        IpcRequest::ListPeers => {
            let entries = guard
                .known_peers
                .to_text()
                .lines()
                .map(str::to_owned)
                .collect();
            IpcResponse::Peers { entries }
        }
        IpcRequest::TrustPeer {
            peer_id,
            public_key_hex,
        } => match decode_public_key_hex(&public_key_hex) {
            Ok(key) => {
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
            let now = guard.started_at.elapsed();
            let _actions = guard.state_machine.handle(StateEvent::LocalSwitchHotkey, now);
            guard.status_response()
        }
        IpcRequest::ReleaseControl => {
            let now = guard.started_at.elapsed();
            let _actions = guard.state_machine.handle(StateEvent::PanicHotkey, now);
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

fn load_or_create_config(path: &Path) -> Result<AppConfig, String> {
    if path.exists() {
        load_from_file(path).map_err(|err| format!("failed to load config: {err}"))
    } else {
        let config = AppConfig::default();
        save_to_file(path, &config).map_err(|err| format!("failed to write default config: {err}"))?;
        Ok(config)
    }
}

fn bind_ipc_socket(path: &Path) -> Result<UnixListener, String> {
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

fn decode_public_key_hex(input: &str) -> Result<[u8; KEY_LEN], String> {
    let trimmed = input.trim();
    if trimmed.len() != KEY_LEN * 2 {
        return Err(format!("expected {} hex characters for public key", KEY_LEN * 2));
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

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<DaemonArgs, String> {
    let mut config_path = default_config_path();
    let mut socket_path = default_socket_path();
    let mut print_identity = false;
    let mut show_help = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--config requires a file path".to_owned())?;
                config_path = PathBuf::from(value);
            }
            "--socket" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--socket requires a file path".to_owned())?;
                socket_path = PathBuf::from(value);
            }
            "--print-identity" => print_identity = true,
            "-h" | "--help" => show_help = true,
            other => return Err(format!("unknown argument '{other}' (use --help)")),
        }
    }

    Ok(DaemonArgs {
        config_path,
        socket_path,
        print_identity,
        show_help,
    })
}

fn print_help() {
    println!(
        "syncrod - SyncroInput background daemon\n\
         \n\
         USAGE:\n\
         \tsyncrod [OPTIONS]\n\
         \n\
         OPTIONS:\n\
         \t--config <PATH>    Path to config.toml\n\
         \t--socket <PATH>    Path to local IPC Unix socket\n\
         \t--print-identity   Print node identity fingerprint and exit\n\
         \t-h, --help         Show this help message"
    );
}
