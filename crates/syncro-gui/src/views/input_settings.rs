use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    input::{Input, InputState},
    switch::Switch,
};
use gpui_kit::{Context, Entity, IntoElement, ParentElement as _, Styled as _, Window, div};

use crate::components::card_container;

/// Inputs and state needed to render the Input & Shortcuts view.
pub struct InputSettingsProps<'a> {
    pub daemon_online: bool,
    pub switch_hotkey: &'a Entity<InputState>,
    pub panic_hotkey: &'a Entity<InputState>,
    pub cooldown_ms: &'a Entity<InputState>,
    pub clipboard_enabled: bool,
    pub clipboard_max_bytes: &'a Entity<InputState>,
}

/// Renders the Input & Shortcuts configuration form.
pub fn render_input_settings<T: 'static>(
    props: InputSettingsProps<'_>,
    cx: &mut Context<T>,
    on_toggle_clipboard: impl Fn(&mut T, bool, &mut Context<T>) + 'static,
    on_save: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    on_reset_defaults: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl IntoElement {
    card_container(cx).child(
        Form::new()
            .child(
                Field::new()
                    .label("Switch Hotkey")
                    .child(Input::new(props.switch_hotkey)),
            )
            .child(
                Field::new()
                    .label("Panic Hotkey")
                    .child(Input::new(props.panic_hotkey)),
            )
            .child(
                Field::new()
                    .label("Switch Cooldown (ms)")
                    .child(Input::new(props.cooldown_ms)),
            )
            .child(
                Field::new().label_indent(false).child(
                    Switch::new("clipboard-enabled")
                        .label("Enable shared clipboard")
                        .checked(props.clipboard_enabled)
                        .on_change(cx.listener(move |this, checked, _, cx| {
                            on_toggle_clipboard(this, *checked, cx);
                        })),
                ),
            )
            .child(
                Field::new()
                    .label("Max Clipboard Size (bytes)")
                    .child(Input::new(props.clipboard_max_bytes)),
            )
            .footer(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("save-input-settings")
                            .primary()
                            .label("Save Changes")
                            .disabled(!props.daemon_online)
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
