use super::*;
use crate::{
    habits::{Analysis, Key, Kind, Pattern, Period as Observations, Status, median},
    services::Snapshot,
};
use Kind::*;
use chrono::Datelike;
mod chart;

#[derive(Default)]
pub(super) struct View {
    cache: Option<(CacheKey, Analysis)>,
    open: Option<Key>,
    all: bool,
}
#[derive(PartialEq)]
struct CacheKey {
    dates: (NaiveDate, NaiveDate),
    guides: (u16, u16),
    generation: u64,
    count: usize,
    followed: Vec<Key>,
}
impl View {
    pub fn invalidate(&mut self) {
        self.cache = None;
    }
}

fn clock(t: u32) -> String {
    format!("{:02}:{:02}", t / 3600, t / 60 % 60)
}
fn title(kind: Kind) -> &'static str {
    match kind {
        NightLow => Text::NightLow,
        MorningRise => Text::MorningRise,
        Peak => Text::Peaks,
        Fall => Text::Falls,
        Swing => Text::WideSwings,
        Weekend => Text::WeekendGap,
        Stable => Text::StablePeriod,
        Rebound => Text::Rebounds,
        LongHigh => Text::LongHigh,
        Range => Text::RangeChange,
    }
    .get()
}
fn metric(kind: Kind, period: &Observations, u: Unit) -> String {
    let days = period.days.len();
    if days == 0 {
        return "—".into();
    }
    match kind {
        Range => percent(period.tir),
        Weekend => period
            .weekend_delta
            .map_or_else(|| "—".into(), |v| format!("{} {}", u.delta(v), u.label())),
        _ if days == 1 => format!("{} / 1", period.hits),
        _ => format!(
            "{} / {} {}",
            period.hits,
            days,
            Text::Days.get().to_lowercase()
        ),
    }
}

fn summary(pattern: &Pattern, c: &Config) -> String {
    let k = pattern.key;
    let u = c.unit;
    let current = &pattern.current;
    let freq = metric(k.kind, current, u);
    let low = u.format(c.low.into());
    let high = u.format(c.high.into());
    let minutes = Text::Minute.get();
    let value = match k.kind {
        Weekend => {
            return format!(
                "{freq}   ·   {}  {} / {}",
                Text::Days.get(),
                current.hits,
                current.days.len() - current.hits
            );
        }
        Range => return format!("{}  →  {freq}", metric(Range, &pattern.previous, u)),
        NightLow => format!("< {low} {}  ≥ 15 {minutes}", u.label()),
        Peak | LongHigh => format!(
            "> {high} {}  ≥ {} {minutes}",
            u.label(),
            if k.kind == LongHigh { 90 } else { 15 }
        ),
        Rebound => format!("< {low} → > {high} {}", u.label()),
        Stable => format!("{}  ≥ 90 %", Text::Within.get()),
        MorningRise | Fall if current.hits == 0 => format!(
            "Δ {} {} {}",
            if k.kind == MorningRise { "≥" } else { "≤" },
            u.delta(if k.kind == MorningRise { 36. } else { -36. }),
            u.label()
        ),
        MorningRise | Fall => format!(
            "{} {} {}",
            Text::Median.get(),
            current
                .median_hit(|d| f64::from(d.change))
                .map_or_else(|| "—".into(), |x| u.delta(x)),
            u.label()
        ),
        Swing => format!("Δ ≥ {} {}", u.format(72.), u.label()),
    };
    format!(
        "{} – {}   ·   {freq}   ·   {value}",
        clock(k.start),
        clock(k.end)
    )
}

impl Ui {
    pub(super) fn habit_card(
        &self,
        view: &mut View,
        r: &Report,
        s: &Snapshot,
        c: &Config,
        dates: (NaiveDate, NaiveDate),
        n: usize,
    ) -> Div {
        let p = self.p;
        let followed = s
            .habit_scope
            .as_ref()
            .and_then(|scope| c.followed_habits.get(scope))
            .cloned()
            .unwrap_or_default();
        let id = CacheKey {
            dates,
            guides: (c.low, c.high),
            generation: s.generation,
            count: n,
            followed,
        };
        if view.cache.as_ref().is_none_or(|(key, _)| key != &id) {
            if view
                .cache
                .as_ref()
                .is_some_and(|(old, _)| old.dates != dates || old.generation != id.generation)
            {
                view.open = None;
                view.all = false;
            }
            let a = Analysis::new(r, &s.readings[..n], &id.followed, dates.1);
            view.cache = Some((id, a));
        }
        let a = &view.cache.as_ref().unwrap().1;
        let mut card = self.card().child(
            row()
                .child(Symbol::Statistics.draw(p.tint, 17.))
                .child(heading(Text::Habits.get())),
        );
        if a.patterns.is_empty() {
            return card.child(
                self.hint(
                    if a.enough {
                        Text::NoHabits
                    } else {
                        Text::NotEnough
                    }
                    .get(),
                ),
            );
        }
        if !a.enough {
            card = card.child(self.hint(Text::NotEnough.get()));
        }
        let all = view.all;
        for pattern in a.patterns.iter().take(if all { usize::MAX } else { 3 }) {
            let key = pattern.key;
            let open = view.open == Some(key);
            let name = title(key.kind);
            let color = match key.kind {
                NightLow => p.red,
                Peak | LongHigh => p.amber,
                Stable => p.green,
                _ => p.tint,
            };
            let description = summary(pattern, c);
            let mut label = row().flex_wrap().child(heading(name).text_size(px(14.)));
            if let Some(status) = pattern.status {
                let text = match status {
                    Status::New => Text::HabitNew,
                    Status::Recurring => Text::HabitRecurring,
                    Status::Decreasing => Text::HabitDecreasing,
                };
                label = label.child(self.badge(text.get(), p.secondary));
            }
            if pattern.followed {
                label = label.child(self.badge(Text::Weekly.get(), p.tint));
            }
            let control = self
                .button("", false, move |m| {
                    m.statistics.habits.open = (!open).then_some(key)
                })
                .aria_label(format!(
                    "{name}  {description}  {}",
                    if pattern.followed {
                        Text::Weekly.get()
                    } else {
                        ""
                    }
                ))
                .aria_toggled(if open { Toggled::True } else { Toggled::False })
                .w_full()
                .py_2()
                .px_1()
                .rounded_md()
                .bg(p.surface)
                .child(Symbol::Pulse.draw(color, 18.))
                .child(
                    col()
                        .flex_1()
                        .gap_1()
                        .child(label)
                        .child(self.hint(description)),
                )
                .child(heading(if open { "⌃" } else { "›" }).text_color(p.secondary));
            card = card.child(
                div()
                    .border_t_1()
                    .border_color(p.divider)
                    .pt_1()
                    .child(control),
            );
            if open {
                card = card.child(self.pattern_detail(a, pattern, c));
            }
        }
        if a.patterns.len() > 3 {
            let text = if all {
                Text::FewerHabits
            } else {
                Text::AllHabits
            };
            card = card.child(row().justify_center().child(self.button(
                format!("{} ({})", text.get(), a.patterns.len()),
                false,
                move |m| m.statistics.habits.all = !all,
            )));
        }
        card
    }

    fn pattern_detail(&self, a: &Analysis, pattern: &Pattern, c: &Config) -> Div {
        let key = pattern.key;
        let p = self.p;
        let u = c.unit;
        let cur = &pattern.current;
        let mut body = col().px_2().pb_2();
        if cur.days.is_empty() {
            body = body.child(self.hint(Text::NotEnough.get()));
        } else {
            body = body.child(self.habit_chart(a, pattern, c));
            let mut info = row().flex_wrap();
            if let Some(v) = cur.days.iter().map(|d| d.min).min() {
                info = info.child(format!("{}  {}", Text::Minimum.get(), u.format(v.into())));
            }
            if let Some(v) = cur.days.iter().map(|d| d.max).max() {
                info = info.child(format!(
                    "{}  {} {}",
                    Text::Maximum.get(),
                    u.format(v.into()),
                    u.label()
                ));
            }
            info = info.child(format!("{}  {}", Text::Within.get(), percent(cur.tir)));
            body = body.child(info);
            if matches!(key.kind, NightLow | LongHigh | Peak | Rebound) && cur.hits > 0 {
                let low = key.kind == NightLow;
                let at = cur
                    .median_hit(|d| f64::from(d.extreme_at))
                    .unwrap_or_default();
                let length = cur
                    .median_hit(|d| f64::from(d.duration))
                    .unwrap_or_default();
                let extreme = cur.median_hit(|d| f64::from(if low { d.min } else { d.max }));
                body = body.child(self.hint(format!(
                    "{}   ·   {}  {} {}   ·   {}   ·   {}  {}",
                    Text::Median.get(),
                    if low { Text::Minimum } else { Text::Maximum }.get(),
                    glucose(extreme, u),
                    u.label(),
                    clock(at as u32),
                    Text::Duration.get(),
                    duration(length as i64 * 1000)
                )));
            }
        }
        body = body.child(self.hint(format!(
            "{}   ·   {}",
            Text::Previous.get(),
            metric(key.kind, &pattern.previous, u)
        )));
        if pattern.followed && !pattern.weeks.is_empty() {
            body = body.child(heading(Text::Weekly.get()).text_size(px(13.)));
            for (first, week) in &pattern.weeks {
                let mut strip = row().gap_1();
                for i in 0..7 {
                    let date = *first + Days::days(i);
                    let d = week.days.iter().find(|d| d.date == date);
                    let color = match d {
                        None => p.track,
                        Some(d) if !d.hit => p.secondary.alpha(0.24),
                        Some(_) if key.kind == NightLow => p.red,
                        Some(_) if key.kind == Stable => p.green,
                        Some(_) if matches!(key.kind, Peak | LongHigh) => p.amber,
                        _ => p.tint,
                    };
                    let glyph = match d {
                        None => "–",
                        Some(_) if matches!(key.kind, Weekend | Range) => "·",
                        Some(d) if d.hit => "✓",
                        _ => " ",
                    };
                    let detail = d.map_or_else(
                        || "—".into(),
                        |d| {
                            format!(
                                "{} {}   ·   {}",
                                u.format(d.mean),
                                u.label(),
                                percent(Some(100. * f64::from(d.within) / f64::from(d.covered)))
                            )
                        },
                    );
                    let tooltip = format!("{}   ·   {detail}", date.format("%d.%m"));
                    strip = strip.child(
                        div()
                            .id(("habit-day", date.num_days_from_ce() as usize))
                            .w(px(20.))
                            .rounded_sm()
                            .text_center()
                            .bg(color)
                            .text_color(if d.is_some_and(|d| d.hit) {
                                p.surface
                            } else {
                                p.secondary
                            })
                            .child(glyph)
                            .tooltip(move |_, cx| cx.new(|_| Tip(tooltip.clone(), p)).into()),
                    );
                }
                body = body.child(
                    row()
                        .flex_wrap()
                        .justify_between()
                        .child(self.hint(format!(
                            "{} – {}",
                            first.format("%d.%m"),
                            (*first + Days::days(6)).format("%d.%m")
                        )))
                        .child(strip)
                        .child(metric(key.kind, week, u)),
                );
            }
        }
        let follow = !pattern.followed;
        let label = if follow {
            Text::FollowHabit
        } else {
            Text::StopFollowing
        };
        body.child(row().child(self.button(label.get(), follow, move |m| {
            if let Some(scope) = &m.snapshot.habit_scope {
                let keys = m.config.followed_habits.entry(scope.clone()).or_default();
                keys.retain(|x| x.kind != key.kind);
                if follow {
                    keys.insert(0, key);
                }
            }
        })))
    }
}
