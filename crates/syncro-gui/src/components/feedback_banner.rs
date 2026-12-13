use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, div};

use crate::types::Feedback;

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
