use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, div};

use crate::types::Feedback;
use crate::updater::{CURRENT_VERSION, UpdateInfo};

/// Renders an optional banner notifying the user when a newer GitHub Release is available.
pub fn render_update_banner<T: 'static>(
    update: Option<&UpdateInfo>,
    cx: &mut Context<T>,
    on_open_release: impl Fn(&mut T, String, &mut Context<T>) + 'static,
    on_dismiss: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let Some(update) = update else {
        return div().into_any_element();
    };
    let theme = cx.theme();
    let primary = theme.primary;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let url = update.release_url.clone();
    let message = if update.managed_by_package_manager {
        format!(
            "SyncroInput {} is available (current v{CURRENT_VERSION}) — update via your package manager.",
            update.version
        )
    } else {
        format!(
            "SyncroInput {} is available (current v{CURRENT_VERSION}).",
            update.version
        )
    };

    div()
        .mx_6()
        .mt_3()
        .px_4()
        .py_2p5()
        .rounded_md()
        .border_1()
        .border_color(primary.opacity(0.45))
        .bg(primary.opacity(0.08))
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(fg)
                .child(Icon::new(IconName::ArrowUp).small())
                .child(message),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(if update.managed_by_package_manager {
                    div().text_xs().text_color(muted_fg).into_any_element()
                } else {
                    Button::new("open-update-release")
                        .primary()
                        .xsmall()
                        .label("Open Release")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            on_open_release(this, url.clone(), cx);
                        }))
                        .into_any_element()
                })
                .child(
                    Button::new("dismiss-update")
                        .ghost()
                        .xsmall()
                        .label("Dismiss")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            on_dismiss(this, cx);
                        })),
                ),
        )
        .into_any_element()
}

/// Renders an optional info or error feedback banner with a dismiss button.
pub fn render_feedback_banner<T: 'static>(
    feedback: Option<&Feedback>,
    cx: &mut Context<T>,
    on_dismiss: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let Some(feedback) = feedback else {
        return div().into_any_element();
    };
    let theme = cx.theme();
    let border = theme.border;
    let muted = theme.muted;
    let (text, color, icon) = match feedback {
        Feedback::Info(msg) => (msg.clone(), theme.foreground, IconName::Info),
        Feedback::Error(msg) => (msg.clone(), theme.danger, IconName::TriangleAlert),
    };

    div()
        .mx_6()
        .mt_4()
        .px_4()
        .py_2p5()
        .rounded_md()
        .border_1()
        .border_color(border)
        .bg(muted)
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(color)
                .child(Icon::new(icon).small())
                .child(text),
        )
        .child(
            Button::new("dismiss-feedback")
                .ghost()
                .xsmall()
                .label("Dismiss")
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_dismiss(this, cx);
                })),
        )
        .into_any_element()
}
