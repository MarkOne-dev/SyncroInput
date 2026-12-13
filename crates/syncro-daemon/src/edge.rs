use syncro_config::PeerPosition;
use syncro_core::{CoreError, EdgeDetector, ScreenEdge};

/// Default virtual screen width used for display-server-independent edge tracking.
pub const DEFAULT_SCREEN_WIDTH: i32 = 1920;

/// Default virtual screen height used for display-server-independent edge tracking.
pub const DEFAULT_SCREEN_HEIGHT: i32 = 1080;

/// Display-server-independent edge detector driven by relative `evdev` motion deltas.
///
/// Tracks a clamped virtual pointer position across `[0..width, 0..height]`.
/// Works identically across X11, Wayland (GNOME, KDE, Hyprland, Sway, Niri), and TTY.
#[derive(Debug, Clone)]
pub struct RelativeEdgeDetector {
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    pending_edge: Option<ScreenEdge>,
}

impl RelativeEdgeDetector {
    /// Creates a detector initialized at the center of a `width x height` virtual screen.
    pub fn new(width: i32, height: i32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            width,
            height,
            x: width / 2,
            y: height / 2,
            pending_edge: None,
        }
    }

    /// Creates a detector using the default `1920x1080` virtual coordinate space.
    pub fn default_screen() -> Self {
        Self::new(DEFAULT_SCREEN_WIDTH, DEFAULT_SCREEN_HEIGHT)
    }

    /// Applies a relative pointer delta and records any screen boundary hit.
    pub fn apply_motion(&mut self, dx: i32, dy: i32) {
        self.x = (self.x.saturating_add(dx)).clamp(0, self.width);
        self.y = (self.y.saturating_add(dy)).clamp(0, self.height);

        if dx < 0 && self.x <= 0 {
            self.pending_edge = Some(ScreenEdge::Left);
        } else if dx > 0 && self.x >= self.width {
            self.pending_edge = Some(ScreenEdge::Right);
        } else if dy < 0 && self.y <= 0 {
            self.pending_edge = Some(ScreenEdge::Top);
        } else if dy > 0 && self.y >= self.height {
            self.pending_edge = Some(ScreenEdge::Bottom);
        }
    }

    /// Recenters the virtual cursor (for example, right after switching control).
    pub fn recenter(&mut self) {
        self.x = self.width / 2;
        self.y = self.height / 2;
        self.pending_edge = None;
    }

    /// Converts a configured [`PeerPosition`] into the corresponding [`ScreenEdge`].
    pub const fn edge_for_position(position: PeerPosition) -> ScreenEdge {
        match position {
            PeerPosition::Left => ScreenEdge::Left,
            PeerPosition::Right => ScreenEdge::Right,
            PeerPosition::Top => ScreenEdge::Top,
            PeerPosition::Bottom => ScreenEdge::Bottom,
        }
    }
}

impl EdgeDetector for RelativeEdgeDetector {
    fn poll_edge(&mut self) -> Result<Option<ScreenEdge>, CoreError> {
        Ok(self.pending_edge.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_right_and_left_edges_and_recenters() {
        let mut detector = RelativeEdgeDetector::new(1000, 500);
        detector.apply_motion(600, 0);
        assert_eq!(detector.poll_edge().expect("poll"), Some(ScreenEdge::Right));

        detector.recenter();
        assert_eq!(detector.poll_edge().expect("poll"), None);

        detector.apply_motion(-600, 0);
        assert_eq!(detector.poll_edge().expect("poll"), Some(ScreenEdge::Left));
    }

    #[test]
    fn detects_top_and_bottom_edges() {
        let mut detector = RelativeEdgeDetector::new(1000, 500);
        detector.apply_motion(0, -300);
        assert_eq!(detector.poll_edge().expect("poll"), Some(ScreenEdge::Top));

        detector.recenter();
        detector.apply_motion(0, 300);
        assert_eq!(detector.poll_edge().expect("poll"), Some(ScreenEdge::Bottom));
    }
}
