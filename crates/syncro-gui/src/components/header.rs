use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::types::NavSection;

/// Renders the top header bar with section info, status indicator, and contextual actions.
///
/// The destructive `Release Control` button is only shown while control is actively
/// being sent or received, keeping the header calm during idle state.
pub fn render_header<T: 'static>(
    section: NavSection,
    daemon_online: bool,
    control_state: &str,
    loading: bool,
    cx: &mut Context<T>,
    on_refresh: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_release: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let theme = cx.theme();
    let border = theme.border;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let is_active_session = daemon_online && control_state != "idle";

    let status_label = if daemon_online {
        format!("Online · {control_state}")
    } else {
        "Offline".to_owned()
    };
    let dot_color = if daemon_online {
        theme.primary
    } else {
        theme.danger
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
                        .border_color(border)
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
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
