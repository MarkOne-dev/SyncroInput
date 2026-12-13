use gpui_kit::base::{Selectable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, ElementId, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use syncro_config::{NodeRole, PeerPosition};

use crate::components::card_container;

/// Renders an interactive 2-screen layout card showing control direction, role, and peer placement.
#[allow(clippy::too_many_arguments)]
pub fn render_screen_layout<T: 'static>(
    local_name: &str,
    peer_name: &str,
    position: PeerPosition,
    local_role: NodeRole,
    control_state: &str,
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

    let local_active = control_state != "receiving";
    let peer_active = control_state == "sending" || control_state == "receiving";
    let status_caption = match control_state {
        "sending" => format!("{local_name} is controlling {peer_name}"),
        "receiving" => format!("{peer_name} is controlling {local_name}"),
        _ => "Both screens are using their local keyboard and mouse".to_owned(),
    };

    let arrow = match (position, control_state) {
        (PeerPosition::Right, "sending") | (PeerPosition::Left, "receiving") => "──►",
        (PeerPosition::Left, "sending") | (PeerPosition::Right, "receiving") => "◄──",
        (PeerPosition::Bottom, "sending") | (PeerPosition::Top, "receiving") => "▼",
        (PeerPosition::Top, "sending") | (PeerPosition::Bottom, "receiving") => "▲",
        (PeerPosition::Left | PeerPosition::Right, _) => "···",
        (PeerPosition::Top | PeerPosition::Bottom, _) => "·",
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
        local_active && control_state != "sending",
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
        border,
        primary,
        muted,
        fg,
        muted_fg,
    );

    let arrow_el = div()
        .text_sm()
        .font_semibold()
        .text_color(if control_state == "idle" { muted_fg } else { primary })
        .child(arrow);

    let diagram = match position {
        PeerPosition::Right => div()
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .child(local_box)
            .child(arrow_el)
            .child(peer_box)
            .into_any_element(),
        PeerPosition::Left => div()
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .child(peer_box)
            .child(arrow_el)
            .child(local_box)
            .into_any_element(),
        PeerPosition::Bottom => div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(local_box)
            .child(arrow_el)
            .child(peer_box)
            .into_any_element(),
        PeerPosition::Top => div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(peer_box)
            .child(arrow_el)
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
                .py_3()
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
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn monitor_box(
    title: &str,
    subtitle: &str,
    highlighted: bool,
    border: gpui_kit::Hsla,
    primary: gpui_kit::Hsla,
    muted: gpui_kit::Hsla,
    fg: gpui_kit::Hsla,
    muted_fg: gpui_kit::Hsla,
) -> impl IntoElement {
    div()
        .w(px(140.0))
        .h(px(74.0))
        .rounded_md()
        .border_2()
        .border_color(if highlighted { primary } else { border })
        .bg(muted)
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_0p5()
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
