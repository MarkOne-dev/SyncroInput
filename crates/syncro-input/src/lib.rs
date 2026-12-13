//! Linux kernel input capture (`evdev`), exclusive grab (`EVIOCGRAB`), and virtual injection (`uinput`).

mod error;
mod hotkey;
mod state;

pub use error::InputError;
pub use hotkey::{Hotkey, HotkeyMatcher, Modifiers};
pub use state::{PressedKeyTracker, from_evdev_event, to_evdev_events};
