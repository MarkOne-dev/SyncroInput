//! Symmetric control state machine, failsafes, and extension ports for SyncroInput.

mod error;
mod state;

pub use error::CoreError;
pub use state::{Action, ControlState, SessionStateMachine, StateEvent};
