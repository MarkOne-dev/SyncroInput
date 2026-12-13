use std::sync::Arc;
use std::time::{Duration, Instant};

use syncro_net::{
    DEFAULT_PEER_TTL, DiscoveryBeacon, bind_discovery_socket, send_beacon,
};
use tokio::sync::{Mutex, watch};
use tokio::time::interval;

use crate::ipc_server::DaemonState;

/// Runs the LAN multicast discovery radar (announcing when discoverable and listening for peers).
pub async fn run_radar(
    state: Arc<Mutex<DaemonState>>,
    local_fingerprint_prefix: String,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let socket = match bind_discovery_socket().await {
        Ok(sock) => sock,
        Err(err) => {
            eprintln!("LAN radar disabled (could not bind multicast socket): {err}");
            return;
        }
    };

    let mut announce_tick = interval(Duration::from_secs(2));
    let mut recv_buf = [0u8; 512];

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = announce_tick.tick() => {
                let (discoverable, node_name, tcp_port) = {
                    let mut guard = state.lock().await;
                    guard.nearby_peers.prune_expired(Instant::now(), DEFAULT_PEER_TTL);
                    (
                        guard.discoverable,
                        guard.config.node_name.clone(),
                        guard.config.network.tcp_port,
                    )
                };
                if discoverable {
                    let beacon = DiscoveryBeacon {
                        node_name,
                        tcp_port,
                        fingerprint_prefix: local_fingerprint_prefix.clone(),
                    };
                    let _ = send_beacon(&socket, &beacon).await;
                }
            }
            received = socket.recv_from(&mut recv_buf) => {
                if let Ok((len, src)) = received
                    && let Some(beacon) = DiscoveryBeacon::decode(&recv_buf[..len])
                    && beacon.fingerprint_prefix != local_fingerprint_prefix
                {
                    let mut guard = state.lock().await;
                    guard.nearby_peers.upsert(beacon, src.ip(), Instant::now());
                }
            }
        }
    }
}
