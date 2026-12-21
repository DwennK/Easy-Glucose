use std::time::{Duration, Instant};
#[cfg(target_os = "macos")]
pub const SIZE: emath::Vec2 = emath::vec2(420.0, 354.0);
#[cfg(windows)]
pub const SIZE: emath::Vec2 = emath::vec2(420.0, 382.0);

pub struct Popover {
    pub open: bool,
    pub position: emath::Pos2,
    focused_once: bool,

    closed_at: Option<Instant>,
}
impl Default for Popover {
    fn default() -> Self {
        Self {
            open: false,
            position: emath::Pos2::ZERO,
            focused_once: false,

            closed_at: None,
        }
    }
}
impl Popover {
    pub fn toggle(&mut self, position: emath::Pos2, now: Instant) {
        if self.open {
            self.close(now);
            return;
        }
        // Clicking the status item can first deliver focus loss, then mouse-up.
        // That same click must close the panel, rather than immediately reopening it.
        if self
            .closed_at
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(250))
        {
            return;
        }
        self.position = position;

        self.focused_once = false;
        self.open = true;
    }
    pub fn close(&mut self, now: Instant) {
        if self.open {
            self.closed_at = Some(now);
        }
        self.open = false;
        self.focused_once = false;
    }
    pub fn focus(&mut self, focused: bool, now: Instant) {
        if focused {
            self.focused_once = true;
        } else if self.focused_once {
            self.close(now);
        }
    }
}

pub fn position(anchor: emath::Rect, screen: emath::Rect, size: emath::Vec2) -> emath::Pos2 {
    const MENU_GAP: f32 = 1.0;
    let min = screen.min + emath::vec2(8.0, MENU_GAP);
    let max = (screen.max - size - emath::vec2(8.0, 8.0)).max(min);
    emath::pos2(
        (anchor.center().x - size.x / 2.0).clamp(min.x, max.x),
        (anchor.bottom() + MENU_GAP).clamp(min.y, max.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stays_below_tray_and_inside_each_screen_in_logical_points() {
        let screen = emath::Rect::from_min_max(emath::pos2(0.0, 25.0), emath::pos2(1470.0, 900.0));
        let anchor = emath::Rect::from_min_size(emath::pos2(1390.0, 0.0), emath::vec2(80.0, 25.0));
        assert_eq!(position(anchor, screen, SIZE), emath::pos2(1042.0, 26.0));
        let central_anchor =
            emath::Rect::from_min_size(emath::pos2(800.0, 0.0), emath::vec2(80.0, 25.0));
        let centered = position(central_anchor, screen, SIZE);
        assert_eq!(centered.x + SIZE.x / 2.0, central_anchor.center().x);
        assert_eq!(centered.y, central_anchor.bottom() + 1.0);
        let left_screen = screen.translate(emath::vec2(-1470.0, -300.0));
        let left_anchor = anchor.translate(emath::vec2(-1470.0, -300.0));
        assert_eq!(
            position(left_anchor, left_screen, SIZE),
            emath::pos2(-428.0, -274.0)
        );
        let left_edge =
            emath::Rect::from_min_size(emath::pos2(-1465.0, -300.0), emath::vec2(80.0, 25.0));
        assert_eq!(position(left_edge, left_screen, SIZE).x, -1462.0);
    }
    #[test]
    fn focus_loss_closes_but_initial_unfocused_frame_does_not() {
        let now = Instant::now();
        let mut panel = Popover::default();
        panel.toggle(emath::Pos2::ZERO, now);
        panel.focus(false, now);
        assert!(panel.open);
        panel.focus(true, now);
        panel.focus(false, now + Duration::from_millis(500));
        assert!(!panel.open);
        panel.toggle(emath::Pos2::ZERO, now + Duration::from_millis(510));
        assert!(!panel.open, "same tray click must not reopen after blur");
        panel.toggle(emath::Pos2::ZERO, now + Duration::from_secs(1));
        assert!(panel.open);
        panel.toggle(emath::Pos2::ZERO, now + Duration::from_secs(2));
        assert!(!panel.open);
    }
}
