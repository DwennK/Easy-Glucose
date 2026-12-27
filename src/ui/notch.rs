//! A non-activating GPUI window anchored to the camera housing on a MacBook.
use super::*;
use crate::platform::widget as native;
use chrono::Utc;
use emath::{Rect, Vec2, pos2, vec2};

const FLIGHT: Duration = Duration::from_millis(380);
const ALERT_TIME: Duration = Duration::from_secs(6);
const WING: f32 = 32.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Compact,
    Detail,
    Alert,
}

#[derive(Clone, Copy)]
struct Flight {
    start: Instant,
    from: Vec2,
}

impl Flight {
    // Underdamped step response, evaluated against elapsed time rather than frame count.
    fn progress(self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= FLIGHT {
            return 1.;
        }
        let t = elapsed.as_secs_f32();
        1. - (-19. * t).exp() * ((18. * t).cos() + 19. / 18. * (18. * t).sin())
    }
}

#[derive(Default)]
pub(crate) struct Notch {
    mode: Mode,
    cutout: Vec2,
    target: Vec2,
    flight: Option<Flight>,
    hover: Option<Instant>,
    alert_until: Option<Instant>,
    dismissed: bool,
    repaint: bool,
    pub(super) menu_requested: bool,
}

impl Notch {
    pub(crate) fn alert(&mut self, now: Instant) {
        self.alert_until = Some(now + ALERT_TIME);
        self.repaint = true;
    }

    pub(super) fn dismiss(&mut self) {
        self.alert_until = None;
        self.dismissed = true;
    }

    pub(super) fn take_repaint(&mut self) -> bool {
        std::mem::take(&mut self.repaint)
    }

    fn size(&self, now: Instant) -> Vec2 {
        self.flight.map_or(self.target, |f| {
            (f.from + (self.target - f.from) * f.progress(now)).max(self.cutout)
        })
    }

    fn update_hover(&mut self, inside: bool, now: Instant, delay: &mut Duration) -> bool {
        let showing = self.mode == Mode::Detail;
        if !inside {
            self.dismissed = false;
        }
        if self.dismissed || self.alert_until.is_some() {
            self.hover = None;
            return false;
        }
        if inside == showing {
            self.hover = None;
            return showing;
        }
        let wait = Duration::from_millis(if inside { 120 } else { 160 });
        let elapsed = now.saturating_duration_since(*self.hover.get_or_insert(now));
        if elapsed >= wait {
            self.hover = None;
            inside
        } else {
            *delay = (*delay).min(wait - elapsed);
            showing
        }
    }

    fn transition(&mut self, mode: Mode, size: Vec2, now: Instant, reduce: bool) {
        if self.mode != mode || self.target != size {
            let from = self.size(now);
            self.flight = (!reduce && self.mode != mode && from != Vec2::ZERO)
                .then_some(Flight { start: now, from });
            self.target = size;
            self.mode = mode;
            self.repaint = true;
        }
        if let Some(f) = self.flight
            && (reduce || now >= f.start + FLIGHT)
        {
            self.flight = None;
            self.repaint = true;
        }
    }
}

// Allow the comparison sign on off-scale values without dropping a digit.
fn compact_width(value: &str) -> f32 {
    WING + (value.chars().count().saturating_sub(3) as f32 * 7.)
}

fn anchored(camera: Rect, size: Vec2) -> Rect {
    let half = (size.x * 0.5).ceil();
    Rect::from_min_size(
        pos2(camera.center().x - half, camera.top()),
        vec2(half * 2., size.y.ceil()),
    )
}

struct Compact {
    value: String,
    detail: String,
    stale: bool,
}
impl Compact {
    fn new(
        config: &Config,
        snapshot: &crate::services::Snapshot,
        now: chrono::DateTime<Utc>,
    ) -> Self {
        let r = snapshot.readings.last();
        let value = r.map_or_else(|| "—".to_owned(), |r| r.display(config.unit));
        let stale = r.is_some_and(|r| r.stale(now));
        let mut detail = String::new();
        if !stale {
            if config.notch.delta
                && let Some((d, _)) = snapshot.current_delta(now)
            {
                detail = config.unit.delta(d);
            }
            if config.notch.trend {
                if !detail.is_empty() {
                    detail.push(' ');
                }
                detail.push_str(r.map_or("—", |r| r.trend.arrow()));
            }
        }
        Self {
            value,
            detail,
            stale,
        }
    }

    fn wing(&self) -> f32 {
        compact_width(&self.value).max(12. + self.detail.chars().count() as f32 * 9.)
    }
}

pub(super) fn placement(m: &mut Model, delay: &mut Duration) -> Option<Rect> {
    let wants_notch = m.config.primary_display.resolve(true) == crate::display::Active::Notch;
    let Some(camera) = wants_notch.then(native::camera_cutout).flatten() else {
        m.notch = Notch::default();
        return None;
    };
    let now = Instant::now();
    let reduce = m.reduce_effects() || native::reduce_motion();
    let state = &mut m.notch;
    let reading = Compact::new(&m.config, &m.snapshot, Utc::now());
    state.cutout = camera.size();
    let compact = state.cutout + vec2(2. * reading.wing(), 0.);
    let detail = state.cutout + vec2(250., 277.);
    let alert = state.cutout + vec2(212., 72.);
    if let Some(end) = state.alert_until {
        if !m.config.notch.alerts
            || end <= now
            || !matches!(&m.active_alerts, Some((g, kinds)) if *g == m.generation && !kinds.is_empty())
        {
            state.alert_until = None;
        } else {
            *delay = (*delay).min(end - now);
        }
    }
    let bounds = anchored(
        camera,
        if state.mode == Mode::Detail {
            detail
        } else {
            compact
        },
    );
    let expanded = if m.config.notch.hover {
        let inside = native::pointer_inside(bounds).unwrap_or(state.mode == Mode::Detail);
        state.update_hover(inside, now, delay)
    } else {
        state.hover = None;
        state.dismissed = false;
        false
    };
    let (mode, target) = if state.alert_until.is_some() {
        (Mode::Alert, alert)
    } else if expanded {
        (Mode::Detail, detail)
    } else {
        (Mode::Compact, compact)
    };
    state.transition(mode, target, now, reduce);
    // Keep a stable Metal drawable for the whole spring. After it settles the native
    // hit area contracts to the content, releasing the rest of the desktop.
    let size = if let Some(f) = state.flight {
        *delay = (*delay).min(f.start + FLIGHT - now);
        target.max(f.from) + vec2(12., 12.)
    } else {
        target
    };
    Some(anchored(camera, size))
}

impl Ui {
    fn compact_notch(&self, m: &Model) -> Div {
        let data = Compact::new(&m.config, &m.snapshot, Utc::now());
        let label = m.snapshot.readings.last().map_or_else(
            || Text::NoReading.get().to_owned(),
            |r| {
                format!(
                    "{} {} {} · {}",
                    data.value,
                    m.config.unit.label(),
                    data.detail,
                    dashboard::freshness(r)
                )
            },
        );
        let demo = m.snapshot.state == State::Simulation;
        let wing = data.wing();
        let slot = || {
            col()
                .w(px(wing))
                .gap_0()
                .items_center()
                .justify_center()
                .line_height(relative(1.))
        };
        let left = slot().child(
            div()
                .id("notch-reading")
                .role(Role::Label)
                .aria_label(label)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if data.stale || m.snapshot.readings.is_empty() {
                    self.p.secondary
                } else if m.config.notch.color {
                    self.p.reading(m)
                } else {
                    self.p.text
                })
                .child(data.value),
        );
        let right = if data.stale {
            slot().child(Symbol::Stale.draw(self.p.secondary, 13.))
        } else {
            slot().child(
                div()
                    .text_size(px(if data.detail.chars().count() > 2 {
                        13.
                    } else {
                        16.
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.p.reading(m))
                    .child(data.detail),
            )
        };
        row()
            .gap_0()
            .h(px(m.notch.cutout.y))
            .child(left)
            .child(div().w(px(m.notch.cutout.x)).flex_none())
            .child(right.when(demo, |s| {
                s.child(
                    div()
                        .text_size(px(8.))
                        .text_color(self.p.amber)
                        .child(Text::Demo.get()),
                )
            }))
    }

    fn detail_notch(&self, m: &Model) -> Div {
        let head = row()
            .h(px(m.notch.cutout.y))
            .flex_none()
            .justify_between()
            .child(
                row()
                    .gap_1()
                    .child(Symbol::Source.draw(self.p.green, 14.))
                    .child(heading("Easy Glucose").text_size(px(12.))),
            )
            .child(self.tool(
                Symbol::Open,
                Text::OpenApp,
                false,
                false,
                Model::show_dashboard,
            ));
        col()
            .size_full()
            .px(px(19.))
            .pb(px(14.))
            .gap(px(6.))
            .child(head)
            .child(self.summary(m, true))
            .child(self.chart(m, 138., Surface::Notch))
            .child(div().flex_1())
            .child(self.periods(m))
    }

    fn alert_notch(&self, m: &Model) -> Div {
        use crate::alerts::Kind;
        let labels = m
            .active_alerts
            .as_ref()
            .filter(|(g, _)| *g == m.generation)
            .map(|(_, kinds)| {
                kinds
                    .iter()
                    .map(|k| {
                        match k {
                            Kind::Low => Text::LowAlarm,
                            Kind::High => Text::HighAlarm,
                            _ => k.title(),
                        }
                        .get()
                    })
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .unwrap_or_default();
        let top = row()
            .h(px(m.notch.cutout.y))
            .justify_between()
            .child(
                row()
                    .gap_1()
                    .child(Symbol::Alerts.draw(self.p.red, 14.))
                    .child(
                        heading(Text::Alerts.get())
                            .text_size(px(12.))
                            .text_color(self.p.red),
                    ),
            )
            .child(
                row()
                    .when(m.snapshot.state == State::Simulation, |s| {
                        s.child(self.badge(Text::Demo.get(), self.p.amber))
                    })
                    .child(self.tool(Symbol::Close, Text::Close, false, false, |m| {
                        m.notch.dismiss()
                    })),
            );
        let info = col()
            .gap_1()
            .items_end()
            .child(heading(labels).text_size(px(14.)).text_right())
            .when_some(m.snapshot.readings.last(), |s, r| {
                s.child(self.hint(dashboard::freshness(r)).text_right())
            });
        col().size_full().px_4().child(top).child(
            row()
                .justify_between()
                .child(self.value(m, 36., true, true).flex_none())
                .child(info),
        )
    }

    pub(super) fn notch(&self, m: &Model, w: &Window) -> impl IntoElement + use<> {
        let now = Instant::now();
        let n = &m.notch;
        let size = n.size(now);
        if let Some(f) = n.flight
            && now < f.start + FLIGHT
        {
            w.request_animation_frame();
        }
        let body = match n.mode {
            Mode::Compact => self.compact_notch(m),
            Mode::Detail => self.detail_notch(m),
            Mode::Alert => self.alert_notch(m),
        };
        let opacity = n
            .flight
            .map_or(1., |f| ((f.progress(now) - 0.3) / 0.65).clamp(0., 1.));
        let shape = col()
            .w(px(size.x))
            .h(px(size.y))
            .rounded_b(px((size.y * 0.3).clamp(9., 26.)))
            .overflow_hidden()
            .bg(rgb(0))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px((size.x - n.target.x) / 2.))
                    .w(px(n.target.x))
                    .h(px(n.target.y))
                    .opacity(opacity)
                    .child(body),
            );
        let left = self.model.clone();
        let right = self.model.clone();
        col().size_full().items_center().child(
            shape
                .cursor_pointer()
                // GPUI updates cursor styles only for the active window.
                .on_mouse_move(|event, w, _| {
                    if !w.is_window_active() && event.pressed_button.is_none() {
                        objc2_app_kit::NSCursor::pointingHandCursor().set();
                    }
                })
                .on_mouse_exit(|_, w, _| w.refresh())
                // Toolbar buttons and period controls consume their own mouse-down.
                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                    let mut m = left.borrow_mut();
                    m.notch.dismiss();
                    m.show_dashboard();
                })
                .on_mouse_down(MouseButton::Right, move |_, _, _| {
                    let mut m = right.borrow_mut();
                    if m.tray.is_some() {
                        m.notch.menu_requested = true;
                        m.ctx.wake();
                    } else {
                        m.show_dashboard();
                        m.page = Page::Settings;
                    }
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_options_are_independent_and_old_readings_always_keep_the_clock() {
        use crate::core::{Reading, Trend, Unit};
        let now = Utc::now();
        let mut c = Config {
            unit: Unit::Mgdl,
            ..Config::default()
        };
        let mut s = crate::services::Snapshot::default();
        assert_eq!(Compact::new(&c, &s, now).value, "—");
        s.readings = vec![
            Reading {
                mgdl: 125,
                measured_at: now - chrono::Duration::minutes(5),
                trend: Trend::Flat,
                limit: None,
            },
            Reading {
                mgdl: 104,
                measured_at: now,
                trend: Trend::DoubleDown,
                limit: None,
            },
        ]
        .into();
        for (trend, delta, detail) in [
            (true, true, "-21 ↓↓"),
            (true, false, "↓↓"),
            (false, true, "-21"),
            (false, false, ""),
        ] {
            c.notch.trend = trend;
            c.notch.delta = delta;
            let fresh = Compact::new(&c, &s, now);
            assert_eq!(fresh.detail, detail);
            assert!(!fresh.stale);
            assert!(fresh.wing() >= compact_width("104"));
            let stale = Compact::new(&c, &s, now + chrono::Duration::minutes(10));
            assert!(stale.stale && stale.detail.is_empty());
            assert_eq!(stale.value, "104");
        }
    }

    #[test]
    fn compact_values_leave_the_camera_free() {
        let camera = Rect::from_min_size(pos2(645.5, 0.), vec2(179., 32.));
        for (value, width) in [("6,8", 32.), ("180", 32.), ("12.4", 39.), ("> 400", 46.)] {
            let wing = compact_width(value);
            assert_eq!(wing, width);
            let r = anchored(camera, camera.size() + vec2(2. * wing, 0.));
            assert_eq!(r.center().x, 735.);
            assert_eq!(r.top(), 0.);
            assert!(r.left() + wing <= camera.left() && r.right() - wing >= camera.right());
        }
    }

    #[test]
    fn spring_reverses_from_the_visible_frame_and_stops() {
        let now = Instant::now();
        let small = vec2(243., 32.);
        let full = vec2(429., 309.);
        let mut n = Notch::default();
        n.transition(Mode::Compact, small, now, false);
        assert!(n.flight.is_none());
        n.transition(Mode::Detail, full, now, false);
        assert_eq!(n.size(now), small);
        let peak = n.size(now + Duration::from_millis(175));
        assert!(peak.y > full.y && peak.y < full.y + 12.);
        let t = now + Duration::from_millis(70);
        let mid = n.size(t);
        n.transition(Mode::Compact, small, t, false);
        assert_eq!(n.size(t), mid);
        n.transition(Mode::Compact, small, t + FLIGHT, false);
        assert!(n.flight.is_none());
        assert_eq!(n.size(t + FLIGHT), small);
        n.transition(Mode::Detail, full, t + FLIGHT, true);
        assert!(n.flight.is_none());
        assert_eq!(n.size(t + FLIGHT), full);
    }

    #[test]
    fn hover_is_debounced_and_alerts_take_priority() {
        let now = Instant::now();
        let mut delay = Duration::from_secs(30);
        let mut n = Notch::default();
        assert!(!n.update_hover(true, now, &mut delay));
        assert_eq!(delay, Duration::from_millis(120));
        assert!(!n.update_hover(false, now + Duration::from_millis(50), &mut delay));
        assert!(!n.update_hover(true, now + Duration::from_millis(130), &mut delay));
        assert!(n.update_hover(true, now + Duration::from_millis(260), &mut delay));
        n.mode = Mode::Detail;
        assert!(n.update_hover(false, now + Duration::from_millis(270), &mut delay));
        n.alert(now);
        assert!(!n.update_hover(true, now + Duration::from_millis(300), &mut delay));
        n.dismiss();
        assert!(!n.update_hover(true, now + Duration::from_millis(500), &mut delay));
        assert!(n.alert_until.is_none());
    }
}
