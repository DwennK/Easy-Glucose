//! Descriptive patterns in the local history. Only numeric, observed intervals
//! participate, so a missing or censored reading cannot extend an episode.
use crate::{
    core::Reading,
    statistics::{Report, Window},
};
use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const HOUR: u32 = 3600;
const DAY: u32 = 24 * HOUR;
const STEP: u32 = HOUR / 2;
const SPAN: u32 = 2 * HOUR;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    NightLow,
    MorningRise,
    Peak,
    Fall,
    Swing,
    Weekend,
    Stable,
    Rebound,
    LongHigh,
    Range,
}
use Kind::*;

/// Persist only the question (pattern and clock window), never its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub(crate) kind: Kind,
    pub(crate) start: u32,
    pub(crate) end: u32,
}
impl Key {
    pub(crate) fn valid(&self) -> bool {
        self.end <= DAY
            && self.start < self.end
            && self.start.is_multiple_of(STEP)
            && if matches!(self.kind, Weekend | Range) {
                self.start == 0 && self.end == DAY
            } else {
                self.end - self.start == SPAN
            }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub from: u32,
    pub to: u32,
    pub value: u16,
}
#[derive(Default)]
pub(crate) struct History(BTreeMap<NaiveDate, Vec<Sample>>);
impl History {
    fn collect(r: &Report, readings: &[Reading], window: Window) -> Self {
        let mut days = BTreeMap::<NaiveDate, Vec<Sample>>::new();
        let mut skipped = None;
        let from = readings
            .partition_point(|r| r.measured_at < window.start)
            .saturating_sub(1);
        for (i, sample) in readings.iter().enumerate().skip(from) {
            if sample.measured_at >= window.end {
                break;
            }
            if sample.limit.is_some() {
                continue;
            }
            let Some((mut t, end, _)) = r.interval(readings, i, window) else {
                continue;
            };
            while t < end {
                let local = t.with_timezone(&Local);
                let date = local.date_naive();
                let from = local.num_seconds_from_midnight();
                let to = (from + (end.timestamp() - t.timestamp()) as u32).min(DAY);
                if from == to {
                    break;
                }
                let next = t + Duration::seconds(i64::from(to - from));
                // Never fold two occurrences of a repeated local hour together.
                let day = days.entry(date).or_default();
                if day.last().is_some_and(|s| s.to > from)
                    || local.offset() != next.with_timezone(&Local).offset()
                {
                    day.clear();
                    skipped = Some(date);
                }
                if skipped != Some(date) {
                    day.push(Sample {
                        from,
                        to,
                        value: sample.mgdl,
                    });
                }
                t = next;
            }
        }
        Self(days)
    }

    pub fn samples(&self, date: NaiveDate, start: u32, end: u32) -> &[Sample] {
        let Some(day) = self.0.get(&date) else {
            return &[];
        };
        &day[day.partition_point(|x| x.to <= start)..day.partition_point(|x| x.from < end)]
    }
}

#[derive(Debug)]
pub(crate) struct Day {
    pub date: NaiveDate,
    pub hit: bool,
    pub min: u16,
    pub max: u16,
    pub extreme_at: u32,
    pub duration: u32,
    pub mean: f64,
    pub within: u32,
    pub covered: u32,
    pub change: i32,
}

fn measure(key: Key, date: NaiveDate, samples: &[Sample], low: u16, high: u16) -> Option<Day> {
    let mut min = u16::MAX;
    let mut max = 0;
    let (mut min_at, mut max_at) = (0, 0);
    let (mut below, mut above, mut longest_low, mut longest_high) = (0, 0, 0, 0);
    let (mut sum, mut covered, mut within) = (0u64, 0, 0);
    let mut last = key.start;
    let mut had_low = false;
    let mut rebound = false;
    let mut continuous = true;
    for s in samples {
        let from = s.from.max(key.start);
        let to = s.to.min(key.end);
        let seconds = to - from;
        if last != from {
            if covered > 0 {
                continuous = false;
            }
            (below, above, had_low) = (0, 0, false);
        }
        last = to;
        if s.value < min {
            min = s.value;
            min_at = from;
        }
        if s.value > max {
            max = s.value;
            max_at = from;
        }
        sum += u64::from(s.value) * u64::from(seconds);
        covered += seconds;
        below = if s.value < low { below + seconds } else { 0 };
        above = if s.value > high { above + seconds } else { 0 };
        longest_low = longest_low.max(below);
        longest_high = longest_high.max(above);
        had_low |= below >= 900;
        rebound |= had_low && above >= 900;
        if (low..=high).contains(&s.value) {
            within += seconds;
        }
    }
    if covered * 5 < (key.end - key.start) * 4 {
        return None;
    }
    if !continuous && matches!(key.kind, MorningRise | Fall | Swing | Rebound) {
        return None;
    }
    let change = i32::from(samples.last()?.value) - i32::from(samples.first()?.value);
    let hit = match key.kind {
        NightLow => longest_low >= 900,
        MorningRise => change >= 36,
        Peak => longest_high >= 900,
        Fall => change <= -36,
        Swing => max - min >= 72,
        Stable => within * 10 >= covered * 9 && max - min <= 36,
        Rebound => rebound,
        LongHigh => longest_high >= HOUR + STEP,
        Weekend => date.weekday().number_from_monday() >= 6,
        Range => true,
    };
    let bottom = matches!(key.kind, NightLow | Fall);
    Some(Day {
        date,
        hit,
        min,
        max,
        extreme_at: if bottom { min_at } else { max_at },
        duration: if bottom { longest_low } else { longest_high },
        mean: sum as f64 / f64::from(covered),
        within,
        covered,
        change,
    })
}

pub(crate) fn median(mut nums: Vec<f64>) -> Option<f64> {
    if nums.is_empty() {
        return None;
    }
    nums.sort_unstable_by(f64::total_cmp);
    Some((nums[(nums.len() - 1) / 2] + nums[nums.len() / 2]) / 2.)
}

#[derive(Default, Debug)]
pub(crate) struct Period {
    pub days: Vec<Day>,
    pub hits: usize,
    pub weekend_delta: Option<f64>,
    pub tir: Option<f64>,
}
impl Period {
    fn new(days: Vec<Day>, kind: Kind) -> Self {
        let hits = days.iter().filter(|d| d.hit).count();
        let weekend_delta = if kind == Weekend && hits >= 2 && days.len() - hits >= 3 {
            let avg = |weekend| {
                let mut total = 0.;
                let mut n = 0.;
                for d in days.iter().filter(|d| d.hit == weekend) {
                    total += d.mean;
                    n += 1.;
                }
                total / n
            };
            Some(avg(true) - avg(false))
        } else {
            None
        };
        let within = days.iter().map(|d| d.within).sum::<u32>();
        let covered = days.iter().map(|d| d.covered).sum::<u32>();
        let tir = (covered > 0).then(|| 100. * f64::from(within) / f64::from(covered));
        Self {
            days,
            hits,
            weekend_delta,
            tir,
        }
    }
    fn detected(&self, kind: Kind) -> bool {
        if kind == Weekend {
            return self.weekend_delta.is_some_and(|d| d.abs() >= 18.);
        }
        self.hits >= 5 && self.hits * 5 >= 3 * self.days.len()
    }
    pub fn median_hit(&self, f: impl Fn(&Day) -> f64) -> Option<f64> {
        median(self.days.iter().filter(|d| d.hit).map(f).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    New,
    Recurring,
    Decreasing,
}

pub(crate) struct Pattern {
    pub key: Key,
    pub current: Period,
    pub previous: Period,
    pub status: Option<Status>,
    pub followed: bool,
    pub weeks: Vec<(NaiveDate, Period)>,
}

pub(crate) struct Analysis {
    pub history: History,
    pub patterns: Vec<Pattern>,
    pub enough: bool,
}
impl Analysis {
    pub fn new(r: &Report, readings: &[Reading], followed: &[Key], last: NaiveDate) -> Self {
        let [current, previous] = r.windows;
        let history = History::collect(r, readings, current);
        let prior = History::collect(r, readings, previous);
        let start = current.start.with_timezone(&Local).date_naive();
        let count = (last - start).num_days() + 1;
        let prior_start = previous.start.with_timezone(&Local).date_naive();
        let prior_count = (start - prior_start).num_days();
        let period = |h: &History, key: Key, first: NaiveDate, end: NaiveDate| {
            let days =
                h.0.range(first..=end)
                    .filter_map(|(&date, _)| {
                        measure(
                            key,
                            date,
                            h.samples(date, key.start, key.end),
                            r.low,
                            r.high,
                        )
                    })
                    .collect();
            Period::new(days, key.kind)
        };
        let mut enough = false;
        let mut patterns = Vec::new();
        let mut evaluate = |key: Key, pinned: bool| {
            let kind = key.kind;
            let now = period(&history, key, start, last);
            enough |= now.days.len() >= 5;
            let prev = period(&prior, key, prior_start, start - Duration::days(1));
            let comparable = [(&now, count), (&prev, prior_count)]
                .into_iter()
                .all(|(p, count)| {
                    p.days.len() >= 5
                        && p.days.len() * 10 >= count as usize * 7
                        && (kind != Weekend || p.weekend_delta.is_some())
                });
            let detected = if kind == Range {
                comparable
                    && now
                        .tir
                        .zip(prev.tir)
                        .is_some_and(|(a, b)| (a - b).abs() >= 10.)
            } else {
                now.detected(kind)
            };
            let status = if !comparable || kind == Range {
                None
            } else if prev.detected(kind) {
                let decreasing = if kind == Weekend {
                    now.weekend_delta?.abs() < prev.weekend_delta?.abs()
                } else {
                    now.hits * prev.days.len() < prev.hits * now.days.len()
                };
                if decreasing {
                    Some(Status::Decreasing)
                } else {
                    detected.then_some(Status::Recurring)
                }
            } else {
                detected.then_some(Status::New)
            };
            if !pinned && !detected && status != Some(Status::Decreasing) {
                return None;
            }
            Some(Pattern {
                key,
                current: now,
                previous: prev,
                status,
                followed: pinned,
                weeks: vec![],
            })
        };
        // A followed window can span more weeks than the selected report.
        // Reuse one snapshot for all tracked patterns, cut off at the selection.
        let tracking = std::cell::LazyCell::new(|| {
            History::collect(
                r,
                readings,
                Window {
                    start: current.end - Duration::days(29),
                    end: current.end,
                },
            )
        });
        for &key in followed.iter().filter(|k| k.valid()) {
            if let Some(mut p) = evaluate(key, true) {
                for i in (0..4).rev() {
                    let end = last - Duration::days(i * 7);
                    let first = end - Duration::days(6);
                    let week = period(&tracking, key, first, end);
                    if !week.days.is_empty() {
                        p.weeks.push((first, week));
                    }
                }
                patterns.push(p);
            }
        }
        // Scan two-hour windows every 30 minutes. Keep one representative
        // per family, preferring the most repeated and best covered signal.
        for kind in [
            NightLow,
            Rebound,
            LongHigh,
            Peak,
            MorningRise,
            Fall,
            Swing,
            Stable,
            Weekend,
            Range,
        ] {
            if followed.iter().any(|k| k.kind == kind) {
                continue;
            }
            let (from, until, span) = match kind {
                NightLow => (0, 6 * HOUR, SPAN),
                MorningRise => (5 * HOUR, 10 * HOUR, SPAN),
                Weekend | Range => (0, DAY, DAY),
                _ => (0, DAY, SPAN),
            };
            let best = (from..=until - span)
                .step_by(STEP as usize)
                .filter_map(|start| {
                    evaluate(
                        Key {
                            kind,
                            start,
                            end: start + span,
                        },
                        false,
                    )
                })
                .max_by_key(|p| {
                    let cur = &p.current;
                    let strength = cur
                        .median_hit(|d| match kind {
                            Fall | MorningRise => d.change.abs() as f64,
                            Swing => f64::from(d.max - d.min),
                            Stable => -f64::from(d.max - d.min),
                            _ => f64::from(d.duration),
                        })
                        .unwrap_or_default();
                    (
                        cur.detected(kind),
                        cur.hits,
                        cur.days.len(),
                        strength as i32,
                        std::cmp::Reverse(p.key.start),
                    )
                });
            if let Some(p) = best {
                if kind == Peak
                    && patterns.iter().any(|x| {
                        x.key.kind == LongHigh
                            && x.current.detected(LongHigh)
                            && x.key.start < p.key.end
                            && x.key.end > p.key.start
                    })
                {
                    continue;
                }
                patterns.push(p);
            }
        }
        Self {
            history,
            patterns,
            enough,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        core::{Limit, Trend},
        storage::Config,
    };
    use chrono::TimeZone;

    fn midnight() -> chrono::DateTime<Local> {
        Local.with_ymd_and_hms(2026, 1, 5, 0, 0, 0).unwrap()
    }
    fn readings(days: i64, value: impl Fn(i64, i64) -> u16) -> Vec<Reading> {
        let start = midnight().to_utc();
        (0..=days * 288)
            .map(|i| Reading {
                measured_at: start + Duration::minutes(i * 5),
                mgdl: value(i / 288, i % 288 * 5),
                limit: None,
                trend: Trend::Flat,
            })
            .collect()
    }
    fn analyze(data: &[Reading], first: i64, end: i64, keys: &[Key]) -> Analysis {
        let date = |offset| midnight().date_naive() + Duration::days(offset);
        let last = date(end - 1);
        let w = Window::dates(date(first), last, midnight() + Duration::days(end + 1));
        Analysis::new(&Report::new(data, w, 70, 180), data, keys, last)
    }
    fn find(a: &Analysis, kind: Kind) -> &Pattern {
        a.patterns
            .iter()
            .find(|p| p.key.kind == kind)
            .expect("missing pattern")
    }
    fn key(kind: Kind) -> Key {
        Key {
            kind,
            start: 0,
            end: SPAN,
        }
    }

    #[test]
    fn requires_five_distinct_hits_and_sixty_percent_of_observable_dates() {
        let data = readings(10, |d, t| {
            if d < 5 && (180..195).contains(&t) {
                65
            } else {
                100
            }
        });
        for n in [4, 9, 10] {
            let a = analyze(&data, 0, n, &[]);
            assert!(!a.patterns.iter().any(|p| p.key.kind == NightLow));
        }
        let a = analyze(&data, 0, 8, &[]);
        let p = find(&a, NightLow);
        assert_eq!((p.current.hits, p.current.days.len()), (5, 8));
        assert_eq!(p.status, None);
        assert_eq!(p.current.median_hit(|d| d.duration as f64), Some(900.));
        assert_eq!(p.current.median_hit(|d| d.extreme_at as f64), Some(10800.));
        assert_eq!(
            a.patterns.iter().filter(|x| x.key.kind == NightLow).count(),
            1
        );
    }

    #[test]
    fn gaps_and_censored_values_break_runs_and_never_extend_coverage() {
        let mut data = readings(7, |_, t| if (15..40).contains(&t) { 50 } else { 120 });
        for item in data.iter_mut().skip(5).step_by(288) {
            item.limit = Some(Limit::Below(60));
        }
        data.retain(|r| (r.measured_at - midnight().to_utc()).num_minutes() % 1440 != 35);
        let a = analyze(&data, 0, 7, &[key(NightLow)]);
        let p = find(&a, NightLow);
        assert_eq!(p.current.hits, 0);
        assert_eq!(p.current.days[0].covered, 105 * 60);
        let a = analyze(&data[..12], 0, 7, &[]);
        assert!(!a.enough && a.patterns.is_empty());
        assert!(analyze(&[], 0, 7, &[]).patterns.is_empty());
    }

    #[test]
    fn threshold_episodes_require_continuity_and_obey_personal_guides() {
        let date = midnight().date_naive();
        let samples = [
            Sample {
                from: 0,
                to: 900,
                value: 69,
            },
            Sample {
                from: 900,
                to: SPAN,
                value: 181,
            },
        ];
        for kind in [NightLow, Peak, LongHigh, Rebound, Swing, MorningRise] {
            assert!(measure(key(kind), date, &samples, 70, 180).unwrap().hit);
        }
        assert!(!measure(key(Rebound), date, &samples, 69, 181).unwrap().hit);
        let mut gap = samples;
        gap[1].from += 300;
        assert!(measure(key(Rebound), date, &gap, 70, 180).is_none());
        let mut reversed = samples;
        reversed[0].value = 181;
        reversed[1].value = 69;
        assert!(!measure(key(Rebound), date, &reversed, 70, 180).unwrap().hit);
        assert!(measure(key(Fall), date, &reversed, 70, 180).unwrap().hit);
    }

    #[test]
    fn history_supports_all_three_states_and_four_weeks_without_future_leakage() {
        let data = readings(30, |d, t| {
            if t < 30 && (7..21).contains(&d) {
                60
            } else {
                100
            }
        });
        for (first, status) in [
            (7, Status::New),
            (14, Status::Recurring),
            (21, Status::Decreasing),
        ] {
            let a = analyze(&data, first, first + 7, &[key(NightLow)]);
            assert_eq!(find(&a, NightLow).status, Some(status));
        }
        let a = analyze(&data, 21, 28, &[key(NightLow)]);
        let p = find(&a, NightLow);
        assert!(p.followed);
        assert_eq!(
            p.weeks.iter().map(|(_, v)| v.hits).collect::<Vec<_>>(),
            [0, 7, 7, 0]
        );
        assert_eq!(
            p.weeks[3].1.days.last().unwrap().date,
            midnight().date_naive() + Duration::days(27)
        );
        assert!(find(&a, Stable).current.hits >= 5);
        let empty = analyze(&data[..288 * 21], 21, 28, &[key(NightLow)]);
        assert_eq!(find(&empty, NightLow).status, None);
    }

    #[test]
    fn weekend_and_time_in_range_use_eligible_days_and_comparable_periods() {
        let data = readings(14, |d, _| {
            if d < 7 {
                200
            } else if d % 7 >= 5 {
                136
            } else {
                100
            }
        });
        let a = analyze(&data, 7, 14, &[]);
        let p = find(&a, Range);
        assert_eq!((p.previous.tir, p.current.tir), (Some(0.), Some(100.)));
        assert_eq!(find(&a, Weekend).current.weekend_delta, Some(36.));
        let partial = analyze(&data[288 * 5..], 7, 14, &[]);
        assert!(!partial.patterns.iter().any(|p| p.key.kind == Range));
        let weekday_only = analyze(&data, 7, 12, &[]);
        assert!(!weekday_only.patterns.iter().any(|p| p.key.kind == Weekend));
    }

    #[test]
    fn followed_windows_survive_settings_roundtrip_without_readings() {
        let mut c = Config::default();
        let mut invalid = key(Stable);
        invalid.end = u32::MAX;
        c.followed_habits
            .insert("demo".into(), vec![key(NightLow), invalid]);
        let json = serde_json::to_string(&c).unwrap();
        let mut restored: Config = serde_json::from_str(&json).unwrap();
        restored.normalize();
        assert_eq!(restored.followed_habits["demo"], [key(NightLow)]);
        assert!(!restored.followed_habits.contains_key("other"));
        assert_eq!(median(vec![6., 1., 4., 3.]), Some(3.5));
    }
}
