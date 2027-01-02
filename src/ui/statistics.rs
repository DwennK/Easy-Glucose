mod compute;
mod habits;
use super::chart::{Plot, Scale};
use super::*;
use crate::{
    core::Unit,
    report::{self, duration, glucose, percent},
    statistics::{Summary, Window as Period},
};
use chrono::{Datelike, Duration as Days, Local, Months, NaiveDate, Timelike};

pub(crate) struct View {
    habits: habits::View,
    days: i64,
    calendar: Option<(u32, u32)>,
    custom: Option<(NaiveDate, NaiveDate)>,
    cache: compute::Cache,
    pub(crate) export: Option<report::Export>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            habits: Default::default(),
            days: 7,
            calendar: None,
            custom: None,
            cache: Default::default(),
            export: None,
        }
    }
}
impl View {
    pub fn invalidate(&mut self) {
        self.cache.ready = None;
    }
    fn dates(&mut self, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        if let Some((months, offset)) = self.calendar {
            let start = today
                .with_day(1)
                .unwrap()
                .with_month0(today.month0() / months * months)
                .unwrap();
            let end = start - Months::new(offset * months);
            return (end - Months::new(months), end - Days::days(1));
        }
        if self.days != 0 {
            return (today - Days::days(self.days - 1), today);
        }
        let (start, end) = self.custom.get_or_insert((today - Days::days(6), today));
        *start = (*start).clamp(today - Days::days(365), today);
        *end = (*end).clamp(*start, today);
        (*start, *end)
    }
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
impl Ui {
    pub(super) fn stats(&self, m: &mut Model) -> Div {
        let p = self.p;
        let reduce_effects = m.reduce_effects();
        let now = Local::now().with_nanosecond(0).unwrap();
        let today = now.date_naive();
        let view = &mut m.statistics;
        let (first, last) = view.dates(today);
        let mut periods = self.segments();
        for n in [1, 7, 14, 30, 90, 365, 0] {
            let title = match n {
                1 => Text::Today.get().into(),
                0 => Text::Custom.get().into(),
                _ => format!("{} {}", n, Text::Days.get().to_lowercase()),
            };
            periods = periods.child(self.segment(
                title,
                view.calendar.is_none() && n == view.days,
                move |a| {
                    a.statistics.calendar = None;
                    a.statistics.days = n;
                },
            ));
        }
        let mut header = self
            .card()
            .gap_3()
            .child(row().justify_center().child(periods));
        let mut calendar = self.segments();
        for (months, title) in [(1, Text::Month), (3, Text::Quarter), (12, Text::Year)] {
            calendar = calendar.child(self.segment(
                title.get(),
                view.calendar.is_some_and(|(span, _)| span == months),
                move |a| a.statistics.calendar = Some((months, 0)),
            ));
        }
        let mut choices = row().flex_wrap().justify_center().child(calendar);
        if let Some((months, offset)) = view.calendar {
            if m.snapshot
                .readings
                .first()
                .is_some_and(|r| r.measured_at.with_timezone(&Local).date_naive() < first)
            {
                choices = choices.child(
                    self.button("‹", false, move |a| {
                        a.statistics.calendar = Some((months, offset + 1))
                    })
                    .aria_label(Text::Previous.get()),
                );
            }
            choices = choices.child(self.hint(format!(
                "{} – {}",
                first.format("%d.%m.%Y"),
                last.format("%d.%m.%Y")
            )));
            if offset > 0 {
                choices = choices.child(
                    self.button("›", false, move |a| {
                        a.statistics.calendar = Some((months, offset - 1))
                    })
                    .aria_label((last + Days::days(1)).format("%d.%m.%Y").to_string()),
                );
            }
        }
        header = header.child(choices);
        if view.calendar.is_none() && view.days == 0 {
            let mut dates = row().flex_wrap();
            for start in [true, false] {
                let value = if start { first } else { last };
                let adjust = move |a: &mut Model, dir| {
                    let d = (value + Days::days(dir)).clamp(today - Days::days(365), today);
                    a.statistics.custom = Some(if start {
                        (d, last.max(d))
                    } else {
                        (first, d.max(first))
                    })
                };
                dates = dates
                    .child(
                        self.button("‹", false, move |a| adjust(a, -1))
                            .aria_label(format!(
                                "{} −1 {}",
                                value.format("%d.%m"),
                                Text::Days.get()
                            )),
                    )
                    .child(value.format("%d.%m.%Y").to_string())
                    .child(
                        self.button("›", false, move |a| adjust(a, 1))
                            .aria_label(format!(
                                "{} +1 {}",
                                value.format("%d.%m"),
                                Text::Days.get()
                            )),
                    );
            }
            header = header.child(dates)
        }
        let mut windows = Period::dates(first, last, now);
        if let Some((months, _)) = view.calendar {
            windows[1] = Period::dates(first - Months::new(months), first - Days::days(1), now)[0];
        }
        let s = &m.snapshot;
        let c = &m.config;
        let u = c.unit;
        let demo = s.state == State::Simulation;
        let request = compute::Request {
            generation: s.generation,
            revision: m.data_revision,
            dates: (first, last),
            guides: (c.low, c.high),
            followed: s
                .habit_scope
                .as_ref()
                .and_then(|scope| c.followed_habits.get(scope))
                .cloned()
                .unwrap_or_default(),
            windows,
        };
        if view.cache.ready.as_ref().is_some_and(|v| {
            v.request.dates != (first, last) || v.request.generation != s.generation
        }) {
            view.habits = Default::default();
        }
        let computed = if s.partial {
            Ok(None)
        } else {
            view.cache.get(request, &s.readings, now.to_utc(), &m.ctx)
        };
        let computed = match computed {
            Ok(Some(value)) => value,
            Ok(None) => {
                return col()
                    .gap_3()
                    .child(header)
                    .child(self.hint(format!("{}…", Text::Statistics.get())));
            }
            Err(()) => {
                return col()
                    .gap_3()
                    .child(header)
                    .child(self.hint(Text::ServiceStopped.get()));
            }
        };
        let r = &*computed.report;
        let windows = r.windows;
        let cur = &r.current;
        let mut exports = row()
            .flex_wrap()
            .gap_2()
            .child(self.hint(windows[0].label()))
            .when(demo, |s| s.child(self.badge(Text::Demo.get(), p.amber)))
            .child(div().flex_1())
            .child(self.hint(Text::Export.get()));
        if view.export.is_some() {
            exports = exports.child(self.hint("…"));
        } else {
            for ext in ["PDF", "CSV"] {
                exports = exports.child(self.button(ext, false, move |a| {
                    if a.statistics.export.is_none()
                        && let Some(result) = &a.statistics.cache.ready
                        && result.request.generation == a.snapshot.generation
                        && result.request.revision == a.data_revision
                        && result.report.windows == windows
                    {
                        let selection = report::Selection {
                            report: result.report.clone(),
                            history: a.snapshot.readings.clone(),
                            until: result.until,
                            unit: u,
                            demo,
                        };
                        match report::Export::start(selection, ext, a.ctx.clone()) {
                            Ok(job) => a.statistics.export = job,
                            Err(()) => a.report(Text::WriteError),
                        }
                    }
                }));
            }
        }
        let mut out = col().gap_3().child(header.child(exports));
        let mut metrics = row();
        for (label, value) in [
            (Text::Coverage, percent(cur.coverage())),
            (Text::Mean, glucose(cur.mean(), u)),
            (Text::Variation, percent(cur.cv())),
        ] {
            metrics = metrics.child(
                col()
                    .gap_0()
                    .flex_1()
                    .child(self.hint(label.get()))
                    .child(heading(value).text_size(px(28.))),
            );
        }
        let mut bar = row()
            .gap_0()
            .w_full()
            .rounded_full()
            .overflow_hidden()
            .h(px(9.))
            .bg(p.soft);
        let mut shares = row();
        for (i, (name, color)) in [
            (Text::Low, p.red),
            (Text::Within, p.green),
            (Text::High, p.amber),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(v) = cur.share(i) {
                bar = bar.child(div().h_full().bg(color).w(relative(v as f32 / 100.)))
            }
            shares = shares.child(
                col()
                    .flex_1()
                    .gap_0()
                    .child(self.badge(format!("{}  {}", name.get(), percent(cur.share(i))), color))
                    .when(cur.covered() > 0, |s| {
                        s.child(self.hint(duration(cur.zones[i])))
                    }),
            );
        }
        out = out.child(
            self.card()
                .gap_3()
                .child(heading(format!(
                    "{} · {} – {} {}",
                    Text::Guides.get(),
                    u.format(c.low.into()),
                    u.format(c.high.into()),
                    u.label()
                )))
                .child(metrics)
                .child(bar)
                .child(shares)
                .child(format!(
                    "{}  {} / {}   ·   {} {}",
                    Text::Coverage.get(),
                    duration(cur.covered()),
                    duration(cur.elapsed),
                    cur.count,
                    Text::Count.get()
                ))
                .when(cur.count == 0, |s| s.child(self.hint(Text::NoData.get())))
                .child(self.hint(Text::StatsMethod.get())),
        );
        out = out.child(self.habit_card(&mut view.habits, &computed.analysis, c, reduce_effects));
        let sums = [cur, &r.previous, &r.night];
        let cells = |name: &str, values: [String; 3]| {
            row()
                .border_t_1()
                .border_color(p.divider)
                .pt_2()
                .child(self.hint(name).flex_1())
                .children(values.map(|s| div().flex_1().child(s)))
        };
        let mut cmp = self
            .card()
            .child(heading(format!(
                "{} · {}",
                Text::Previous.get(),
                windows[1].label()
            )))
            .child(cells(
                u.label(),
                [
                    Text::Selection.get().into(),
                    Text::Previous.get().into(),
                    format!("{} 00–06", Text::Night.get()),
                ],
            ))
            .child(cells(Text::Mean.get(), sums.map(|s| glucose(s.mean(), u))))
            .child(cells("CV", sums.map(|s| percent(s.cv()))));
        for (i, t) in [Text::Low, Text::Within, Text::High]
            .into_iter()
            .enumerate()
        {
            cmp = cmp.child(cells(t.get(), sums.map(|s| percent(s.share(i)))))
        }
        out = out.child(cmp.child(cells(
            Text::Coverage.get(),
            sums.map(|s| percent(s.coverage())),
        )));
        out = out.child(
            self.card()
                .gap_3()
                .child(heading(format!("{} · {}", Text::Profile.get(), u.label())))
                .child(self.hourly_profile(&r.hours, c, reduce_effects)),
        );
        let mut cal = self.card().child(heading(format!(
            "{} · {}",
            Text::Calendar.get(),
            Text::Within.get()
        )));
        for (week, days) in r.days.chunks(7).enumerate() {
            let mut line = row().gap_1();
            for (i, (date, s)) in days.iter().enumerate() {
                let msg = detail(s, u);
                line = line.child(
                    col()
                        .gap_0()
                        .items_center()
                        .py_2()
                        .rounded_md()
                        .w(relative(0.136))
                        .id(("day", week * 7 + i))
                        .bg(s
                            .share(1)
                            .map_or(p.soft, |v| p.green.alpha(0.05 + v as f32 * 0.003)))
                        .child(self.hint(date.format("%d.%m").to_string()))
                        .child(percent(s.share(1)))
                        .tooltip(move |_, cx| cx.new(|_| Tip(msg.clone(), p)).into()),
                );
            }
            cal = cal.child(line)
        }
        out.child(cal).child(self.hint(format!(
            "{} · {}   ·   {}",
            Text::Retention.get(),
            if !demo && c.history_days == 0 {
                Text::Unlimited.get().to_owned()
            } else {
                format!(
                    "{} {}",
                    if demo { 90 } else { c.history_days },
                    Text::Days.get()
                )
            },
            Text::SecondaryUse.get()
        )))
    }

    fn hourly_profile(
        &self,
        hours: &[Summary; 24],
        c: &Config,
        reduce_effects: bool,
    ) -> Stateful<Div> {
        let p = self.p;
        let unit = c.unit;
        let scale = Scale::new(c, hours.iter().filter_map(Summary::mean));
        let hours = hours.clone();
        let ticks: Vec<_> = (0..=4)
            .map(|i| (i as f32 / 4., format!("{:02}:00", i * 6)))
            .collect();
        let graph = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let Some(plot) = Plot::new(bounds, p, false) else {
                    return;
                };
                plot.axes(w, cx, scale, unit, &ticks);
                let mouse = w.mouse_position();
                let hover = (w.is_window_hovered() && bounds.contains(&mouse))
                    .then(|| hour_at(f32::from(mouse.x - plot.origin.x) / plot.width))
                    .flatten();
                // A dot represents the whole hour, not a sample at its beginning.
                let x = |h: usize| (h as f32 + 0.5) * plot.width / 24.;
                for (h, summary) in hours.iter().enumerate() {
                    if let Some(v) = summary.mean() {
                        plot.dot(
                            w,
                            x(h),
                            scale.y(v) * plot.height,
                            scale.color(v, p),
                            hover == Some(h),
                            reduce_effects,
                        );
                    }
                }
                if let Some(h) = hover {
                    let text = format!("{h:02}:00 – {:02}:00\n{}", h + 1, detail(&hours[h], unit));
                    plot.tooltip(w, cx, x(h), &text);
                }
            },
        )
        .size_full();
        div()
            .id("hourly-profile")
            .w_full()
            .h(px(208.))
            .flex_none()
            .on_mouse_move(|_, w, _| w.refresh())
            .on_hover(|_, w, _| w.refresh())
            .child(graph)
    }
}

fn hour_at(fraction: f32) -> Option<usize> {
    (0.0..=1.0)
        .contains(&fraction)
        .then(|| ((fraction * 24.) as usize).min(23))
}

#[cfg(test)]
mod tests {
    use super::{Days, NaiveDate, View, hour_at};

    #[test]
    fn hourly_profile_uses_full_hour_bins_and_excludes_axis_labels() {
        for h in 0..24 {
            assert_eq!(hour_at((h as f32 + 0.5) / 24.), Some(h));
        }
        assert_eq!(hour_at(0.), Some(0));
        assert_eq!(hour_at(0.5), Some(12));
        assert_eq!(hour_at(1.), Some(23));
        assert_eq!(hour_at(-0.001), None);
        assert_eq!(hour_at(1.001), None);
    }

    #[test]
    fn completed_calendar_periods_cross_year_and_leap_day() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let today = day(2024, 3, 31);
        let mut view = View {
            calendar: Some((1, 0)),
            ..Default::default()
        };
        assert_eq!(view.dates(today), (day(2024, 2, 1), day(2024, 2, 29)));
        view.calendar = Some((3, 0));
        assert_eq!(view.dates(today), (day(2023, 10, 1), day(2023, 12, 31)));
        view.calendar = Some((12, 1));
        assert_eq!(view.dates(today), (day(2022, 1, 1), day(2022, 12, 31)));
    }
    #[test]
    fn a_custom_period_stays_within_the_last_366_local_dates() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let mut view = View {
            days: 0,
            custom: Some((day - Days::days(500), day + Days::days(4))),
            ..Default::default()
        };
        assert_eq!(view.dates(day), (day - Days::days(365), day));
        view.days = 1;
        assert_eq!(view.dates(day), (day, day));
    }
}
