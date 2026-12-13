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

/// Inputs and state needed to render the Peers management view.
pub struct PeersViewProps<'a> {
    pub daemon_online: bool,
    pub configured_peers: &'a [PeerConfig],
    pub trusted_peers: &'a [String],
    pub new_peer_name: &'a Entity<InputState>,
    pub new_peer_address: &'a Entity<InputState>,
    pub new_peer_port: &'a Entity<InputState>,
    pub trust_peer_id: &'a Entity<InputState>,
    pub trust_peer_key: &'a Entity<InputState>,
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
    let theme = cx.theme();
    let border = theme.border;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;

    let configured_rows: Vec<_> = props
        .configured_peers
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

    let trusted_rows: Vec<_> = props
        .trusted_peers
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
                        .child(Field::new().label("Peer Name").child(Input::new(props.new_peer_name)))
                        .child(
                            Field::new()
                                .label("IP or Hostname")
                                .child(Input::new(props.new_peer_address)),
                        )
                        .child(Field::new().label("TCP Port").child(Input::new(props.new_peer_port)))
                        .footer(
                            Button::new("add-peer-submit")
                                .primary()
                                .icon(IconName::Plus)
                                .label("Add Peer")
                                .disabled(!props.daemon_online)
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
                        .child(Field::new().label("Peer ID").child(Input::new(props.trust_peer_id)))
                        .child(
                            Field::new()
                                .label("Public Key (Hex)")
                                .child(Input::new(props.trust_peer_key)),
                        )
                        .footer(
                            Button::new("trust-peer-submit")
                                .outline()
                                .label("Trust Peer")
                                .disabled(!props.daemon_online)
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
