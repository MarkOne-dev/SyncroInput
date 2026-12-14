use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
    switch::Switch,
};
use gpui_kit::{Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div};
use syncro_config::AppConfig;

use crate::components::card_container;
use crate::config_form::{new_input, set_input};

/// Form state owned by the Network & Security section.
pub struct NetworkSettingsState {
    pub node_name: Entity<InputState>,
    pub bind_address: Entity<InputState>,
    pub tcp_port: Entity<InputState>,
    pub udp_port: Entity<InputState>,
    pub heartbeat_interval_ms: Entity<InputState>,
    pub heartbeat_timeout_ms: Entity<InputState>,
    pub trust_on_first_use: bool,
}

impl NetworkSettingsState {
    /// Initializes inputs from the provided configuration defaults.
    pub fn new<T: 'static>(config: &AppConfig, window: &mut Window, cx: &mut Context<T>) -> Self {
        Self {
            node_name: new_input(window, cx, "workstation", &config.node_name),
            bind_address: new_input(window, cx, "0.0.0.0", &config.network.bind_address),
            tcp_port: new_input(window, cx, "24800", &config.network.tcp_port.to_string()),
            udp_port: new_input(window, cx, "24801", &config.network.udp_port.to_string()),
            heartbeat_interval_ms: new_input(
                window,
                cx,
                "500",
                &config.network.heartbeat_interval_ms.to_string(),
            ),
            heartbeat_timeout_ms: new_input(
                window,
                cx,
                "2000",
                &config.network.heartbeat_timeout_ms.to_string(),
            ),
            trust_on_first_use: config.security.trust_on_first_use,
        }
    }

    /// Synchronizes input controls with an updated configuration snapshot.
    pub fn apply_config<T: 'static>(
        &mut self,
        config: &AppConfig,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        self.trust_on_first_use = config.security.trust_on_first_use;
        set_input(&self.node_name, &config.node_name, window, cx);
        set_input(&self.bind_address, &config.network.bind_address, window, cx);
        set_input(&self.tcp_port, &config.network.tcp_port.to_string(), window, cx);
        set_input(&self.udp_port, &config.network.udp_port.to_string(), window, cx);
        set_input(
            &self.heartbeat_interval_ms,
            &config.network.heartbeat_interval_ms.to_string(),
            window,
            cx,
        );
        set_input(
            &self.heartbeat_timeout_ms,
            &config.network.heartbeat_timeout_ms.to_string(),
            window,
            cx,
        );
    }

    /// Parses input fields and writes them into `target`.
    pub fn apply_into<T: 'static>(&self, target: &mut AppConfig, cx: &Context<T>) -> Result<(), String> {
        target.node_name = self.node_name.read(cx).value().trim().to_owned();
        target.network.bind_address = self.bind_address.read(cx).value().trim().to_owned();
        target.network.tcp_port = self
            .tcp_port
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| "TCP port must be a number between 1 and 65535.".to_owned())?;
        target.network.udp_port = self
            .udp_port
            .read(cx)
            .value()
            .trim()
            .parse::<u16>()
            .map_err(|_| "UDP port must be a number between 1 and 65535.".to_owned())?;
        target.network.heartbeat_interval_ms = self
            .heartbeat_interval_ms
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .map_err(|_| "Heartbeat interval must be a positive integer (ms).".to_owned())?;
        target.network.heartbeat_timeout_ms = self
            .heartbeat_timeout_ms
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .map_err(|_| "Heartbeat timeout must be a positive integer (ms).".to_owned())?;
        target.security.trust_on_first_use = self.trust_on_first_use;
        Ok(())
    }
}

/// Renders the Network & Security configuration form along with local node identity details.
#[allow(clippy::too_many_arguments)]
pub fn render_network_settings<T: 'static>(
    daemon_online: bool,
    node_name: &str,
    fingerprint: &str,
    socket_path: String,
    state: &NetworkSettingsState,
    cx: &mut Context<T>,
    on_copy_fingerprint: impl Fn(&mut T, String, &mut Context<T>) + 'static,
    on_toggle_tofu: impl Fn(&mut T, bool, &mut Context<T>) + 'static,
    on_save: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    let theme = cx.theme();
    let fg = theme.foreground;
    let muted_fg = theme.muted_foreground;
    let fp_owned = fingerprint.to_owned();
    let fp_for_copy = fp_owned.clone();

    let form_card = card_container(cx).child(
        Form::new()
            .child(
                Field::new()
                    .label("Node Name")
                    .child(Input::new(&state.node_name)),
            )
            .child(
                Field::new()
                    .label("Bind Address")
                    .child(Input::new(&state.bind_address)),
            )
            .child(
                Field::new()
                    .label("TCP Control Port")
                    .child(Input::new(&state.tcp_port)),
            )
            .child(
                Field::new()
                    .label("UDP Motion Port")
                    .child(Input::new(&state.udp_port)),
            )
            .child(
                Field::new()
                    .label("Heartbeat Interval (ms)")
                    .child(Input::new(&state.heartbeat_interval_ms)),
            )
            .child(
                Field::new()
                    .label("Heartbeat Timeout (ms)")
                    .child(Input::new(&state.heartbeat_timeout_ms)),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("tofu-auto-trust")
                        .label("Trust new peers automatically (TOFU)")
                        .checked(state.trust_on_first_use)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            on_toggle_tofu(this, *checked, cx);
                        })),
                ),
            )
            .footer(
                Button::new("save-network-settings")
                    .primary()
                    .label("Save Changes")
                    .disabled(!daemon_online)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        on_save(this, window, cx);
                    })),
            ),
    );

    let identity_card = card_container(cx)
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
                .child(div().text_color(fg).child(node_name.to_owned())),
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
                        .child(div().text_xs().text_color(fg).child(fp_owned))
                        .child(
                            Button::new("copy-fingerprint")
                                .outline()
                                .xsmall()
                                .icon(IconName::Copy)
                                .label("Copy")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    on_copy_fingerprint(this, fp_for_copy.clone(), cx);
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
                .child(div().text_xs().text_color(muted_fg).child(socket_path)),
        );

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(form_card)
        .child(identity_card)
}
