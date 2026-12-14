use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
use gpui_kit::{
    ClipboardItem, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use syncro_config::AppConfig;
use syncro_ipc::{IpcRequest, NearbyPeerInfo, PendingPairingInfo, default_socket_path};

use crate::components::{
    HeaderProps, render_feedback_banner, render_header, render_pairing_prompt, render_sidebar,
    render_update_banner,
};
use crate::types::{Feedback, NavSection};
use crate::updater::{UpdateInfo, check_for_update, open_release_url};
use crate::views::{
    InputSettingsState, NetworkSettingsState, OverviewCallbacks, OverviewProps, PeersCallbacks,
    PeersFormState, PeersViewProps, render_input_settings, render_network_settings,
    render_overview, render_peers,
};

/// Root view coordinating `syncrod` session state, section forms, and shell layout.
pub struct SyncroApp {
    pub(crate) socket_path: PathBuf,
    pub(crate) section: NavSection,
    pub(crate) daemon_online: bool,
    pub(crate) loading: bool,
    pub(crate) feedback: Option<Feedback>,

    pub(crate) status_node_name: String,
    pub(crate) control_state: String,
    pub(crate) connected_peer: Option<String>,
    pub(crate) identity_fingerprint: String,
    pub(crate) config: AppConfig,
    pub(crate) trusted_peers: Vec<String>,
    pub(crate) nearby_peers: Vec<NearbyPeerInfo>,
    pub(crate) discoverable: bool,
    pub(crate) pending_pairing: Option<PendingPairingInfo>,
    pub(crate) available_update: Option<UpdateInfo>,
    pub(crate) radar_phase: f32,
    pub(crate) show_radar_when_connected: bool,
    pub(crate) show_manual_peer_setup: bool,

    pub(crate) peers_form: PeersFormState,
    pub(crate) input_form: InputSettingsState,
    pub(crate) network_form: NetworkSettingsState,
}

impl SyncroApp {
    /// Creates the application shell and triggers an initial background refresh from `syncrod`.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let defaults = Self::default_config();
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
            trusted_peers: Vec::new(),
            nearby_peers: Vec::new(),
            discoverable: true,
            pending_pairing: None,
            available_update: None,
            radar_phase: 0.0,
            show_radar_when_connected: false,
            show_manual_peer_setup: false,

            peers_form: PeersFormState::new(window, cx),
            input_form: InputSettingsState::new(&defaults, window, cx),
            network_form: NetworkSettingsState::new(&defaults, window, cx),
            config: defaults,
        };

        app.refresh(window, cx);
        app.start_update_check(window, cx);
        app.start_radar_animation(window, cx);
        app.start_auto_refresh(window, cx);
        app
    }

    fn start_update_check(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                check_for_update()
            })
            .await;
            if let Some(update) = result {
                let _ = this.update_in(cx, |app, _, cx| {
                    app.available_update = Some(update);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn start_auto_refresh(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(3))
                    .await;
                let keep_running = this.update_in(cx, |app, window, cx| {
                    app.refresh_live(window, cx);
                });
                if keep_running.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_radar_animation(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
                let keep_running = this.update_in(cx, |app, _, cx| {
                    let radar_visible =
                        app.connected_peer.is_none() || app.show_radar_when_connected;
                    let control_active = app.control_state != "idle";
                    if app.section == NavSection::Overview
                        && ((radar_visible && app.discoverable) || control_active)
                    {
                        app.radar_phase = (app.radar_phase + 0.008).rem_euclid(1.0);
                        cx.notify();
                    }
                });
                if keep_running.is_err() {
                    break;
                }
            }
        })
        .detach();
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
        let pending_pairing = self.pending_pairing.clone();

        let body = match section {
            NavSection::Overview => {
                let layout_peer = self
                    .connected_peer
                    .as_deref()
                    .and_then(|name| {
                        self.config
                            .peers
                            .iter()
                            .find(|p| p.name == name)
                            .map(|p| (p.name.as_str(), p.position))
                    })
                    .or_else(|| {
                        self.config
                            .peers
                            .first()
                            .map(|p| (p.name.as_str(), p.position))
                    });
                let radar_collapsed =
                    self.connected_peer.is_some() && !self.show_radar_when_connected;
                let props = OverviewProps {
                    node_name: &self.status_node_name,
                    connected_peer: self.connected_peer.as_deref(),
                    layout_peer,
                    local_role: self.config.role,
                    control_state: &control_state,
                    panic_hotkey: &self.config.input.panic_hotkey,
                    daemon_online,
                    discoverable: self.discoverable,
                    radar_collapsed,
                    scan_phase: self.radar_phase,
                    nearby_peers: &self.nearby_peers,
                };
                let callbacks = OverviewCallbacks::<Self> {
                    on_toggle_discoverable: |app, enabled, window, cx| {
                        app.set_discoverable(enabled, window, cx);
                    },
                    on_toggle_radar: |app, cx| {
                        app.show_radar_when_connected = !app.show_radar_when_connected;
                        cx.notify();
                    },
                    on_pair_nearby: |app, peer, window, cx| {
                        app.pair_nearby_peer(peer, window, cx);
                    },
                    on_change_position: |app, peer_name, position, window, cx| {
                        app.set_peer_position(peer_name, position, window, cx);
                    },
                    on_change_role: |app, role, window, cx| {
                        app.set_node_role(role, window, cx);
                    },
                    on_switch_control: |app, window, cx| {
                        app.send_action(IpcRequest::SwitchControl, window, cx);
                    },
                    on_manage_peers: |app, cx| {
                        app.section = NavSection::Peers;
                        cx.notify();
                    },
                };
                render_overview(props, callbacks, cx).into_any_element()
            }
            NavSection::Peers => {
                let props = PeersViewProps {
                    daemon_online,
                    discoverable: self.discoverable,
                    show_manual_setup: self.show_manual_peer_setup,
                    connected_peer: self.connected_peer.as_deref(),
                    nearby_peers: &self.nearby_peers,
                    configured_peers: &self.config.peers,
                    trusted_peers: &self.trusted_peers,
                    form: &self.peers_form,
                };
                let callbacks = PeersCallbacks::<Self> {
                    on_toggle_discoverable: |app, enabled, window, cx| {
                        app.set_discoverable(enabled, window, cx);
                    },
                    on_pair_nearby: |app, peer, window, cx| {
                        app.pair_nearby_peer(peer, window, cx);
                    },
                    on_toggle_manual: |app, cx| {
                        app.show_manual_peer_setup = !app.show_manual_peer_setup;
                        cx.notify();
                    },
                    on_add_peer: |app, window, cx| app.add_peer(window, cx),
                    on_remove_peer: |app, name, window, cx| {
                        app.remove_configured_peer(name, window, cx);
                    },
                    on_trust_peer: |app, window, cx| app.trust_peer(window, cx),
                    on_revoke_peer: |app, peer_id, window, cx| {
                        app.send_action(IpcRequest::RemovePeer { peer_id }, window, cx);
                    },
                };
                render_peers(props, callbacks, cx).into_any_element()
            }
            NavSection::Input => render_input_settings(
                daemon_online,
                &self.input_form,
                cx,
                |app, checked, cx| {
                    app.input_form.edge_switch_enabled = checked;
                    cx.notify();
                },
                |app, checked, cx| {
                    app.input_form.clipboard_enabled = checked;
                    cx.notify();
                },
                |app, window, cx| app.save_config(window, cx),
                |app, window, cx| app.reset_input_defaults(window, cx),
            )
            .into_any_element(),
            NavSection::Network => render_network_settings(
                daemon_online,
                &self.status_node_name,
                &self.identity_fingerprint,
                self.socket_path.display().to_string(),
                &self.network_form,
                cx,
                |app, fingerprint, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(fingerprint));
                    app.feedback =
                        Some(Feedback::Info("Fingerprint copied to clipboard.".into()));
                    cx.notify();
                },
                |app, checked, cx| {
                    app.network_form.trust_on_first_use = checked;
                    cx.notify();
                },
                |app, window, cx| app.save_config(window, cx),
            )
            .into_any_element(),
        };

        div()
            .flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(render_sidebar(
                section,
                cx,
                |app, next, cx| {
                    app.section = next;
                    cx.notify();
                },
                |_, window, cx| {
                    let next_mode = if cx.theme().mode == ThemeMode::Dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    Theme::change(next_mode, Some(window), cx);
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .h_full()
                    .child(render_header(
                        HeaderProps {
                            section,
                            daemon_online,
                            control_state: &control_state,
                            connected_peer: self.connected_peer.as_deref(),
                            loading,
                        },
                        cx,
                        |app, window, cx| {
                            app.feedback = None;
                            app.loading = true;
                            app.refresh(window, cx);
                            cx.notify();
                        },
                        |app, window, cx| app.send_action(IpcRequest::ReleaseControl, window, cx),
                    ))
                    .child(render_pairing_prompt(
                        pending_pairing.as_ref(),
                        cx,
                        |app, peer_id, accept, window, cx| {
                            app.respond_pairing(peer_id, accept, window, cx);
                        },
                    ))
                    .child(render_update_banner(
                        self.available_update.as_ref(),
                        cx,
                        |_, url, _| {
                            open_release_url(&url);
                        },
                        |app, cx| {
                            app.available_update = None;
                            cx.notify();
                        },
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
                            .child(div().w_full().max_w(px(760.0)).mx_auto().child(body)),
                    ),
            )
    }
}
