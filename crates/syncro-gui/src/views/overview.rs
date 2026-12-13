use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
};
use gpui_kit::{Context, IntoElement, ParentElement as _, Styled as _, Window, div};

use crate::components::card_container;

/// Data needed to render the Overview dashboard view.
pub struct OverviewProps<'a> {
    pub node_name: &'a str,
    pub fingerprint: &'a str,
    pub socket_path: String,
    pub connected_peer: Option<&'a str>,
    pub daemon_online: bool,
}

/// Renders the Overview view with local identity, fingerprint copy, and quick controls.
pub fn render_overview<T: 'static>(
    props: OverviewProps<'_>,
    cx: &mut Context<T>,
    on_copy_fingerprint: impl Fn(&mut T, String, &mut Context<T>) + 'static,
    on_switch_control: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_manage_peers: impl Fn(&mut T, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let peer_text = props
        .connected_peer
        .unwrap_or("No active peer connected")
        .to_owned();
    let fingerprint = props.fingerprint.to_owned();
    let fingerprint_for_copy = fingerprint.clone();

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            card_container(cx)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("Local Node Identity"),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_sm()
                        .child(div().text_color(muted_fg).child("Node Name"))
                        .child(div().text_color(fg).child(props.node_name.to_owned())),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .child(div().text_color(muted_fg).child("SHA-256 Fingerprint"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_xs().text_color(fg).child(fingerprint))
                                .child(
                                    Button::new("copy-fingerprint")
                                        .outline()
                                        .xsmall()
                                        .icon(IconName::Copy)
                                        .label("Copy")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            on_copy_fingerprint(
                                                this,
                                                fingerprint_for_copy.clone(),
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_sm()
                        .child(div().text_color(muted_fg).child("IPC Socket"))
                        .child(div().text_xs().text_color(muted_fg).child(props.socket_path)),
                ),
        )
        .child(
            card_container(cx)
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(fg)
                        .child("Session Control"),
                )
                .child(div().text_sm().text_color(muted_fg).child(peer_text))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("overview-switch")
                                .primary()
                                .label("Switch Control")
                                .disabled(!props.daemon_online)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    on_switch_control(this, window, cx);
                                })),
                        )
                        .child(
                            Button::new("overview-configure-peers")
                                .outline()
                                .label("Manage Peers")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    on_manage_peers(this, cx);
                                })),
                        ),
                ),
        )
}
