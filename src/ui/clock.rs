use super::*;
use crate::platform::clock::{ClockMonitor, cursor_position};
use emath::{Pos2, Rect, pos2, vec2};
fn fit(p: Pos2, size: emath::Vec2, r: Rect) -> Pos2 {
    p.clamp(r.min, (r.max - size).max(r.min))
}
pub(super) fn placement(m: &mut Model, next: &mut Duration) -> Option<Rect> {
    if !m.config.clock_widget {
        if m.clock_monitor.take().is_some() {
            m.popover.close(Instant::now())
        }
        return None;
    }
    let monitor = m
        .clock_monitor
        .get_or_insert_with(|| ClockMonitor::start(m.ctx.clone()));
    let Some((work, screen)) = monitor.bounds(1.) else {
        m.popover.close(Instant::now());
        return None;
    };
    let size = vec2(158., 48.);
    let mut origin = fit(
        m.config
            .clock_widget_position
            .map(Pos2::from)
            .unwrap_or(work.right_bottom() - size - vec2(8., 8.)),
        size,
        screen,
    );
    if let Some((grab, start)) = m.clock_drag {
        let scale =
            unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }.max(96) as f32 / 96.;
        let pressed =
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) } < 0;
        if let Some(mouse) = cursor_position(scale)
            && (mouse - start).length() > 3.
        {
            origin = fit(mouse - grab, size, screen);
            if m.config.clock_widget_position != Some(origin.into()) {
                m.config.clock_widget_position = Some(origin.into());
                m.mark_placement(next);
            }
        } else if !pressed {
            let y = if origin.y - popover::SIZE.y - 8. >= work.top() {
                origin.y - popover::SIZE.y - 8.
            } else {
                origin.y + size.y + 8.
            };
            m.popover.toggle(
                fit(
                    pos2(origin.x + size.x - popover::SIZE.x, y),
                    popover::SIZE,
                    work,
                ),
                Instant::now(),
            );
        }
        if pressed {
            *next = (*next).min(Duration::from_millis(16))
        } else {
            m.clock_drag = None
        }
    }
    Some(Rect::from_min_size(origin, size))
}
impl Ui {
    pub(super) fn clock(&self, m: &Model) -> Div {
        let model = self.model.clone();
        let mut info = vec![];
        let now = chrono::Utc::now();
        if m.snapshot.state == State::Simulation {
            info.push(Text::Demo.get().to_owned())
        }
        if let Some(r) = m.snapshot.readings.last() {
            if r.stale(now) {
                info.push(Text::Stale.get().to_owned())
            }
            info.push(format!(
                "{} {}",
                r.age_seconds(now).max(0) / 60,
                Text::Minute.get()
            ));
        } else {
            info.push(Text::NoReading.get().to_owned())
        }
        let delta = m
            .snapshot
            .current_delta(now)
            .map(|(d, _)| m.config.unit.delta(d))
            .unwrap_or_default();
        col()
            .size_full()
            .gap_0()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(self.p.panel.alpha(0.8))
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, move |e, w, _| {
                if let Some(start) = cursor_position(w.scale_factor()) {
                    let mut a = model.borrow_mut();
                    a.clock_drag = Some((vec2(e.position.x.into(), e.position.y.into()), start));
                    a.ctx.layout();
                }
            })
            .child(
                row()
                    .child(self.value(m, 20., false, false))
                    .child(div().text_color(self.p.reading(m)).child(delta)),
            )
            .child(self.hint(info.join(" · ")).text_size(px(10.)))
    }
}
