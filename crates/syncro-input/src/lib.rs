//! Linux kernel input capture (`evdev`), exclusive grab (`EVIOCGRAB`), and virtual injection (`uinput`).

mod device;
mod error;
mod hotkey;
mod state;

pub use evdev::Device;
pub use device::{
    DeviceKind, DiscoveredDevice, VIRTUAL_DEVICE_PREFIX, VIRTUAL_INPUT_NAME, VirtualInputDevice,
    discover_input_devices, is_virtual_device_name, open_device,
};
pub use error::InputError;
pub use hotkey::{Hotkey, HotkeyMatcher, Modifiers};
pub use state::{PressedKeyTracker, from_evdev_event, to_evdev_events};
