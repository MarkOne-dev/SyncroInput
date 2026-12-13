use std::collections::BTreeSet;
use evdev::{EventSummary, KeyCode, RelativeAxisCode, SynchronizationCode};
use syncro_protocol::{InputEvent, KeyState};

/// Linux evdev button code range start (`BTN_MISC` / mouse buttons start at `BTN_LEFT = 0x110`).
const BTN_MOUSE_MIN: u16 = 0x110;
const BTN_MOUSE_MAX: u16 = 0x11F;

/// Tracks currently pressed keyboard keys and mouse buttons so they can be
/// cleanly released on disconnect, heartbeat timeout, or panic key activation.
#[derive(Debug, Default, Clone)]
pub struct PressedKeyTracker {
    keys: BTreeSet<u16>,
    buttons: BTreeSet<u16>,
}

impl PressedKeyTracker {
    /// Creates an empty tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the state transition of a protocol [`InputEvent`].
    pub fn observe(&mut self, event: InputEvent) {
        match event {
            InputEvent::Key { code, state } => match state {
                KeyState::Pressed | KeyState::Repeat => {
                    self.keys.insert(code);
                }
                KeyState::Released => {
                    self.keys.remove(&code);
                }
            },
            InputEvent::MouseButton { code, state } => match state {
                KeyState::Pressed | KeyState::Repeat => {
                    self.buttons.insert(code);
                }
                KeyState::Released => {
                    self.buttons.remove(&code);
                }
            },
            _ => {}
        }
    }

    /// Returns `true` if no keys or buttons are currently tracked as pressed.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_empty()
    }

    /// Drains all tracked pressed keys and buttons, returning synthetic release events
    /// followed by a [`InputEvent::Sync`] barrier when at least one release is emitted.
    pub fn drain_release_events(&mut self) -> Vec<InputEvent> {
        if self.is_empty() {
            return Vec::new();
        }

        let mut events = Vec::with_capacity(self.keys.len() + self.buttons.len() + 1);
        for code in std::mem::take(&mut self.keys) {
            events.push(InputEvent::Key {
                code,
                state: KeyState::Released,
            });
        }
        for code in std::mem::take(&mut self.buttons) {
            events.push(InputEvent::MouseButton {
                code,
                state: KeyState::Released,
            });
        }
        events.push(InputEvent::Sync);
        events
    }
}

/// Converts a kernel [`evdev::InputEvent`] into a protocol [`InputEvent`], if supported.
pub fn from_evdev_event(event: evdev::InputEvent) -> Option<InputEvent> {
    match event.destructure() {
        EventSummary::Key(_, key_code, value) => {
            let state = match value {
                0 => KeyState::Released,
                1 => KeyState::Pressed,
                2 => KeyState::Repeat,
                _ => return None,
            };
            let code = key_code.code();
            if (BTN_MOUSE_MIN..=BTN_MOUSE_MAX).contains(&code) {
                Some(InputEvent::MouseButton { code, state })
            } else {
                Some(InputEvent::Key { code, state })
            }
        }
        EventSummary::RelativeAxis(_, axis, value) => match axis {
            RelativeAxisCode::REL_X => Some(InputEvent::MouseMotion { dx: value, dy: 0 }),
            RelativeAxisCode::REL_Y => Some(InputEvent::MouseMotion { dx: 0, dy: value }),
            RelativeAxisCode::REL_WHEEL => Some(InputEvent::Scroll {
                delta_x: 0,
                delta_y: value,
            }),
            RelativeAxisCode::REL_HWHEEL => Some(InputEvent::Scroll {
                delta_x: value,
                delta_y: 0,
            }),
            RelativeAxisCode::REL_WHEEL_HI_RES => Some(InputEvent::HighResScroll {
                delta_x: 0,
                delta_y: value,
            }),
            RelativeAxisCode::REL_HWHEEL_HI_RES => Some(InputEvent::HighResScroll {
                delta_x: value,
                delta_y: 0,
            }),
            _ => None,
        },
        EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
            Some(InputEvent::Sync)
        }
        _ => None,
    }
}

/// Converts a protocol [`InputEvent`] into one or more kernel [`evdev::InputEvent`] frames.
pub fn to_evdev_events(event: InputEvent) -> Vec<evdev::InputEvent> {
    match event {
        InputEvent::Key { code, state } | InputEvent::MouseButton { code, state } => {
            vec![evdev::InputEvent::new(
                evdev::EventType::KEY.0,
                KeyCode::new(code).code(),
                state as i32,
            )]
        }
        InputEvent::MouseMotion { dx, dy } => {
            let mut out = Vec::with_capacity(2);
            if dx != 0 {
                out.push(evdev::InputEvent::new(
                    evdev::EventType::RELATIVE.0,
                    RelativeAxisCode::REL_X.0,
                    dx,
                ));
            }
            if dy != 0 {
                out.push(evdev::InputEvent::new(
                    evdev::EventType::RELATIVE.0,
                    RelativeAxisCode::REL_Y.0,
                    dy,
                ));
            }
            out
        }
        InputEvent::Scroll { delta_x, delta_y } => {
            let mut out = Vec::with_capacity(2);
            if delta_x != 0 {
                out.push(evdev::InputEvent::new(
                    evdev::EventType::RELATIVE.0,
                    RelativeAxisCode::REL_HWHEEL.0,
                    delta_x,
                ));
            }
            if delta_y != 0 {
                out.push(evdev::InputEvent::new(
                    evdev::EventType::RELATIVE.0,
                    RelativeAxisCode::REL_WHEEL.0,
                    delta_y,
                ));
            }
            out
        }
        InputEvent::HighResScroll { delta_x, delta_y } => {
            let mut out = Vec::with_capacity(2);
            if delta_x != 0 {
                out.push(evdev::InputEvent::new(
                    evdev::EventType::RELATIVE.0,
                    RelativeAxisCode::REL_HWHEEL_HI_RES.0,
                    delta_x,
                ));
            }
            if delta_y != 0 {
                out.push(evdev::InputEvent::new(
                    evdev::EventType::RELATIVE.0,
                    RelativeAxisCode::REL_WHEEL_HI_RES.0,
                    delta_y,
                ));
            }
            out
        }
        InputEvent::Sync => vec![evdev::InputEvent::new(
            evdev::EventType::SYNCHRONIZATION.0,
            SynchronizationCode::SYN_REPORT.0,
            0,
        )],
    }
}
