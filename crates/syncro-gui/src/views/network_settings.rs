use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
    switch::Switch,
};
use gpui_kit::{Context, Entity, IntoElement, ParentElement as _, Window};

use crate::components::card_container;

/// Inputs and state needed to render the Network & Security view.
pub struct NetworkSettingsProps<'a> {
    pub daemon_online: bool,
    pub node_name: &'a Entity<InputState>,
    pub bind_address: &'a Entity<InputState>,
    pub tcp_port: &'a Entity<InputState>,
    pub udp_port: &'a Entity<InputState>,
    pub heartbeat_interval_ms: &'a Entity<InputState>,
    pub heartbeat_timeout_ms: &'a Entity<InputState>,
    pub trust_on_first_use: bool,
}

/// Renders the Network & Security configuration form.
pub fn render_network_settings<T: 'static>(
    props: NetworkSettingsProps<'_>,
    cx: &mut Context<T>,
    on_toggle_tofu: impl Fn(&mut T, bool, &mut Context<T>) + 'static,
    on_save: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    card_container(cx).child(
        Form::new()
            .child(
                Field::new()
                    .label("Node Name")
                    .child(Input::new(props.node_name)),
            )
            .child(
                Field::new()
                    .label("Bind Address")
                    .child(Input::new(props.bind_address)),
            )
            .child(
                Field::new()
                    .label("TCP Control Port")
                    .child(Input::new(props.tcp_port)),
            )
            .child(
                Field::new()
                    .label("UDP Motion Port")
                    .child(Input::new(props.udp_port)),
            )
            .child(
                Field::new()
                    .label("Heartbeat Interval (ms)")
                    .child(Input::new(props.heartbeat_interval_ms)),
            )
            .child(
                Field::new()
                    .label("Heartbeat Timeout (ms)")
                    .child(Input::new(props.heartbeat_timeout_ms)),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("tofu-auto-trust")
                        .label("Trust new peers automatically (TOFU)")
                        .checked(props.trust_on_first_use)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            on_toggle_tofu(this, *checked, cx);
                        })),
                ),
            )
            .footer(
                Button::new("save-network-settings")
                    .primary()
                    .label("Save Changes")
                    .disabled(!props.daemon_online)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        on_save(this, window, cx);
                    })),
            ),
    )
}
