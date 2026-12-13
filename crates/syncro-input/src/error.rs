use std::path::PathBuf;
use thiserror::Error;

/// Errors returned by input discovery, hotkey parsing, capture, or virtual injection.
#[derive(Debug, Error)]
pub enum InputError {
    /// Failed to parse a hotkey specification string.
    #[error("invalid hotkey '{raw}': {reason}")]
    InvalidHotkey {
        /// Raw hotkey string provided by configuration.
        raw: String,
        /// Human-readable reason parsing failed.
        reason: String,
    },
    /// OS I/O error while accessing `/dev/input/*` or `/dev/uinput`.
    #[error("input I/O error on '{path}': {source}")]
    Io {
        /// Device path or subsystem label.
        path: PathBuf,
        /// Underlying OS error.
        source: std::io::Error,
    },
    /// Permission denied when opening an `evdev` node or `/dev/uinput`.
    #[error("permission denied accessing '{path}' (ensure user is in 'input' group and udev rules are installed)")]
    PermissionDenied {
        /// Device path that denied access.
        path: PathBuf,
    },
    /// Failed to create or emit events through the virtual `uinput` device.
    #[error("virtual device error: {0}")]
    VirtualDevice(std::io::Error),
}
