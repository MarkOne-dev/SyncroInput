use std::path::PathBuf;

use gpui_kit::base::{Disableable as _, Selectable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
    switch::Switch,
};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, ElementId, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use syncro_config::{AppConfig, PeerConfig};
use syncro_ipc::{IpcRequest, IpcResponse, default_socket_path};

use crate::ipc_client::{self, DaemonSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NavSection {
    Overview,
    Peers,
    Input,
    Network,
}

impl NavSection {
    const ALL: [Self; 4] = [Self::Overview, Self::Peers, Self::Input, Self::Network];

    const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Peers => "Peers",
            Self::Input => "Input & Shortcuts",
            Self::Network => "Network & Security",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::Overview => "Daemon status, local identity, and quick control actions.",
            Self::Peers => "Configure remote machines and manage SSH-style TOFU trust.",
            Self::Input => "Keyboard shortcuts, switch cooldown, and clipboard sync.",
            Self::Network => "TCP/UDP ports, heartbeat timers, and security policy.",
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Self::Overview => IconName::LayoutDashboard,
            Self::Peers => IconName::User,
            Self::Input => IconName::Settings2,
            Self::Network => IconName::Globe,
        }
    }
}

#[derive(Debug, Clone)]
enum Feedback {
    Info(SharedString),
    Error(SharedString),
}

/// Root view of the SyncroInput GPUI desktop configuration application.
pub struct SyncroApp {
    socket_path: PathBuf,
    section: NavSection,
    daemon_online: bool,
    loading: bool,
    feedback: Option<Feedback>,

    // Live daemon status snapshot.
    status_node_name: String,
    control_state: String,
    connected_peer: Option<String>,
    identity_fingerprint: String,
    config: AppConfig,
    trusted_peers: Vec<String>,

    // Input & Shortcuts fields.
    switch_hotkey_input: Entity<InputState>,
    panic_hotkey_input: Entity<InputState>,
    cooldown_input: Entity<InputState>,
    clipboard_max_bytes_input: Entity<InputState>,
    clipboard_enabled: bool,

    // Network & Security fields.
    node_name_input: Entity<InputState>,
    bind_address_input: Entity<InputState>,
    tcp_port_input: Entity<InputState>,
    udp_port_input: Entity<InputState>,
    heartbeat_interval_input: Entity<InputState>,
    heartbeat_timeout_input: Entity<InputState>,
    trust_on_first_use: bool,

    // Add Peer fields.
    new_peer_name_input: Entity<InputState>,
    new_peer_address_input: Entity<InputState>,
    new_peer_port_input: Entity<InputState>,

    // Trust Peer (TOFU) fields.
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

            switch_hotkey_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Ctrl+Alt+S")
                    .default_value(defaults.input.switch_hotkey.clone())
            }),
            panic_hotkey_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Ctrl+Alt+Shift+Escape")
                    .default_value(defaults.input.panic_hotkey.clone())
            }),
            cooldown_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("250")
                    .default_value(defaults.input.switch_cooldown_ms.to_string())
            }),
            clipboard_max_bytes_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("1048576")
                    .default_value(defaults.clipboard.max_bytes.to_string())
            }),

            node_name_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("workstation")
                    .default_value(defaults.node_name.clone())
            }),
            bind_address_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("0.0.0.0")
                    .default_value(defaults.network.bind_address.clone())
            }),
            tcp_port_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("24800")
                    .default_value(defaults.network.tcp_port.to_string())
            }),
            udp_port_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("24801")
                    .default_value(defaults.network.udp_port.to_string())
            }),
            heartbeat_interval_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("500")
                    .default_value(defaults.network.heartbeat_interval_ms.to_string())
            }),
            heartbeat_timeout_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("2000")
                    .default_value(defaults.network.heartbeat_timeout_ms.to_string())
            }),

            new_peer_name_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("e.g. laptop-b")),
            new_peer_address_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("e.g. 192.168.1.40")),
            new_peer_port_input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("24800")
                    .default_value("24800")
            }),

            trust_peer_id_input: cx
                .new(|cx| InputState::new(window, cx).placeholder("e.g. laptop-b")),
            trust_peer_key_input: cx.new(|cx| {
                InputState::new(window, cx).placeholder("64-character hex Ed25519 public key")
            }),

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

        self.config = snapshot.config.clone();
        self.trusted_peers = snapshot.trusted_peers;
        self.clipboard_enabled = snapshot.config.clipboard.enabled;
        self.trust_on_first_use = snapshot.config.security.trust_on_first_use;

        self.set_input(&self.switch_hotkey_input, &snapshot.config.input.switch_hotkey, window, cx);
        self.set_input(&self.panic_hotkey_input, &snapshot.config.input.panic_hotkey, window, cx);
        self.set_input(
            &self.cooldown_input,
            &snapshot.config.input.switch_cooldown_ms.to_string(),
            window,
            cx,
        );
        self.set_input(
            &self.clipboard_max_bytes_input,
            &snapshot.config.clipboard.max_bytes.to_string(),
            window,
            cx,
        );

        self.set_input(&self.node_name_input, &snapshot.config.node_name, window, cx);
        self.set_input(
            &self.bind_address_input,
            &snapshot.config.network.bind_address,
            window,
            cx,
        );
        self.set_input(
            &self.tcp_port_input,
            &snapshot.config.network.tcp_port.to_string(),
            window,
            cx,
        );
        self.set_input(
            &self.udp_port_input,
            &snapshot.config.network.udp_port.to_string(),
            window,
            cx,
        );
        self.set_input(
            &self.heartbeat_interval_input,
            &snapshot.config.network.heartbeat_interval_ms.to_string(),
            window,
            cx,
        );
        self.set_input(
            &self.heartbeat_timeout_input,
            &snapshot.config.network.heartbeat_timeout_ms.to_string(),
            window,
            cx,
        );
    }

    fn set_input(
        &self,
        input: &Entity<InputState>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = value.to_owned();
        input.update(cx, |state, cx| {
            state.set_value(value, window, cx);
        });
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
                    Ok(_) => {
                        app.refresh(window, cx);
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

    fn collect_config_from_inputs(&self, cx: &Context<Self>) -> Result<AppConfig, String> {
        let mut updated = self.config.clone();
        updated.node_name = self.node_name_input.read(cx).value().trim().to_owned();
        updated.network.bind_address = self.bind_address_input.read(cx).value().trim().to_owned();
        updated.network.tcp_port = self
            .tcp_port_input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| "TCP port must be a number between 1 and 65535.".to_owned())?;
        updated.network.udp_port = self
            .udp_port_input
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| "UDP port must be a number between 1 and 65535.".to_owned())?;
        updated.network.heartbeat_interval_ms = self
            .heartbeat_interval_input
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .map_err(|_| "Heartbeat interval must be a positive integer (ms).".to_owned())?;
        updated.network.heartbeat_timeout_ms = self
            .heartbeat_timeout_input
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .map_err(|_| "Heartbeat timeout must be a positive integer (ms).".to_owned())?;

        updated.input.switch_hotkey = self.switch_hotkey_input.read(cx).value().trim().to_owned();
        updated.input.panic_hotkey = self.panic_hotkey_input.read(cx).value().trim().to_owned();
        updated.input.switch_cooldown_ms = self
            .cooldown_input
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .map_err(|_| "Switch cooldown must be a non-negative integer (ms).".to_owned())?;

        updated.clipboard.enabled = self.clipboard_enabled;
        updated.clipboard.max_bytes = self
            .clipboard_max_bytes_input
            .read(cx)
            .value()
            .trim()
            .parse::<usize>()
            .map_err(|_| "Clipboard max size must be a positive integer (bytes).".to_owned())?;

        updated.security.trust_on_first_use = self.trust_on_first_use;
        updated.validate().map_err(|err| err.to_string())?;
        Ok(updated)
    }

    fn save_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.collect_config_from_inputs(cx) {
            Ok(config) => {
                self.send_action(
                    IpcRequest::SaveConfig {
                        config: Box::new(config),
                    },
                    window,
                    cx,
                );
            }
            Err(message) => {
                self.feedback = Some(Feedback::Error(message.into()));
                cx.notify();
            }
        }
    }

    fn add_peer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_peer_name_input.read(cx).value().trim().to_owned();
        let address = self.new_peer_address_input.read(cx).value().trim().to_owned();
        let tcp_port = match self.new_peer_port_input.read(cx).value().trim().parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                self.feedback = Some(Feedback::Error(
                    "Peer TCP port must be a number between 1 and 65535.".into(),
                ));
                cx.notify();
                return;
            }
        };

        if name.is_empty() || address.is_empty() {
            self.feedback = Some(Feedback::Error(
                "Peer name and IP/hostname are required.".into(),
            ));
            cx.notify();
            return;
        }

        let mut updated = self.config.clone();
        updated.peers.push(PeerConfig {
            name,
            address,
            tcp_port,
        });
        if let Err(err) = updated.validate() {
            self.feedback = Some(Feedback::Error(err.to_string().into()));
            cx.notify();
            return;
        }

        self.set_input(&self.new_peer_name_input, "", window, cx);
        self.set_input(&self.new_peer_address_input, "", window, cx);
        self.send_action(
            IpcRequest::SaveConfig {
                config: Box::new(updated),
            },
            window,
            cx,
        );
    }

    fn remove_configured_peer(&mut self, peer_name: String, window: &mut Window, cx: &mut Context<Self>) {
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

        self.set_input(&self.trust_peer_id_input, "", window, cx);
        self.set_input(&self.trust_peer_key_input, "", window, cx);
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
        self.set_input(&self.switch_hotkey_input, &defaults.input.switch_hotkey, window, cx);
        self.set_input(&self.panic_hotkey_input, &defaults.input.panic_hotkey, window, cx);
        self.set_input(
            &self.cooldown_input,
            &defaults.input.switch_cooldown_ms.to_string(),
            window,
            cx,
        );
        self.set_input(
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

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .w(px(230.0))
            .h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .child(
                div()
                    .px_2()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("SyncroInput"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Software KVM Control"),
                    ),
            )
            .children(NavSection::ALL.into_iter().map(|section| {
                let active = self.section == section;
                Button::new(ElementId::Name(format!("nav-{}", section.label()).into()))
                    .ghost()
                    .selected(active)
                    .w_full()
                    .justify_start()
                    .icon(section.icon())
                    .label(section.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.section = section;
                        cx.notify();
                    }))
            }))
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let status_label = if self.daemon_online {
            format!("Daemon Online · {}", self.control_state)
        } else {
            "Daemon Offline".to_owned()
        };
        let status_color = if self.daemon_online {
            theme.primary
        } else {
            theme.danger
        };

        div()
            .w_full()
            .px_6()
            .py_4()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .text_lg()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child(self.section.label()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(self.section.description()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .px_2p5()
                            .py_1()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(status_color)
                            .child(status_label),
                    )
                    .child(
                        Button::new("header-refresh")
                            .outline()
                            .small()
                            .label("Refresh")
                            .loading(self.loading)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.feedback = None;
                                this.loading = true;
                                this.refresh(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("header-release")
                            .danger()
                            .small()
                            .label("Release Control")
                            .disabled(!self.daemon_online)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.send_action(IpcRequest::ReleaseControl, window, cx);
                            })),
                    ),
            )
    }

    fn render_feedback(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(feedback) = &self.feedback else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let (text, color, icon) = match feedback {
            Feedback::Info(msg) => (msg.clone(), theme.foreground, IconName::Info),
            Feedback::Error(msg) => (msg.clone(), theme.danger, IconName::TriangleAlert),
        };

        div()
            .mx_6()
            .mt_4()
            .px_4()
            .py_2p5()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.muted)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(color)
                    .child(Icon::new(icon).small())
                    .child(text),
            )
            .child(
                Button::new("dismiss-feedback")
                    .ghost()
                    .xsmall()
                    .label("Dismiss")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.feedback = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let peer_text = self
            .connected_peer
            .clone()
            .unwrap_or_else(|| "No active peer connected".to_owned());
        let fingerprint = self.identity_fingerprint.clone();

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .p_5()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Local Node Identity"),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_sm()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child("Node Name"),
                            )
                            .child(
                                div()
                                    .text_color(theme.foreground)
                                    .child(self.status_node_name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child("SHA-256 Fingerprint"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .child(fingerprint.clone()),
                                    )
                                    .child(
                                        Button::new("copy-fingerprint")
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::Copy)
                                            .label("Copy")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    fingerprint.clone(),
                                                ));
                                                this.feedback = Some(Feedback::Info(
                                                    "Fingerprint copied to clipboard.".into(),
                                                ));
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_sm()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child("IPC Socket"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(self.socket_path.display().to_string()),
                            ),
                    ),
            )
            .child(
                div()
                    .p_5()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Session Control"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(peer_text),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("overview-switch")
                                    .primary()
                                    .label("Switch Control")
                                    .disabled(!self.daemon_online)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.send_action(IpcRequest::SwitchControl, window, cx);
                                    })),
                            )
                            .child(
                                Button::new("overview-configure-peers")
                                    .outline()
                                    .label("Manage Peers")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.section = NavSection::Peers;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    fn render_peers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        let configured_rows: Vec<_> = self
            .config
            .peers
            .iter()
            .map(|peer| {
                let remove_name = peer.name.clone();
                div()
                    .id(ElementId::Name(format!("peer-{}", peer.name).into()))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(theme.foreground)
                                    .child(peer.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{}:{}", peer.address, peer.tcp_port)),
                            ),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("remove-peer-{}", peer.name).into()))
                            .danger()
                            .xsmall()
                            .label(format!("Remove \"{}\"", peer.name))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.remove_configured_peer(remove_name.clone(), window, cx);
                            })),
                    )
            })
            .collect();

        let trusted_rows: Vec<_> = self
            .trusted_peers
            .iter()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let peer_id = parts.next()?.to_owned();
                let key_hex = parts.next()?.to_owned();
                Some((peer_id, key_hex))
            })
            .map(|(peer_id, key_hex)| {
                let remove_id = peer_id.clone();
                div()
                    .id(ElementId::Name(format!("trusted-{peer_id}").into()))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(theme.foreground)
                                    .child(peer_id.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(key_hex),
                            ),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("untrust-{peer_id}").into()))
                            .outline()
                            .xsmall()
                            .label("Revoke")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.send_action(
                                    IpcRequest::RemovePeer {
                                        peer_id: remove_id.clone(),
                                    },
                                    window,
                                    cx,
                                );
                            })),
                    )
            })
            .collect();

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .p_5()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Add Remote Peer"),
                    )
                    .child(
                        Form::new()
                            .child(Field::new().label("Peer Name").child(Input::new(&self.new_peer_name_input)))
                            .child(Field::new().label("IP or Hostname").child(Input::new(&self.new_peer_address_input)))
                            .child(Field::new().label("TCP Port").child(Input::new(&self.new_peer_port_input)))
                            .footer(
                                Button::new("add-peer-submit")
                                    .primary()
                                    .icon(IconName::Plus)
                                    .label("Add Peer")
                                    .disabled(!self.daemon_online)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_peer(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .p_5()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Configured Peers"),
                    )
                    .child(if configured_rows.is_empty() {
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("No peers configured yet. Add a peer above to connect.")
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(configured_rows)
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .p_5()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .child("Trusted Peers (SSH-style TOFU)"),
                    )
                    .child(
                        Form::new()
                            .child(Field::new().label("Peer ID").child(Input::new(&self.trust_peer_id_input)))
                            .child(Field::new().label("Public Key (Hex)").child(Input::new(&self.trust_peer_key_input)))
                            .footer(
                                Button::new("trust-peer-submit")
                                    .outline()
                                    .label("Trust Peer")
                                    .disabled(!self.daemon_online)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.trust_peer(window, cx);
                                    })),
                            ),
                    )
                    .child(if trusted_rows.is_empty() {
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("No trusted keys stored yet.")
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(trusted_rows)
                            .into_any_element()
                    }),
            )
    }

    fn render_input_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .p_5()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .child(
                Form::new()
                    .child(
                        Field::new()
                            .label("Switch Hotkey")
                            .child(Input::new(&self.switch_hotkey_input)),
                    )
                    .child(
                        Field::new()
                            .label("Panic Hotkey")
                            .child(Input::new(&self.panic_hotkey_input)),
                    )
                    .child(
                        Field::new()
                            .label("Switch Cooldown (ms)")
                            .child(Input::new(&self.cooldown_input)),
                    )
                    .child(
                        Field::new().label_indent(false).child(
                            Switch::new("clipboard-enabled")
                                .label("Enable shared clipboard")
                                .checked(self.clipboard_enabled)
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.clipboard_enabled = *checked;
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(
                        Field::new()
                            .label("Max Clipboard Size (bytes)")
                            .child(Input::new(&self.clipboard_max_bytes_input)),
                    )
                    .footer(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("save-input-settings")
                                    .primary()
                                    .label("Save Changes")
                                    .disabled(!self.daemon_online)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_config(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("reset-input-defaults")
                                    .outline()
                                    .label("Reset Defaults")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reset_input_defaults(window, cx);
                                    })),
                            ),
                    ),
            )
    }

    fn render_network_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .p_5()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .child(
                Form::new()
                    .child(
                        Field::new()
                            .label("Node Name")
                            .child(Input::new(&self.node_name_input)),
                    )
                    .child(
                        Field::new()
                            .label("Bind Address")
                            .child(Input::new(&self.bind_address_input)),
                    )
                    .child(
                        Field::new()
                            .label("TCP Control Port")
                            .child(Input::new(&self.tcp_port_input)),
                    )
                    .child(
                        Field::new()
                            .label("UDP Motion Port")
                            .child(Input::new(&self.udp_port_input)),
                    )
                    .child(
                        Field::new()
                            .label("Heartbeat Interval (ms)")
                            .child(Input::new(&self.heartbeat_interval_input)),
                    )
                    .child(
                        Field::new()
                            .label("Heartbeat Timeout (ms)")
                            .child(Input::new(&self.heartbeat_timeout_input)),
                    )
                    .child(
                        Field::new().label_indent(false).child(
                            Switch::new("tofu-auto-trust")
                                .label("Trust new peers automatically (TOFU)")
                                .checked(self.trust_on_first_use)
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.trust_on_first_use = *checked;
                                    cx.notify();
                                })),
                        ),
                    )
                    .footer(
                        Button::new("save-network-settings")
                            .primary()
                            .label("Save Changes")
                            .disabled(!self.daemon_online)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_config(window, cx);
                            })),
                    ),
            )
    }
}

impl Render for SyncroApp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = cx.theme().background;
        let fg = cx.theme().foreground;
        let body = match self.section {
            NavSection::Overview => self.render_overview(cx).into_any_element(),
            NavSection::Peers => self.render_peers(cx).into_any_element(),
            NavSection::Input => self.render_input_settings(cx).into_any_element(),
            NavSection::Network => self.render_network_settings(cx).into_any_element(),
        };

        div()
            .flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .child(self.render_header(cx))
                    .child(self.render_feedback(cx))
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
