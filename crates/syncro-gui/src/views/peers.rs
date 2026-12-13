use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
};
use gpui_kit::{
    Context, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, div,
};
use syncro_config::PeerConfig;

use crate::components::card_container;
use crate::config_form::{build_peer, new_input, set_input};

/// Form state owned by the Peers section for adding remotes and trusting TOFU keys.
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
    pub configured_peers: &'a [PeerConfig],
    pub trusted_peers: &'a [String],
    pub form: &'a PeersFormState,
}

/// Renders the Peers view (configured remotes and SSH-style TOFU trust store).
pub fn render_peers<T: 'static>(
    props: PeersViewProps<'_>,
    cx: &mut Context<T>,
    on_add_peer: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_remove_peer: impl Fn(&mut T, String, &mut Window, &mut Context<T>) + 'static + Clone,
    on_trust_peer: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_revoke_peer: impl Fn(&mut T, String, &mut Window, &mut Context<T>) + 'static + Clone,
) -> impl IntoElement {
    let form = props.form;
    let daemon_online = props.daemon_online;
    let configured_peers = props.configured_peers;
    let trusted_peers = props.trusted_peers;
    let theme = cx.theme();
    let border = theme.border;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;

    let configured_rows: Vec<_> = configured_peers
        .iter()
        .map(|peer| {
            let remove_name = peer.name.clone();
            let handler = on_remove_peer.clone();
            div()
                .id(ElementId::Name(format!("peer-{}", peer.name).into()))
                .px_3()
                .py_2()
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
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .text_color(fg)
                                .child(peer.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(format!("{}:{}", peer.address, peer.tcp_port)),
                        ),
                )
                .child(
                    Button::new(ElementId::Name(format!("remove-peer-{}", peer.name).into()))
                        .danger()
                        .xsmall()
                        .label(format!("Remove \"{}\"", peer.name))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            handler(this, remove_name.clone(), window, cx);
                        })),
                )
        })
        .collect();

    let trusted_rows: Vec<_> = trusted_peers
        .iter()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.to_owned(), parts.next()?.to_owned()))
        })
        .map(|(peer_id, key_hex)| {
            let remove_id = peer_id.clone();
            let handler = on_revoke_peer.clone();
            div()
                .id(ElementId::Name(format!("trusted-{peer_id}").into()))
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(border)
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
                                .text_color(fg)
                                .child(peer_id.clone()),
                        )
                        .child(div().text_xs().text_color(muted_fg).child(key_hex)),
                )
                .child(
                    Button::new(ElementId::Name(format!("untrust-{peer_id}").into()))
                        .outline()
                        .xsmall()
                        .label("Revoke")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            handler(this, remove_id.clone(), window, cx);
                        })),
                )
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(
            card_container(cx)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("Add Remote Peer"),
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
                ),
        )
        .child(
            card_container(cx)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("Configured Peers"),
                )
                .child(if configured_rows.is_empty() {
                    div()
                        .text_sm()
                        .text_color(muted_fg)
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
            card_container(cx)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("Trusted Peers (SSH-style TOFU)"),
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
                .child(if trusted_rows.is_empty() {
                    div()
                        .text_sm()
                        .text_color(muted_fg)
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
