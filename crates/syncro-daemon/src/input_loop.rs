use std::thread;
use std::time::Duration;

use syncro_input::{
    Device, Hotkey, HotkeyMatcher, discover_input_devices, from_evdev_event, open_device,
};
use syncro_protocol::InputEvent;
use tokio::sync::{mpsc, watch};

/// Events emitted by the dedicated `evdev` capture thread into the async session loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalInputEvent {
    /// Configured switch hotkey was triggered locally.
    SwitchHotkey,
    /// Emergency panic hotkey was triggered locally.
    PanicHotkey,
    /// Raw converted hardware event to forward while in `Sending` mode.
    Hardware(InputEvent),
}

/// Spawns a dedicated OS thread that monitors physical `evdev` devices.
///
/// The thread applies or releases `EVIOCGRAB` according to `grab_rx` and exits
/// cleanly once `shutdown_rx` turns `true` (always releasing any active grab).
pub fn spawn_input_capture(
    switch_hotkey_raw: String,
    panic_hotkey_raw: String,
    event_tx: mpsc::Sender<LocalInputEvent>,
    mut grab_rx: watch::Receiver<bool>,
    shutdown_rx: watch::Receiver<bool>,
) {
    let switch_hotkey = match switch_hotkey_raw.parse::<Hotkey>() {
        Ok(hk) => hk,
        Err(err) => {
            eprintln!("input capture disabled (invalid switch_hotkey): {err}");
            return;
        }
    };
    let panic_hotkey = match panic_hotkey_raw.parse::<Hotkey>() {
        Ok(hk) => hk,
        Err(err) => {
            eprintln!("input capture disabled (invalid panic_hotkey): {err}");
            return;
        }
    };

    thread::Builder::new()
        .name("syncrod-evdev".to_owned())
        .spawn(move || {
            let discovered = discover_input_devices();
            let mut devices = Vec::new();
            for entry in discovered {
                match open_device(&entry.path) {
                    Ok(device) => {
                        if let Err(err) = device.set_nonblocking(true) {
                            eprintln!(
                                "skipping device '{}' ({}): failed setting nonblocking: {err}",
                                entry.name,
                                entry.path.display()
                            );
                            continue;
                        }
                        println!(
                            "monitoring {:?} '{}' ({})",
                            entry.kind,
                            entry.name,
                            entry.path.display()
                        );
                        devices.push((entry.name, device));
                    }
                    Err(err) => {
                        eprintln!(
                            "skipping device '{}' ({}): {err}",
                            entry.name,
                            entry.path.display()
                        );
                    }
                }
            }

            if devices.is_empty() {
                eprintln!(
                    "no accessible input devices found (check 'input' group and /dev/input permissions)"
                );
                return;
            }

            let mut is_grabbed = false;
            let mut matcher = HotkeyMatcher::new();
            let hotkeys = [panic_hotkey, switch_hotkey];

            while !*shutdown_rx.borrow() {
                let want_grab = *grab_rx.borrow_and_update();
                if want_grab != is_grabbed {
                    set_grab_all(&mut devices, want_grab);
                    is_grabbed = want_grab;
                    if !is_grabbed {
                        matcher.reset();
                    }
                }

                let mut had_activity = false;
                for (_, device) in &mut devices {
                    match device.fetch_events() {
                        Ok(events) => {
                            let mut pending_dx = 0i32;
                            let mut pending_dy = 0i32;

                            for raw in events {
                                had_activity = true;
                                let Some(ev) = from_evdev_event(raw) else {
                                    continue;
                                };

                                if let InputEvent::MouseMotion { dx, dy } = ev {
                                    pending_dx = pending_dx.saturating_add(dx);
                                    pending_dy = pending_dy.saturating_add(dy);
                                    continue;
                                }

                                if pending_dx != 0 || pending_dy != 0 {
                                    let _ = event_tx.try_send(LocalInputEvent::Hardware(
                                        InputEvent::MouseMotion {
                                            dx: pending_dx,
                                            dy: pending_dy,
                                        },
                                    ));
                                    pending_dx = 0;
                                    pending_dy = 0;
                                }

                                if let InputEvent::Key { code, state } = ev {
                                    match matcher.observe_any(code, state, &hotkeys) {
                                        Some(0) => {
                                            let _ = event_tx.try_send(LocalInputEvent::PanicHotkey);
                                            continue;
                                        }
                                        Some(1) => {
                                            let _ = event_tx.try_send(LocalInputEvent::SwitchHotkey);
                                            continue;
                                        }
                                        _ => {}
                                    }
                                }

                                if is_grabbed {
                                    let _ = event_tx.try_send(LocalInputEvent::Hardware(ev));
                                }
                            }

                            if pending_dx != 0 || pending_dy != 0 {
                                let _ = event_tx.try_send(LocalInputEvent::Hardware(
                                    InputEvent::MouseMotion {
                                        dx: pending_dx,
                                        dy: pending_dy,
                                    },
                                ));
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(err) => {
                            eprintln!("evdev read error: {err}");
                        }
                    }
                }

                if !had_activity {
                    thread::sleep(Duration::from_millis(1));
                }
            }

            if is_grabbed {
                set_grab_all(&mut devices, false);
            }
        })
        .ok();
}

fn set_grab_all(devices: &mut [(String, Device)], grab: bool) {
    for (name, device) in devices {
        let result = if grab {
            device.grab()
        } else {
            device.ungrab()
        };
        if let Err(err) = result {
            eprintln!(
                "failed to {} '{}': {err}",
                if grab { "grab" } else { "ungrab" },
                name
            );
        }
    }
}
