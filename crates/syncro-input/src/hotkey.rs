use std::collections::BTreeSet;
use std::str::FromStr;
use evdev::KeyCode;
use syncro_protocol::KeyState;
use crate::error::InputError;

/// Bit-flags representing keyboard modifier groups (either left or right key satisfies each).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// `Ctrl` (`KEY_LEFTCTRL` or `KEY_RIGHTCTRL`).
    pub ctrl: bool,
    /// `Alt` (`KEY_LEFTALT` or `KEY_RIGHTALT`).
    pub alt: bool,
    /// `Shift` (`KEY_LEFTSHIFT` or `KEY_RIGHTSHIFT`).
    pub shift: bool,
    /// `Super`/`Meta` (`KEY_LEFTMETA` or `KEY_RIGHTMETA`).
    pub meta: bool,
}

impl Modifiers {
    fn from_pressed(pressed: &BTreeSet<u16>) -> Self {
        Self {
            ctrl: pressed.contains(&KeyCode::KEY_LEFTCTRL.code())
                || pressed.contains(&KeyCode::KEY_RIGHTCTRL.code()),
            alt: pressed.contains(&KeyCode::KEY_LEFTALT.code())
                || pressed.contains(&KeyCode::KEY_RIGHTALT.code()),
            shift: pressed.contains(&KeyCode::KEY_LEFTSHIFT.code())
                || pressed.contains(&KeyCode::KEY_RIGHTSHIFT.code()),
            meta: pressed.contains(&KeyCode::KEY_LEFTMETA.code())
                || pressed.contains(&KeyCode::KEY_RIGHTMETA.code()),
        }
    }
}

/// Parsed keyboard shortcut consisting of optional modifiers and a primary trigger key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    /// Required modifier state.
    pub modifiers: Modifiers,
    /// Primary Linux `EV_KEY` key code that triggers the shortcut.
    pub trigger_key: u16,
}

impl FromStr for Hotkey {
    type Err = InputError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(InputError::InvalidHotkey {
                raw: raw.to_owned(),
                reason: "hotkey string must not be empty".to_owned(),
            });
        }

        let mut modifiers = Modifiers::default();
        let mut trigger_key: Option<u16> = None;

        for token in trimmed.split('+') {
            let part = token.trim();
            if part.is_empty() {
                return Err(InputError::InvalidHotkey {
                    raw: raw.to_owned(),
                    reason: "empty token between '+' separators".to_owned(),
                });
            }

            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.ctrl = true,
                "alt" => modifiers.alt = true,
                "shift" => modifiers.shift = true,
                "super" | "meta" | "win" => modifiers.meta = true,
                key_name => {
                    if trigger_key.is_some() {
                        return Err(InputError::InvalidHotkey {
                            raw: raw.to_owned(),
                            reason: "multiple non-modifier trigger keys specified".to_owned(),
                        });
                    }
                    let code = parse_key_code(key_name).ok_or_else(|| InputError::InvalidHotkey {
                        raw: raw.to_owned(),
                        reason: format!("unrecognized key name '{part}'"),
                    })?;
                    trigger_key = Some(code.code());
                }
            }
        }

        let trigger_key = trigger_key.ok_or_else(|| InputError::InvalidHotkey {
            raw: raw.to_owned(),
            reason: "hotkey must include a non-modifier trigger key".to_owned(),
        })?;

        Ok(Self {
            modifiers,
            trigger_key,
        })
    }
}

/// Stateful matcher that tracks pressed keys and detects exact [`Hotkey`] activations.
#[derive(Debug, Default)]
pub struct HotkeyMatcher {
    pressed: BTreeSet<u16>,
}

impl HotkeyMatcher {
    /// Creates a new matcher with no keys pressed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates tracked key state and returns `true` if `hotkey` was just triggered.
    ///
    /// Only initial press transitions (`KeyState::Pressed`) trigger a match;
    /// repeats and releases update state without re-firing.
    pub fn observe(&mut self, code: u16, state: KeyState, hotkey: Hotkey) -> bool {
        match state {
            KeyState::Pressed => {
                let was_down = !self.pressed.insert(code);
                if was_down || code != hotkey.trigger_key {
                    return false;
                }
                Modifiers::from_pressed(&self.pressed) == hotkey.modifiers
            }
            KeyState::Repeat => false,
            KeyState::Released => {
                self.pressed.remove(&code);
                false
            }
        }
    }

    /// Updates tracked key state against multiple hotkeys, returning the first matching index.
    pub fn observe_any(&mut self, code: u16, state: KeyState, hotkeys: &[Hotkey]) -> Option<usize> {
        match state {
            KeyState::Pressed => {
                let was_down = !self.pressed.insert(code);
                if was_down {
                    return None;
                }
                let active_mods = Modifiers::from_pressed(&self.pressed);
                hotkeys
                    .iter()
                    .position(|hk| hk.trigger_key == code && hk.modifiers == active_mods)
            }
            KeyState::Repeat => None,
            KeyState::Released => {
                self.pressed.remove(&code);
                None
            }
        }
    }

    /// Clears all tracked key state (for example, after releasing grab).
    pub fn reset(&mut self) {
        self.pressed.clear();
    }
}

fn parse_key_code(name: &str) -> Option<KeyCode> {
    match name {
        "a" => Some(KeyCode::KEY_A),
        "b" => Some(KeyCode::KEY_B),
        "c" => Some(KeyCode::KEY_C),
        "d" => Some(KeyCode::KEY_D),
        "e" => Some(KeyCode::KEY_E),
        "f" => Some(KeyCode::KEY_F),
        "g" => Some(KeyCode::KEY_G),
        "h" => Some(KeyCode::KEY_H),
        "i" => Some(KeyCode::KEY_I),
        "j" => Some(KeyCode::KEY_J),
        "k" => Some(KeyCode::KEY_K),
        "l" => Some(KeyCode::KEY_L),
        "m" => Some(KeyCode::KEY_M),
        "n" => Some(KeyCode::KEY_N),
        "o" => Some(KeyCode::KEY_O),
        "p" => Some(KeyCode::KEY_P),
        "q" => Some(KeyCode::KEY_Q),
        "r" => Some(KeyCode::KEY_R),
        "s" => Some(KeyCode::KEY_S),
        "t" => Some(KeyCode::KEY_T),
        "u" => Some(KeyCode::KEY_U),
        "v" => Some(KeyCode::KEY_V),
        "w" => Some(KeyCode::KEY_W),
        "x" => Some(KeyCode::KEY_X),
        "y" => Some(KeyCode::KEY_Y),
        "z" => Some(KeyCode::KEY_Z),
        "0" => Some(KeyCode::KEY_0),
        "1" => Some(KeyCode::KEY_1),
        "2" => Some(KeyCode::KEY_2),
        "3" => Some(KeyCode::KEY_3),
        "4" => Some(KeyCode::KEY_4),
        "5" => Some(KeyCode::KEY_5),
        "6" => Some(KeyCode::KEY_6),
        "7" => Some(KeyCode::KEY_7),
        "8" => Some(KeyCode::KEY_8),
        "9" => Some(KeyCode::KEY_9),
        "f1" => Some(KeyCode::KEY_F1),
        "f2" => Some(KeyCode::KEY_F2),
        "f3" => Some(KeyCode::KEY_F3),
        "f4" => Some(KeyCode::KEY_F4),
        "f5" => Some(KeyCode::KEY_F5),
        "f6" => Some(KeyCode::KEY_F6),
        "f7" => Some(KeyCode::KEY_F7),
        "f8" => Some(KeyCode::KEY_F8),
        "f9" => Some(KeyCode::KEY_F9),
        "f10" => Some(KeyCode::KEY_F10),
        "f11" => Some(KeyCode::KEY_F11),
        "f12" => Some(KeyCode::KEY_F12),
        "escape" | "esc" => Some(KeyCode::KEY_ESC),
        "tab" => Some(KeyCode::KEY_TAB),
        "space" => Some(KeyCode::KEY_SPACE),
        "enter" | "return" => Some(KeyCode::KEY_ENTER),
        "backspace" => Some(KeyCode::KEY_BACKSPACE),
        "delete" | "del" => Some(KeyCode::KEY_DELETE),
        "insert" | "ins" => Some(KeyCode::KEY_INSERT),
        "home" => Some(KeyCode::KEY_HOME),
        "end" => Some(KeyCode::KEY_END),
        "pageup" => Some(KeyCode::KEY_PAGEUP),
        "pagedown" => Some(KeyCode::KEY_PAGEDOWN),
        "up" => Some(KeyCode::KEY_UP),
        "down" => Some(KeyCode::KEY_DOWN),
        "left" => Some(KeyCode::KEY_LEFT),
        "right" => Some(KeyCode::KEY_RIGHT),
        "grave" | "backtick" => Some(KeyCode::KEY_GRAVE),
        "minus" => Some(KeyCode::KEY_MINUS),
        "equal" => Some(KeyCode::KEY_EQUAL),
        "backslash" => Some(KeyCode::KEY_BACKSLASH),
        "semicolon" => Some(KeyCode::KEY_SEMICOLON),
        _ => None,
    }
}
