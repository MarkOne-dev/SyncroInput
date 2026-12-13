use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme, input::InputState};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use syncro_config::AppConfig;
use syncro_ipc::{IpcRequest, IpcResponse, default_socket_path};

use crate::components::{render_feedback_banner, render_header, render_sidebar};
use crate::config_form::{ConfigFormValues, build_config, build_peer};
use crate::ipc_client::{self, DaemonSnapshot};
use crate::types::{Feedback, NavSection};
use crate::views::{
    InputSettingsProps, NetworkSettingsProps, OverviewProps, PeersViewProps,
    render_input_settings, render_network_settings, render_overview, render_peers,
};

/// Root view coordinating `syncrod` IPC state, navigation, and extracted view modules.
pub struct SyncroApp {
    socket_path: PathBuf,
    section: NavSection,
    daemon_online: bool,
    loading: bool,
    feedback: Option<Feedback>,

    status_node_name: String,
    control_state: String,
    connected_peer: Option<String>,
    identity_fingerprint: String,
    config: AppConfig,
    trusted_peers: Vec<String>,

    switch_hotkey_input: Entity<InputState>,
    panic_hotkey_input: Entity<InputState>,
    cooldown_input: Entity<InputState>,
    clipboard_max_bytes_input: Entity<InputState>,
    clipboard_enabled: bool,

    node_name_input: Entity<InputState>,
    bind_address_input: Entity<InputState>,
    tcp_port_input: Entity<InputState>,
    udp_port_input: Entity<InputState>,
    heartbeat_interval_input: Entity<InputState>,
    heartbeat_timeout_input: Entity<InputState>,
    trust_on_first_use: bool,

    new_peer_name_input: Entity<InputState>,
    new_peer_address_input: Entity<InputState>,
    new_peer_port_input: Entity<InputState>,

    trust_peer_id_input: Entity<InputState>,
    trust_peer_key_input: Entity<InputState>,
}

impl SyncroApp {
    /// Creates the application view and triggers an initial background refresh from `syncrod`.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let defaults = AppConfig::default();
        let app = Self {
            socket_path: default_socket_path(),
            section: NavSection::Overview,
            daemon_online: false,
            loading: false,
            feedback: None,

            status_node_name: defaults.node_name.clone(),
            control_state: "idle".to_owned(),
            connected_peer: None,
            identity_fingerprint: "Unavailable".to_owned(),
            clipboard_enabled: defaults.clipboard.enabled,
            trust_on_first_use: defaults.security.trust_on_first_use,

            switch_hotkey_input: new_input(window, cx, "Ctrl+Alt+S", &defaults.input.switch_hotkey),
            panic_hotkey_input: new_input(
                window,
                cx,
                "Ctrl+Alt+Shift+Escape",
                &defaults.input.panic_hotkey,
            ),
            cooldown_input: new_input(
                window,
                cx,
                "250",
                &defaults.input.switch_cooldown_ms.to_string(),
            ),
            clipboard_max_bytes_input: new_input(
                window,
                cx,
                "1048576",
                &defaults.clipboard.max_bytes.to_string(),
            ),

            node_name_input: new_input(window, cx, "workstation", &defaults.node_name),
            bind_address_input: new_input(window, cx, "0.0.0.0", &defaults.network.bind_address),
            tcp_port_input: new_input(window, cx, "24800", &defaults.network.tcp_port.to_string()),
            udp_port_input: new_input(window, cx, "24801", &defaults.network.udp_port.to_string()),
            heartbeat_interval_input: new_input(
                window,
                cx,
                "500",
                &defaults.network.heartbeat_interval_ms.to_string(),
            ),
            heartbeat_timeout_input: new_input(
                window,
                cx,
                "2000",
                &defaults.network.heartbeat_timeout_ms.to_string(),
            ),

            new_peer_name_input: new_input(window, cx, "e.g. laptop-b", ""),
            new_peer_address_input: new_input(window, cx, "e.g. 192.168.1.40", ""),
            new_peer_port_input: new_input(window, cx, "24800", "24800"),

            trust_peer_id_input: new_input(window, cx, "e.g. laptop-b", ""),
            trust_peer_key_input: new_input(window, cx, "64-character hex Ed25519 public key", ""),

            config: defaults,
            trusted_peers: Vec::new(),
        };

        app.refresh(window, cx);
        app
    }

    fn refresh(&self, window: &mut Window, cx: &mut Context<Self>) {
        let socket = self.socket_path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { ipc_client::fetch_snapshot(&socket) })
                .await;

            let _ = this.update_in(cx, |app, window, cx| {
                app.loading = false;
                match result {
                    Ok(snapshot) => {
                        app.apply_snapshot(snapshot, window, cx);
                        app.daemon_online = true;
                    }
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

    fn apply_snapshot(
        &mut self,
        snapshot: DaemonSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let IpcResponse::Status {
            node_name,
            state,
            connected_peer,
            identity_fingerprint,
            ..
        } = snapshot.status
        {
            self.status_node_name = node_name;
            self.control_state = state;
            self.connected_peer = connected_peer;
            self.identity_fingerprint = identity_fingerprint;
        }

        let cfg = &snapshot.config;
        self.clipboard_enabled = cfg.clipboard.enabled;
        self.trust_on_first_use = cfg.security.trust_on_first_use;
        self.trusted_peers = snapshot.trusted_peers;

        set_input(&self.switch_hotkey_input, &cfg.input.switch_hotkey, window, cx);
        set_input(&self.panic_hotkey_input, &cfg.input.panic_hotkey, window, cx);
        set_input(&self.cooldown_input, &cfg.input.switch_cooldown_ms.to_string(), window, cx);
        set_input(&self.clipboard_max_bytes_input, &cfg.clipboard.max_bytes.to_string(), window, cx);
        set_input(&self.node_name_input, &cfg.node_name, window, cx);
        set_input(&self.bind_address_input, &cfg.network.bind_address, window, cx);
        set_input(&self.tcp_port_input, &cfg.network.tcp_port.to_string(), window, cx);
        set_input(&self.udp_port_input, &cfg.network.udp_port.to_string(), window, cx);
        set_input(
            &self.heartbeat_interval_input,
            &cfg.network.heartbeat_interval_ms.to_string(),
            window,
            cx,
        );
        set_input(
            &self.heartbeat_timeout_input,
            &cfg.network.heartbeat_timeout_ms.to_string(),
            window,
            cx,
        );

        self.config = snapshot.config;
    }

    fn send_action(&mut self, request: IpcRequest, window: &mut Window, cx: &mut Context<Self>) {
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

    fn save_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values = ConfigFormValues {
            node_name: self.node_name_input.read(cx).value().to_string(),
            bind_address: self.bind_address_input.read(cx).value().to_string(),
            tcp_port: self.tcp_port_input.read(cx).value().to_string(),
            udp_port: self.udp_port_input.read(cx).value().to_string(),
            heartbeat_interval_ms: self.heartbeat_interval_input.read(cx).value().to_string(),
            heartbeat_timeout_ms: self.heartbeat_timeout_input.read(cx).value().to_string(),
            switch_hotkey: self.switch_hotkey_input.read(cx).value().to_string(),
            panic_hotkey: self.panic_hotkey_input.read(cx).value().to_string(),
            switch_cooldown_ms: self.cooldown_input.read(cx).value().to_string(),
            clipboard_enabled: self.clipboard_enabled,
            clipboard_max_bytes: self.clipboard_max_bytes_input.read(cx).value().to_string(),
            trust_on_first_use: self.trust_on_first_use,
        };

        match build_config(&self.config, values) {
            Ok(config) => self.send_action(
                IpcRequest::SaveConfig {
                    config: Box::new(config),
                },
                window,
                cx,
            ),
            Err(message) => {
                self.feedback = Some(Feedback::Error(message.into()));
                cx.notify();
            }
        }
    }

    fn add_peer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_peer_name_input.read(cx).value().to_string();
        let address = self.new_peer_address_input.read(cx).value().to_string();
        let port = self.new_peer_port_input.read(cx).value().to_string();

        let peer = match build_peer(&name, &address, &port) {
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

        set_input(&self.new_peer_name_input, "", window, cx);
        set_input(&self.new_peer_address_input, "", window, cx);
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    fn remove_configured_peer(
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

    fn trust_peer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let peer_id = self.trust_peer_id_input.read(cx).value().trim().to_owned();
        let public_key_hex = self.trust_peer_key_input.read(cx).value().trim().to_owned();

        if peer_id.is_empty() || public_key_hex.is_empty() {
            self.feedback = Some(Feedback::Error(
                "Peer ID and 64-character hex public key are required.".into(),
            ));
            cx.notify();
            return;
        }

        set_input(&self.trust_peer_id_input, "", window, cx);
        set_input(&self.trust_peer_key_input, "", window, cx);
        self.send_action(
            IpcRequest::TrustPeer {
                peer_id,
                public_key_hex,
            },
            window,
            cx,
        );
    }

    fn reset_input_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = AppConfig::default();
        self.clipboard_enabled = defaults.clipboard.enabled;
        set_input(&self.switch_hotkey_input, &defaults.input.switch_hotkey, window, cx);
        set_input(&self.panic_hotkey_input, &defaults.input.panic_hotkey, window, cx);
        set_input(&self.cooldown_input, &defaults.input.switch_cooldown_ms.to_string(), window, cx);
        set_input(
            &self.clipboard_max_bytes_input,
            &defaults.clipboard.max_bytes.to_string(),
            window,
            cx,
        );
        self.feedback = Some(Feedback::Info(
            "Input defaults loaded. Click Save Changes to apply.".into(),
        ));
        cx.notify();
    }
}

impl Render for SyncroApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = cx.theme().background;
        let fg = cx.theme().foreground;
        let section = self.section;
        let daemon_online = self.daemon_online;
        let loading = self.loading;
        let control_state = self.control_state.clone();
        let feedback = self.feedback.clone();

        let body = match section {
            NavSection::Overview => {
                let props = OverviewProps {
                    node_name: &self.status_node_name,
                    fingerprint: &self.identity_fingerprint,
                    socket_path: self.socket_path.display().to_string(),
                    connected_peer: self.connected_peer.as_deref(),
                    daemon_online,
                };
                render_overview(
                    props,
                    cx,
                    |app, fingerprint, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(fingerprint));
                        app.feedback = Some(Feedback::Info("Fingerprint copied to clipboard.".into()));
                        cx.notify();
                    },
                    |app, window, cx| app.send_action(IpcRequest::SwitchControl, window, cx),
                    |app, cx| {
                        app.section = NavSection::Peers;
                        cx.notify();
                    },
                )
                .into_any_element()
            }
            NavSection::Peers => {
                let props = PeersViewProps {
                    daemon_online,
                    configured_peers: &self.config.peers,
                    trusted_peers: &self.trusted_peers,
                    new_peer_name: &self.new_peer_name_input,
                    new_peer_address: &self.new_peer_address_input,
                    new_peer_port: &self.new_peer_port_input,
                    trust_peer_id: &self.trust_peer_id_input,
                    trust_peer_key: &self.trust_peer_key_input,
                };
                render_peers(
                    props,
                    cx,
                    |app, window, cx| app.add_peer(window, cx),
                    |app, name, window, cx| app.remove_configured_peer(name, window, cx),
                    |app, window, cx| app.trust_peer(window, cx),
                    |app, peer_id, window, cx| {
                        app.send_action(IpcRequest::RemovePeer { peer_id }, window, cx);
                    },
                )
                .into_any_element()
            }
            NavSection::Input => {
                let props = InputSettingsProps {
                    daemon_online,
                    switch_hotkey: &self.switch_hotkey_input,
                    panic_hotkey: &self.panic_hotkey_input,
                    cooldown_ms: &self.cooldown_input,
                    clipboard_enabled: self.clipboard_enabled,
                    clipboard_max_bytes: &self.clipboard_max_bytes_input,
                };
                render_input_settings(
                    props,
                    cx,
                    |app, checked, cx| {
                        app.clipboard_enabled = checked;
                        cx.notify();
                    },
                    |app, window, cx| app.save_config(window, cx),
                    |app, window, cx| app.reset_input_defaults(window, cx),
                )
                .into_any_element()
            }
            NavSection::Network => {
                let props = NetworkSettingsProps {
                    daemon_online,
                    node_name: &self.node_name_input,
                    bind_address: &self.bind_address_input,
                    tcp_port: &self.tcp_port_input,
                    udp_port: &self.udp_port_input,
                    heartbeat_interval_ms: &self.heartbeat_interval_input,
                    heartbeat_timeout_ms: &self.heartbeat_timeout_input,
                    trust_on_first_use: self.trust_on_first_use,
                };
                render_network_settings(
                    props,
                    cx,
                    |app, checked, cx| {
                        app.trust_on_first_use = checked;
                        cx.notify();
                    },
                    |app, window, cx| app.save_config(window, cx),
                )
                .into_any_element()
            }
        };

        div()
            .flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(render_sidebar(section, cx, |app, next, cx| {
                app.section = next;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .child(render_header(
                        section,
                        daemon_online,
                        &control_state,
                        loading,
                        cx,
                        |app, window, cx| {
                            app.feedback = None;
                            app.loading = true;
                            app.refresh(window, cx);
                            cx.notify();
                        },
                        |app, window, cx| app.send_action(IpcRequest::ReleaseControl, window, cx),
                    ))
                    .child(render_feedback_banner(feedback.as_ref(), cx, |app, cx| {
                        app.feedback = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("content-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .p_6()
                            .child(body),
                    ),
            )
    }
}

fn new_input(
    window: &mut Window,
    cx: &mut Context<SyncroApp>,
    placeholder: &str,
    default_value: &str,
) -> Entity<InputState> {
    let placeholder = placeholder.to_owned();
    let default_value = default_value.to_owned();
    cx.new(|cx| {
        let state = InputState::new(window, cx).placeholder(placeholder);
        if default_value.is_empty() {
            state
        } else {
            state.default_value(default_value)
        }
    })
}

fn set_input(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<SyncroApp>,
) {
    let value = value.to_owned();
    input.update(cx, |state, cx| {
        state.set_value(value, window, cx);
    });
}
