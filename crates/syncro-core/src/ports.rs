use crate::error::CoreError;

/// Logical screen edge crossed by the pointer when edge-switching is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenEdge {
    /// Left boundary of the virtual desktop layout.
    Left,
    /// Right boundary of the virtual desktop layout.
    Right,
    /// Top boundary of the virtual desktop layout.
    Top,
    /// Bottom boundary of the virtual desktop layout.
    Bottom,
}

/// Extension port for optional compositor-specific screen-edge detection backends.
///
/// The MVP relies on universal hotkey switching, while X11/Wayland session agents
/// can implement this trait without modifying core daemon logic.
pub trait EdgeDetector: Send {
    /// Checks whether the pointer crossed a screen boundary since the previous poll.
    fn poll_edge(&mut self) -> Result<Option<ScreenEdge>, CoreError>;
}

/// Clipboard content transferred between paired peers via the reliable TCP channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardPayload {
    /// MIME type describing `data` (e.g., `text/plain;charset=utf-8`).
    pub mime_type: String,
    /// Raw clipboard payload bytes.
    pub data: Vec<u8>,
}

/// Extension port for session-level clipboard synchronization backends (X11/Wayland).
pub trait ClipboardBackend: Send {
    /// Reads the current local clipboard entry, if available.
    fn read(&self) -> Result<Option<ClipboardPayload>, CoreError>;

    /// Writes `payload` into the local clipboard.
    fn write(&mut self, payload: &ClipboardPayload) -> Result<(), CoreError>;
}

/// Default no-op [`EdgeDetector`] used when only hotkey switching is active.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEdgeDetector;

impl EdgeDetector for NoopEdgeDetector {
    fn poll_edge(&mut self) -> Result<Option<ScreenEdge>, CoreError> {
        Ok(None)
    }
}

/// Default no-op [`ClipboardBackend`] used in headless or daemon-only mode.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopClipboardBackend;

impl ClipboardBackend for NoopClipboardBackend {
    fn read(&self) -> Result<Option<ClipboardPayload>, CoreError> {
        Ok(None)
    }

    fn write(&mut self, _payload: &ClipboardPayload) -> Result<(), CoreError> {
        Ok(())
    }
}
