use gpui_kit::{Context, Window};
use syncro_config::AppConfig;
use syncro_ipc::{IpcRequest, IpcResponse, NearbyPeerInfo};

use crate::app::SyncroApp;
use crate::ipc_client::{self, DaemonSnapshot};
use crate::types::Feedback;

impl SyncroApp {
    /// Fetches daemon status, active config, and trusted peers off the UI thread.
    pub fn refresh(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_with_mode(true, window, cx);
    }

    /// Refreshes only live status and radar data without overwriting unsaved form edits.
    pub fn refresh_live(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_with_mode(false, window, cx);
    }

    fn refresh_with_mode(&self, sync_forms: bool, window: &mut Window, cx: &mut Context<Self>) {
        let socket = self.socket_path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if sync_forms {
                        ipc_client::ensure_daemon_running(&socket);
                    }
                    ipc_client::fetch_snapshot(&socket)
                })
                .await;

            let _ = this.update_in(cx, |app, window, cx| {
                app.loading = false;
                match result {
                    Ok(snapshot) => {
                        app.apply_snapshot(snapshot, sync_forms, window, cx);
                        app.daemon_online = true;
                    }
                    Err(err) => {
                        app.daemon_online = false;
                        if sync_forms {
                            app.feedback = Some(Feedback::Error(err.into()));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends a single IPC request to `syncrod` and updates UI feedback on completion.
    pub fn send_action(&mut self, request: IpcRequest, window: &mut Window, cx: &mut Context<Self>) {
        let socket = self.socket_path.clone();
        self.loading = true;
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { ipc_client::send_request(&socket, &request) })
                .await;

            let _ = this.update_in(cx, |app, window, cx| {
                app.loading = false;
                match result {
                    Ok(IpcResponse::Ok { message }) => {
                        app.feedback = Some(Feedback::Info(message.into()));
                        app.refresh(window, cx);
                    }
                    Ok(IpcResponse::Error { message }) => {
                        app.feedback = Some(Feedback::Error(message.into()));
                    }
                    Ok(IpcResponse::Status { state, .. }) => {
                        app.control_state = state;
                        app.feedback = Some(Feedback::Info("Control state updated.".into()));
                    }
                    Ok(_) => app.refresh(window, cx),
                    Err(err) => {
                        app.daemon_online = false;
                        app.feedback = Some(Feedback::Error(err.into()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Validates both settings forms and persists the updated configuration via IPC.
    pub fn save_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut updated = self.config.clone();
        if let Err(message) = self.input_form.apply_into(&mut updated, cx) {
            self.feedback = Some(Feedback::Error(message.into()));
            cx.notify();
            return;
        }
        if let Err(message) = self.network_form.apply_into(&mut updated, cx) {
            self.feedback = Some(Feedback::Error(message.into()));
            cx.notify();
            return;
        }
        if let Err(err) = updated.validate() {
            self.feedback = Some(Feedback::Error(err.to_string().into()));
            cx.notify();
            return;
        }
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    /// Validates and appends a new remote peer entry to the daemon configuration.
    pub fn add_peer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let peer = match self.peers_form.read_new_peer(cx) {
            Ok(peer) => peer,
            Err(message) => {
                self.feedback = Some(Feedback::Error(message.into()));
                cx.notify();
                return;
            }
        };

        let mut updated = self.config.clone();
        updated.peers.push(peer);
        if let Err(err) = updated.validate() {
            self.feedback = Some(Feedback::Error(err.to_string().into()));
            cx.notify();
            return;
        }

        self.peers_form.clear_new_peer(window, cx);
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    /// Removes a configured remote peer by name and saves the updated config.
    pub fn remove_configured_peer(
        &mut self,
        peer_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut updated = self.config.clone();
        updated.peers.retain(|peer| peer.name != peer_name);
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    /// Approves and stores a peer's Ed25519 public key in the daemon's TOFU store.
    pub fn trust_peer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (peer_id, public_key_hex) = match self.peers_form.read_trust_peer(cx) {
            Ok(pair) => pair,
            Err(message) => {
                self.feedback = Some(Feedback::Error(message.into()));
                cx.notify();
                return;
            }
        };

        self.peers_form.clear_trust_peer(window, cx);
        self.send_action(
            IpcRequest::TrustPeer {
                peer_id,
                public_key_hex,
            },
            window,
            cx,
        );
    }

    /// Loads default input/clipboard values into the form without saving yet.
    pub fn reset_input_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input_form.reset_defaults(window, cx);
        self.feedback = Some(Feedback::Info(
            "Input defaults loaded. Click Save Changes to apply.".into(),
        ));
        cx.notify();
    }

    fn apply_snapshot(
        &mut self,
        snapshot: DaemonSnapshot,
        sync_forms: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let IpcResponse::Status {
            node_name,
            state,
            connected_peer,
            identity_fingerprint,
            last_error,
            ..
        } = snapshot.status
        {
            let previous_peer = self.connected_peer.clone();
            self.status_node_name = node_name;
            self.control_state = state;
            self.connected_peer = connected_peer.clone();
            self.identity_fingerprint = identity_fingerprint;
            if let Some(peer) = connected_peer {
                if previous_peer.as_deref() != Some(peer.as_str()) {
                    self.feedback = Some(Feedback::Info(
                        format!("Connected to {peer} — encrypted session active.").into(),
                    ));
                }
            } else if let Some(err) = last_error {
                self.feedback = Some(Feedback::Error(err.into()));
            }
        }

        if sync_forms {
            self.input_form.apply_config(&snapshot.config, window, cx);
            self.network_form.apply_config(&snapshot.config, window, cx);
            self.config = snapshot.config;
        }
        self.trusted_peers = snapshot.trusted_peers;
        self.nearby_peers = snapshot.nearby_peers;
        self.discoverable = snapshot.discoverable;
        self.pending_pairing = snapshot.pending_pairing;
    }

    /// Approves or rejects a pending 6-digit SAS pairing request.
    pub fn respond_pairing(
        &mut self,
        peer_id: String,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_pairing = None;
        self.send_action(IpcRequest::RespondPairing { peer_id, accept }, window, cx);
    }

    /// Adds a peer discovered on the LAN radar with a single click and triggers connection.
    pub fn pair_nearby_peer(
        &mut self,
        peer: NearbyPeerInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut updated = self.config.clone();
        if !updated.peers.iter().any(|existing| existing.name == peer.node_name) {
            updated.peers.push(syncro_config::PeerConfig {
                name: peer.node_name.clone(),
                address: peer.address,
                tcp_port: peer.tcp_port,
                position: syncro_config::PeerPosition::Right,
            });
        }
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    /// Toggles whether this node broadcasts itself on the LAN multicast radar.
    pub fn set_discoverable(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.discoverable = enabled;
        self.send_action(IpcRequest::SetDiscoverable { enabled }, window, cx);
    }

    /// Updates a configured peer's physical screen placement and persists it immediately.
    pub fn set_peer_position(
        &mut self,
        peer_name: String,
        position: syncro_config::PeerPosition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut updated = self.config.clone();
        let target_idx = updated
            .peers
            .iter()
            .position(|p| p.name == peer_name)
            .or_else(|| (updated.peers.len() == 1).then_some(0));
        if let Some(idx) = target_idx {
            updated.peers[idx].position = position;
        }
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    /// Updates this machine's Primary/Secondary/Auto role and syncs it to the connected peer.
    pub fn set_node_role(
        &mut self,
        role: syncro_config::NodeRole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut updated = self.config.clone();
        updated.role = role;
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    /// Ensures default config exists cleanly on startup before async fetch completes.
    pub fn default_config() -> AppConfig {
        AppConfig::default()
    }
}
