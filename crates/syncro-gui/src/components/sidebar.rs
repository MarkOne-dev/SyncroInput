use gpui_kit::base::{Selectable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, IconName, ThemeMode,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, ElementId, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::types::NavSection;

/// Renders the persistent left navigation sidebar with a bottom theme switcher.
pub fn render_sidebar<T: 'static>(
    active_section: NavSection,
    cx: &mut Context<T>,
    on_select: impl Fn(&mut T, NavSection, &mut Context<T>) + 'static + Copy,
    on_toggle_theme: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let theme = cx.theme();
    let border = theme.border;
    let muted = theme.muted;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let is_dark = theme.mode == ThemeMode::Dark;

    div()
        .w(px(230.0))
        .h_full()
        .flex()
        .flex_col()
        .justify_between()
        .p_3()
        .border_r_1()
        .border_color(border)
        .bg(muted)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .px_2()
                        .py_3()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(fg)
                                .child("SyncroInput"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child("Software KVM Control"),
                        ),
                )
                .children(NavSection::ALL.into_iter().map(|section| {
                    let active = active_section == section;
                    Button::new(ElementId::Name(format!("nav-{}", section.label()).into()))
                        .ghost()
                        .selected(active)
                        .w_full()
                        .justify_start()
                        .icon(section.icon())
                        .label(section.label())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            on_select(this, section, cx);
                        }))
                })),
        )
        .child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(border)
                .child(
                    Button::new("toggle-theme")
                        .ghost()
                        .w_full()
                        .justify_start()
                        .icon(if is_dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        })
                        .label(if is_dark {
                            "Light Mode"
                        } else {
                            "Dark Mode"
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_toggle_theme(this, window, cx);
                        })),
                ),
        )
}
