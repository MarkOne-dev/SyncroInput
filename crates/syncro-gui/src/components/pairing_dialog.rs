use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div};
use syncro_ipc::PendingPairingInfo;

/// Renders a prominent confirmation card when a remote peer requests SAS pairing.
pub fn render_pairing_prompt<T: 'static>(
    pairing: Option<&PendingPairingInfo>,
    cx: &mut Context<T>,
    on_respond: impl Fn(&mut T, String, bool, &mut Window, &mut Context<T>) + 'static + Clone,
) -> impl IntoElement {
    let Some(pairing) = pairing else {
        return div().into_any_element();
    };

    let theme = cx.theme();
    let border = theme.primary;
    let bg = theme.muted;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let peer_accept = pairing.peer_id.clone();
    let peer_reject = pairing.peer_id.clone();
    let on_accept = on_respond.clone();
    let on_reject = on_respond;

    div()
        .mx_6()
        .mt_4()
        .p_4()
        .rounded_lg()
        .border_2()
        .border_color(border)
        .bg(bg)
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child(format!("Pair with \"{}\"?", pairing.peer_id)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!(
                            "From {} · Confirm this code matches the other screen:",
                            pairing.address
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .text_lg()
                        .font_bold()
                        .text_color(fg)
                        .child(pairing.sas_code.clone()),
                )
                .child(
                    Button::new("pairing-reject")
                        .outline()
                        .small()
                        .label("Reject")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_reject(this, peer_reject.clone(), false, window, cx);
                        })),
                )
                .child(
                    Button::new("pairing-accept")
                        .primary()
                        .small()
                        .label("Confirm & Pair")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_accept(this, peer_accept.clone(), true, window, cx);
                        })),
                ),
        )
        .into_any_element()
}
