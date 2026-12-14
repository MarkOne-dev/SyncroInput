use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::types::NavSection;

/// Display snapshot for the top header bar.
pub struct HeaderProps<'a> {
    pub section: NavSection,
    pub daemon_online: bool,
    pub control_state: &'a str,
    pub connected_peer: Option<&'a str>,
    pub loading: bool,
}

/// Renders the top header bar with section info, explicit control ownership, and actions.
pub fn render_header<T: 'static>(
    props: HeaderProps<'_>,
    cx: &mut Context<T>,
    on_refresh: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_release: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let section = props.section;
    let daemon_online = props.daemon_online;
    let control_state = props.control_state;
    let connected_peer = props.connected_peer;
    let loading = props.loading;
    let theme = cx.theme();
    let border = theme.border;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let is_active_session = daemon_online && control_state != "idle";
    let is_connected = daemon_online && connected_peer.is_some();
    let green = gpui_kit::hsla(142.0 / 360.0, 0.71, 0.45, 1.0);

    let status_label = if !daemon_online {
        "Offline".to_owned()
    } else if control_state == "sending" {
        match connected_peer {
            Some(peer) => format!("Controlling \"{peer}\""),
            None => "Controlling remote".to_owned(),
        }
    } else if control_state == "receiving" {
        match connected_peer {
            Some(peer) => format!("Controlled by \"{peer}\""),
            None => "Controlled remotely".to_owned(),
        }
    } else {
        match connected_peer {
            Some(peer) => format!("Connected · {peer}"),
            None => "Idle".to_owned(),
        }
    };
    let dot_color = if !daemon_online {
        theme.danger
    } else if is_active_session {
        theme.primary
    } else if is_connected {
        green
    } else {
        theme.muted_foreground
    };
    let pill_border = if is_active_session {
        theme.primary
    } else if is_connected {
        green.opacity(0.6)
    } else {
        border
    };
    let pill_bg = if is_active_session {
        theme.primary.opacity(0.10)
    } else if is_connected {
        green.opacity(0.12)
    } else {
        theme.transparent
    };

    let release_btn = if is_active_session {
        Button::new("header-release")
            .danger()
            .small()
            .label("Release Control")
            .on_click(cx.listener(move |this, _, window, cx| {
                on_release(this, window, cx);
            }))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    div()
        .w_full()
        .px_6()
        .py_4()
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_lg()
                        .font_semibold()
                        .text_color(fg)
                        .child(section.label()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(section.description()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(pill_border)
                        .bg(pill_bg)
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .font_medium()
                        .text_color(fg)
                        .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(dot_color))
                        .child(status_label),
                )
                .child(
                    Button::new("header-refresh")
                        .outline()
                        .small()
                        .label("Refresh")
                        .loading(loading)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_refresh(this, window, cx);
                        })),
                )
                .child(release_btn),
        )
}
