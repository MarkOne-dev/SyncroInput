use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div};

use crate::types::NavSection;

/// Renders the top header bar with current section metadata, daemon status, and quick actions.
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
    let status_label = if daemon_online {
        format!("Daemon Online · {control_state}")
    } else {
        "Daemon Offline".to_owned()
    };
    let status_color = if daemon_online {
        theme.primary
    } else {
        theme.danger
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
                        .text_xs()
                        .text_color(status_color)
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
                .child(
                    Button::new("header-release")
                        .danger()
                        .small()
                        .label("Release Control")
                        .disabled(!daemon_online)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_release(this, window, cx);
                        })),
                ),
        )
}
