use gpui_kit::component::ActiveTheme;
use gpui_kit::{Context, Div, ParentElement as _, Styled as _, div};

/// Returns a themed card container with consistent padding, radius, and border.
pub fn card_container<T: 'static>(cx: &Context<T>) -> Div {
    let border = cx.theme().border;
    div()
        .p_5()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .flex()
        .flex_col()
        .gap_3()
}
