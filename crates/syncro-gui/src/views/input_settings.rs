use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
    switch::Switch,
};
use gpui_kit::{Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div};
use syncro_config::AppConfig;

use crate::components::card_container;
use crate::config_form::{new_input, set_input};

/// Form state owned by the Input & Shortcuts section.
pub struct InputSettingsState {
    pub switch_hotkey: Entity<InputState>,
    pub panic_hotkey: Entity<InputState>,
    pub cooldown_ms: Entity<InputState>,
    pub edge_switch_enabled: bool,
    pub clipboard_enabled: bool,
    pub clipboard_max_bytes: Entity<InputState>,
}

impl InputSettingsState {
    /// Initializes inputs from the provided configuration defaults.
    pub fn new<T: 'static>(config: &AppConfig, window: &mut Window, cx: &mut Context<T>) -> Self {
        Self {
            switch_hotkey: new_input(window, cx, "Ctrl+Alt+S", &config.input.switch_hotkey),
            panic_hotkey: new_input(
                window,
                cx,
                "Ctrl+Alt+Shift+Escape",
                &config.input.panic_hotkey,
            ),
            cooldown_ms: new_input(
                window,
                cx,
                "250",
                &config.input.switch_cooldown_ms.to_string(),
            ),
            edge_switch_enabled: config.input.edge_switch_enabled,
            clipboard_enabled: config.clipboard.enabled,
            clipboard_max_bytes: new_input(
                window,
                cx,
                "1048576",
                &config.clipboard.max_bytes.to_string(),
            ),
        }
    }

    /// Synchronizes input controls with an updated configuration snapshot.
    pub fn apply_config<T: 'static>(
        &mut self,
        config: &AppConfig,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        self.edge_switch_enabled = config.input.edge_switch_enabled;
        self.clipboard_enabled = config.clipboard.enabled;
        set_input(&self.switch_hotkey, &config.input.switch_hotkey, window, cx);
        set_input(&self.panic_hotkey, &config.input.panic_hotkey, window, cx);
        set_input(
            &self.cooldown_ms,
            &config.input.switch_cooldown_ms.to_string(),
            window,
            cx,
        );
        set_input(
            &self.clipboard_max_bytes,
            &config.clipboard.max_bytes.to_string(),
            window,
            cx,
        );
    }

    /// Parses input fields and writes them into `target`.
    pub fn apply_into<T: 'static>(&self, target: &mut AppConfig, cx: &Context<T>) -> Result<(), String> {
        target.input.switch_hotkey = self.switch_hotkey.read(cx).value().trim().to_owned();
        target.input.panic_hotkey = self.panic_hotkey.read(cx).value().trim().to_owned();
        target.input.switch_cooldown_ms = self
            .cooldown_ms
            .read(cx)
            .value()
            .trim()
            .parse::<u64>()
            .map_err(|_| "Switch cooldown must be a non-negative integer (ms).".to_owned())?;
        target.input.edge_switch_enabled = self.edge_switch_enabled;
        target.clipboard.enabled = self.clipboard_enabled;
        target.clipboard.max_bytes = self
            .clipboard_max_bytes
            .read(cx)
            .value()
            .trim()
            .parse::<usize>()
            .map_err(|_| "Clipboard max size must be a positive integer (bytes).".to_owned())?;
        Ok(())
    }

    /// Resets all fields in this section to [`AppConfig::default()`].
    pub fn reset_defaults<T: 'static>(&mut self, window: &mut Window, cx: &mut Context<T>) {
        self.apply_config(&AppConfig::default(), window, cx);
    }
}

/// Renders the Input & Shortcuts configuration form.
pub fn render_input_settings<T: 'static>(
    daemon_online: bool,
    state: &InputSettingsState,
    cx: &mut Context<T>,
    on_toggle_edge_switch: impl Fn(&mut T, bool, &mut Context<T>) + 'static,
    on_toggle_clipboard: impl Fn(&mut T, bool, &mut Context<T>) + 'static,
    on_save: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_reset_defaults: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    card_container(cx).child(
        Form::new()
            .child(
                Field::new()
                    .label("Switch Hotkey")
                    .child(Input::new(&state.switch_hotkey)),
            )
            .child(
                Field::new()
                    .label("Panic Hotkey")
                    .child(Input::new(&state.panic_hotkey)),
            )
            .child(
                Field::new()
                    .label("Switch Cooldown (ms)")
                    .child(Input::new(&state.cooldown_ms)),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("edge-switch-enabled")
                        .label("Switch control at screen edge")
                        .checked(state.edge_switch_enabled)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            on_toggle_edge_switch(this, *checked, cx);
                        })),
                ),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("clipboard-enabled")
                        .label("Enable shared clipboard")
                        .checked(state.clipboard_enabled)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            on_toggle_clipboard(this, *checked, cx);
                        })),
                ),
            )
            .child(
                Field::new()
                    .label("Max Clipboard Size (bytes)")
                    .child(Input::new(&state.clipboard_max_bytes)),
            )
            .footer(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("save-input-settings")
                            .primary()
                            .label("Save Changes")
                            .disabled(!daemon_online)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                on_save(this, window, cx);
                            })),
                    )
                    .child(
                        Button::new("reset-input-defaults")
                            .outline()
                            .label("Reset Defaults")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                on_reset_defaults(this, window, cx);
                            })),
                    ),
            ),
    )
}
