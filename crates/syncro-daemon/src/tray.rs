use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use ksni::menu::{CheckmarkItem, StandardItem};
use ksni::{MenuItem, ToolTip, Tray, TrayMethods as _};
use syncro_core::ControlState;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::time::interval;

use crate::ipc_server::{DaemonState, SessionCommand};

struct SyncroTray {
    status_line: String,
    control_state: ControlState,
    discoverable: bool,
    command_tx: mpsc::Sender<SessionCommand>,
    state: Arc<Mutex<DaemonState>>,
    shutdown_tx: watch::Sender<bool>,
}

impl SyncroTray {
    fn from_snapshot(
        control_state: ControlState,
        connected_peer: Option<&str>,
        discoverable: bool,
        command_tx: mpsc::Sender<SessionCommand>,
        state: Arc<Mutex<DaemonState>>,
        shutdown_tx: watch::Sender<bool>,
    ) -> Self {
        Self {
            status_line: format_status_line(control_state, connected_peer),
            control_state,
            discoverable,
            command_tx,
            state,
            shutdown_tx,
        }
    }
}

impl Tray for SyncroTray {
    fn id(&self) -> String {
        "syncroinput".to_owned()
    }

    fn title(&self) -> String {
        "SyncroInput".to_owned()
    }

    fn icon_name(&self) -> String {
        "syncroinput".to_owned()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "SyncroInput".to_owned(),
            description: self.status_line.clone(),
            ..ToolTip::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        launch_gui();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let is_active = self.control_state != ControlState::Idle;
        vec![
            StandardItem {
                label: self.status_line.clone(),
                enabled: false,
                ..StandardItem::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Open SyncroInput".to_owned(),
                activate: Box::new(|_| launch_gui()),
                ..StandardItem::default()
            }
            .into(),
            StandardItem {
                label: "Switch Control".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.command_tx.try_send(SessionCommand::SwitchControl);
                }),
                ..StandardItem::default()
            }
            .into(),
            StandardItem {
                label: "Release Control".to_owned(),
                enabled: is_active,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.command_tx.try_send(SessionCommand::ReleaseControl);
                }),
                ..StandardItem::default()
            }
            .into(),
            CheckmarkItem {
                label: "Discoverable on LAN".to_owned(),
                checked: self.discoverable,
                activate: Box::new(|this: &mut Self| {
                    let next = !this.discoverable;
                    this.discoverable = next;
                    let shared = Arc::clone(&this.state);
                    tokio::spawn(async move {
                        shared.lock().await.discoverable = next;
                    });
                }),
                ..CheckmarkItem::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit SyncroInput".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.shutdown_tx.send(true);
                }),
                ..StandardItem::default()
            }
            .into(),
        ]
    }
}

/// Runs the StatusNotifierItem system tray icon while `syncrod` is active.
///
/// Logs a warning and exits quietly if no D-Bus session bus is available.
pub async fn run_tray(
    state: Arc<Mutex<DaemonState>>,
    command_tx: mpsc::Sender<SessionCommand>,
    shutdown_tx: watch::Sender<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let (control_state, connected_peer, discoverable) = {
        let guard = state.lock().await;
        (
            guard.control_state,
            guard.connected_peer.clone(),
            guard.discoverable,
        )
    };

    let mut logged_unavailable = false;
    let handle = loop {
        let tray = SyncroTray::from_snapshot(
            control_state,
            connected_peer.as_deref(),
            discoverable,
            command_tx.clone(),
            Arc::clone(&state),
            shutdown_tx.clone(),
        );
        match tray.spawn().await {
            Ok(handle) => break handle,
            Err(err) => {
                if !logged_unavailable {
                    eprintln!("system tray not ready yet (retrying every 3s): {err}");
                    logged_unavailable = true;
                }
                tokio::select! {
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            return;
                        }
                    }
                    _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                }
            }
        }
    };

    let mut last_snapshot = (control_state, connected_peer, discoverable);
    let mut refresh_tick = interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = refresh_tick.tick() => {
                let snapshot = {
                    let guard = state.lock().await;
                    (
                        guard.control_state,
                        guard.connected_peer.clone(),
                        guard.discoverable,
                    )
                };
                if snapshot == last_snapshot {
                    continue;
                }
                let next_status = format_status_line(snapshot.0, snapshot.1.as_deref());
                let control_state = snapshot.0;
                let discoverable = snapshot.2;
                last_snapshot = snapshot;
                let _ = handle.update(move |tray| {
                    tray.status_line = next_status;
                    tray.control_state = control_state;
                    tray.discoverable = discoverable;
                }).await;
            }
        }
    }

    handle.shutdown().await;
}

fn format_status_line(control_state: ControlState, connected_peer: Option<&str>) -> String {
    match control_state {
        ControlState::Sending => match connected_peer {
            Some(peer) => format!("Controlling \"{peer}\""),
            None => "Controlling remote".to_owned(),
        },
        ControlState::Receiving => match connected_peer {
            Some(peer) => format!("Controlled by \"{peer}\""),
            None => "Controlled remotely".to_owned(),
        },
        ControlState::Idle => match connected_peer {
            Some(peer) => format!("Connected · {peer}"),
            None => "Idle".to_owned(),
        },
    }
}

fn launch_gui() {
    let already_running = Command::new("pgrep")
        .args(["-x", "syncro-gui"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if already_running {
        return;
    }

    let _ = Command::new("syncro-gui")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}
