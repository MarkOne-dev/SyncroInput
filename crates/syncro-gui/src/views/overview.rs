use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use syncro_config::{NodeRole, PeerPosition};
use syncro_ipc::NearbyPeerInfo;

use crate::components::{card_container, render_radar, render_screen_layout};

/// Data needed to render the Overview dashboard view.
pub struct OverviewProps<'a> {
    pub node_name: &'a str,
    pub fingerprint: &'a str,
    pub socket_path: String,
    pub connected_peer: Option<&'a str>,
    pub layout_peer: Option<(&'a str, PeerPosition)>,
    pub local_role: NodeRole,
    pub control_state: &'a str,
    pub daemon_online: bool,
    pub discoverable: bool,
    pub scan_phase: f32,
    pub nearby_peers: &'a [NearbyPeerInfo],
}

/// Event callbacks emitted by the Overview view.
pub struct OverviewCallbacks<T: 'static> {
    pub on_toggle_discoverable: fn(&mut T, bool, &mut Window, &mut Context<T>),
    pub on_pair_nearby: fn(&mut T, NearbyPeerInfo, &mut Window, &mut Context<T>),
    pub on_change_position: fn(&mut T, String, PeerPosition, &mut Window, &mut Context<T>),
    pub on_change_role: fn(&mut T, NodeRole, &mut Window, &mut Context<T>),
    pub on_copy_fingerprint: fn(&mut T, String, &mut Context<T>),
    pub on_switch_control: fn(&mut T, &mut Window, &mut Context<T>),
    pub on_manage_peers: fn(&mut T, &mut Context<T>),
}

/// Renders the Overview view with the live visual LAN radar, identity, and session control.
pub fn render_overview<T: 'static>(
    props: OverviewProps<'_>,
    callbacks: OverviewCallbacks<T>,
    cx: &mut Context<T>,
) -> impl IntoElement {
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let peer_text = props
        .connected_peer
        .unwrap_or("No active peer connected")
        .to_owned();
    let fingerprint = props.fingerprint.to_owned();
    let fingerprint_for_copy = fingerprint.clone();

    let on_copy_fingerprint = callbacks.on_copy_fingerprint;
    let on_switch_control = callbacks.on_switch_control;
    let on_manage_peers = callbacks.on_manage_peers;

    let layout_section = if let Some((peer_name, position)) = props.layout_peer {
        render_screen_layout(
            props.node_name,
            peer_name,
            position,
            props.local_role,
            props.control_state,
            cx,
            callbacks.on_change_position,
            callbacks.on_change_role,
        )
        .into_any_element()
    } else {
        div().into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(layout_section)
        .child(render_radar(
            props.node_name,
            props.nearby_peers,
            props.discoverable,
            props.scan_phase,
            cx,
            callbacks.on_toggle_discoverable,
            callbacks.on_pair_nearby,
        ))
        .child(
            card_container(cx)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("Session Control"),
                )
                .child(div().text_sm().text_color(muted_fg).child(peer_text))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("overview-switch")
                                .primary()
                                .label("Switch Control")
                                .disabled(!props.daemon_online)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_switch_control(this, window, cx);
                                })),
                        )
                        .child(
                            Button::new("overview-configure-peers")
                                .outline()
                                .label("Manage Peers")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    on_manage_peers(this, cx);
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
                        .child("Local Node Identity"),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_sm()
                        .child(div().text_color(muted_fg).child("Node Name"))
                        .child(div().text_color(fg).child(props.node_name.to_owned())),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .child(div().text_color(muted_fg).child("SHA-256 Fingerprint"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_xs().text_color(fg).child(fingerprint))
                                .child(
                                    Button::new("copy-fingerprint")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Copy)
                                        .label("Copy")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            on_copy_fingerprint(
                                                this,
                                                fingerprint_for_copy.clone(),
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_sm()
                        .child(div().text_color(muted_fg).child("IPC Socket"))
                        .child(div().text_xs().text_color(muted_fg).child(props.socket_path)),
                ),
        )
}
