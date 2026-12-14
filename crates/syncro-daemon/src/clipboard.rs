//! Session-level clipboard backend for Wayland and X11 supporting text and images.
//!
//! Uses standard command-line clipboard helpers (`wl-copy`/`wl-paste` on
//! Wayland, `xclip` or `xsel` on X11) so `syncrod` stays free of GTK/C library
//! dependencies while working across desktop environments and compositors.

use std::io::Write;
use std::process::{Command, Stdio};

use syncro_core::{ClipboardBackend, ClipboardPayload, CoreError};

use crate::wayland_edge::discover_wayland_display;

/// MIME type used for UTF-8 plain-text clipboard synchronization.
pub const TEXT_PLAIN_UTF8: &str = "text/plain;charset=utf-8";

/// Maximum chunk size (64 KiB) used when streaming large clipboard payloads
/// such as PNG/JPEG/WebP images over TCP without stalling discrete input frames.
pub const CLIPBOARD_CHUNK_SIZE: usize = 64 * 1024;

/// Hard upper bound (64 MiB) for reassembled clipboard payloads.
const HARD_MAX_CLIPBOARD_BYTES: usize = 64 * 1024 * 1024;

/// Supported MIME types ordered by preference when multiple targets exist.
const SUPPORTED_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/webp",
    TEXT_PLAIN_UTF8,
    "text/plain",
];

/// Returns the effective maximum clipboard payload size in bytes, capped at a
/// safe hard ceiling while allowing multi-megabyte chunked images.
pub fn effective_max_bytes(configured_max: usize) -> usize {
    configured_max.min(HARD_MAX_CLIPBOARD_BYTES)
}

/// Picks the highest-priority supported MIME type from a newline-separated target list.
pub fn select_preferred_mime(targets_output: &str) -> Option<&'static str> {
    let available: Vec<&str> = targets_output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    SUPPORTED_MIMES
        .iter()
        .copied()
        .find(|candidate| available.contains(candidate))
}

/// Detected desktop clipboard tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardTool {
    /// Wayland clipboard using `wl-paste` and `wl-copy` (`wl-clipboard`).
    WaylandWlClipboard,
    /// X11 clipboard using `xclip`.
    X11Xclip,
    /// X11 clipboard using `xsel` (plain text only).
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
    wayland_display: Option<String>,
}

impl SystemClipboardBackend {
    /// Auto-detects the best available clipboard helper for the current session.
    pub fn detect() -> Self {
        let wayland_display = discover_wayland_display();
        let has_wayland = wayland_display.is_some();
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

        Self {
            tool,
            wayland_display,
        }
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

    fn detect_mime(&self) -> Option<&'static str> {
        let tool = self.tool?;
        let mut cmd = match tool {
            ClipboardTool::WaylandWlClipboard => {
                let mut c = Command::new("wl-paste");
                if let Some(disp) = &self.wayland_display {
                    c.env("WAYLAND_DISPLAY", disp);
                }
                c.arg("--list-types");
                c
            }
            ClipboardTool::X11Xclip => {
                let mut c = Command::new("xclip");
                c.args(["-o", "-selection", "clipboard", "-t", "TARGETS"]);
                c
            }
            ClipboardTool::X11Xsel => return Some(TEXT_PLAIN_UTF8),
        };

        let output = cmd
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let listing = String::from_utf8_lossy(&output.stdout);
        select_preferred_mime(&listing)
    }
}

impl ClipboardBackend for SystemClipboardBackend {
    fn read(&self) -> Result<Option<ClipboardPayload>, CoreError> {
        let Some(tool) = self.tool else {
            return Ok(None);
        };
        let Some(mime_type) = self.detect_mime() else {
            return Ok(None);
        };
        let is_text = mime_type.starts_with("text/");

        let mut cmd = match tool {
            ClipboardTool::WaylandWlClipboard => {
                let mut c = Command::new("wl-paste");
                if let Some(disp) = &self.wayland_display {
                    c.env("WAYLAND_DISPLAY", disp);
                }
                if is_text {
                    c.arg("--no-newline");
                }
                c.args(["--type", mime_type]);
                c
            }
            ClipboardTool::X11Xclip => {
                let mut c = Command::new("xclip");
                c.args(["-o", "-selection", "clipboard", "-t", mime_type]);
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

        // Non-zero exit is normal when the clipboard is empty or holds an unsupported MIME type.
        if !output.status.success() || output.stdout.is_empty() {
            return Ok(None);
        }

        Ok(Some(ClipboardPayload {
            mime_type: mime_type.to_owned(),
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
                if let Some(disp) = &self.wayland_display {
                    c.env("WAYLAND_DISPLAY", disp);
                }
                c.args(["--type", &payload.mime_type]);
                c
            }
            ClipboardTool::X11Xclip => {
                let mut c = Command::new("xclip");
                c.args(["-i", "-selection", "clipboard", "-t", &payload.mime_type]);
                c
            }
            ClipboardTool::X11Xsel => {
                if !payload.mime_type.starts_with("text/") {
                    return Ok(());
                }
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

/// Reassembles incoming [`syncro_protocol::Message::ClipboardChunk`] frames.
#[derive(Debug, Default)]
pub struct ClipboardReassembler {
    active_id: Option<u32>,
    mime_type: String,
    buffer: Vec<u8>,
    received: usize,
}

impl ClipboardReassembler {
    /// Appends a chunk and returns the complete [`ClipboardPayload`] once all bytes arrive.
    pub fn push_chunk(
        &mut self,
        transfer_id: u32,
        offset: u32,
        total_len: u32,
        mime_type: &str,
        data: &[u8],
        max_bytes: usize,
    ) -> Option<ClipboardPayload> {
        let total = total_len as usize;
        let off = offset as usize;
        if total == 0 || total > max_bytes || off.saturating_add(data.len()) > total {
            return None;
        }

        if self.active_id != Some(transfer_id) {
            self.active_id = Some(transfer_id);
            self.mime_type = mime_type.to_owned();
            self.buffer = vec![0u8; total];
            self.received = 0;
        }

        if self.buffer.len() != total {
            return None;
        }

        self.buffer[off..off + data.len()].copy_from_slice(data);
        self.received = self.received.saturating_add(data.len());

        if self.received >= total {
            self.active_id = None;
            let complete = ClipboardPayload {
                mime_type: std::mem::take(&mut self.mime_type),
                data: std::mem::take(&mut self.buffer),
            };
            self.received = 0;
            Some(complete)
        } else {
            None
        }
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
    fn effective_max_bytes_clamps_to_hard_ceiling() {
        assert_eq!(effective_max_bytes(4096), 4096);
        assert_eq!(effective_max_bytes(16 * 1024 * 1024), 16 * 1024 * 1024);
        assert_eq!(
            effective_max_bytes(HARD_MAX_CLIPBOARD_BYTES * 2),
            HARD_MAX_CLIPBOARD_BYTES
        );
    }

    #[test]
    fn selects_image_mime_over_plain_text() {
        let targets = "text/plain;charset=utf-8\nimage/png\ntext/html\n";
        assert_eq!(select_preferred_mime(targets), Some("image/png"));
        assert_eq!(
            select_preferred_mime("text/plain;charset=utf-8\n"),
            Some(TEXT_PLAIN_UTF8)
        );
        assert_eq!(select_preferred_mime("application/octet-stream\n"), None);
    }

    #[test]
    fn reassembles_chunked_image_payload() {
        let mut r = ClipboardReassembler::default();
        assert!(r.push_chunk(7, 0, 10, "image/png", b"1234", 100).is_none());
        let done = r
            .push_chunk(7, 4, 10, "image/png", b"567890", 100)
            .expect("transfer should complete");
        assert_eq!(done.mime_type, "image/png");
        assert_eq!(done.data, b"1234567890");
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
        let mut backend = SystemClipboardBackend {
            tool: None,
            wayland_display: None,
        };
        assert_eq!(backend.backend_name(), "noop");
        assert!(backend.read().expect("noop read should succeed").is_none());
        let payload = ClipboardPayload {
            mime_type: TEXT_PLAIN_UTF8.to_owned(),
            data: b"sample".to_vec(),
        };
        assert!(backend.write(&payload).is_ok());
    }
}
