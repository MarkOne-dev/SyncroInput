use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syncro_config::{NodeRole, PeerPosition, save_to_file};
use syncro_core::{
    Action, ClipboardBackend, ClipboardPayload, ControlState, ScreenEdge, SessionStateMachine,
    StateEvent,
};
use syncro_input::VirtualInputDevice;
use syncro_net::{EstablishedSession, NetError};
use syncro_protocol::{InputEvent, Message};
use tokio::net::UdpSocket;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::time::interval;

use crate::clipboard::{
    CLIPBOARD_CHUNK_SIZE, ClipboardReassembler, ClipboardTracker, SystemClipboardBackend,
    effective_max_bytes,
};
use crate::edge::RelativeEdgeDetector;
use crate::input_loop::LocalInputEvent;
use crate::ipc_server::{DaemonState, SessionCommand};
use crate::wayland_edge::spawn_wayland_edge_barrier;

/// Runs the bidirectional encrypted KVM loop for one authenticated peer session.
///
/// Always releases any local `EVIOCGRAB` and synthesizes releases for stuck
/// remote virtual keys before returning.
#[allow(clippy::too_many_arguments)]
pub async fn run_session(
    mut session: EstablishedSession,
    udp_socket: UdpSocket,
    state: Arc<Mutex<DaemonState>>,
    local_input_rx: &mut mpsc::Receiver<LocalInputEvent>,
    cmd_rx: &mut mpsc::Receiver<SessionCommand>,
    grab_tx: &watch::Sender<bool>,
    config_changed_rx: &mut watch::Receiver<u64>,
    shutdown_rx: &mut watch::Receiver<bool>,
) {
    let (heartbeat_interval, heartbeat_timeout, switch_cooldown) = {
        let guard = state.lock().await;
        (
            Duration::from_millis(guard.config.network.heartbeat_interval_ms),
            Duration::from_millis(guard.config.network.heartbeat_timeout_ms),
            Duration::from_millis(guard.config.input.switch_cooldown_ms),
        )
    };

    let peer_name = session.peer.node_name.clone();
    let (
        mut edge_switch_enabled,
        mut peer_position,
        mut local_role,
        mut clipboard_enabled,
        mut clipboard_max_bytes,
    ) = {
        let mut guard = state.lock().await;
        guard.connected_peer = Some(peer_name.clone());
        guard.control_state = ControlState::Idle;
        let position = find_peer_position(&guard.config, &peer_name);
        (
            guard.config.input.edge_switch_enabled,
            position,
            guard.config.role,
            guard.config.clipboard.enabled,
            effective_max_bytes(guard.config.clipboard.max_bytes),
        )
    };
    let mut send_edge = RelativeEdgeDetector::edge_for_position(peer_position);
    let mut return_edge = RelativeEdgeDetector::edge_for_position(peer_position);
    let mut local_edge_detector = RelativeEdgeDetector::default_screen();
    let mut remote_edge_detector = RelativeEdgeDetector::default_screen();

    let desired_barrier_edge = |state: ControlState, enabled: bool, role: NodeRole, send: _, ret: _| {
        if !enabled {
            None
        } else if state == ControlState::Idle && role != NodeRole::Secondary {
            Some(send)
        } else if state == ControlState::Receiving {
            Some(ret)
        } else {
            None
        }
    };
    let initial_barrier_edge =
        desired_barrier_edge(ControlState::Idle, edge_switch_enabled, local_role, send_edge, return_edge);
    let (mut wl_barrier, mut wl_edge_rx) =
        match spawn_wayland_edge_barrier(initial_barrier_edge, shutdown_rx.clone()) {
            Some((barrier, rx)) => {
                println!("native Wayland 1px edge barrier active");
                (Some(barrier), Some(rx))
            }
            None => (None, None),
        };
    let mut use_wl_barrier = wl_barrier.is_some();

    let mut clipboard_backend = SystemClipboardBackend::detect();
    let mut clipboard_active = clipboard_enabled && clipboard_backend.tool().is_some();
    let clipboard_tracker = Arc::new(Mutex::new(ClipboardTracker::default()));
    let mut clipboard_reassembler = ClipboardReassembler::default();
    let mut pending_clipboard_chunks: VecDeque<Message> = VecDeque::new();
    let mut next_clipboard_transfer_id: u32 = 1;
    let (clipboard_out_tx, mut clipboard_out_rx) = mpsc::channel::<ClipboardPayload>(8);
    let mut clipboard_task = if clipboard_backend.tool().is_some() {
        if clipboard_active {
            println!(
                "clipboard sync active (backend={}, max_bytes={clipboard_max_bytes})",
                clipboard_backend.backend_name()
            );
        }
        Some(spawn_clipboard_poller(
            clipboard_backend.clone(),
            Arc::clone(&clipboard_tracker),
            Arc::clone(&state),
            clipboard_out_tx.clone(),
        ))
    } else {
        if clipboard_enabled {
            println!("clipboard sync unavailable (waiting for graphical session)");
        }
        None
    };
    let mut graphical_retry_tick = interval(Duration::from_secs(3));
    graphical_retry_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let mut udp = session.attach_udp_socket(udp_socket);
    let mut virtual_dev = match VirtualInputDevice::create() {
        Ok(dev) => Some(dev),
        Err(err) => {
            eprintln!("virtual uinput device unavailable (injection disabled): {err}");
            None
        }
    };

    let mut sm = SessionStateMachine::new(switch_cooldown, heartbeat_timeout);
    let started_at = Instant::now();
    // Grace window after entering Receiving prevents immediate edge bounce-back.
    let receiving_grace = Duration::from_millis(80);
    let mut receiving_entered_at: Option<Duration> = None;
    let mut heartbeat_tick = interval(heartbeat_interval);
    heartbeat_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // 250 Hz motion coalescing window reduces Wi-Fi packet storms without dropping distance.
    let motion_flush_interval = Duration::from_millis(4);
    let mut motion_flush_tick = interval(motion_flush_interval);
    motion_flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut pending_out_dx: i32 = 0;
    let mut pending_out_dy: i32 = 0;
    let mut last_motion_sent_at = Instant::now() - motion_flush_interval;

    println!("session active with peer '{peer_name}' (udp={})", udp.remote_addr());

    // Push the Primary node's layout snapshot immediately so both displays mirror.
    if local_role == NodeRole::Primary {
        let _ = session
            .tcp
            .send(&Message::LayoutSync {
                peer_position: peer_position.to_wire_byte(),
                sender_role: local_role.to_wire_byte(),
            })
            .await;
    }

    loop {
        if let Some(barrier) = wl_barrier.as_ref() {
            barrier.set_edge(desired_barrier_edge(
                sm.state(),
                edge_switch_enabled,
                local_role,
                send_edge,
                return_edge,
            ));
        }
        tokio::select! {
            biased;
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = session.tcp.send(&Message::Disconnect {
                        reason: "daemon shutting down".to_owned(),
                    }).await;
                    break;
                }
            }
            Some(wl_edge) = async {
                match wl_edge_rx.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                let now = started_at.elapsed();
                if edge_switch_enabled {
                    if sm.state() == ControlState::Idle
                        && local_role != NodeRole::Secondary
                        && wl_edge == send_edge
                    {
                        let actions = sm.handle(StateEvent::LocalSwitchHotkey, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                        if sm.state() == ControlState::Sending {
                            // Flush the very first motion event immediately on switch.
                            last_motion_sent_at = Instant::now() - motion_flush_interval;
                        }
                    } else if sm.state() == ControlState::Receiving
                        && wl_edge == return_edge
                        && receiving_entered_at.is_none_or(|t| now.saturating_sub(t) >= receiving_grace)
                    {
                        let actions = sm.handle(StateEvent::PanicHotkey, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                    }
                    if let Some(barrier) = wl_barrier.as_ref() {
                        barrier.set_edge(desired_barrier_edge(
                            sm.state(),
                            edge_switch_enabled,
                            local_role,
                            send_edge,
                            return_edge,
                        ));
                    }
                }
            }
            changed = config_changed_rx.changed() => {
                if changed.is_ok() {
                    let guard = state.lock().await;
                    edge_switch_enabled = guard.config.input.edge_switch_enabled;
                    peer_position = find_peer_position(&guard.config, &peer_name);
                    local_role = guard.config.role;
                    clipboard_enabled = guard.config.clipboard.enabled;
                    clipboard_max_bytes = effective_max_bytes(guard.config.clipboard.max_bytes);
                    drop(guard);

                    send_edge = RelativeEdgeDetector::edge_for_position(peer_position);
                    return_edge = RelativeEdgeDetector::edge_for_position(peer_position);
                    if let Some(barrier) = wl_barrier.as_ref() {
                        barrier.set_edge(desired_barrier_edge(
                            sm.state(),
                            edge_switch_enabled,
                            local_role,
                            send_edge,
                            return_edge,
                        ));
                    }
                    clipboard_active = clipboard_enabled && clipboard_backend.tool().is_some();

                    let _ = session
                        .tcp
                        .send(&Message::LayoutSync {
                            peer_position: peer_position.to_wire_byte(),
                            sender_role: local_role.to_wire_byte(),
                        })
                        .await;
                }
            }
            _ = graphical_retry_tick.tick(), if wl_barrier.is_none() || clipboard_backend.tool().is_none() => {
                if wl_barrier.is_none() {
                    let edge = desired_barrier_edge(
                        sm.state(),
                        edge_switch_enabled,
                        local_role,
                        send_edge,
                        return_edge,
                    );
                    if let Some((barrier, rx)) =
                        spawn_wayland_edge_barrier(edge, shutdown_rx.clone())
                    {
                        println!("native Wayland 1px edge barrier active");
                        wl_barrier = Some(barrier);
                        wl_edge_rx = Some(rx);
                        use_wl_barrier = true;
                    }
                }
                if clipboard_backend.tool().is_none() {
                    let detected = SystemClipboardBackend::detect();
                    if detected.tool().is_some() {
                        clipboard_backend = detected;
                        clipboard_active = clipboard_enabled;
                        println!(
                            "clipboard sync active (backend={}, max_bytes={clipboard_max_bytes})",
                            clipboard_backend.backend_name()
                        );
                        clipboard_task = Some(spawn_clipboard_poller(
                            clipboard_backend.clone(),
                            Arc::clone(&clipboard_tracker),
                            Arc::clone(&state),
                            clipboard_out_tx.clone(),
                        ));
                    }
                }
            }
            _ = heartbeat_tick.tick() => {
                let now = started_at.elapsed();
                let ts_ms = now.as_millis() as u64;
                if let Err(err) = session.tcp.send(&Message::Heartbeat { timestamp_ms: ts_ms }).await {
                    eprintln!("heartbeat send failed for '{peer_name}': {err}");
                    break;
                }
                let actions = sm.check_heartbeat(now);
                execute_actions(
                    actions,
                    &mut session,
                    &mut virtual_dev,
                    grab_tx,
                    &state,
                    sm.state(),
                ).await;
            }
            Some(payload) = clipboard_out_rx.recv(), if clipboard_active && pending_clipboard_chunks.is_empty() => {
                let byte_len = payload.data.len() as u32;
                let offer = Message::ClipboardOffer {
                    mime_type: payload.mime_type.clone(),
                    byte_len,
                };
                if let Err(err) = session.tcp.send(&offer).await {
                    eprintln!("failed sending clipboard offer to '{peer_name}': {err}");
                    break;
                }
                if payload.data.len() <= CLIPBOARD_CHUNK_SIZE {
                    let data_msg = Message::ClipboardData {
                        mime_type: payload.mime_type,
                        data: payload.data,
                    };
                    if let Err(err) = session.tcp.send(&data_msg).await {
                        eprintln!("failed sending clipboard data to '{peer_name}': {err}");
                        break;
                    }
                } else {
                    let transfer_id = next_clipboard_transfer_id;
                    next_clipboard_transfer_id = next_clipboard_transfer_id.wrapping_add(1).max(1);
                    let total_len = payload.data.len() as u32;
                    for (idx, chunk) in payload.data.chunks(CLIPBOARD_CHUNK_SIZE).enumerate() {
                        pending_clipboard_chunks.push_back(Message::ClipboardChunk {
                            transfer_id,
                            offset: (idx * CLIPBOARD_CHUNK_SIZE) as u32,
                            total_len,
                            mime_type: payload.mime_type.clone(),
                            data: chunk.to_vec(),
                        });
                    }
                }
            }
            // Send at most one image chunk per iteration so input and heartbeats stay prioritized.
            _ = async {}, if !pending_clipboard_chunks.is_empty() => {
                if let Some(chunk_msg) = pending_clipboard_chunks.pop_front()
                    && let Err(err) = session.tcp.send(&chunk_msg).await
                {
                    eprintln!("failed sending clipboard chunk to '{peer_name}': {err}");
                    break;
                }
            }
            _ = motion_flush_tick.tick(), if pending_out_dx != 0 || pending_out_dy != 0 => {
                if sm.state() == ControlState::Sending {
                    let event = InputEvent::MouseMotion {
                        dx: pending_out_dx,
                        dy: pending_out_dy,
                    };
                    if let Err(err) = udp.send_motion(event).await {
                        eprintln!("failed forwarding coalesced motion to '{peer_name}': {err}");
                        break;
                    }
                    last_motion_sent_at = Instant::now();
                }
                pending_out_dx = 0;
                pending_out_dy = 0;
            }
            Some(local_ev) = local_input_rx.recv() => {
                let now = started_at.elapsed();
                match local_ev {
                    LocalInputEvent::PanicHotkey => {
                        let actions = sm.handle(StateEvent::PanicHotkey, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                    }
                    LocalInputEvent::SwitchHotkey => {
                        let actions = sm.handle(StateEvent::LocalSwitchHotkey, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                    }
                    LocalInputEvent::Hardware(event) => {
                        if sm.state() == ControlState::Sending {
                            if let InputEvent::MouseMotion { dx, dy } = event {
                                pending_out_dx = pending_out_dx.saturating_add(dx);
                                pending_out_dy = pending_out_dy.saturating_add(dy);
                                if last_motion_sent_at.elapsed() >= motion_flush_interval {
                                    let coalesced = InputEvent::MouseMotion {
                                        dx: pending_out_dx,
                                        dy: pending_out_dy,
                                    };
                                    pending_out_dx = 0;
                                    pending_out_dy = 0;
                                    if let Err(err) = udp.send_motion(coalesced).await {
                                        eprintln!("failed forwarding motion to '{peer_name}': {err}");
                                        break;
                                    }
                                    last_motion_sent_at = Instant::now();
                                }
                            } else {
                                // Flush pending motion first so clicks/keys preserve exact ordering.
                                if pending_out_dx != 0 || pending_out_dy != 0 {
                                    let coalesced = InputEvent::MouseMotion {
                                        dx: pending_out_dx,
                                        dy: pending_out_dy,
                                    };
                                    pending_out_dx = 0;
                                    pending_out_dy = 0;
                                    if let Err(err) = udp.send_motion(coalesced).await {
                                        eprintln!("failed forwarding motion to '{peer_name}': {err}");
                                        break;
                                    }
                                    last_motion_sent_at = Instant::now();
                                }
                                if let Err(err) = session.tcp.send(&Message::Input(event)).await {
                                    eprintln!("failed forwarding input to '{peer_name}': {err}");
                                    break;
                                }
                            }
                        } else if !use_wl_barrier
                            && sm.state() == ControlState::Idle
                            && edge_switch_enabled
                            && local_role != NodeRole::Secondary
                            && let InputEvent::MouseMotion { dx, dy } = event
                            && local_edge_detector.apply_motion_for_edge(dx, dy, send_edge)
                        {
                            local_edge_detector.recenter();
                            let actions = sm.handle(StateEvent::LocalSwitchHotkey, now);
                            execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                        }
                    }
                }
            }
            Some(cmd) = cmd_rx.recv() => {
                let now = started_at.elapsed();
                let event = match cmd {
                    SessionCommand::SwitchControl => StateEvent::LocalSwitchHotkey,
                    SessionCommand::ReleaseControl => StateEvent::PanicHotkey,
                };
                let actions = sm.handle(event, now);
                execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
            }
            tcp_res = session.tcp.recv() => {
                let now = started_at.elapsed();
                let message = match tcp_res {
                    Ok((_, message)) => message,
                    Err(NetError::ConnectionClosed) => {
                        println!("peer '{peer_name}' disconnected");
                        break;
                    }
                    Err(err) => {
                        eprintln!("peer '{peer_name}' TCP receive error: {err}");
                        break;
                    }
                };
                match message {
                    Message::Heartbeat { timestamp_ms } => {
                        sm.handle(StateEvent::HeartbeatReceived, now);
                        let _ = session.tcp.send(&Message::HeartbeatAck { timestamp_ms }).await;
                    }
                    Message::HeartbeatAck { .. } => {
                        sm.handle(StateEvent::HeartbeatReceived, now);
                    }
                    Message::SwitchRequest => {
                        let prev = sm.state();
                        let actions = sm.handle(StateEvent::RemoteSwitchRequest, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                        if prev != ControlState::Receiving && sm.state() == ControlState::Receiving {
                            receiving_entered_at = Some(now);
                            // Nudge the virtual pointer inward off the shared edge/corner so the
                            // barrier never immediately bounces control back to the sender.
                            if let Some(dev) = virtual_dev.as_mut() {
                                let (dx, dy) = inward_nudge(return_edge);
                                let _ = dev.inject(InputEvent::MouseMotion { dx, dy });
                            }
                        }
                    }
                    Message::SwitchAck => {
                        let actions = sm.handle(StateEvent::RemoteSwitchAck, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                    }
                    Message::ReleaseControl => {
                        let actions = sm.handle(StateEvent::RemoteRelease, now);
                        execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                    }
                    Message::Input(event) => {
                        if sm.state() == ControlState::Receiving
                            && let Some(dev) = virtual_dev.as_mut()
                            && let Err(err) = dev.inject(event)
                        {
                            eprintln!("failed injecting TCP input event: {err}");
                        }
                    }
                    Message::ClipboardData { mime_type, data } => {
                        if clipboard_active
                            && data.len() <= clipboard_max_bytes
                            && clipboard_tracker.lock().await.record_if_changed(&data)
                        {
                            let mut writer = clipboard_backend.clone();
                            let payload = ClipboardPayload { mime_type, data };
                            tokio::spawn(async move {
                                match tokio::task::spawn_blocking(move || writer.write(&payload)).await {
                                    Ok(Ok(())) => {}
                                    Ok(Err(err)) => {
                                        eprintln!("failed writing clipboard payload: {err}");
                                    }
                                    Err(err) => {
                                        eprintln!("clipboard write task failed: {err}");
                                    }
                                }
                            });
                        }
                    }
                    Message::ClipboardChunk {
                        transfer_id,
                        offset,
                        total_len,
                        mime_type,
                        data,
                    } => {
                        if clipboard_active
                            && let Some(payload) = clipboard_reassembler.push_chunk(
                                transfer_id,
                                offset,
                                total_len,
                                &mime_type,
                                &data,
                                clipboard_max_bytes,
                            )
                            && clipboard_tracker.lock().await.record_if_changed(&payload.data)
                        {
                            let mut writer = clipboard_backend.clone();
                            tokio::spawn(async move {
                                match tokio::task::spawn_blocking(move || writer.write(&payload)).await {
                                    Ok(Ok(())) => {}
                                    Ok(Err(err)) => {
                                        eprintln!("failed writing chunked clipboard payload: {err}");
                                    }
                                    Err(err) => {
                                        eprintln!("clipboard chunk write task failed: {err}");
                                    }
                                }
                            });
                        }
                    }
                    Message::LayoutSync {
                        peer_position: remote_pos_byte,
                        sender_role: remote_role_byte,
                    } => {
                        if let Some(remote_pos) = PeerPosition::from_wire_byte(remote_pos_byte) {
                            let mirrored_pos = remote_pos.opposite();
                            peer_position = mirrored_pos;
                            send_edge = RelativeEdgeDetector::edge_for_position(peer_position);
                            return_edge = RelativeEdgeDetector::edge_for_position(peer_position);

                            let mirrored_role = NodeRole::from_wire_byte(remote_role_byte)
                                .map(NodeRole::opposite)
                                .unwrap_or(local_role);
                            if mirrored_role != NodeRole::Auto || remote_role_byte == NodeRole::Auto.to_wire_byte() {
                                local_role = mirrored_role;
                            }

                            let mut guard = state.lock().await;
                            guard.config.role = local_role;
                            let target_idx = guard
                                .config
                                .peers
                                .iter()
                                .position(|p| p.name == peer_name)
                                .or_else(|| (guard.config.peers.len() == 1).then_some(0));
                            if let Some(idx) = target_idx {
                                guard.config.peers[idx].position = mirrored_pos;
                            } else {
                                let tcp_port = guard.config.network.tcp_port;
                                guard.config.peers.push(syncro_config::PeerConfig {
                                    name: peer_name.clone(),
                                    address: session.tcp.peer_addr().ip().to_string(),
                                    tcp_port,
                                    position: mirrored_pos,
                                });
                            }
                            if let Err(err) = save_to_file(&guard.config_path, &guard.config) {
                                eprintln!("failed to persist synced layout: {err}");
                            }
                            println!(
                                "layout synced from '{peer_name}': peer_position={}, local_role={}",
                                mirrored_pos.label(),
                                local_role.label()
                            );
                        }
                    }
                    Message::Disconnect { reason } => {
                        println!("peer '{peer_name}' disconnected: {reason}");
                        break;
                    }
                    _ => {}
                }
            }
            udp_res = udp.recv_motion() => {
                if let Ok((_, first_event)) = udp_res
                    && sm.state() == ControlState::Receiving
                {
                    let (mut total_dx, mut total_dy) = match first_event {
                        InputEvent::MouseMotion { dx, dy } => (dx, dy),
                        _ => (0, 0),
                    };
                    // Drain any already-queued UDP motion datagrams into a single uinput injection.
                    while let Ok(Some((_, queued))) = udp.try_recv_motion() {
                        if let InputEvent::MouseMotion { dx, dy } = queued {
                            total_dx = total_dx.saturating_add(dx);
                            total_dy = total_dy.saturating_add(dy);
                        }
                    }

                    if total_dx != 0 || total_dy != 0 {
                        let coalesced = InputEvent::MouseMotion {
                            dx: total_dx,
                            dy: total_dy,
                        };
                        if let Some(dev) = virtual_dev.as_mut()
                            && let Err(err) = dev.inject(coalesced)
                        {
                            eprintln!("failed injecting UDP motion event: {err}");
                        }
                        if !use_wl_barrier
                            && edge_switch_enabled
                            && receiving_entered_at.is_none_or(|t| started_at.elapsed().saturating_sub(t) >= receiving_grace)
                            && remote_edge_detector.apply_motion_for_edge(total_dx, total_dy, return_edge)
                        {
                            remote_edge_detector.recenter();
                            let actions = sm.handle(StateEvent::PanicHotkey, started_at.elapsed());
                            execute_actions(actions, &mut session, &mut virtual_dev, grab_tx, &state, sm.state()).await;
                        }
                    }
                }
            }
        }
    }

    if let Some(task) = clipboard_task {
        task.abort();
    }

    // Failsafe cleanup on session exit.
    let _ = sm.handle(StateEvent::Disconnected, started_at.elapsed());
    let _ = grab_tx.send(false);
    if let Some(dev) = virtual_dev.as_mut() {
        let _ = dev.release_all();
    }
    let mut guard = state.lock().await;
    guard.connected_peer = None;
    guard.control_state = ControlState::Idle;
    println!("session closed with peer '{peer_name}'");
}

fn spawn_clipboard_poller(
    reader: SystemClipboardBackend,
    tracker: Arc<Mutex<ClipboardTracker>>,
    shared_state: Arc<Mutex<DaemonState>>,
    clipboard_out_tx: mpsc::Sender<ClipboardPayload>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Seed tracker with initial clipboard contents so connecting does not overwrite the peer.
        let init_reader = reader.clone();
        if let Ok(Ok(Some(initial))) =
            tokio::task::spawn_blocking(move || init_reader.read()).await
        {
            tracker.lock().await.record_if_changed(&initial.data);
        }

        let mut tick = interval(Duration::from_millis(500));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let (enabled, max_bytes) = {
                let guard = shared_state.lock().await;
                (
                    guard.config.clipboard.enabled,
                    effective_max_bytes(guard.config.clipboard.max_bytes),
                )
            };
            if !enabled {
                continue;
            }
            let poll_reader = reader.clone();
            if let Ok(Ok(Some(payload))) =
                tokio::task::spawn_blocking(move || poll_reader.read()).await
                && payload.data.len() <= max_bytes
                && tracker.lock().await.record_if_changed(&payload.data)
                && clipboard_out_tx.send(payload).await.is_err()
            {
                break;
            }
        }
    })
}

fn inward_nudge(edge: ScreenEdge) -> (i32, i32) {
    match edge {
        ScreenEdge::Left => (48, 0),
        ScreenEdge::Right => (-48, 0),
        ScreenEdge::Top => (0, 48),
        ScreenEdge::Bottom => (0, -48),
    }
}

fn find_peer_position(config: &syncro_config::AppConfig, peer_name: &str) -> PeerPosition {
    config
        .peers
        .iter()
        .find(|p| p.name == peer_name)
        .or_else(|| (config.peers.len() == 1).then(|| &config.peers[0]))
        .map(|p| p.position)
        .unwrap_or(PeerPosition::Right)
}

async fn execute_actions(
    actions: Vec<Action>,
    session: &mut EstablishedSession,
    virtual_dev: &mut Option<VirtualInputDevice>,
    grab_tx: &watch::Sender<bool>,
    state: &Arc<Mutex<DaemonState>>,
    new_state: ControlState,
) {
    for action in actions {
        match action {
            Action::GrabLocalInput => {
                let _ = grab_tx.send(true);
            }
            Action::UngrabLocalInput => {
                let _ = grab_tx.send(false);
            }
            Action::ReleaseAllRemoteKeys => {
                if let Some(dev) = virtual_dev.as_mut() {
                    let _ = dev.release_all();
                }
            }
            Action::SendSwitchRequest => {
                let _ = session.tcp.send(&Message::SwitchRequest).await;
            }
            Action::SendSwitchAck => {
                let _ = session.tcp.send(&Message::SwitchAck).await;
            }
            Action::SendReleaseControl => {
                let _ = session.tcp.send(&Message::ReleaseControl).await;
            }
        }
    }
    state.lock().await.control_state = new_state;
}
