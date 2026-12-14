use std::f32::consts::{PI, TAU};

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
    switch::Switch,
};
use gpui_kit::{
    AnyElement, Context, ElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use syncro_ipc::NearbyPeerInfo;

use crate::components::card_container;

const RADAR_SIZE: f32 = 316.0;
const RADAR_CENTER: f32 = RADAR_SIZE / 2.0;

/// Renders a polished concentric-ring LAN radar with smooth sonar pulse waves,
/// breathing center hub, and interactive peer pills.
#[allow(clippy::too_many_arguments)]
pub fn render_radar<T: 'static>(
    local_node_name: &str,
    nearby_peers: &[NearbyPeerInfo],
    discoverable: bool,
    scan_phase: f32,
    collapsed: bool,
    cx: &mut Context<T>,
    on_toggle_discoverable: impl Fn(&mut T, bool, &mut Window, &mut Context<T>) + 'static,
    on_pair_nearby: impl Fn(&mut T, NearbyPeerInfo, &mut Window, &mut Context<T>) + 'static + Clone,
    on_toggle_expanded: Option<impl Fn(&mut T, &mut Context<T>) + 'static>,
) -> AnyElement {
    let theme = cx.theme();
    let border = theme.border;
    let primary = theme.primary;
    let primary_fg = theme.primary_foreground;
    let muted = theme.muted;
    let card = theme.background;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;

    if collapsed {
        let count_label = if nearby_peers.is_empty() {
            "Find another device".to_owned()
        } else {
            format!("{} nearby device(s) found", nearby_peers.len())
        };
        let expand_btn = if let Some(on_toggle) = on_toggle_expanded {
            Button::new("radar-expand-toggle")
                .outline()
                .xsmall()
                .label("Show Radar")
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_toggle(this, cx);
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        return card_container(cx).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(if discoverable { primary } else { border }),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child("Nearby Devices Radar"),
                        )
                        .child(div().text_xs().text_color(muted_fg).child(count_label)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Switch::new("overview-discoverable-compact")
                                .label("Discoverable")
                                .checked(discoverable)
                                .on_change(cx.listener(move |this, checked, window, cx| {
                                    on_toggle_discoverable(this, *checked, window, cx);
                                })),
                        )
                        .child(expand_btn),
                ),
        )
        .into_any_element();
    }

    let breath = ((scan_phase * TAU).sin() + 1.0) * 0.5;

    let peer_nodes: Vec<_> = nearby_peers
        .iter()
        .enumerate()
        .map(|(index, peer)| {
            let (left, top) = compute_node_position(&peer.fingerprint_prefix, index);
            let peer_clone = peer.clone();
            let on_pair = on_pair_nearby.clone();
            let dot_opacity = 0.55 + 0.45 * (((scan_phase + index as f32 * 0.23) * TAU).sin() + 1.0) * 0.5;

            div()
                .id(ElementId::Name(
                    format!("radar-node-{}", peer.fingerprint_prefix).into(),
                ))
                .absolute()
                .left(px(left))
                .top(px(top))
                .cursor_pointer()
                .rounded_full()
                .border_1()
                .border_color(primary.opacity(0.45))
                .bg(card)
                .px_2p5()
                .py_1()
                .shadow_sm()
                .hover(|style| style.border_color(primary).bg(primary.opacity(0.08)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    on_pair(this, peer_clone.clone(), window, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .bg(primary.opacity(dot_opacity)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(fg)
                                .child(peer.node_name.clone()),
                        ),
                )
        })
        .collect();

    let status_text = if !discoverable {
        "Hidden on LAN. Enable Discoverable to announce this device."
    } else if nearby_peers.is_empty() {
        "Scanning local network… Open SyncroInput on another machine to see it appear here."
    } else {
        "Click a device pill on the radar to pair in one click."
    };

    let pulse_layers = if discoverable {
        let p1 = scan_phase.rem_euclid(1.0);
        let p2 = (scan_phase + 0.333).rem_euclid(1.0);
        let p3 = (scan_phase + 0.666).rem_euclid(1.0);
        vec![
            sonar_ring(p1, primary).into_any_element(),
            sonar_ring(p2, primary).into_any_element(),
            sonar_ring(p3, primary).into_any_element(),
        ]
    } else {
        Vec::new()
    };

    let collapse_btn = if let Some(on_toggle) = on_toggle_expanded {
        Button::new("radar-collapse-toggle")
            .ghost()
            .xsmall()
            .label("Hide")
            .on_click(cx.listener(move |this, _, _, cx| {
                on_toggle(this, cx);
            }))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let halo_size = 64.0 + 18.0 * breath;
    let halo_offset = (RADAR_SIZE - halo_size) / 2.0;

    card_container(cx)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(fg)
                                .child("Nearby Devices Radar"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(if discoverable { "Live" } else { "Paused" }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Switch::new("overview-discoverable")
                                .label("Discoverable on LAN")
                                .checked(discoverable)
                                .on_change(cx.listener(move |this, checked, window, cx| {
                                    on_toggle_discoverable(this, *checked, window, cx);
                                })),
                        )
                        .child(collapse_btn),
                ),
        )
        .child(
            div()
                .w_full()
                .py_3()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .relative()
                        .w(px(RADAR_SIZE))
                        .h(px(RADAR_SIZE))
                        .rounded_full()
                        .border_1()
                        .border_color(border)
                        .bg(muted.opacity(0.65))
                        // Concentric range rings.
                        .child(guide_ring(248.0, border.opacity(0.75)))
                        .child(guide_ring(180.0, border.opacity(0.65)))
                        .child(guide_ring(112.0, border.opacity(0.55)))
                        // Subtle axis crosshairs.
                        .child(
                            div()
                                .absolute()
                                .left(px(14.0))
                                .top(px(RADAR_CENTER))
                                .w(px(RADAR_SIZE - 28.0))
                                .h(px(1.0))
                                .bg(border.opacity(0.6)),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(RADAR_CENTER))
                                .top(px(14.0))
                                .w(px(1.0))
                                .h(px(RADAR_SIZE - 28.0))
                                .bg(border.opacity(0.6)),
                        )
                        // Smooth staggered sonar pulse waves.
                        .children(pulse_layers)
                        // Soft breathing halo around local hub.
                        .child(
                            div()
                                .absolute()
                                .left(px(halo_offset))
                                .top(px(halo_offset))
                                .w(px(halo_size))
                                .h(px(halo_size))
                                .rounded_full()
                                .bg(primary.opacity(if discoverable { 0.10 + 0.10 * breath } else { 0.05 })),
                        )
                        // Local center hub.
                        .child(
                            div()
                                .absolute()
                                .left(px(RADAR_CENTER - 28.0))
                                .top(px(RADAR_CENTER - 28.0))
                                .w(px(56.0))
                                .h(px(56.0))
                                .rounded_full()
                                .bg(primary)
                                .shadow_md()
                                .text_color(primary_fg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .font_semibold()
                                .child("You"),
                        )
                        .children(peer_nodes),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!("{local_node_name} · {status_text}")),
                ),
        )
        .into_any_element()
}

fn guide_ring(diameter: f32, color: Hsla) -> impl IntoElement {
    let offset = (RADAR_SIZE - diameter) / 2.0;
    div()
        .absolute()
        .left(px(offset))
        .top(px(offset))
        .w(px(diameter))
        .h(px(diameter))
        .rounded_full()
        .border_1()
        .border_color(color)
}

fn sonar_ring(phase: f32, color: Hsla) -> impl IntoElement {
    // Smooth ease-out expansion with sine fade-in/out so waves appear and vanish cleanly.
    let eased = 1.0 - (1.0 - phase).powi(2);
    let diameter = 58.0 + (RADAR_SIZE - 58.0) * eased;
    let offset = (RADAR_SIZE - diameter) / 2.0;
    let opacity = (phase * PI).sin() * 0.48;
    div()
        .absolute()
        .left(px(offset))
        .top(px(offset))
        .w(px(diameter))
        .h(px(diameter))
        .rounded_full()
        .border_2()
        .border_color(color.opacity(opacity))
        .bg(color.opacity(opacity * 0.14))
}

fn compute_node_position(fingerprint_prefix: &str, index: usize) -> (f32, f32) {
    let mut hash: u32 = 2_166_136_261;
    for byte in fingerprint_prefix.as_bytes() {
        hash ^= *byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    let angle = (((hash as f32) / (u32::MAX as f32)) + (index as f32 * 0.29)) * TAU;
    let radius = if index.is_multiple_of(2) { 84.0 } else { 118.0 };
    let x = (RADAR_CENTER + radius * angle.cos() - 44.0).clamp(10.0, RADAR_SIZE - 102.0);
    let y = (RADAR_CENTER + radius * angle.sin() - 14.0).clamp(10.0, RADAR_SIZE - 38.0);
    (x, y)
}
