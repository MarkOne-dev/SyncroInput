use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div, px};
use syncro_ipc::PendingPairingInfo;

/// Renders a prominent centered confirmation card when a remote peer requests SAS pairing.
pub fn render_pairing_prompt<T: 'static>(
    pairing: Option<&PendingPairingInfo>,
    cx: &mut Context<T>,
    on_respond: impl Fn(&mut T, String, bool, &mut Window, &mut Context<T>) + 'static + Clone,
) -> impl IntoElement {
    let Some(pairing) = pairing else {
        return div().into_any_element();
    };

    let theme = cx.theme();
    let primary = theme.primary;
    let bg = theme.muted;
    let card = theme.background;
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let peer_accept = pairing.peer_id.clone();
    let peer_reject = pairing.peer_id.clone();
    let on_accept = on_respond.clone();
    let on_reject = on_respond;

    div()
        .mx_6()
        .mt_4()
        .p_5()
        .rounded_lg()
        .border_2()
        .border_color(primary)
        .bg(bg)
        .shadow_md()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_base()
                        .font_semibold()
                        .text_color(fg)
                        .child(format!("Does this code match on \"{}\"?", pairing.peer_id)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(format!(
                            "Connection from {} · Request expires in 30s",
                            pairing.address
                        )),
                ),
        )
        .child(
            div()
                .px_6()
                .py_2p5()
                .rounded_lg()
                .border_2()
                .border_color(primary.opacity(0.6))
                .bg(card)
                .text_2xl()
                .font_bold()
                .text_color(fg)
                .min_w(px(180.0))
                .flex()
                .items_center()
                .justify_center()
                .child(pairing.sas_code.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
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
                        .label("Codes Match — Pair")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            on_accept(this, peer_accept.clone(), true, window, cx);
                        })),
                ),
        )
        .into_any_element()
}
