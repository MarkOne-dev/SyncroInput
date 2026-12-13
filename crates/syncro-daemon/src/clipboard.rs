//! Session-level clipboard backend for Wayland and X11.
//!
//! Uses standard command-line clipboard helpers (`wl-copy`/`wl-paste` on
//! Wayland, `xclip` or `xsel` on X11) so `syncrod` stays free of GTK/C library
//! dependencies while working across desktop environments and compositors.

use std::io::Write;
use std::process::{Command, Stdio};

use syncro_core::{ClipboardBackend, ClipboardPayload, CoreError};
use syncro_protocol::MAX_PAYLOAD_LEN;

/// MIME type used for UTF-8 plain-text clipboard synchronization.
pub const TEXT_PLAIN_UTF8: &str = "text/plain;charset=utf-8";

/// Bytes reserved inside a protocol frame for the `ClipboardData` envelope
/// (length prefixes and MIME type string).
const CLIPBOARD_FRAME_OVERHEAD: usize = 256;

/// Returns the effective maximum clipboard payload size in bytes, guaranteed
/// to fit within a single protocol frame even when `configured_max` equals
/// [`MAX_PAYLOAD_LEN`].
pub fn effective_max_bytes(configured_max: usize) -> usize {
    configured_max.min(MAX_PAYLOAD_LEN.saturating_sub(CLIPBOARD_FRAME_OVERHEAD))
}

/// Detected desktop clipboard tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardTool {
    /// Wayland clipboard using `wl-paste` and `wl-copy` (`wl-clipboard`).
    WaylandWlClipboard,
    /// X11 clipboard using `xclip`.
    X11Xclip,
    /// X11 clipboard using `xsel`.
    X11Xsel,
}

impl ClipboardTool {
    /// Human-readable backend identifier used in logs and errors.
    pub const fn name(self) -> &'static str {
        match self {
            Self::WaylandWlClipboard => "wayland-wl-clipboard",
            Self::X11Xclip => "x11-xclip",
            Self::X11Xsel => "x11-xsel",
        }
    }
}

/// Clipboard adapter backed by the detected Wayland or X11 CLI helper.
#[derive(Debug, Clone)]
pub struct SystemClipboardBackend {
    tool: Option<ClipboardTool>,
}

impl SystemClipboardBackend {
    /// Auto-detects the best available clipboard helper for the current session.
    pub fn detect() -> Self {
        let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        let has_x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());

        let tool = if has_wayland && command_exists("wl-paste") && command_exists("wl-copy") {
            Some(ClipboardTool::WaylandWlClipboard)
        } else if has_x11 && command_exists("xclip") {
            Some(ClipboardTool::X11Xclip)
        } else if has_x11 && command_exists("xsel") {
            Some(ClipboardTool::X11Xsel)
        } else {
            None
        };

        Self { tool }
    }

    /// Returns the detected clipboard backend tool, if any.
    pub const fn tool(&self) -> Option<ClipboardTool> {
        self.tool
    }

    /// Returns the backend identifier for logging.
    pub const fn backend_name(&self) -> &'static str {
        match self.tool {
            Some(tool) => tool.name(),
            None => "noop",
        }
    }
}

impl ClipboardBackend for SystemClipboardBackend {
    fn read(&self) -> Result<Option<ClipboardPayload>, CoreError> {
        let Some(tool) = self.tool else {
            return Ok(None);
        };

        let mut cmd = match tool {
            ClipboardTool::WaylandWlClipboard => {
                let mut c = Command::new("wl-paste");
                c.args(["--no-newline", "--type", TEXT_PLAIN_UTF8]);
                c
            }
            ClipboardTool::X11Xclip => {
                let mut c = Command::new("xclip");
                c.args(["-o", "-selection", "clipboard"]);
                c
            }
            ClipboardTool::X11Xsel => {
                let mut c = Command::new("xsel");
                c.args(["--clipboard", "--output"]);
                c
            }
        };

        let output = cmd
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| CoreError::Backend {
                backend: tool.name(),
                message: err.to_string(),
            })?;

        // Non-zero exit is normal when the clipboard is empty or holds a non-text MIME type.
        if !output.status.success() || output.stdout.is_empty() {
            return Ok(None);
        }

        Ok(Some(ClipboardPayload {
            mime_type: TEXT_PLAIN_UTF8.to_owned(),
            data: output.stdout,
        }))
    }

    fn write(&mut self, payload: &ClipboardPayload) -> Result<(), CoreError> {
        let Some(tool) = self.tool else {
            return Ok(());
        };

        // Redirect stdout/stderr to null because wl-copy, xclip, and xsel fork a
        // background owner process to serve selection requests; leaving pipes
        // open would cause wait() to block indefinitely.
        let mut cmd = match tool {
            ClipboardTool::WaylandWlClipboard => {
                let mut c = Command::new("wl-copy");
                c.args(["--type", &payload.mime_type]);
                c
            }
            ClipboardTool::X11Xclip => {
                let mut c = Command::new("xclip");
                c.args(["-i", "-selection", "clipboard"]);
                c
            }
            ClipboardTool::X11Xsel => {
                let mut c = Command::new("xsel");
                c.args(["--clipboard", "--input"]);
                c
            }
        };

        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| CoreError::Backend {
                backend: tool.name(),
                message: err.to_string(),
            })?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(&payload.data)
                .map_err(|err| CoreError::Backend {
                    backend: tool.name(),
                    message: err.to_string(),
                })?;
        }

        let status = child.wait().map_err(|err| CoreError::Backend {
            backend: tool.name(),
            message: err.to_string(),
        })?;
        if !status.success() {
            return Err(CoreError::Backend {
                backend: tool.name(),
                message: format!("exited with status {status}"),
            });
        }

        Ok(())
    }
}

/// Tracks the last synced clipboard payload to prevent echo loops between peers.
#[derive(Debug, Default)]
pub struct ClipboardTracker {
    last_payload: Option<Vec<u8>>,
}

impl ClipboardTracker {
    /// Returns `true` and records `data` if it differs from the last synced value.
    pub fn record_if_changed(&mut self, data: &[u8]) -> bool {
        if self.last_payload.as_deref() == Some(data) {
            return false;
        }
        self.last_payload = Some(data.to_vec());
        true
    }
}

fn command_exists(binary: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(binary).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_max_bytes_clamps_to_frame_limit() {
        assert_eq!(effective_max_bytes(4096), 4096);
        assert!(effective_max_bytes(MAX_PAYLOAD_LEN) < MAX_PAYLOAD_LEN);
        assert_eq!(
            effective_max_bytes(MAX_PAYLOAD_LEN * 2),
            MAX_PAYLOAD_LEN - CLIPBOARD_FRAME_OVERHEAD
        );
    }

    #[test]
    fn tracker_suppresses_duplicate_payloads() {
        let mut tracker = ClipboardTracker::default();
        assert!(tracker.record_if_changed(b"hello"));
        assert!(!tracker.record_if_changed(b"hello"));
        assert!(tracker.record_if_changed(b"world"));
        assert!(!tracker.record_if_changed(b"world"));
        assert!(tracker.record_if_changed(b"hello"));
    }

    #[test]
    fn noop_backend_returns_none_and_accepts_write() {
        let mut backend = SystemClipboardBackend { tool: None };
        assert_eq!(backend.backend_name(), "noop");
        assert!(backend.read().expect("noop read should succeed").is_none());
        let payload = ClipboardPayload {
            mime_type: TEXT_PLAIN_UTF8.to_owned(),
            data: b"sample".to_vec(),
        };
        assert!(backend.write(&payload).is_ok());
    }
}
