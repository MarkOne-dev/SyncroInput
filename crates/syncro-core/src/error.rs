use thiserror::Error;

/// Errors returned by optional edge-detection or clipboard backend adapters.
#[derive(Debug, Error)]
pub enum CoreError {
    /// An external backend adapter failed to perform its operation.
    #[error("backend '{backend}' failed: {message}")]
    Backend {
        /// Adapter identifier (e.g., `wayland-clipboard`, `x11-edge`).
        backend: &'static str,
        /// Human-readable error message.
        message: String,
    },
}
