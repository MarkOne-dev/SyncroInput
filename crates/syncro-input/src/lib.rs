//! Linux kernel input capture (`evdev`), exclusive grab (`EVIOCGRAB`), and virtual injection (`uinput`).

mod error;
mod hotkey;

pub use error::InputError;
pub use hotkey::{Hotkey, HotkeyMatcher, Modifiers};
