use std::time::Duration;

/// Symmetric role state of the local SyncroInput node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlState {
    /// Neither peer is actively hijacking input; local devices behave normally.
    Idle,
    /// Local input is exclusively grabbed (`EVIOCGRAB`) and forwarded to the remote peer.
    Sending,
    /// Local virtual `uinput` device is receiving and injecting events from the remote peer.
    Receiving,
}

/// Inputs driving transitions of [`SessionStateMachine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateEvent {
    /// User pressed the configured switch hotkey locally.
    LocalSwitchHotkey,
    /// User pressed the local emergency panic hotkey.
    PanicHotkey,
    /// Remote peer requested to hand over input control.
    RemoteSwitchRequest,
    /// Remote peer acknowledged our switch request.
    RemoteSwitchAck,
    /// Remote peer released input control back to us.
    RemoteRelease,
    /// Valid heartbeat frame was received from the remote peer.
    HeartbeatReceived,
    /// Active peer connection dropped or closed.
    Disconnected,
}

/// Side-effect commands emitted by [`SessionStateMachine`] for the runtime to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Apply exclusive `EVIOCGRAB` to local input devices.
    GrabLocalInput,
    /// Release `EVIOCGRAB` on local input devices.
    UngrabLocalInput,
    /// Inject synthetic release events for all stuck virtual keys and buttons.
    ReleaseAllRemoteKeys,
    /// Send `Message::SwitchRequest` to the remote peer.
    SendSwitchRequest,
    /// Send `Message::SwitchAck` to the remote peer.
    SendSwitchAck,
    /// Send `Message::ReleaseControl` to the remote peer.
    SendReleaseControl,
}

/// Deterministic state machine coordinating symmetric control handoff and failsafes.
#[derive(Debug)]
pub struct SessionStateMachine {
    state: ControlState,
    switch_cooldown: Duration,
    heartbeat_timeout: Duration,
    last_switch_at: Option<Duration>,
    last_heartbeat_at: Option<Duration>,
}

impl SessionStateMachine {
    /// Creates a new state machine starting in [`ControlState::Idle`].
    pub const fn new(switch_cooldown: Duration, heartbeat_timeout: Duration) -> Self {
        Self {
            state: ControlState::Idle,
            switch_cooldown,
            heartbeat_timeout,
            last_switch_at: None,
            last_heartbeat_at: None,
        }
    }

    /// Returns the current [`ControlState`].
    pub const fn state(&self) -> ControlState {
        self.state
    }

    /// Processes a [`StateEvent`] at monotonic timestamp `now` and returns actions to execute.
    pub fn handle(&mut self, event: StateEvent, now: Duration) -> Vec<Action> {
        match event {
            StateEvent::HeartbeatReceived => {
                self.last_heartbeat_at = Some(now);
                Vec::new()
            }
            StateEvent::PanicHotkey => self.force_idle(true),
            StateEvent::Disconnected => self.force_idle(false),
            StateEvent::LocalSwitchHotkey => self.handle_local_switch(now),
            StateEvent::RemoteSwitchRequest => self.handle_remote_switch_request(now),
            StateEvent::RemoteSwitchAck => self.handle_remote_switch_ack(now),
            StateEvent::RemoteRelease => self.handle_remote_release(now),
        }
    }

    /// Checks whether the heartbeat timeout has expired at `now`.
    ///
    /// When expired while in `Sending` or `Receiving`, transitions immediately to
    /// [`ControlState::Idle`] and emits the corresponding failsafe actions.
    pub fn check_heartbeat(&mut self, now: Duration) -> Vec<Action> {
        if self.state == ControlState::Idle {
            return Vec::new();
        }
        let Some(last_seen) = self.last_heartbeat_at else {
            return Vec::new();
        };
        if now.saturating_sub(last_seen) >= self.heartbeat_timeout {
            self.force_idle(false)
        } else {
            Vec::new()
        }
    }

    fn is_in_cooldown(&self, now: Duration) -> bool {
        self.last_switch_at
            .is_some_and(|last| now.saturating_sub(last) < self.switch_cooldown)
    }

    fn handle_local_switch(&mut self, now: Duration) -> Vec<Action> {
        if self.is_in_cooldown(now) {
            return Vec::new();
        }
        match self.state {
            ControlState::Idle => {
                // Optimistically grab and start streaming immediately instead of stalling
                // for a TCP SwitchAck round-trip over Wi-Fi.
                self.state = ControlState::Sending;
                self.last_switch_at = Some(now);
                self.last_heartbeat_at = Some(now);
                vec![Action::SendSwitchRequest, Action::GrabLocalInput]
            }
            ControlState::Sending => {
                self.state = ControlState::Idle;
                self.last_switch_at = Some(now);
                vec![Action::UngrabLocalInput, Action::SendReleaseControl]
            }
            ControlState::Receiving => {
                self.state = ControlState::Idle;
                self.last_switch_at = Some(now);
                vec![Action::ReleaseAllRemoteKeys, Action::SendReleaseControl]
            }
        }
    }

    fn handle_remote_switch_request(&mut self, now: Duration) -> Vec<Action> {
        if self.state != ControlState::Idle || self.is_in_cooldown(now) {
            return Vec::new();
        }
        self.state = ControlState::Receiving;
        self.last_switch_at = Some(now);
        self.last_heartbeat_at = Some(now);
        vec![Action::SendSwitchAck]
    }

    fn handle_remote_switch_ack(&mut self, now: Duration) -> Vec<Action> {
        if self.state == ControlState::Sending {
            self.last_heartbeat_at = Some(now);
            return Vec::new();
        }
        if self.state != ControlState::Idle {
            return Vec::new();
        }
        self.state = ControlState::Sending;
        self.last_switch_at = Some(now);
        self.last_heartbeat_at = Some(now);
        vec![Action::GrabLocalInput]
    }

    fn handle_remote_release(&mut self, now: Duration) -> Vec<Action> {
        match self.state {
            ControlState::Idle => Vec::new(),
            ControlState::Sending => {
                self.state = ControlState::Idle;
                self.last_switch_at = Some(now);
                vec![Action::UngrabLocalInput]
            }
            ControlState::Receiving => {
                self.state = ControlState::Idle;
                self.last_switch_at = Some(now);
                vec![Action::ReleaseAllRemoteKeys]
            }
        }
    }

    fn force_idle(&mut self, notify_peer: bool) -> Vec<Action> {
        let mut actions = Vec::new();
        match self.state {
            ControlState::Idle => {}
            ControlState::Sending => {
                actions.push(Action::UngrabLocalInput);
                if notify_peer {
                    actions.push(Action::SendReleaseControl);
                }
            }
            ControlState::Receiving => {
                actions.push(Action::ReleaseAllRemoteKeys);
                if notify_peer {
                    actions.push(Action::SendReleaseControl);
                }
            }
        }
        self.state = ControlState::Idle;
        self.last_heartbeat_at = None;
        actions
    }
}
