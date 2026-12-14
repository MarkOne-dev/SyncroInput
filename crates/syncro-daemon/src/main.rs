//! SyncroInput background daemon (`syncrod`).
//!
//! Coordinates configuration, SSH-style identity keys, `evdev`/`uinput` input
//! capture/injection, encrypted hybrid networking (`TCP_NODELAY` + AEAD UDP),
//! and local Unix Domain Socket IPC for `syncro-gui`.

mod clipboard;
mod edge;
mod input_loop;
mod ipc_server;
mod radar;
mod session;
mod tray;
mod wayland_edge;

use std::collections::HashMap;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use input_loop::{LocalInputEvent, spawn_input_capture};
use ipc_server::{DaemonState, SessionCommand, bind_ipc_socket, handle_ipc_client};
use session::run_session;
use syncro_config::{AppConfig, default_config_dir, default_config_path, load_from_file, save_to_file};
use syncro_core::ControlState;
use syncro_crypto::{IdentityKeypair, KnownPeers, derive_sas_code};
use syncro_ipc::{PendingPairingInfo, default_socket_path};
use syncro_net::{NearbyPeerRegistry, NetError, accept_handshake, initiate_handshake};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::time::sleep;

struct DaemonArgs {
    config_path: PathBuf,
    socket_path: PathBuf,
    print_identity: bool,
    show_help: bool,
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
    let local_udp_port = config.network.udp_port;

    let tcp_listener = TcpListener::bind(&tcp_bind)
        .await
        .map_err(|err| format!("failed to bind TCP listener on {tcp_bind}: {err}"))?;
    let ipc_listener = bind_ipc_socket(&args.socket_path)?;

    println!(
        "syncrod listening (node={}, tcp={}, udp={}, ipc={}, fingerprint={})",
        config.node_name,
        tcp_bind,
        udp_bind,
        args.socket_path.display(),
        identity.fingerprint()
    );

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let (grab_tx, grab_rx) = watch::channel(false);
    let (config_changed_tx, mut config_changed_rx) = watch::channel(0u64);
    let (local_input_tx, mut local_input_rx) = mpsc::channel::<LocalInputEvent>(256);
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<SessionCommand>(32);
    let tray_cmd_tx = cmd_tx.clone();

    spawn_input_capture(
        config.input.switch_hotkey.clone(),
        config.input.panic_hotkey.clone(),
        local_input_tx,
        grab_rx,
        shutdown_rx.clone(),
    );

    let local_fp_prefix: String = identity.fingerprint().chars().take(12).collect();

    let state = Arc::new(Mutex::new(DaemonState {
        config,
        config_path: args.config_path.clone(),
        identity,
        known_peers,
        known_peers_path,
        control_state: ControlState::Idle,
        connected_peer: None,
        last_error: None,
        discoverable: true,
        nearby_peers: NearbyPeerRegistry::new(),
        pending_pairing: None,
        command_tx: cmd_tx,
        config_changed_tx,
    }));

    let radar_state = Arc::clone(&state);
    let radar_shutdown_rx = shutdown_rx.clone();
    let radar_task = tokio::spawn(async move {
        radar::run_radar(radar_state, local_fp_prefix, radar_shutdown_rx).await;
    });

    let tray_state = Arc::clone(&state);
    let tray_shutdown_tx = shutdown_tx.clone();
    let tray_shutdown_rx = shutdown_rx.clone();
    let tray_task = tokio::spawn(async move {
        tray::run_tray(tray_state, tray_cmd_tx, tray_shutdown_tx, tray_shutdown_rx).await;
    });

    // Dedicated IPC acceptor task so the UI remains responsive even during active sessions.
    let ipc_state = Arc::clone(&state);
    let ipc_shutdown_tx = shutdown_tx.clone();
    let mut ipc_shutdown_rx = shutdown_rx.clone();
    let ipc_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = ipc_shutdown_rx.changed() => {
                    if changed.is_err() || *ipc_shutdown_rx.borrow() {
                        break;
                    }
                }
                accepted = ipc_listener.accept() => {
                    match accepted {
                        Ok((stream, _)) => {
                            let shared = Arc::clone(&ipc_state);
                            let tx = ipc_shutdown_tx.clone();
                            tokio::spawn(async move {
                                if let Err(err) = handle_ipc_client(stream, shared, tx).await {
                                    eprintln!("IPC client error: {err}");
                                }
                            });
                        }
                        Err(err) => eprintln!("IPC accept error: {err}"),
                    }
                }
            }
        }
    });

    // Main connection loop: accepts inbound peers or dials configured outbound peers.
    let mut inbound_rate_limiter: HashMap<IpAddr, (u32, Instant)> = HashMap::new();
    let mut reconnect_delay = Duration::from_millis(250);
    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        let established = tokio::select! {
            ctrl_c = tokio::signal::ctrl_c() => {
                if let Err(err) = ctrl_c {
                    eprintln!("failed to listen for Ctrl+C: {err}");
                }
                let _ = shutdown_tx.send(true);
                break;
            }
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
            _ = local_input_rx.recv() => continue,
            Some(cmd) = cmd_rx.recv() => {
                if cmd == SessionCommand::ReleaseControl {
                    let _ = grab_tx.send(false);
                }
                continue;
            }
            accepted = tcp_listener.accept() => {
                match accepted {
                    Ok((stream, addr)) => {
                        if !allow_inbound_attempt(&mut inbound_rate_limiter, addr.ip()) {
                            eprintln!("rate-limited inbound connection from {addr}");
                            None
                        } else {
                        let (node_name, identity, mut known_peers, auto_trust) = snapshot_handshake_params(&state).await;
                        match tokio::time::timeout(
                            Duration::from_secs(3),
                            accept_handshake(stream, &node_name, &identity, local_udp_port, &mut known_peers, auto_trust),
                        )
                        .await
                        {
                            Ok(Ok(session)) => {
                                persist_peers(&state, known_peers).await;
                                state.lock().await.last_error = None;
                                Some(session)
                            }
                            Ok(Err(NetError::UntrustedPeer {
                                peer_id,
                                public_key,
                                ..
                            })) => {
                                record_pending_pairing(&state, peer_id, public_key, addr.to_string()).await;
                                None
                            }
                            Ok(Err(NetError::KeyMismatch { peer_id, .. })) => {
                                let msg = format!(
                                    "Key changed for '{peer_id}' — revoke old key in Peers or click Reset & Re-pair."
                                );
                                eprintln!("rejected peer from {addr}: {msg}");
                                state.lock().await.last_error = Some(msg);
                                None
                            }
                            Ok(Err(err)) => {
                                eprintln!("rejected peer from {addr}: {err}");
                                state.lock().await.last_error = Some(format!("Connection rejected: {err}"));
                                None
                            }
                            Err(_) => {
                                eprintln!("inbound handshake from {addr} timed out");
                                state.lock().await.last_error = Some(format!(
                                    "Handshake from {addr} timed out — check firewall or retry."
                                ));
                                None
                            }
                        }
                        }
                    }
                    Err(err) => {
                        eprintln!("TCP accept error: {err}");
                        None
                    }
                }
            }
            _ = sleep(reconnect_delay) => {
                let connected = try_connect_configured_peer(&state, local_udp_port).await;
                if connected.is_some() {
                    reconnect_delay = Duration::from_millis(250);
                } else {
                    reconnect_delay = (reconnect_delay * 2).min(Duration::from_secs(2));
                }
                connected
            }
            changed = config_changed_rx.changed() => {
                if changed.is_ok() {
                    reconnect_delay = Duration::from_millis(250);
                    try_connect_configured_peer(&state, local_udp_port).await
                } else {
                    None
                }
            }
        };

        if let Some(session) = established {
            match UdpSocket::bind(&udp_bind).await {
                Ok(udp_socket) => {
                    run_session(
                        session,
                        udp_socket,
                        Arc::clone(&state),
                        &mut local_input_rx,
                        &mut cmd_rx,
                        &grab_tx,
                        &mut config_changed_rx,
                        &mut shutdown_rx,
                    )
                    .await;
                }
                Err(err) => {
                    eprintln!("failed to bind UDP socket on {udp_bind}: {err}");
                }
            }
        }
    }

    let _ = grab_tx.send(false);
    let _ = shutdown_tx.send(true);
    let _ = tray_task.await;
    let _ = radar_task.await;
    let _ = ipc_task.await;
    let _ = fs::remove_file(&args.socket_path);
    println!("syncrod stopped cleanly");
    Ok(())
}

async fn snapshot_handshake_params(
    state: &Arc<Mutex<DaemonState>>,
) -> (String, IdentityKeypair, KnownPeers, bool) {
    let guard = state.lock().await;
    (
        guard.config.node_name.clone(),
        guard.identity.clone(),
        guard.known_peers.clone(),
        guard.config.security.trust_on_first_use,
    )
}

fn allow_inbound_attempt(limiter: &mut HashMap<IpAddr, (u32, Instant)>, ip: IpAddr) -> bool {
    const WINDOW: Duration = Duration::from_secs(10);
    const MAX_ATTEMPTS_PER_WINDOW: u32 = 10;

    let now = Instant::now();
    limiter.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);

    let entry = limiter.entry(ip).or_insert((0, now));
    if entry.0 >= MAX_ATTEMPTS_PER_WINDOW {
        return false;
    }
    entry.0 += 1;
    true
}

async fn record_pending_pairing(
    state: &Arc<Mutex<DaemonState>>,
    peer_id: String,
    public_key: [u8; 32],
    address: String,
) {
    let mut guard = state.lock().await;
    if let Some((existing, created_at)) = guard.pending_pairing.as_ref()
        && created_at.elapsed() < ipc_server::PAIRING_TTL
        && existing.peer_id != peer_id
    {
        // Do not let another peer overwrite an active pairing confirmation prompt.
        return;
    }
    let sas_code = derive_sas_code(&guard.identity.public_key_bytes(), &public_key);
    let public_key_hex = public_key
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    println!("pairing confirmation required for '{peer_id}' (SAS: {sas_code})");
    guard.pending_pairing = Some((
        PendingPairingInfo {
            peer_id,
            public_key_hex,
            sas_code,
            address,
        },
        Instant::now(),
    ));
}

async fn persist_peers(state: &Arc<Mutex<DaemonState>>, known_peers: KnownPeers) {
    let mut guard = state.lock().await;
    guard.known_peers = known_peers;
    if let Err(err) = guard.known_peers.save_to_file(&guard.known_peers_path) {
        eprintln!("failed to persist known_peers: {err}");
    }
}

async fn try_connect_configured_peer(
    state: &Arc<Mutex<DaemonState>>,
    local_udp_port: u16,
) -> Option<syncro_net::EstablishedSession> {
    let (peers, node_name, identity, mut known_peers, auto_trust) = {
        let guard = state.lock().await;
        if guard.config.peers.is_empty() {
            return None;
        }
        (
            guard.config.peers.clone(),
            guard.config.node_name.clone(),
            guard.identity.clone(),
            guard.known_peers.clone(),
            guard.config.security.trust_on_first_use,
        )
    };

    for peer in peers {
        let addr = format!("{}:{}", peer.address, peer.tcp_port);
        let Ok(Ok(stream)) =
            tokio::time::timeout(Duration::from_millis(800), TcpStream::connect(&addr)).await
        else {
            continue;
        };
        match tokio::time::timeout(
            Duration::from_secs(3),
            initiate_handshake(stream, &node_name, &identity, local_udp_port, &mut known_peers, auto_trust),
        )
        .await
        {
            Ok(Ok(session)) => {
                persist_peers(state, known_peers).await;
                state.lock().await.last_error = None;
                return Some(session);
            }
            Ok(Err(NetError::UntrustedPeer {
                peer_id,
                public_key,
                ..
            })) => {
                record_pending_pairing(state, peer_id, public_key, addr).await;
            }
            Ok(Err(NetError::KeyMismatch { peer_id, .. })) => {
                let msg = format!(
                    "Key changed for '{peer_id}' — revoke old key in Peers or click Reset & Re-pair."
                );
                eprintln!("handshake with peer '{}' ({addr}) failed: {msg}", peer.name);
                state.lock().await.last_error = Some(msg);
            }
            Ok(Err(err)) => {
                let msg = format!("Could not connect to '{}' ({addr}): {err}", peer.name);
                eprintln!("handshake with peer '{}' ({addr}) failed: {err}", peer.name);
                state.lock().await.last_error = Some(msg);
            }
            Err(_) => {
                let msg = format!(
                    "Connection to '{}' ({addr}) timed out — check firewall (port {}).",
                    peer.name, peer.tcp_port
                );
                eprintln!("handshake with peer '{}' ({addr}) timed out", peer.name);
                state.lock().await.last_error = Some(msg);
            }
        }
    }
    None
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
