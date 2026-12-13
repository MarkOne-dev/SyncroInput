use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;

/// IPv4 link-local multicast group used for SyncroInput LAN radar discovery.
pub const DISCOVERY_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 77);

/// UDP port used for SyncroInput LAN radar discovery beacons.
pub const DISCOVERY_PORT: u16 = 24802;

/// Magic header bytes identifying a SyncroInput discovery beacon.
const BEACON_MAGIC: [u8; 2] = *b"SR";

/// Discovery beacon format version.
const BEACON_VERSION: u8 = 1;

/// Maximum age before an unseen nearby peer is pruned from the radar list.
pub const DEFAULT_PEER_TTL: Duration = Duration::from_secs(10);

/// Minimal unprivileged announcement broadcast by discoverable SyncroInput nodes.
///
/// Only contains non-sensitive metadata (`node_name`, `tcp_port`, and a short
/// fingerprint prefix). Never broadcasts private keys or session secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryBeacon {
    /// Human-readable node label.
    pub node_name: String,
    /// TCP port where this node accepts handshakes.
    pub tcp_port: u16,
    /// First 12 characters of the node's SHA-256 identity fingerprint.
    pub fingerprint_prefix: String,
}

impl DiscoveryBeacon {
    /// Encodes this beacon into a compact binary datagram.
    pub fn encode(&self) -> Vec<u8> {
        let name_bytes = self.node_name.as_bytes();
        let fp_bytes = self.fingerprint_prefix.as_bytes();
        let name_len = name_bytes.len().min(u8::MAX as usize) as u8;
        let fp_len = fp_bytes.len().min(u8::MAX as usize) as u8;

        let mut out = Vec::with_capacity(7 + name_len as usize + fp_len as usize);
        out.extend_from_slice(&BEACON_MAGIC);
        out.push(BEACON_VERSION);
        out.extend_from_slice(&self.tcp_port.to_be_bytes());
        out.push(name_len);
        out.extend_from_slice(&name_bytes[..name_len as usize]);
        out.push(fp_len);
        out.extend_from_slice(&fp_bytes[..fp_len as usize]);
        out
    }

    /// Decodes a discovery beacon datagram, returning `None` if malformed or unsupported.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 7 || bytes[0..2] != BEACON_MAGIC || bytes[2] != BEACON_VERSION {
            return None;
        }
        let tcp_port = u16::from_be_bytes([bytes[3], bytes[4]]);
        let name_len = bytes[5] as usize;
        let name_end = 6 + name_len;
        if bytes.len() < name_end + 1 {
            return None;
        }
        let node_name = std::str::from_utf8(&bytes[6..name_end]).ok()?.to_owned();
        let fp_len = bytes[name_end] as usize;
        let fp_start = name_end + 1;
        let fp_end = fp_start + fp_len;
        if bytes.len() < fp_end {
            return None;
        }
        let fingerprint_prefix = std::str::from_utf8(&bytes[fp_start..fp_end]).ok()?.to_owned();
        Some(Self {
            node_name,
            tcp_port,
            fingerprint_prefix,
        })
    }
}

/// Live entry representing a peer currently visible on the LAN radar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearbyPeer {
    /// Human-readable node label.
    pub node_name: String,
    /// Source IP address reported by UDP.
    pub address: IpAddr,
    /// Peer's TCP control port.
    pub tcp_port: u16,
    /// Short SHA-256 fingerprint prefix for visual disambiguation.
    pub fingerprint_prefix: String,
    /// Monotonic timestamp of the most recent beacon received.
    pub last_seen: Instant,
}

/// Tracks active nearby peers discovered on the local network and prunes stale entries.
#[derive(Debug, Default)]
pub struct NearbyPeerRegistry {
    peers: BTreeMap<String, NearbyPeer>,
}

impl NearbyPeerRegistry {
    /// Creates an empty radar registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or refreshes a peer entry keyed by its fingerprint prefix (fallback: node name).
    pub fn upsert(&mut self, beacon: DiscoveryBeacon, address: IpAddr, now: Instant) {
        let key = if beacon.fingerprint_prefix.is_empty() {
            beacon.node_name.clone()
        } else {
            beacon.fingerprint_prefix.clone()
        };
        self.peers.insert(
            key,
            NearbyPeer {
                node_name: beacon.node_name,
                address,
                tcp_port: beacon.tcp_port,
                fingerprint_prefix: beacon.fingerprint_prefix,
                last_seen: now,
            },
        );
    }

    /// Removes entries that have not sent a beacon within `ttl`.
    pub fn prune_expired(&mut self, now: Instant, ttl: Duration) {
        self.peers
            .retain(|_, peer| now.saturating_duration_since(peer.last_seen) <= ttl);
    }

    /// Returns a snapshot of currently visible peers sorted deterministically.
    pub fn snapshot(&self) -> Vec<NearbyPeer> {
        self.peers.values().cloned().collect()
    }
}

/// Opens a UDP socket bound to [`DISCOVERY_PORT`] with both multicast and broadcast enabled.
pub async fn bind_discovery_socket() -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)).await?;
    let _ = socket.set_broadcast(true);
    let _ = socket.join_multicast_v4(DISCOVERY_MULTICAST_ADDR, Ipv4Addr::UNSPECIFIED);
    let _ = socket.set_multicast_loop_v4(true);
    Ok(socket)
}

/// Broadcasts a single [`DiscoveryBeacon`] via both multicast and limited IPv4 broadcast.
///
/// Sending to both destinations keeps radar discovery working even on Wi-Fi routers
/// that filter multicast traffic.
pub async fn send_beacon(socket: &UdpSocket, beacon: &DiscoveryBeacon) -> std::io::Result<()> {
    let bytes = beacon.encode();
    let multicast_target =
        SocketAddr::V4(SocketAddrV4::new(DISCOVERY_MULTICAST_ADDR, DISCOVERY_PORT));
    let broadcast_target = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT));

    let mcast_res = socket.send_to(&bytes, multicast_target).await;
    let bcast_res = socket.send_to(&bytes, broadcast_target).await;
    if mcast_res.is_ok() || bcast_res.is_ok() {
        Ok(())
    } else {
        mcast_res.map(|_| ())
    }
}
