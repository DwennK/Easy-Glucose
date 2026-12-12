use crate::ui::{self, theme};
use crate::{
    app::App,
    core::Unit,
    i18n::Text,
    report::{self, duration, glucose, percent},
    services::State,
    statistics::{Report, Summary, Window},
};
use chrono::{Duration, Local, NaiveDate, Timelike};
use eframe::egui::{self, RichText, vec2};

pub(crate) struct View {
    days: i64,
    custom: Option<(NaiveDate, NaiveDate)>,
    cache: Option<(u64, Report)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            days: 7,
            custom: None,
            cache: None,
        }
    }
}
impl View {
    pub fn invalidate(&mut self) {
        self.cache = None;
    }
    fn period(&mut self, ui: &mut egui::Ui, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        let days = Text::Days.get().to_lowercase();
        ui::segments(
            ui,
            &mut self.days,
            ui::SegmentStyle::Control,
            &[
                (1, ui::Segment::Text(Text::Today.get())),
                (7, ui::Segment::Text(&format!("7 {days}"))),
                (14, ui::Segment::Text(&format!("14 {days}"))),
                (30, ui::Segment::Text(&format!("30 {days}"))),
                (0, ui::Segment::Text(Text::Custom.get())),
            ],
        );
        if self.days != 0 {
            return (today - Duration::days(self.days - 1), today);
        }
        let (first, last) = self
            .custom
            .get_or_insert((today - Duration::days(6), today));
        let oldest = today - Duration::days(29);
        *first = (*first).clamp(oldest, today);
        *last = (*last).clamp(*first, today);
        ui.horizontal(|ui| {
            let date = |ui: &mut egui::Ui, id: &str, value: &mut NaiveDate, min: NaiveDate| {
                egui::ComboBox::from_id_salt(id)
                    .width(128.0)
                    .selected_text(value.format("%d.%m.%Y").to_string())
                    .show_ui(ui, |ui| {
                        for i in 0..=(today - min).num_days() {
                            let day = today - Duration::days(i);
                            ui.selectable_value(value, day, day.format("%d.%m.%Y").to_string());
                        }
                    });
            };
            date(ui, "first", first, oldest);
            ui.label("–");
            *last = (*last).max(*first);
            date(ui, "last", last, *first);
        });
        (*first, *last)
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let view = &mut app.statistics;
    let now = Local::now().with_nanosecond(0).unwrap();
    let (first, last) = view.period(ui, now.date_naive());
    let windows = Window::dates(first, last, now);
    let s = &app.snapshot;
    let readings = &s.readings[..s
        .readings
        .partition_point(|r| r.measured_at <= now.to_utc())];
    let c = &app.config;
    let unit = c.unit;
    let demo = s.state == State::Simulation;
    if view.cache.as_ref().is_none_or(|(generation, r)| {
        *generation != s.generation || r.windows != windows || (r.low, r.high) != (c.low, c.high)
    }) {
        view.cache = Some((s.generation, Report::new(readings, windows, c.low, c.high)));
    }
    let report = &view.cache.as_ref().unwrap().1;
    let current = &report.current;
    let mut notice = None;
    ui.horizontal_wrapped(|ui| {
        ui::muted(ui, windows[0].label());
        if demo {
            ui::pill(ui, Text::Demo.get(), theme::ORANGE, false);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button(Text::Export.get(), |ui| {
                for ext in ["PDF", "CSV"] {
                    if ui.button(ext).clicked() {
                        ui.close();
                        notice = report::save(report, readings, unit, demo, ext);
                    }
                }
            });
        });
    });
    let target = format!(
        "{} – {} {}",
        unit.format(c.low.into()),
        unit.format(c.high.into()),
        unit.label()
    );
    ui::group(ui, &format!("{}  ·  {target}", Text::Guides.get()), |ui| {
        ui.columns(3, |cols| {
            metric(&mut cols[0], Text::Within.get(), percent(current.share(1)));
            metric(
                &mut cols[1],
                &format!("{} · {}", Text::Mean.get(), unit.label()),
                glucose(current.mean(), unit),
            );
            metric(
                &mut cols[2],
                &format!("{} · CV", Text::Variation.get()),
                percent(current.cv()),
            );
        });
        ui.add_space(5.0);
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 10.0), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 4, theme::palette(ui.ctx()).secondary);
        let colors = [theme::RED, theme::GREEN, theme::ORANGE];
        let mut x = rect.left();
        for (i, color) in colors.into_iter().enumerate() {
            let w = rect.width() * current.share(i).unwrap_or_default() as f32 / 100.0;
            if w > 0.0 {
                p.rect_filled(
                    egui::Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, 10.0)),
                    2,
                    color,
                );
            }
            x += w;
        }
        ui.columns(3, |cols| {
            for (i, label) in [Text::Low, Text::Within, Text::High]
                .into_iter()
                .enumerate()
            {
                let ui = &mut cols[i];
                ui.colored_label(
                    theme::ink(ui.ctx(), colors[i]),
                    format!("{}  {}", label.get(), percent(current.share(i))),
                );
                if current.covered() > 0 {
                    ui::muted(ui, duration(current.zones[i]));
                }
            }
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{}  {}",
                Text::Coverage.get(),
                percent(current.coverage())
            ));
            ui::muted(
                ui,
                format!(
                    "{} / {}  ·  {} {}",
                    duration(current.covered()),
                    duration(current.elapsed),
                    current.count,
                    Text::Count.get().to_lowercase()
                ),
            );
        });
        if current.count == 0 {
            ui::muted(ui, Text::NoData.get());
        }
        ui.small(Text::StatsMethod.get());
    });
    ui.add_space(5.0);
    ui::group(
        ui,
        &format!("{}  ·  {}", Text::Previous.get(), windows[1].label()),
        |ui| {
            comparison(ui, report, unit);
        },
    );
    ui.add_space(5.0);
    ui::group(
        ui,
        &format!("{}  ·  {}", Text::Profile.get(), unit.label()),
        |ui| {
            profile(ui, report, unit);
        },
    );
    ui.add_space(5.0);
    ui::group(
        ui,
        &format!("{}  ·  {}", Text::Calendar.get(), Text::Within.get()),
        |ui| {
            calendar(ui, report, unit);
        },
    );
    ui::muted(
        ui,
        format!(
            "{} · {} {}   ·   {}",
            Text::Retention.get(),
            if demo { 30 } else { c.history_days },
            Text::Days.get().to_lowercase(),
            Text::SecondaryUse.get()
        ),
    );
    if let Some(message) = notice {
        app.report(message);
    }
}

fn metric(ui: &mut egui::Ui, label: &str, value: String) {
    ui.label(RichText::new(value).size(25.0).strong());
    ui::muted(ui, label);
}

fn comparison(ui: &mut egui::Ui, report: &Report, unit: Unit) {
    let sums = [&report.current, &report.previous, &report.night];
    let row = |ui: &mut egui::Ui, label: &str, values: [String; 3]| {
        ui.columns(4, |cols| {
            ui::muted(&mut cols[0], label);
            for (ui, value) in cols[1..].iter_mut().zip(values) {
                ui.label(value);
            }
        });
    };
    row(
        ui,
        unit.label(),
        [
            Text::Selection.get().into(),
            Text::Previous.get().into(),
            format!("{} 00–06", Text::Night.get()),
        ],
    );
    ui.separator();
    row(ui, Text::Mean.get(), sums.map(|s| glucose(s.mean(), unit)));
    row(ui, "CV", sums.map(|s| percent(s.cv())));
    for (i, label) in [Text::Low, Text::Within, Text::High]
        .into_iter()
        .enumerate()
    {
        row(ui, label.get(), sums.map(|s| percent(s.share(i))));
    }
    row(
        ui,
        Text::Coverage.get(),
        sums.map(|s| percent(s.coverage())),
    );
}

fn detail(s: &Summary, unit: Unit) -> String {
    format!(
        "{} · {} {}\n{}  {}\n{}  {}\n{}  {}",
        Text::Mean.get(),
        glucose(s.mean(), unit),
        unit.label(),
        Text::Within.get(),
        percent(s.share(1)),
        Text::Coverage.get(),
        percent(s.coverage()),
        Text::Count.get(),
        s.count
    )
}

fn profile(ui: &mut egui::Ui, r: &Report, unit: Unit) {
    use egui_plot::{HLine, Plot, Points};
    let label = move |m: egui_plot::GridMark, _: &std::ops::RangeInclusive<f64>| {
        format!("{:02}:00", m.value as i32)
    };
    Plot::new("hourly")
        .height(148.0)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_drag(false)
        .allow_boxed_zoom(false)
        .show_grid([false, true])
        .show_x(true)
        .show_y(false)
        .include_x(0.0)
        .include_x(24.0)
        .include_y(unit.convert(f64::from(r.low) - 10.0))
        .include_y(unit.convert(f64::from(r.high) + 10.0))
        .x_grid_spacer(egui_plot::uniform_grid_spacer(|_| [4.0, 8.0, 24.0]))
        .x_axis_formatter(label)
        .label_formatter(|_, point| {
            let h = (point.x.floor() as usize).min(23);
            format!("{h:02}:00 – {:02}:00\n{}", h + 1, detail(&r.hours[h], unit))
        })
        .show(ui, |plot| {
            for (bound, color) in [(r.low, theme::RED), (r.high, theme::ORANGE)] {
                plot.hline(
                    HLine::new("", unit.convert(bound.into()))
                        .color(color)
                        .allow_hover(false),
                );
            }
            for (h, s) in r.hours.iter().enumerate() {
                if let Some(mean) = s.mean() {
                    plot.points(
                        Points::new(h.to_string(), vec![[h as f64 + 0.5, unit.convert(mean)]])
                            .radius(4.0)
                            .color(theme::ink(plot.ctx(), theme::ACCENT)),
                    );
                }
            }
        });
}

fn calendar(ui: &mut egui::Ui, r: &Report, unit: Unit) {
    let p = theme::palette(ui.ctx());
    for week in r.days.chunks(7) {
        ui.columns(7, |cols| {
            for (ui, (d, s)) in cols.iter_mut().zip(week) {
                let fill = s.share(1).map_or(p.secondary, |v| {
                    theme::GREEN.gamma_multiply(0.08 + v as f32 * 0.0045)
                });
                let button = egui::Button::new(
                    RichText::new(format!("{}\n{}", d.format("%d.%m"), percent(s.share(1))))
                        .size(12.0),
                )
                .fill(fill)
                .stroke(egui::Stroke::NONE)
                .sense(egui::Sense::hover());
                ui.add_sized([ui.available_width(), 44.0], button)
                    .on_hover_text(detail(s, unit));
            }
        });
    }
}
