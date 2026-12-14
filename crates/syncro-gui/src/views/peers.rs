use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
    switch::Switch,
};
use gpui_kit::{
    Context, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, div, hsla, px,
};
use syncro_config::PeerConfig;
use syncro_ipc::NearbyPeerInfo;

use crate::components::card_container;
use crate::config_form::{build_peer, new_input, set_input};

/// Form state owned by the Peers section for optional manual setup and TOFU keys.
pub struct PeersFormState {
    pub new_peer_name: Entity<InputState>,
    pub new_peer_address: Entity<InputState>,
    pub new_peer_port: Entity<InputState>,
    pub trust_peer_id: Entity<InputState>,
    pub trust_peer_key: Entity<InputState>,
}

impl PeersFormState {
    /// Initializes empty peer management inputs.
    pub fn new<T: 'static>(window: &mut Window, cx: &mut Context<T>) -> Self {
        Self {
            new_peer_name: new_input(window, cx, "e.g. laptop-b", ""),
            new_peer_address: new_input(window, cx, "e.g. 192.168.1.40", ""),
            new_peer_port: new_input(window, cx, "24800", "24800"),
            trust_peer_id: new_input(window, cx, "e.g. laptop-b", ""),
            trust_peer_key: new_input(window, cx, "64-character hex Ed25519 public key", ""),
        }
    }

    /// Reads and validates a new remote peer entry from the form inputs.
    pub fn read_new_peer<T: 'static>(&self, cx: &Context<T>) -> Result<PeerConfig, String> {
        let name = self.new_peer_name.read(cx).value().to_string();
        let address = self.new_peer_address.read(cx).value().to_string();
        let port = self.new_peer_port.read(cx).value().to_string();
        build_peer(&name, &address, &port)
    }

    /// Clears the new peer name and address fields after successful submission.
    pub fn clear_new_peer<T: 'static>(&self, window: &mut Window, cx: &mut Context<T>) {
        set_input(&self.new_peer_name, "", window, cx);
        set_input(&self.new_peer_address, "", window, cx);
    }

    /// Reads and validates a `(peer_id, public_key_hex)` pair for TOFU trust approval.
    pub fn read_trust_peer<T: 'static>(&self, cx: &Context<T>) -> Result<(String, String), String> {
        let peer_id = self.trust_peer_id.read(cx).value().trim().to_owned();
        let public_key_hex = self.trust_peer_key.read(cx).value().trim().to_owned();
        if peer_id.is_empty() || public_key_hex.is_empty() {
            return Err("Peer ID and 64-character hex public key are required.".to_owned());
        }
        Ok((peer_id, public_key_hex))
    }

    /// Clears the TOFU trust fields after submission.
    pub fn clear_trust_peer<T: 'static>(&self, window: &mut Window, cx: &mut Context<T>) {
        set_input(&self.trust_peer_id, "", window, cx);
        set_input(&self.trust_peer_key, "", window, cx);
    }
}

/// Data and form state needed to render the Peers view.
pub struct PeersViewProps<'a> {
    pub daemon_online: bool,
    pub discoverable: bool,
    pub show_manual_setup: bool,
    pub connected_peer: Option<&'a str>,
    pub nearby_peers: &'a [NearbyPeerInfo],
    pub configured_peers: &'a [PeerConfig],
    pub trusted_peers: &'a [String],
    pub form: &'a PeersFormState,
}

/// Event callbacks emitted by the Peers view.
pub struct PeersCallbacks<T: 'static> {
    pub on_toggle_discoverable: fn(&mut T, bool, &mut Window, &mut Context<T>),
    pub on_pair_nearby: fn(&mut T, NearbyPeerInfo, &mut Window, &mut Context<T>),
    pub on_toggle_manual: fn(&mut T, &mut Context<T>),
    pub on_add_peer: fn(&mut T, &mut Window, &mut Context<T>),
    pub on_remove_peer: fn(&mut T, String, &mut Window, &mut Context<T>),
    pub on_trust_peer: fn(&mut T, &mut Window, &mut Context<T>),
    pub on_revoke_peer: fn(&mut T, String, &mut Window, &mut Context<T>),
}

/// Renders the Peers view with the 1-click LAN radar, paired list, and optional manual setup.
pub fn render_peers<T: 'static>(
    props: PeersViewProps<'_>,
    callbacks: PeersCallbacks<T>,
    cx: &mut Context<T>,
) -> impl IntoElement {
    let form = props.form;
    let daemon_online = props.daemon_online;
    let theme = cx.theme();
    let border = theme.border;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;

    let nearby_rows: Vec<_> = props
        .nearby_peers
        .iter()
        .map(|peer| {
            let peer_clone = peer.clone();
            let on_pair = callbacks.on_pair_nearby;
            div()
                .id(ElementId::Name(
                    format!("nearby-{}", peer.fingerprint_prefix).into(),
                ))
                .px_3()
                .py_2p5()
                .rounded_md()
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .text_color(fg)
                                .child(peer.node_name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(format!(
                                    "{}:{} · ID {}",
                                    peer.address, peer.tcp_port, peer.fingerprint_prefix
                                )),
                        ),
                )
                .child(
                    Button::new(ElementId::Name(
                        format!("pair-{}", peer.fingerprint_prefix).into(),
                    ))
                    .primary()
                    .xsmall()
                    .label("Pair")
                    .disabled(!daemon_online)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        on_pair(this, peer_clone.clone(), window, cx);
                    })),
                )
        })
        .collect();

    let green = hsla(142.0 / 360.0, 0.71, 0.45, 1.0);
    let amber = hsla(38.0 / 360.0, 0.92, 0.50, 1.0);

    // Build a unified My Devices list combining configured peers and trusted keys.
    let mut trusted_map: Vec<(String, String)> = props
        .trusted_peers
        .iter()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
        })
        .collect();

    let mut device_rows: Vec<_> = Vec::new();
    for peer in props.configured_peers {
        let matched_key = trusted_map
            .iter()
            .position(|(id, _)| id == &peer.name)
            .map(|idx| trusted_map.remove(idx).1);
        let is_connected = props.connected_peer == Some(peer.name.as_str());
        let (status_label, dot_color) = if is_connected {
            ("Connected", green)
        } else if matched_key.is_some() {
            ("Trusted", theme.primary)
        } else {
            ("Unpaired", amber)
        };
        let subtitle = match matched_key {
            Some(ref key) => {
                let short: String = key.chars().take(12).collect();
                format!("{}:{} · Key {short}", peer.address, peer.tcp_port)
            }
            None => format!("{}:{} · Awaiting SAS pairing", peer.address, peer.tcp_port),
        };
        let forget_name = peer.name.clone();
        let forget_revoke_name = peer.name.clone();
        let has_key = matched_key.is_some();
        let on_remove = callbacks.on_remove_peer;
        let on_revoke = callbacks.on_revoke_peer;

        device_rows.push(
            div()
                .id(ElementId::Name(format!("device-{}", peer.name).into()))
                .px_3()
                .py_2p5()
                .rounded_md()
                .border_1()
                .border_color(if is_connected { green.opacity(0.6) } else { border })
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(dot_color))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_medium()
                                        .text_color(fg)
                                        .child(peer.name.clone()),
                                )
                                .child(div().text_xs().text_color(dot_color).child(status_label)),
                        )
                        .child(div().text_xs().text_color(muted_fg).child(subtitle)),
                )
                .child(
                    Button::new(ElementId::Name(format!("forget-{}", peer.name).into()))
                        .outline()
                        .xsmall()
                        .label("Forget")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if has_key {
                                on_revoke(this, forget_revoke_name.clone(), window, cx);
                            }
                            on_remove(this, forget_name.clone(), window, cx);
                        })),
                ),
        );
    }

    for (peer_id, key_hex) in trusted_map {
        let is_connected = props.connected_peer == Some(peer_id.as_str());
        let (status_label, dot_color) = if is_connected {
            ("Connected", green)
        } else {
            ("Trusted", theme.primary)
        };
        let short: String = key_hex.chars().take(12).collect();
        let remove_id = peer_id.clone();
        let on_revoke = callbacks.on_revoke_peer;
        device_rows.push(
            div()
                .id(ElementId::Name(format!("device-key-{peer_id}").into()))
                .px_3()
                .py_2p5()
                .rounded_md()
                .border_1()
                .border_color(if is_connected { green.opacity(0.6) } else { border })
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(dot_color))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_medium()
                                        .text_color(fg)
                                        .child(peer_id.clone()),
                                )
                                .child(div().text_xs().text_color(dot_color).child(status_label)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(format!("Key {short}")),
                        ),
                )
                .child(
                    Button::new(ElementId::Name(format!("forget-key-{peer_id}").into()))
                        .outline()
                        .xsmall()
                        .label("Forget")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_revoke(this, remove_id.clone(), window, cx);
                        })),
                ),
        );
    }

    let on_toggle_discoverable = callbacks.on_toggle_discoverable;
    let on_toggle_manual = callbacks.on_toggle_manual;
    let on_add_peer = callbacks.on_add_peer;
    let on_trust_peer = callbacks.on_trust_peer;

    let manual_section = if props.show_manual_setup {
        card_container(cx)
            .child(
                div()
                    .text_sm()
                    .font_semibold()
                    .text_color(fg)
                    .child("Manual Setup (Advanced)"),
            )
            .child(
                Form::new()
                    .child(Field::new().label("Peer Name").child(Input::new(&form.new_peer_name)))
                    .child(
                        Field::new()
                            .label("IP or Hostname")
                            .child(Input::new(&form.new_peer_address)),
                    )
                    .child(Field::new().label("TCP Port").child(Input::new(&form.new_peer_port)))
                    .footer(
                        Button::new("add-peer-submit")
                            .primary()
                            .icon(IconName::Plus)
                            .label("Add Peer")
                            .disabled(!daemon_online)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                on_add_peer(this, window, cx);
                            })),
                    ),
            )
            .child(
                Form::new()
                    .child(Field::new().label("Peer ID").child(Input::new(&form.trust_peer_id)))
                    .child(
                        Field::new()
                            .label("Public Key (Hex)")
                            .child(Input::new(&form.trust_peer_key)),
                    )
                    .footer(
                        Button::new("trust-peer-submit")
                            .outline()
                            .label("Trust Peer")
                            .disabled(!daemon_online)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                on_trust_peer(this, window, cx);
                            })),
                    ),
            )
            .into_any_element()
    } else {
        div().into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(
            card_container(cx)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child("Nearby Devices (LAN Radar)"),
                        )
                        .child(
                            Switch::new("discoverable-switch")
                                .label("Discoverable on LAN")
                                .checked(props.discoverable)
                                .on_change(cx.listener(move |this, checked, window, cx| {
                                    on_toggle_discoverable(this, *checked, window, cx);
                                })),
                        ),
                )
                .child(if nearby_rows.is_empty() {
                    div()
                        .text_sm()
                        .text_color(muted_fg)
                        .child("Scanning local network… Open SyncroInput on the other machine to see it here.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(nearby_rows)
                        .into_any_element()
                }),
        )
        .child(
            card_container(cx)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child("My Devices"),
                        )
                        .child(
                            Button::new("toggle-manual-setup")
                                .ghost()
                                .xsmall()
                                .label(if props.show_manual_setup {
                                    "Hide Advanced"
                                } else {
                                    "Add by IP / Advanced…"
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    on_toggle_manual(this, cx);
                                })),
                        ),
                )
                .child(if device_rows.is_empty() {
                    div()
                        .text_sm()
                        .text_color(muted_fg)
                        .child("No paired devices yet. Click Pair on a nearby device above.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(device_rows)
                        .into_any_element()
                }),
        )
        .child(manual_section)
}
