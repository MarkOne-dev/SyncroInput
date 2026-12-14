use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div, hsla, px};
use syncro_config::{NodeRole, PeerPosition};
use syncro_ipc::NearbyPeerInfo;

use crate::components::{card_container, render_radar, render_screen_layout};

/// Data needed to render the Overview dashboard view.
pub struct OverviewProps<'a> {
    pub node_name: &'a str,
    pub connected_peer: Option<&'a str>,
    pub layout_peer: Option<(&'a str, PeerPosition)>,
    pub local_role: NodeRole,
    pub control_state: &'a str,
    pub panic_hotkey: &'a str,
    pub daemon_online: bool,
    pub discoverable: bool,
    pub radar_collapsed: bool,
    pub scan_phase: f32,
    pub nearby_peers: &'a [NearbyPeerInfo],
}

/// Event callbacks emitted by the Overview view.
pub struct OverviewCallbacks<T: 'static> {
    pub on_toggle_discoverable: fn(&mut T, bool, &mut Window, &mut Context<T>),
    pub on_toggle_radar: fn(&mut T, &mut Context<T>),
    pub on_pair_nearby: fn(&mut T, NearbyPeerInfo, &mut Window, &mut Context<T>),
    pub on_change_position: fn(&mut T, String, PeerPosition, &mut Window, &mut Context<T>),
    pub on_change_role: fn(&mut T, NodeRole, &mut Window, &mut Context<T>),
    pub on_switch_control: fn(&mut T, &mut Window, &mut Context<T>),
    pub on_manage_peers: fn(&mut T, &mut Context<T>),
}

/// Renders the Overview view focused on the physical screen layout, adaptive
/// LAN radar, and session control.
pub fn render_overview<T: 'static>(
    props: OverviewProps<'_>,
    callbacks: OverviewCallbacks<T>,
    cx: &mut Context<T>,
) -> impl IntoElement {
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let is_connected = props.connected_peer.is_some();
    let green = hsla(142.0 / 360.0, 0.71, 0.45, 1.0);
    let peer_text = match props.connected_peer {
        Some(peer) => format!("Connected to {peer}"),
        None => "No active peer connected".to_owned(),
    };

    let on_switch_control = callbacks.on_switch_control;
    let on_manage_peers = callbacks.on_manage_peers;
    let on_toggle_radar = callbacks.on_toggle_radar;
    let show_radar_toggle = props.connected_peer.is_some();

    let layout_section = if let Some((peer_name, position)) = props.layout_peer {
        render_screen_layout(
            props.node_name,
            peer_name,
            position,
            props.local_role,
            props.control_state,
            props.panic_hotkey,
            props.scan_phase,
            cx,
            callbacks.on_change_position,
            callbacks.on_change_role,
        )
        .into_any_element()
    } else {
        div().into_any_element()
    };

    let radar_section = render_radar(
        props.node_name,
        props.nearby_peers,
        props.discoverable,
        props.scan_phase,
        props.radar_collapsed,
        cx,
        callbacks.on_toggle_discoverable,
        callbacks.on_pair_nearby,
        show_radar_toggle.then_some(move |this: &mut T, cx: &mut Context<T>| {
            on_toggle_radar(this, cx);
        }),
    );

    let session_card = card_container(cx)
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
                        .child("Session Control"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(if is_connected { green } else { muted_fg }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(if is_connected { green } else { muted_fg })
                                .child(peer_text),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(
                    Button::new("overview-switch")
                        .primary()
                        .small()
                        .label("Switch Control")
                        .disabled(!props.daemon_online || props.connected_peer.is_none())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_switch_control(this, window, cx);
                        })),
                )
                .child(
                    Button::new("overview-configure-peers")
                        .outline()
                        .small()
                        .label("Manage Peers")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            on_manage_peers(this, cx);
                        })),
                ),
        );

    if props.connected_peer.is_some() {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(layout_section)
            .child(session_card)
            .child(radar_section)
    } else {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(radar_section)
            .child(layout_section)
            .child(session_card)
    }
}
