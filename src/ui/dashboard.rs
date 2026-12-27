use super::*;
#[cfg(test)]
use crate::core::Unit;
use crate::core::{GAP_SECONDS, Limit, Reading, STALE_SECONDS, nearest_reading};
use chrono::{Local, Utc};
pub fn freshness(reading: &Reading) -> String {
    relative_age(reading.age_seconds(Utc::now()))
}

fn relative_age(age: i64) -> String {
    if age < -60 {
        return Text::Clock.get().into();
    }
    if age < 60 {
        return Text::JustNow.get().into();
    }
    let minutes = (age % 3600) / 60;
    let duration = if age < 3600 {
        format!("{minutes} {}", Text::Minute.get())
    } else if minutes == 0 {
        format!("{} {}", age / 3600, Text::Hour.get())
    } else {
        format!(
            "{} {} {minutes} {}",
            age / 3600,
            Text::Hour.get(),
            Text::Minute.get()
        )
    };
    let elapsed = Text::Ago.get().replace("{duration}", &duration);
    if age >= STALE_SECONDS {
        format!("{elapsed} · {}", Text::Stale.get())
    } else {
        elapsed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Zone {
    Below,
    Within,
    Above,
}

fn glucose_zone(reading: &Reading, config: &Config) -> Zone {
    match reading.limit {
        Some(Limit::Below(bound)) if bound <= config.low => Zone::Below,
        Some(Limit::Above(bound)) if bound >= config.high => Zone::Above,
        _ if reading.mgdl < config.low => Zone::Below,
        _ if reading.mgdl > config.high => Zone::Above,
        _ => Zone::Within,
    }
}

fn visible_readings(readings: &[Reading], start: i64, end: i64) -> &[Reading] {
    // The history is sorted by measurement time.
    let first = readings.partition_point(|r| r.measured_at.timestamp() < start);
    let past_last = readings.partition_point(|r| r.measured_at.timestamp() <= end);
    &readings[first..past_last]
}

// Geometry is normalized so the dashboard, preview and widget can share one
// entry. Screen coordinates and the tooltip are resolved at paint time.
#[derive(PartialEq)]
struct ChartKey {
    generation: u64,
    revision: u64,
    period: u8,
    limits: (u16, u16),
    dark: bool,
    clock: i64,
}
struct Chart {
    key: ChartKey,
    start: i64,
    end: i64,
    floor: f32,
    ceil: f32,
    data: Vec<Reading>,
    dots: Vec<(f32, f32, Rgba)>,
    ticks: Vec<(f32, String)>,
}
#[cfg(target_os = "macos")]
fn chart_pointer(
    surface: Surface,
    gpui_mouse: Option<gpui::Point<gpui::Pixels>>,
    notch_pointer: impl FnOnce() -> Option<emath::Pos2>,
) -> Option<gpui::Point<gpui::Pixels>> {
    // GPUI equates hover with keyboard focus on macOS. The non-activating
    // notch must work while another app stays key, even across a resize.
    if surface == Surface::Notch {
        return notch_pointer().map(|p| point(px(p.x), px(p.y)));
    }
    gpui_mouse
}

impl Chart {
    fn nearest(&self, time: f64) -> Option<&Reading> {
        let i = self
            .data
            .partition_point(|r| (r.measured_at.timestamp() as f64) < time);
        nearest_reading(
            &self.data[i.saturating_sub(1)..(i + 1).min(self.data.len())],
            time,
            self.start as f64,
            self.end as f64,
        )
    }
}

#[derive(Default)]
pub(crate) struct ChartCache(RefCell<Option<Rc<Chart>>>);
impl ChartCache {
    fn get(
        &self,
        readings: &[Reading],
        c: &Config,
        p: Palette,
        version: (u64, u64),
        now: i64,
    ) -> Rc<Chart> {
        let key = ChartKey {
            generation: version.0,
            revision: version.1,
            period: c.period_hours,
            limits: (c.low, c.high),
            dark: p.dark,
            clock: now.div_euclid(30),
        };
        let mut cache = self.0.borrow_mut();
        if let Some(old) = cache.as_ref().filter(|v| v.key == key) {
            return old.clone();
        }
        let start = now - i64::from(c.period_hours) * 3600;
        let end = now + i64::from(c.period_hours) * 54;
        let data = visible_readings(readings, start, end).to_vec();
        let floor = data
            .iter()
            .map(|r| r.mgdl as f32)
            .fold(c.low as f32, f32::min)
            - 20.;
        let ceil = data
            .iter()
            .map(|r| r.mgdl as f32)
            .fold(c.high as f32, f32::max)
            + 20.;
        let x = |t: i64| (t - start) as f32 / (end - start) as f32;
        let dots = data
            .iter()
            .map(|r| {
                (
                    x(r.measured_at.timestamp()),
                    (ceil - r.mgdl as f32) / (ceil - floor),
                    p.zone(glucose_zone(r, c)),
                )
            })
            .collect();
        let ticks = (0..=4)
            .filter_map(|i| {
                let t = start + i * (now - start) / 4;
                let dt = chrono::DateTime::from_timestamp(t, 0)?;
                Some((x(t), dt.with_timezone(&Local).format("%H:%M").to_string()))
            })
            .collect();
        let chart = Rc::new(Chart {
            key,
            start,
            end,
            floor,
            ceil,
            data,
            dots,
            ticks,
        });
        *cache = Some(chart.clone());
        chart
    }
}

impl Palette {
    fn zone(self, z: Zone) -> Rgba {
        match z {
            Zone::Below => self.red,
            Zone::Within => self.green,
            Zone::Above => self.amber,
        }
    }
    pub(super) fn reading(self, m: &Model) -> Rgba {
        m.snapshot
            .readings
            .last()
            .filter(|r| !r.stale(Utc::now()))
            .map_or(self.muted, |r| self.zone(glucose_zone(r, &m.config)))
    }
}
impl Ui {
    pub(super) fn periods(&self, m: &Model) -> Div {
        let mut controls = self.segments();
        for h in Config::HISTORY_PERIODS {
            controls = controls.child(
                self.segment(
                    format!("{h} {}", Text::Hour.get()),
                    m.config.period_hours == h,
                    move |m| m.config.period_hours = h,
                )
                .px_2()
                .flex_grow(1.),
            );
        }
        controls
    }
    pub(super) fn value(&self, m: &Model, font: f32, trend: bool, unit: bool) -> Div {
        let reading = m.snapshot.readings.last();
        let value = reading.map_or_else(|| "—".into(), |r| r.display(m.config.unit));
        let arrow = reading
            .filter(|r| trend && !r.stale(Utc::now()))
            .map_or("", |r| r.trend.arrow());
        let color = self.p.reading(m);
        let description = format!(
            "{} {} {} {}",
            value,
            m.config.unit.label(),
            arrow,
            reading
                .map(freshness)
                .unwrap_or_else(|| Text::NoReading.get().into())
        );
        row()
            .gap_2()
            .line_height(relative(1.1))
            .child(
                div()
                    .id("reading")
                    .role(Role::Label)
                    .aria_label(description)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(font))
                    .child(value),
            )
            .when(!arrow.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(px(font * 0.62))
                        .text_color(color)
                        .child(arrow),
                )
            })
            .when(unit, |s| s.child(self.hint(m.config.unit.label())))
    }
    pub(super) fn summary(&self, m: &Model, small: bool) -> Div {
        let mut box_ = col().gap_1();
        if let Some(r) = m.snapshot.readings.last() {
            let mut values = row().flex_wrap().justify_between().child(self.value(
                m,
                if small { 38. } else { 60. },
                true,
                true,
            ));
            if let Some((change, mins)) = m.snapshot.current_delta(Utc::now()) {
                let unit = m.config.unit;
                let delta = if change == 0. {
                    unit.format(0.)
                } else {
                    unit.delta(change)
                };
                values =
                    values.child(
                        col()
                            .items_end()
                            .gap_0()
                            .child(
                                heading(format!("{delta} {}", unit.label()))
                                    .text_size(px(if small { 16. } else { 20. })),
                            )
                            .child(self.hint(format!(
                                "{} · {mins} {}",
                                r.trend.label(),
                                Text::Minute.get()
                            ))),
                    );
            }
            let mut status = row().flex_wrap();
            if m.snapshot.state == State::Simulation {
                status = status.child(self.badge(Text::Demo.get(), self.p.amber))
            }
            if !r.stale(Utc::now()) {
                let zone = glucose_zone(r, &m.config);
                if zone != Zone::Within {
                    status = status.child(
                        self.badge(
                            if zone == Zone::Below {
                                Text::Below
                            } else {
                                Text::Above
                            }
                            .get(),
                            self.p.zone(zone),
                        ),
                    )
                }
            }
            status = status.child(self.hint(format!(
                "{} {}  ·  {}",
                Text::Measured.get(),
                r.measured_at.with_timezone(&Local).format("%H:%M"),
                freshness(r)
            )));
            box_ = box_.child(values).child(status);
        } else if m.snapshot.state.needs_account() {
            box_ = box_
                .child(self.hint(Text::ConnectHint.get()))
                .child(self.button(Text::ConnectSource.get(), true, |m| {
                    m.show_dashboard();
                    m.page = Page::Settings;
                    m.settings_tab = 1;
                }));
        } else {
            box_ = box_.child(self.hint(Text::Waiting.get()))
        }
        box_
    }
    pub(super) fn dashboard(&self, m: &Model) -> Div {
        let mut view = col().gap_3();
        let s = &m.snapshot;
        let mut status = row().justify_between().flex_wrap().child(self.button(
            format!("{}  ·  {}", s.provider.label(), s.state.label()),
            false,
            |a| {
                a.page = Page::Settings;
                a.settings_tab = 1;
            },
        ));
        let mut actions = row().flex_wrap();
        if let Some(sync) = s.last_sync {
            actions = actions.child(self.hint(format!(
                "{} {}",
                Text::Synced.get(),
                sync.with_timezone(&Local).format("%H:%M")
            )))
        }
        if m.can_refresh() {
            actions = actions.child(self.tool(
                Symbol::Refresh,
                Text::Refresh,
                true,
                false,
                Model::refresh,
            ))
        }
        status = status.child(actions);
        if let Some(error) = &s.error {
            view = view.child(
                div()
                    .text_color(self.p.red)
                    .child(crate::i18n::notice(error).to_string()),
            )
        }
        let c = &m.config;
        let legend = row()
            .flex_wrap()
            .child(self.badge(
                format!("{}  {}", Text::Low.get(), c.unit.format(c.low.into())),
                self.p.red,
            ))
            .child(self.badge(
                format!("{}  {}", Text::High.get(), c.unit.format(c.high.into())),
                self.p.amber,
            ))
            .child(self.hint(c.unit.label()));
        view = view
            .child(
                self.card()
                    .child(status)
                    .child(div().h(px(1.)).bg(self.p.divider))
                    .child(self.summary(m, false)),
            )
            .child(
                self.card()
                    .gap_3()
                    .child(
                        row()
                            .flex_wrap()
                            .justify_between()
                            .child(heading(Text::History.get()))
                            .child(self.periods(m)),
                    )
                    .child(self.chart(m, 260., Surface::Main))
                    .child(legend),
            );
        if s.state == State::Simulation {
            view = view.child(self.hint(Text::DemoDisclaimer.get()))
        }
        view
    }
    pub(super) fn preview(&self, m: &Model) -> Div {
        // The macOS material and its border live under the transparent Metal view.
        let panel = col().size_full();
        #[cfg(target_os = "macos")]
        // Keep labels legible even over a bright desktop in dark mode.
        let panel = panel
            .bg(self.p.surface.alpha(if self.p.dark { 0.66 } else { 0.48 }))
            .p(px(14.));
        #[cfg(windows)]
        let panel = panel.bg(self.p.surface).rounded_xl().p_3();
        panel
            .child(
                row()
                    .gap_1()
                    .child(self.tool(
                        Symbol::Pulse,
                        Text::Dashboard,
                        true,
                        false,
                        Model::show_dashboard,
                    ))
                    .child(div().flex_1())
                    .child(
                        self.tool(Symbol::Settings, Text::Settings, true, false, |m| {
                            m.show_dashboard();
                            m.page = Page::Settings
                        }),
                    )
                    .child(self.tool(Symbol::Close, Text::Close, false, false, |m| {
                        m.popover.close(Instant::now())
                    })),
            )
            .child(div().h(px(1.)).bg(self.p.divider))
            .child(self.summary(m, true))
            .child(self.periods(m))
            .child(self.chart(m, 172., Surface::Preview))
    }
    pub(super) fn chart(
        &self,
        m: &Model,
        height: f32,
        surface: Surface,
    ) -> impl IntoElement + use<> {
        let mini = surface == Surface::Widget;
        let p = self.p;
        let c = &m.config;
        let hours = c.period_hours;
        let chart = m.chart.get(
            &m.snapshot.readings,
            c,
            p,
            (m.generation, m.data_revision),
            Utc::now().timestamp(),
        );
        let (start, end, floor, ceil) = (chart.start, chart.end, chart.floor, chart.ceil);
        let frame = div().w_full().h(px(height)).flex_none();
        if chart.data.is_empty() {
            let label = if m.snapshot.readings.is_empty() {
                Text::NoData.get().into()
            } else {
                Text::NoDataPeriod
                    .get()
                    .replace("{hours}", &hours.to_string())
            };
            return frame
                .flex()
                .items_center()
                .justify_center()
                .child(self.hint(label))
                .into_any_element();
        }
        let (low, high, unit) = (c.low as f32, c.high as f32, c.unit);
        let reduce_effects = m.reduce_effects();
        let plot = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let width = f32::from(bounds.size.width) - if mini { 12. } else { 53. };
                let height = f32::from(bounds.size.height) - if mini { 12. } else { 34. };
                if width < 10. || height < 10. {
                    return;
                }
                let origin = bounds.origin + point(px(6.), px(6.));
                let at = |x: f32, y: f32| origin + point(px(x), px(y));
                let y = |v: f32| (ceil - v) / (ceil - floor) * height;
                let x = |t: i64| (t - start) as f32 / (end - start) as f32 * width;
                let rect =
                    |x: f32, y: f32, a: f32, b: f32| Bounds::new(at(x, y), size(px(a), px(b)));
                let text =
                    |w: &mut Window, cx: &mut gpui::App, s: String, x: f32, y: f32, color: Rgba| {
                        let run = TextRun {
                            len: s.len(),
                            font: w.text_style().font(),
                            color: color.into(),
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = w.text_system().shape_line(s.into(), px(11.), &[run], None);
                        let _ = line.paint(at(x, y), px(16.), TextAlign::Left, None, w, cx);
                    };
                w.paint_quad(fill(
                    rect(0., y(high), width, y(low) - y(high)),
                    p.green.alpha(0.065),
                ));
                if !mini {
                    for (position, label) in &chart.ticks {
                        let xx = position * width;
                        w.paint_quad(fill(rect(xx, 0., 1., height), p.line));
                        text(
                            w,
                            cx,
                            label.clone(),
                            (xx - 14.).max(0.),
                            height + 6.,
                            p.muted,
                        );
                    }
                }
                for (value, color) in [(low, p.red), (high, p.amber)] {
                    w.paint_quad(fill(rect(0., y(value), width, 1.), color.alpha(0.65)));
                    if !mini {
                        text(
                            w,
                            cx,
                            unit.format(value.into()),
                            width + 5.,
                            y(value) - 8.,
                            color,
                        )
                    }
                }
                let mouse = w.is_window_hovered().then(|| w.mouse_position());
                #[cfg(target_os = "macos")]
                let mouse = chart_pointer(surface, mouse, crate::platform::widget::notch_pointer);
                let hover = if let Some(mouse) = mouse.filter(|p| bounds.contains(p)) {
                    let time = start as f64
                        + f64::from((mouse.x - origin.x) / px(width)) * (end - start) as f64;
                    chart.nearest(time).map(|r| (r, time))
                } else {
                    None
                };
                for (i, &(nx, ny, color)) in chart.dots.iter().enumerate() {
                    let (xx, yy) = (nx * width, ny * height);
                    let latest = i + 1 == chart.dots.len();
                    let selected = hover.is_some_and(|(v, _)| std::ptr::eq(v, &chart.data[i]));
                    let radius = if selected || latest {
                        if mini { 3. } else { 4.5 }
                    } else if mini {
                        1.55
                    } else {
                        2.6
                    };
                    if !reduce_effects && (latest || selected) {
                        w.paint_quad(
                            fill(
                                rect(xx - radius * 2., yy - radius * 2., radius * 4., radius * 4.),
                                color.alpha(0.18),
                            )
                            .corner_radii(px(radius * 2.)),
                        )
                    }
                    w.paint_quad(
                        fill(
                            rect(xx - radius, yy - radius, radius * 2., radius * 2.),
                            color,
                        )
                        .corner_radii(px(radius)),
                    );
                }
                if let Some((r, time)) = hover {
                    let xx = x(r.measured_at.timestamp());
                    w.paint_quad(fill(rect(xx, 0., 1., height), p.accent));
                    let distance = (time - r.measured_at.timestamp() as f64).abs();
                    let mut lines = vec![format!(
                        "{} {}  ·  {}",
                        r.display(unit),
                        unit.label(),
                        r.measured_at.with_timezone(&Local).format("%H:%M")
                    )];
                    if distance > GAP_SECONDS as f64 / 2. {
                        lines.push(format!(
                            "{} · {} {}",
                            Text::Nearest.get(),
                            (distance / 60.).ceil(),
                            Text::Minute.get()
                        ))
                    }
                    let tw = 156_f32.min(width);
                    let tx = if xx + tw + 8. > width {
                        (xx - tw - 8.).max(0.)
                    } else {
                        xx + 8.
                    };
                    w.paint_quad(
                        fill(rect(tx, 0., tw, lines.len() as f32 * 16. + 8.), p.ink)
                            .corner_radii(px(6.)),
                    );
                    for (i, line) in lines.into_iter().enumerate() {
                        text(w, cx, line, tx + 6., 4. + i as f32 * 16., p.panel)
                    }
                }
            },
        )
        .size_full();
        frame
            .id("history")
            .on_mouse_move(|_, w, _| w.refresh())
            .on_hover(|_, w, _| w.refresh())
            .child(plot)
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn notch_hover_follows_the_live_pointer_even_without_keyboard_focus() {
        let bounds = Bounds::new(point(px(19.), px(106.)), size(px(372.), px(138.)));
        let stale = point(px(20.), px(110.));
        let mouse = emath::pos2(180., 154.);
        let hover = |surface, cached, native| {
            chart_pointer(surface, cached, || native).filter(|p| bounds.contains(p))
        };
        for cached in [None, Some(stale)] {
            assert_eq!(
                hover(Surface::Notch, cached, Some(mouse)),
                Some(point(px(180.), px(154.)))
            );
            assert_eq!(hover(Surface::Notch, cached, None), None);
            assert_eq!(
                hover(Surface::Notch, cached, Some(emath::pos2(180., 260.))),
                None
            );
        }
        for other in [Surface::Main, Surface::Preview, Surface::Widget] {
            assert_eq!(hover(other, None, Some(mouse)), None);
            assert_eq!(hover(other, Some(stale), None), Some(stale));
        }
    }

    #[test]
    fn cache_shares_geometry_and_invalidates_without_changing_hover_selection() {
        let cache = ChartCache::default();
        let mut c = Config::default();
        let p = Palette::new(crate::storage::Theme::Light, WindowAppearance::Light);
        let readings: Vec<_> = [120, 300, 900]
            .into_iter()
            .map(|t| Reading {
                mgdl: 100,
                measured_at: chrono::DateTime::from_timestamp(t, 0).unwrap(),
                trend: crate::core::Trend::Flat,
                limit: None,
            })
            .collect();
        let get = |c: &Config, p, version, t| cache.get(&readings, c, p, version, t);
        let a = get(&c, p, (0, 1), 900);
        c.unit = Unit::Mgdl;
        assert!(Rc::ptr_eq(&a, &get(&c, p, (0, 1), 929)));
        for t in [0., 120., 210., 211., 600., 800., 980.] {
            assert_eq!(
                a.nearest(t),
                nearest_reading(&readings, t, a.start as f64, a.end as f64)
            );
        }
        let mut old = a;
        for (period, low, dark, version, time) in [
            (6, 70, false, (0, 1), 930),
            (6, 70, false, (0, 2), 930),
            (6, 70, false, (1, 2), 930),
            (3, 70, false, (1, 2), 930),
            (3, 110, false, (1, 2), 930),
            (3, 110, true, (1, 2), 930),
        ] {
            c.period_hours = period;
            c.low = low;
            let new = get(&c, Palette { dark, ..p }, version, time);
            assert!(!Rc::ptr_eq(&old, &new));
            old = new;
        }
    }

    #[test]
    fn sample_colors_respect_exact_values_and_sensor_limits_in_both_units() {
        for unit in [Unit::Mmol, Unit::Mgdl] {
            let config = Config {
                unit,
                low: 40,
                high: 400,
                ..Config::default()
            };
            for (mgdl, limit, expected) in [
                (39, None, Zone::Below),
                (40, Some(Limit::Below(40)), Zone::Below),
                (40, None, Zone::Within),
                (400, None, Zone::Within),
                (400, Some(Limit::Above(400)), Zone::Above),
                (401, None, Zone::Above),
            ] {
                let reading = Reading {
                    mgdl,
                    limit,
                    measured_at: Utc::now(),
                    trend: crate::core::Trend::Flat,
                };
                assert_eq!(glucose_zone(&reading, &config), expected);
            }
        }
    }

    #[test]
    fn chart_period_excludes_old_readings_and_includes_both_edges() {
        let now = Utc::now();
        let history = [24, 3, 0].map(|hours| Reading {
            measured_at: now - chrono::Duration::hours(hours),
            mgdl: 100,
            trend: crate::core::Trend::Flat,
            limit: None,
        });
        let end = now.timestamp();
        let start = end - 3 * 3600;
        assert!(visible_readings(&history[..1], start, end).is_empty());
        assert_eq!(visible_readings(&history, start, end), &history[1..]);
    }

    #[test]
    fn relative_age_keeps_clock_and_stale_indicators_at_their_boundaries() {
        assert_eq!(relative_age(-61), Text::Clock.get());
        assert_eq!(relative_age(-60), Text::JustNow.get());
        assert_eq!(relative_age(59), Text::JustNow.get());
        assert_eq!(relative_age(120), "2 min ago");
        assert_eq!(relative_age(STALE_SECONDS - 1), "9 min ago");
        assert_eq!(relative_age(STALE_SECONDS), "10 min ago · Stale reading");
        assert_eq!(relative_age(3600), "1 h ago · Stale reading");
        assert_eq!(relative_age(3660), "1 h 1 min ago · Stale reading");
    }
}
