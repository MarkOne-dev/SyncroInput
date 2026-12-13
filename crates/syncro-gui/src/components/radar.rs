use std::f32::consts::TAU;

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
    switch::Switch,
};
use gpui_kit::{
    Context, ElementId, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};
use syncro_ipc::NearbyPeerInfo;

use crate::components::card_container;

const RADAR_SIZE: f32 = 300.0;
const RADAR_CENTER: f32 = RADAR_SIZE / 2.0;

/// Renders a visual concentric-ring LAN radar with an animated sonar pulse
/// and orbiting sweep marker while discovery is active.
pub fn render_radar<T: 'static>(
    local_node_name: &str,
    nearby_peers: &[NearbyPeerInfo],
    discoverable: bool,
    scan_phase: f32,
    cx: &mut Context<T>,
    on_toggle_discoverable: impl Fn(&mut T, bool, &mut Window, &mut Context<T>) + 'static,
    on_pair_nearby: impl Fn(&mut T, NearbyPeerInfo, &mut Window, &mut Context<T>) + 'static + Clone,
) -> impl IntoElement {
    let theme = cx.theme();
    let border = theme.border;
    let primary = theme.primary;
    let primary_fg = theme.primary_foreground;
    let muted = theme.muted;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;

    let peer_nodes: Vec<_> = nearby_peers
        .iter()
        .enumerate()
        .map(|(index, peer)| {
            let (left, top) = compute_node_position(&peer.fingerprint_prefix, index);
            let peer_clone = peer.clone();
            let on_pair = on_pair_nearby.clone();
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .child(
                    Button::new(ElementId::Name(
                        format!("radar-node-{}", peer.fingerprint_prefix).into(),
                    ))
                    .primary()
                    .xsmall()
                    .label(peer.node_name.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        on_pair(this, peer_clone.clone(), window, cx);
                    })),
                )
        })
        .collect();

    let status_text = if !discoverable {
        "Hidden on LAN. Enable Discoverable to announce this device."
    } else if nearby_peers.is_empty() {
        "Scanning local network… Open SyncroInput on another machine to see it appear here."
    } else {
        "Click a device node on the radar to pair in one click."
    };

    let pulse_layers = if discoverable {
        let phase_a = scan_phase.rem_euclid(1.0);
        let phase_b = (scan_phase + 0.5).rem_euclid(1.0);

        let sweep_angle = phase_a * TAU;
        let sweep_x = RADAR_CENTER + 146.0 * sweep_angle.cos() - 5.0;
        let sweep_y = RADAR_CENTER + 146.0 * sweep_angle.sin() - 5.0;

        vec![
            sonar_ring(phase_a, primary).into_any_element(),
            sonar_ring(phase_b, primary).into_any_element(),
            // Orbiting sweep beacon along the outer ring.
            div()
                .absolute()
                .left(px(sweep_x))
                .top(px(sweep_y))
                .w(px(10.0))
                .h(px(10.0))
                .rounded_full()
                .bg(primary)
                .into_any_element(),
        ]
    } else {
        Vec::new()
    };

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
                        .child("Nearby Devices Radar"),
                )
                .child(
                    Switch::new("overview-discoverable")
                        .label("Discoverable on LAN")
                        .checked(discoverable)
                        .on_change(cx.listener(move |this, checked, window, cx| {
                            on_toggle_discoverable(this, *checked, window, cx);
                        })),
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
                        .bg(muted)
                        // Middle ring.
                        .child(
                            div()
                                .absolute()
                                .left(px(45.0))
                                .top(px(45.0))
                                .w(px(210.0))
                                .h(px(210.0))
                                .rounded_full()
                                .border_1()
                                .border_color(border),
                        )
                        // Inner ring.
                        .child(
                            div()
                                .absolute()
                                .left(px(95.0))
                                .top(px(95.0))
                                .w(px(110.0))
                                .h(px(110.0))
                                .rounded_full()
                                .border_1()
                                .border_color(border),
                        )
                        // Horizontal crosshair.
                        .child(
                            div()
                                .absolute()
                                .left(px(0.0))
                                .top(px(RADAR_CENTER))
                                .w(px(RADAR_SIZE))
                                .h(px(1.0))
                                .bg(border),
                        )
                        // Vertical crosshair.
                        .child(
                            div()
                                .absolute()
                                .left(px(RADAR_CENTER))
                                .top(px(0.0))
                                .w(px(1.0))
                                .h(px(RADAR_SIZE))
                                .bg(border),
                        )
                        // Animated sonar pulse rings and sweep marker.
                        .children(pulse_layers)
                        // Local center node ("This PC").
                        .child(
                            div()
                                .absolute()
                                .left(px(RADAR_CENTER - 28.0))
                                .top(px(RADAR_CENTER - 28.0))
                                .w(px(56.0))
                                .h(px(56.0))
                                .rounded_full()
                                .bg(primary)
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
}

fn sonar_ring(phase: f32, color: gpui_kit::Hsla) -> impl IntoElement {
    let diameter = 56.0 + (RADAR_SIZE - 56.0) * phase;
    let offset = (RADAR_SIZE - diameter) / 2.0;
    let opacity = (1.0 - phase) * 0.55;
    div()
        .absolute()
        .left(px(offset))
        .top(px(offset))
        .w(px(diameter))
        .h(px(diameter))
        .rounded_full()
        .border_2()
        .border_color(color.opacity(opacity))
}

fn compute_node_position(fingerprint_prefix: &str, index: usize) -> (f32, f32) {
    let mut hash: u32 = 2_166_136_261;
    for byte in fingerprint_prefix.as_bytes() {
        hash ^= *byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    let angle = (((hash as f32) / (u32::MAX as f32)) + (index as f32 * 0.27)) * TAU;
    let radius = if index.is_multiple_of(2) { 78.0 } else { 114.0 };
    let x = (RADAR_CENTER + radius * angle.cos() - 36.0).clamp(8.0, RADAR_SIZE - 88.0);
    let y = (RADAR_CENTER + radius * angle.sin() - 14.0).clamp(8.0, RADAR_SIZE - 36.0);
    (x, y)
}
