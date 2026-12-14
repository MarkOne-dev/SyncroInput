use std::f32::consts::TAU;

use gpui_kit::base::{Selectable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{
    Context, ElementId, Hsla, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};
use syncro_config::{NodeRole, PeerPosition};

use crate::components::card_container;

/// Renders an interactive 2-screen layout hero card with animated directional
/// control indicators, role badges, and peer placement controls.
#[allow(clippy::too_many_arguments)]
pub fn render_screen_layout<T: 'static>(
    local_name: &str,
    peer_name: &str,
    position: PeerPosition,
    local_role: NodeRole,
    control_state: &str,
    panic_hotkey: &str,
    anim_phase: f32,
    cx: &mut Context<T>,
    on_change_position: impl Fn(&mut T, String, PeerPosition, &mut Window, &mut Context<T>)
        + 'static
        + Copy,
    on_change_role: impl Fn(&mut T, NodeRole, &mut Window, &mut Context<T>) + 'static + Copy,
) -> impl IntoElement {
    let theme = cx.theme();
    let border = theme.border;
    let primary = theme.primary;
    let muted = theme.muted;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;

    let pulse = ((anim_phase * TAU).sin() + 1.0) * 0.5;
    let is_sending = control_state == "sending";
    let is_receiving = control_state == "receiving";
    let local_active = is_sending || control_state == "idle";
    let peer_active = is_receiving;

    let status_caption = match control_state {
        "sending" => format!("{local_name} is controlling {peer_name}"),
        "receiving" => format!("{peer_name} is controlling {local_name}"),
        _ => "Move cursor across the shared edge to switch control".to_owned(),
    };

    let local_subtitle = match local_role {
        NodeRole::Primary => "Primary · This PC".to_owned(),
        NodeRole::Secondary => "Secondary · This PC".to_owned(),
        NodeRole::Auto => "This PC".to_owned(),
    };
    let peer_subtitle = match local_role.opposite() {
        NodeRole::Primary => format!("Primary · {}", position.label()),
        NodeRole::Secondary => format!("Secondary · {}", position.label()),
        NodeRole::Auto => position.label().to_owned(),
    };

    let local_box = monitor_box(
        local_name,
        &local_subtitle,
        local_active,
        is_sending,
        pulse,
        border,
        primary,
        muted,
        fg,
        muted_fg,
    );
    let peer_box = monitor_box(
        peer_name,
        &peer_subtitle,
        peer_active,
        is_receiving,
        pulse,
        border,
        primary,
        muted,
        fg,
        muted_fg,
    );

    let horizontal = matches!(position, PeerPosition::Left | PeerPosition::Right);
    let forward = matches!(
        (position, control_state),
        (PeerPosition::Right | PeerPosition::Bottom, "sending")
            | (PeerPosition::Left | PeerPosition::Top, "receiving")
    );
    let connector = animated_connector(
        horizontal,
        is_sending || is_receiving,
        forward,
        anim_phase,
        primary,
        border,
    );

    let diagram = match position {
        PeerPosition::Right => div()
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .child(local_box)
            .child(connector)
            .child(peer_box)
            .into_any_element(),
        PeerPosition::Left => div()
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .child(peer_box)
            .child(connector)
            .child(local_box)
            .into_any_element(),
        PeerPosition::Bottom => div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(local_box)
            .child(connector)
            .child(peer_box)
            .into_any_element(),
        PeerPosition::Top => div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(peer_box)
            .child(connector)
            .child(local_box)
            .into_any_element(),
    };

    let peer_for_btns = peer_name.to_owned();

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
                        .child("Screen Layout & Control Owner"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .children(PeerPosition::ALL.into_iter().map(|pos| {
                            let peer_name = peer_for_btns.clone();
                            Button::new(ElementId::Name(format!("pos-{}", pos.label()).into()))
                                .ghost()
                                .xsmall()
                                .selected(pos == position)
                                .label(pos.label())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_change_position(this, peer_name.clone(), pos, window, cx);
                                }))
                        })),
                ),
        )
        .child(
            div()
                .py_4()
                .flex()
                .flex_col()
                .items_center()
                .gap_3()
                .child(diagram)
                .child(div().text_xs().text_color(muted_fg).child(status_caption))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("role-primary")
                                .outline()
                                .xsmall()
                                .selected(local_role == NodeRole::Primary)
                                .label(if local_role == NodeRole::Primary {
                                    "This PC is Primary"
                                } else {
                                    "Make this PC Primary"
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_change_role(this, NodeRole::Primary, window, cx);
                                })),
                        )
                        .child(
                            Button::new("role-auto")
                                .ghost()
                                .xsmall()
                                .selected(local_role == NodeRole::Auto)
                                .label("Auto")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_change_role(this, NodeRole::Auto, window, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!("Emergency release: {panic_hotkey}")),
                ),
        )
}

fn animated_connector(
    horizontal: bool,
    active: bool,
    forward: bool,
    phase: f32,
    primary: Hsla,
    border: Hsla,
) -> impl IntoElement {
    let dots: Vec<_> = (0..3)
        .map(|i| {
            let idx = if forward { i } else { 2 - i };
            let opacity = if active {
                let wave = ((phase * 3.0 - idx as f32 * 0.35).rem_euclid(1.0) * TAU).cos();
                0.28 + 0.72 * ((wave + 1.0) * 0.5)
            } else {
                0.55
            };
            let color = if active {
                primary.opacity(opacity)
            } else {
                border
            };
            div()
                .w(px(if active { 7.0 } else { 5.0 }))
                .h(px(if active { 7.0 } else { 5.0 }))
                .rounded_full()
                .bg(color)
        })
        .collect();

    if horizontal {
        div().flex().items_center().gap_1p5().children(dots)
    } else {
        div().flex().flex_col().items_center().gap_1p5().children(dots)
    }
}

#[allow(clippy::too_many_arguments)]
fn monitor_box(
    title: &str,
    subtitle: &str,
    highlighted: bool,
    pulsing: bool,
    pulse: f32,
    border: Hsla,
    primary: Hsla,
    muted: Hsla,
    fg: Hsla,
    muted_fg: Hsla,
) -> impl IntoElement {
    let border_color = if pulsing {
        primary.opacity(0.65 + 0.35 * pulse)
    } else if highlighted {
        primary
    } else {
        border
    };
    let bg_color = if pulsing {
        primary.opacity(0.06 + 0.06 * pulse)
    } else {
        muted
    };

    div()
        .w(px(156.0))
        .h(px(82.0))
        .rounded_lg()
        .border_2()
        .border_color(border_color)
        .bg(bg_color)
        .shadow_sm()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(fg)
                .child(title.to_owned()),
        )
        .child(
            div()
                .text_xs()
                .text_color(muted_fg)
                .child(subtitle.to_owned()),
        )
}
