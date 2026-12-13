use gpui_kit::component::input::InputState;
use gpui_kit::{AppContext as _, Context, Entity, Window};
use syncro_config::{PeerConfig, PeerPosition};

/// Creates a stateful text input owned by the caller view context.
pub fn new_input<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    placeholder: &str,
    default_value: &str,
) -> Entity<InputState> {
    let placeholder = placeholder.to_owned();
    let default_value = default_value.to_owned();
    cx.new(|cx| {
        let state = InputState::new(window, cx).placeholder(placeholder);
        if default_value.is_empty() {
            state
        } else {
            state.default_value(default_value)
        }
    })
}

/// Replaces the current text of a retained [`InputState`] entity.
pub fn set_input<T: 'static>(
    input: &Entity<InputState>,
    value: &str,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let value = value.to_owned();
    input.update(cx, |state, cx| {
        state.set_value(value, window, cx);
    });
}

/// Parses and validates a new peer entry from raw GUI input strings.
pub fn build_peer(name: &str, address: &str, port: &str) -> Result<PeerConfig, String> {
    let tcp_port = match port.trim().parse::<u16>() {
        Ok(value) if value > 0 => value,
        _ => return Err("Peer TCP port must be a number between 1 and 65535.".to_owned()),
    };
    let name = name.trim().to_owned();
    let address = address.trim().to_owned();
    if name.is_empty() || address.is_empty() {
        return Err("Peer name and IP/hostname are required.".to_owned());
    }
    Ok(PeerConfig {
        name,
        address,
        tcp_port,
        position: PeerPosition::Right,
    })
}
