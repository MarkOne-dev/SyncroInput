use std::path::{Path, PathBuf};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, Device, KeyCode, RelativeAxisCode};
use syncro_protocol::InputEvent;
use crate::error::InputError;
use crate::state::{PressedKeyTracker, to_evdev_events};

/// Name prefix applied to SyncroInput virtual `uinput` devices.
///
/// Any `evdev` node starting with this prefix is skipped during discovery to
/// prevent self-capture feedback loops.
pub const VIRTUAL_DEVICE_PREFIX: &str = "SyncroInput Virtual";

/// Default name assigned to the virtual keyboard + mouse `uinput` device.
pub const VIRTUAL_INPUT_NAME: &str = "SyncroInput Virtual Keyboard & Mouse";

/// Classification of a physical Linux input device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    /// Device exposes keyboard keys.
    Keyboard,
    /// Device exposes relative pointer axes and/or mouse buttons.
    Mouse,
    /// Composite device exposing both keyboard and mouse capabilities.
    KeyboardAndMouse,
}

/// Metadata for a discovered physical input device suitable for capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    /// Filesystem path under `/dev/input/event*`.
    pub path: PathBuf,
    /// Kernel-reported device name.
    pub name: String,
    /// Classified device kind.
    pub kind: DeviceKind,
}

/// Returns `true` when `name` identifies one of SyncroInput's own virtual devices.
pub fn is_virtual_device_name(name: &str) -> bool {
    name.starts_with(VIRTUAL_DEVICE_PREFIX)
}

/// Discovers physical keyboard and mouse devices via `evdev::enumerate()`.
///
/// Virtual devices created by SyncroInput are excluded automatically.
pub fn discover_input_devices() -> Vec<DiscoveredDevice> {
    let mut devices = Vec::new();
    for (path, device) in evdev::enumerate() {
        let name = device.name().unwrap_or("unknown").to_owned();
        if is_virtual_device_name(&name) {
            continue;
        }
        if let Some(kind) = classify_device(&device) {
            devices.push(DiscoveredDevice { path, name, kind });
        }
    }
    devices
}

/// Opens an `evdev` device node, mapping permission errors explicitly.
pub fn open_device(path: &Path) -> Result<Device, InputError> {
    Device::open(path).map_err(|source| map_io_error(path, source))
}

/// Classifies an `evdev` device by checking supported key and relative-axis capabilities.
fn classify_device(device: &Device) -> Option<DeviceKind> {
    let has_keyboard = device.supported_keys().is_some_and(|keys| {
        keys.contains(KeyCode::KEY_A)
            && keys.contains(KeyCode::KEY_ENTER)
            && keys.contains(KeyCode::KEY_SPACE)
    });

    let has_rel_xy = device.supported_relative_axes().is_some_and(|axes| {
        axes.contains(RelativeAxisCode::REL_X) && axes.contains(RelativeAxisCode::REL_Y)
    });
    let has_mouse_btn = device
        .supported_keys()
        .is_some_and(|keys| keys.contains(KeyCode::BTN_LEFT));
    let has_mouse = has_rel_xy && has_mouse_btn;

    match (has_keyboard, has_mouse) {
        (true, true) => Some(DeviceKind::KeyboardAndMouse),
        (true, false) => Some(DeviceKind::Keyboard),
        (false, true) => Some(DeviceKind::Mouse),
        (false, false) => None,
    }
}

/// Virtual keyboard + mouse device backed by Linux `/dev/uinput`.
///
/// Tracks pressed keys and buttons internally so [`Self::release_all`] can
/// synthesize clean releases on disconnect or timeout.
pub struct VirtualInputDevice {
    device: VirtualDevice,
    tracker: PressedKeyTracker,
}

impl VirtualInputDevice {
    /// Creates a new composite virtual keyboard and mouse device via `/dev/uinput`.
    pub fn create() -> Result<Self, InputError> {
        let mut keys = AttributeSet::<KeyCode>::new();
        // Register standard keyboard key range (KEY_ESC..=KEY_MICMUTE).
        for code in 1u16..=248u16 {
            keys.insert(KeyCode::new(code));
        }
        // Register standard mouse buttons (BTN_LEFT..=BTN_TASK).
        for code in 0x110u16..=0x117u16 {
            keys.insert(KeyCode::new(code));
        }

        let mut rel_axes = AttributeSet::<RelativeAxisCode>::new();
        rel_axes.insert(RelativeAxisCode::REL_X);
        rel_axes.insert(RelativeAxisCode::REL_Y);
        rel_axes.insert(RelativeAxisCode::REL_WHEEL);
        rel_axes.insert(RelativeAxisCode::REL_HWHEEL);
        rel_axes.insert(RelativeAxisCode::REL_WHEEL_HI_RES);
        rel_axes.insert(RelativeAxisCode::REL_HWHEEL_HI_RES);

        let device = VirtualDevice::builder()
            .map_err(InputError::VirtualDevice)?
            .name(VIRTUAL_INPUT_NAME)
            .with_keys(&keys)
            .map_err(InputError::VirtualDevice)?
            .with_relative_axes(&rel_axes)
            .map_err(InputError::VirtualDevice)?
            .build()
            .map_err(InputError::VirtualDevice)?;

        Ok(Self {
            device,
            tracker: PressedKeyTracker::new(),
        })
    }

    /// Injects a single protocol [`InputEvent`] into the virtual kernel device.
    pub fn inject(&mut self, event: InputEvent) -> Result<(), InputError> {
        self.tracker.observe(event);
        let raw_events = to_evdev_events(event);
        if raw_events.is_empty() {
            return Ok(());
        }
        self.device
            .emit(&raw_events)
            .map_err(InputError::VirtualDevice)
    }

    /// Releases every key and mouse button currently tracked as pressed.
    pub fn release_all(&mut self) -> Result<(), InputError> {
        let releases = self.tracker.drain_release_events();
        for event in releases {
            let raw_events = to_evdev_events(event);
            if !raw_events.is_empty() {
                self.device
                    .emit(&raw_events)
                    .map_err(InputError::VirtualDevice)?;
            }
        }
        Ok(())
    }
}

fn map_io_error(path: &Path, source: std::io::Error) -> InputError {
    if source.kind() == std::io::ErrorKind::PermissionDenied {
        InputError::PermissionDenied {
            path: path.to_path_buf(),
        }
    } else {
        InputError::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}
