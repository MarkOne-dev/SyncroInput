//! Symmetric control state machine, failsafes, and extension ports for SyncroInput.

mod error;
mod ports;
mod state;

pub use error::CoreError;
pub use ports::{
    ClipboardBackend, ClipboardPayload, EdgeDetector, NoopClipboardBackend, NoopEdgeDetector,
    ScreenEdge,
};
pub use state::{Action, ControlState, SessionStateMachine, StateEvent};
