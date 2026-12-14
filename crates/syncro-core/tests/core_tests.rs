//! Integration tests for `syncro-core` state transitions, cooldown, failsafes, and ports.

use std::time::Duration;
use syncro_core::{
    Action, ClipboardBackend, ClipboardPayload, ControlState, EdgeDetector, NoopClipboardBackend,
    NoopEdgeDetector, SessionStateMachine, StateEvent,
};

fn machine() -> SessionStateMachine {
    SessionStateMachine::new(Duration::from_millis(250), Duration::from_millis(2000))
}

#[test]
fn idle_to_sending_optimistically_on_local_switch() {
    let mut sm = machine();
    let t0 = Duration::from_secs(1);

    assert_eq!(sm.state(), ControlState::Idle);
    assert_eq!(
        sm.handle(StateEvent::LocalSwitchHotkey, t0),
        vec![Action::SendSwitchRequest, Action::GrabLocalInput]
    );
    assert_eq!(sm.state(), ControlState::Sending);
    assert!(
        sm.handle(StateEvent::RemoteSwitchAck, t0 + Duration::from_millis(10))
            .is_empty()
    );
    assert_eq!(sm.state(), ControlState::Sending);
}

#[test]
fn idle_to_receiving_on_remote_switch_request() {
    let mut sm = machine();
    let t0 = Duration::from_secs(1);

    assert_eq!(
        sm.handle(StateEvent::RemoteSwitchRequest, t0),
        vec![Action::SendSwitchAck]
    );
    assert_eq!(sm.state(), ControlState::Receiving);
}

#[test]
fn cooldown_prevents_immediate_bounce_after_switch() {
    let mut sm = machine();
    let t0 = Duration::from_secs(1);

    sm.handle(StateEvent::RemoteSwitchAck, t0);
    assert_eq!(sm.state(), ControlState::Sending);

    // Within 250ms cooldown: ignored.
    assert!(
        sm.handle(StateEvent::LocalSwitchHotkey, t0 + Duration::from_millis(100))
            .is_empty()
    );
    assert_eq!(sm.state(), ControlState::Sending);

    // After cooldown: cleanly releases grab.
    assert_eq!(
        sm.handle(StateEvent::LocalSwitchHotkey, t0 + Duration::from_millis(300)),
        vec![Action::UngrabLocalInput, Action::SendReleaseControl]
    );
    assert_eq!(sm.state(), ControlState::Idle);
}

#[test]
fn panic_hotkey_immediately_ungrabs_even_during_cooldown() {
    let mut sm = machine();
    let t0 = Duration::from_secs(1);

    sm.handle(StateEvent::RemoteSwitchAck, t0);
    let actions = sm.handle(StateEvent::PanicHotkey, t0 + Duration::from_millis(10));
    assert_eq!(
        actions,
        vec![Action::UngrabLocalInput, Action::SendReleaseControl]
    );
    assert_eq!(sm.state(), ControlState::Idle);
}

#[test]
fn heartbeat_timeout_releases_stuck_keys_when_receiving() {
    let mut sm = machine();
    let t0 = Duration::from_secs(1);

    sm.handle(StateEvent::RemoteSwitchRequest, t0);
    assert_eq!(sm.state(), ControlState::Receiving);

    // Still alive before timeout.
    assert!(sm.check_heartbeat(t0 + Duration::from_millis(1500)).is_empty());

    // Heartbeat resets timer.
    sm.handle(StateEvent::HeartbeatReceived, t0 + Duration::from_millis(1500));
    assert!(sm.check_heartbeat(t0 + Duration::from_millis(3000)).is_empty());

    // Expired after 2000ms without heartbeat.
    assert_eq!(
        sm.check_heartbeat(t0 + Duration::from_millis(3600)),
        vec![Action::ReleaseAllRemoteKeys]
    );
    assert_eq!(sm.state(), ControlState::Idle);
}

#[test]
fn disconnect_ungrabs_when_sending() {
    let mut sm = machine();
    let t0 = Duration::from_secs(1);

    sm.handle(StateEvent::RemoteSwitchAck, t0);
    assert_eq!(
        sm.handle(StateEvent::Disconnected, t0 + Duration::from_millis(50)),
        vec![Action::UngrabLocalInput]
    );
    assert_eq!(sm.state(), ControlState::Idle);
}

#[test]
fn noop_ports_succeed_without_side_effects() {
    let mut edge = NoopEdgeDetector;
    assert_eq!(edge.poll_edge().expect("noop edge poll should succeed"), None);

    let mut clipboard = NoopClipboardBackend;
    assert_eq!(clipboard.read().expect("noop read should succeed"), None);
    let payload = ClipboardPayload {
        mime_type: "text/plain".to_owned(),
        data: b"sample".to_vec(),
    };
    assert!(clipboard.write(&payload).is_ok());
}
