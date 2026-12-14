//! Native 1-pixel Wayland edge barrier powered by `zwlr_layer_shell_v1`.
//!
//! Creates a transparent overlay strip spanning the entire length of the
//! configured screen edge. When the compositor's real pointer touches any
//! pixel along that edge, `wl_pointer::Event::Enter` fires immediately —
//! independent of pointer acceleration, DPI, or monitor resolution.
//!
//! Falls back gracefully (returning `None`) on X11, TTY, or compositors that
//! do not expose `zwlr_layer_shell_v1` (such as GNOME without extensions).

use std::fs::File;
use std::io::Write;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use syncro_core::ScreenEdge;
use tokio::sync::{mpsc, watch};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool,
    wl_surface,
};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

/// Handle to a running Wayland 1 px edge barrier thread.
pub struct WaylandEdgeBarrier {
    edge_tx: watch::Sender<Option<ScreenEdge>>,
    conn: Connection,
}

impl WaylandEdgeBarrier {
    /// Updates the active barrier edge (or hides it when `None`).
    pub fn set_edge(&self, edge: Option<ScreenEdge>) {
        let changed = self.edge_tx.send_if_modified(|current| {
            if *current == edge {
                false
            } else {
                *current = edge;
                true
            }
        });
        if changed {
            // Flushing wakes the compositor roundtrip so the Wayland thread applies the update.
            let _ = self.conn.flush();
        }
    }
}

/// Discovers the active Wayland socket name (e.g., `"wayland-1"`).
///
/// Checks `WAYLAND_DISPLAY` first, then scans `$XDG_RUNTIME_DIR` for live
/// `wayland-*` sockets (ignoring `.lock` files) so `syncrod` works even when
/// `systemd --user` starts before the compositor exports environment variables.
pub fn discover_wayland_display() -> Option<String> {
    if let Ok(val) = std::env::var("WAYLAND_DISPLAY") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    let entries = std::fs::read_dir(&runtime_dir).ok()?;
    let names = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok());
    pick_wayland_socket_name(names)
}

fn pick_wayland_socket_name(names: impl Iterator<Item = String>) -> Option<String> {
    let mut candidates: Vec<String> = names
        .filter(|name| name.starts_with("wayland-") && !name.ends_with(".lock"))
        .collect();
    candidates.sort();
    candidates.into_iter().next()
}

fn connect_wayland() -> Option<Connection> {
    if let Ok(conn) = Connection::connect_to_env() {
        return Some(conn);
    }
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)?;
    let name = discover_wayland_display()?;
    let socket_path = runtime_dir.join(name);
    let stream = UnixStream::connect(socket_path).ok()?;
    Connection::from_socket(stream).ok()
}

/// Attempts to spawn a Wayland `wlr-layer-shell` 1 px edge barrier.
///
/// Returns `Some((barrier, rx))` when a Wayland session is available and the
/// compositor supports `zwlr_layer_shell_v1`, or `None` otherwise so the
/// daemon can fall back to [`crate::edge::RelativeEdgeDetector`].
pub fn spawn_wayland_edge_barrier(
    initial_edge: Option<ScreenEdge>,
    shutdown_rx: watch::Receiver<bool>,
) -> Option<(WaylandEdgeBarrier, mpsc::Receiver<ScreenEdge>)> {
    discover_wayland_display()?;

    let rt_handle = tokio::runtime::Handle::current();
    let (edge_tx, mut edge_rx) = watch::channel(initial_edge);
    let (hit_tx, hit_rx) = mpsc::channel::<ScreenEdge>(8);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Option<Connection>>();

    let spawned = thread::Builder::new()
        .name("syncrod-wl-edge".to_owned())
        .spawn(move || {
            let Some(conn) = connect_wayland() else {
                let _ = ready_tx.send(None);
                return;
            };
            let mut event_queue = conn.new_event_queue::<BarrierState>();
            let qh = event_queue.handle();
            let display = conn.display();
            let _registry = display.get_registry(&qh, ());

            let mut state = BarrierState {
                compositor: None,
                shm: None,
                layer_shell: None,
                seat: None,
                pointer: None,
                surface: None,
                layer_surface: None,
                shm_file: None,
                buffer: None,
                configured_size: (0, 0),
                active_edge: initial_edge,
                pointer_on_barrier: false,
                hit_tx,
            };

            // First roundtrip discovers globals; second binds wl_pointer if wl_seat was found.
            if event_queue.roundtrip(&mut state).is_err() {
                let _ = ready_tx.send(None);
                return;
            }
            if state.compositor.is_none()
                || state.shm.is_none()
                || state.layer_shell.is_none()
                || state.seat.is_none()
            {
                let _ = ready_tx.send(None);
                return;
            }
            let _ = event_queue.roundtrip(&mut state);
            state.rebuild_surface(&qh);
            let _ = conn.flush();

            // Spawn a tiny watcher on the Tokio runtime that triggers a compositor sync reply whenever edge/shutdown changes.
            let wake_display = display.clone();
            let wake_qh = qh.clone();
            let wake_conn = conn.clone();
            let mut wake_edge_rx = edge_rx.clone();
            let mut wake_shutdown_rx = shutdown_rx.clone();
            let wake_task = rt_handle.spawn(async move {
                loop {
                    tokio::select! {
                        res = wake_edge_rx.changed() => {
                            if res.is_err() {
                                break;
                            }
                            let _ = wake_display.sync(&wake_qh, ());
                            let _ = wake_conn.flush();
                        }
                        res = wake_shutdown_rx.changed() => {
                            if res.is_err() || *wake_shutdown_rx.borrow() {
                                let _ = wake_display.sync(&wake_qh, ());
                                let _ = wake_conn.flush();
                                break;
                            }
                        }
                    }
                }
            });

            let _ = ready_tx.send(Some(conn.clone()));

            while !*shutdown_rx.borrow() {
                if edge_rx.has_changed().unwrap_or(false) {
                    let next = *edge_rx.borrow_and_update();
                    if next != state.active_edge {
                        state.active_edge = next;
                        state.rebuild_surface(&qh);
                        let _ = conn.flush();
                    }
                }

                if event_queue.blocking_dispatch(&mut state).is_err() {
                    break;
                }
            }

            wake_task.abort();
            state.destroy_surface();
            let _ = conn.flush();
        });

    if spawned.is_err() {
        return None;
    }

    match ready_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Some(conn)) => Some((WaylandEdgeBarrier { edge_tx, conn }, hit_rx)),
        _ => None,
    }
}

struct BarrierState {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    surface: Option<wl_surface::WlSurface>,
    layer_surface: Option<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1>,
    shm_file: Option<File>,
    buffer: Option<wl_buffer::WlBuffer>,
    configured_size: (u32, u32),
    active_edge: Option<ScreenEdge>,
    pointer_on_barrier: bool,
    hit_tx: mpsc::Sender<ScreenEdge>,
}

impl BarrierState {
    fn destroy_surface(&mut self) {
        if let Some(buf) = self.buffer.take() {
            buf.destroy();
        }
        if let Some(ls) = self.layer_surface.take() {
            ls.destroy();
        }
        if let Some(surf) = self.surface.take() {
            surf.destroy();
        }
        self.shm_file = None;
        self.configured_size = (0, 0);
        self.pointer_on_barrier = false;
    }

    fn rebuild_surface(&mut self, qh: &QueueHandle<Self>) {
        self.destroy_surface();
        let Some(edge) = self.active_edge else {
            return;
        };
        let (Some(compositor), Some(layer_shell)) = (&self.compositor, &self.layer_shell) else {
            return;
        };

        let surface = compositor.create_surface(qh, ());
        let layer_surface = layer_shell.get_layer_surface(
            &surface,
            None,
            zwlr_layer_shell_v1::Layer::Overlay,
            "syncroinput-edge-barrier".to_owned(),
            qh,
            (),
        );

        let (anchor, width, height) = match edge {
            ScreenEdge::Left => (
                zwlr_layer_surface_v1::Anchor::Top
                    | zwlr_layer_surface_v1::Anchor::Bottom
                    | zwlr_layer_surface_v1::Anchor::Left,
                1,
                0,
            ),
            ScreenEdge::Right => (
                zwlr_layer_surface_v1::Anchor::Top
                    | zwlr_layer_surface_v1::Anchor::Bottom
                    | zwlr_layer_surface_v1::Anchor::Right,
                1,
                0,
            ),
            ScreenEdge::Top => (
                zwlr_layer_surface_v1::Anchor::Left
                    | zwlr_layer_surface_v1::Anchor::Right
                    | zwlr_layer_surface_v1::Anchor::Top,
                0,
                1,
            ),
            ScreenEdge::Bottom => (
                zwlr_layer_surface_v1::Anchor::Left
                    | zwlr_layer_surface_v1::Anchor::Right
                    | zwlr_layer_surface_v1::Anchor::Bottom,
                0,
                1,
            ),
        };

        layer_surface.set_anchor(anchor);
        layer_surface.set_size(width, height);
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
        surface.commit();

        self.surface = Some(surface);
        self.layer_surface = Some(layer_surface);
    }

    fn attach_transparent_buffer(&mut self, width: u32, height: u32, qh: &QueueHandle<Self>) {
        let width = width.max(1);
        let height = height.max(1);
        if self.configured_size == (width, height) && self.buffer.is_some() {
            return;
        }
        let (Some(shm), Some(surface)) = (&self.shm, &self.surface) else {
            return;
        };

        let stride = width.saturating_mul(4);
        let size_bytes = stride.saturating_mul(height) as usize;
        let path = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("syncroinput-wl-edge-{}.shm", std::process::id()));

        let Ok(mut file) = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
        else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        let zeros = vec![0u8; size_bytes];
        if file.write_all(&zeros).is_err() {
            return;
        }

        if let Some(old) = self.buffer.take() {
            old.destroy();
        }
        let pool = shm.create_pool(file.as_fd(), size_bytes as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            stride as i32,
            wl_shm::Format::Argb8888,
            qh,
            (),
        );
        pool.destroy();

        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        surface.commit();

        self.shm_file = Some(file);
        self.buffer = Some(buffer);
        self.configured_size = (width, height);
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for BarrierState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<wl_compositor::WlCompositor, _, _>(
                            name,
                            version.min(4),
                            qh,
                            (),
                        ));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind::<wl_shm::WlShm, _, _>(
                        name,
                        version.min(1),
                        qh,
                        (),
                    ));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(
                        registry.bind::<zwlr_layer_shell_v1::ZwlrLayerShellV1, _, _>(
                            name,
                            version.min(4),
                            qh,
                            (),
                        ),
                    );
                }
                "wl_seat" => {
                    state.seat = Some(registry.bind::<wl_seat::WlSeat, _, _>(
                        name,
                        version.min(5),
                        qh,
                        (),
                    ));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for BarrierState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event
            && let wayland_client::WEnum::Value(caps) = capabilities
            && caps.contains(wl_seat::Capability::Pointer)
            && state.pointer.is_none()
        {
            state.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for BarrierState {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface, .. }
                if state.surface.as_ref() == Some(&surface) =>
            {
                state.pointer_on_barrier = true;
                if let Some(edge) = state.active_edge {
                    let _ = state.hit_tx.try_send(edge);
                }
            }
            wl_pointer::Event::Motion { .. } if state.pointer_on_barrier => {
                // Re-fire when the pointer moves while already parked on the 1 px edge.
                if let Some(edge) = state.active_edge {
                    let _ = state.hit_tx.try_send(edge);
                }
            }
            wl_pointer::Event::Leave { surface, .. }
                if state.surface.as_ref() == Some(&surface) =>
            {
                state.pointer_on_barrier = false;
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for BarrierState {
    fn event(
        state: &mut Self,
        layer_surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer_surface.ack_configure(serial);
                state.attach_transparent_buffer(width, height, qh);
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.destroy_surface();
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm::WlShm, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for BarrierState {
    fn event(
        _: &mut Self,
        _: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_first_non_lock_wayland_socket() {
        let names = vec![
            "wayland-0.lock".to_owned(),
            "wayland-1.lock".to_owned(),
            "wayland-1".to_owned(),
            "wayland-0".to_owned(),
            "syncroinput.sock".to_owned(),
        ];
        assert_eq!(
            pick_wayland_socket_name(names.into_iter()),
            Some("wayland-0".to_owned())
        );
    }
}
