//! Local calendar windows, with elapsed time measured on the UTC timeline.
use crate::core::{GAP_SECONDS, Limit, Reading};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

// Use the first occurrence of an ambiguous clock time. Advance through skipped
// local times (some zones change offset at midnight).
fn resolve<T: TimeZone>(zone: &T, mut local: NaiveDateTime) -> DateTime<Utc> {
    loop {
        if let Some(t) = zone.from_local_datetime(&local).earliest() {
            return t.to_utc();
        }
        local += Duration::minutes(1);
    }
}

impl Window {
    pub fn dates(first: NaiveDate, last: NaiveDate, now: DateTime<Local>) -> [Self; 2] {
        let span = last - first + Duration::days(1);
        let midnight = first.and_time(chrono::NaiveTime::MIN);
        let end = midnight + span;
        let current_end = resolve(&Local, end).min(now.to_utc());
        let local_end = if last == now.date_naive() {
            now.naive_local()
        } else {
            end
        };
        let start = resolve(&Local, midnight);
        [
            Self {
                start,
                end: current_end,
            },
            Self {
                start: resolve(&Local, midnight - span),
                end: resolve(&Local, local_end - span).min(start),
            },
        ]
    }
    pub fn label(self) -> String {
        format!(
            "{} – {}",
            self.start.with_timezone(&Local).format("%d.%m.%Y %H:%M"),
            self.end.with_timezone(&Local).format("%d.%m.%Y %H:%M")
        )
    }
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Summary {
    pub elapsed: i64,
    pub zones: [i64; 3],
    pub count: usize,
    numeric: usize,
    sum: f64,
    squares: f64,
}
impl Summary {
    fn sample(&mut self, r: &Reading) {
        self.count += 1;
        if r.limit.is_none() {
            self.numeric += 1;
            let x = f64::from(r.mgdl);
            self.sum += x;
            self.squares += x * x;
        }
    }
    pub fn mean(&self) -> Option<f64> {
        if self.numeric == 0 {
            return None;
        }
        Some(self.sum / self.numeric as f64)
    }
    pub fn cv(&self) -> Option<f64> {
        let mean = self.mean()?;
        (self.numeric > 1).then(|| {
            let variance = self.squares / self.numeric as f64 - mean * mean;
            100.0 * variance.max(0.0).sqrt() / mean
        })
    }
    pub fn covered(&self) -> i64 {
        self.zones.iter().sum()
    }
    pub fn coverage(&self) -> Option<f64> {
        ratio(self.covered(), self.elapsed)
    }
    pub fn share(&self, zone: usize) -> Option<f64> {
        ratio(self.zones[zone], self.covered())
    }
}
fn ratio(n: i64, d: i64) -> Option<f64> {
    if d <= 0 {
        return None;
    }
    Some(100.0 * n as f64 / d as f64)
}

fn classify(r: &Reading, low: u16, high: u16) -> Option<usize> {
    match r.limit {
        Some(Limit::Below(bound)) if bound <= low => Some(0),
        Some(Limit::Above(bound)) if bound >= high => Some(2),
        Some(_) => None,
        None if r.mgdl < low => Some(0),
        None if r.mgdl > high => Some(2),
        None => Some(1),
    }
}

pub(crate) struct Report {
    pub windows: [Window; 2],
    pub low: u16,
    pub high: u16,
    pub current: Summary,
    pub previous: Summary,
    pub night: Summary,
    pub hours: [Summary; 24],
    pub days: Vec<(NaiveDate, Summary)>,
}

impl Report {
    /// Input is the sorted, deduplicated snapshot from merge_readings.
    pub fn new(readings: &[Reading], windows: [Window; 2], low: u16, high: u16) -> Self {
        let mut report = Self {
            windows,
            low,
            high,
            current: Summary::default(),
            previous: Summary::default(),
            night: Summary::default(),
            hours: Default::default(),
            days: Vec::new(),
        };
        report.aggregate(readings, 0);
        report.aggregate(readings, 1);
        report
    }

    /// One half-open interval, clipped to the requested reporting window.
    /// The CSV and aggregate views must agree even at midnight and at the cut-off.
    pub fn interval(
        &self,
        readings: &[Reading],
        j: usize,
        window: Window,
    ) -> Option<(DateTime<Utc>, DateTime<Utc>, usize)> {
        let r = &readings[j];
        let next = readings.get(j + 1)?;
        let from = r.measured_at.max(window.start);
        let to = next.measured_at.min(window.end);
        if from >= to || next.measured_at - r.measured_at > Duration::seconds(GAP_SECONDS) {
            return None;
        }
        Some((from, to, classify(r, self.low, self.high)?))
    }

    fn aggregate(&mut self, readings: &[Reading], index: usize) {
        let Window { start, end } = self.windows[index];
        // Split at local hour boundaries, including repeated hours on DST changes.
        let mut t = start;
        let mut i = readings.partition_point(|r| r.measured_at < start);
        while t < end {
            let local = t.with_timezone(&Local);
            let hour = local.hour() as usize;
            let date = local.date_naive();
            let until =
                (t + Duration::seconds(3600 - i64::from(local.minute() * 60 + local.second())))
                    .min(end);
            let mut bucket = Summary {
                elapsed: until.timestamp_millis() - t.timestamp_millis(),
                ..Default::default()
            };
            // Never project through an interruption or beyond the last reading.
            // A valid pair assigns its elapsed time to the left-hand sample.
            for j in i.saturating_sub(1)..readings.len() {
                let r = &readings[j];
                if r.measured_at >= until {
                    break;
                }
                if r.measured_at >= t {
                    bucket.sample(r);
                    i = j + 1;
                }
                if let Some((from, to, zone)) = self.interval(
                    readings,
                    j,
                    Window {
                        start: t,
                        end: until,
                    },
                ) {
                    // Round shared boundaries once so adjacent fragments sum exactly.
                    bucket.zones[zone] += to.timestamp_millis() - from.timestamp_millis();
                }
            }
            if index == 0 {
                if self.days.last().is_none_or(|(d, _)| *d != date) {
                    self.days.push((date, Summary::default()));
                }
                self.days.last_mut().unwrap().1.add(&bucket);
                self.current.add(&bucket);
                self.hours[hour].add(&bucket);
                if hour < 6 {
                    self.night.add(&bucket);
                }
            } else {
                self.previous.add(&bucket);
            }
            t = until;
        }
    }
}
impl Summary {
    fn add(&mut self, other: &Self) {
        self.count += other.count;
        self.numeric += other.numeric;
        self.sum += other.sum;
        self.squares += other.squares;
        self.elapsed += other.elapsed;
        for (total, part) in self.zones.iter_mut().zip(other.zones) {
            *total += part;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Trend;
    fn at(hour: u32, minute: u32) -> DateTime<Utc> {
        Local
            .with_ymd_and_hms(2026, 1, 14, hour, minute, 0)
            .unwrap()
            .to_utc()
    }
    fn reading(t: DateTime<Utc>, mgdl: u16) -> Reading {
        Reading {
            mgdl,
            measured_at: t,
            limit: None,
            trend: Trend::Flat,
        }
    }
    fn calculate(readings: &[Reading], start: DateTime<Utc>, end: DateTime<Utc>) -> Report {
        let w = Window { start, end };
        Report::new(
            readings,
            [
                w,
                Window {
                    start: start - (end - start),
                    end: start,
                },
            ],
            70,
            180,
        )
    }
    #[test]
    fn actual_intervals_clipped_at_both_ends_and_gap_excluded() {
        let start = at(12, 0);
        let samples = [
            (-2, 69),
            (1, 70),
            (6, 180),
            (8, 181),
            (11, 140),
            (22, 100),
            (26, 80),
        ]
        .map(|(minute, x)| reading(start + Duration::minutes(minute), x));
        let r = calculate(&samples, start, start + Duration::minutes(25));
        assert_eq!(r.current.zones, [60000, 600000, 180000]);
        assert_eq!(r.current.coverage(), Some(56.0));
        assert_eq!(r.current.count, 5);
        assert_eq!(r.current.mean(), Some(134.2));
        assert_eq!(r.previous.zones, [120000, 0, 0]);
        assert_eq!(r.previous.count, 1);
        assert_eq!(r.night.coverage(), None);
    }
    #[test]
    fn numeric_population_cv_and_exact_gap_boundary() {
        let start = at(0, 0);
        let samples = [(0, 80), (450, 120), (901, 80), (1351, 120)]
            .map(|(s, x)| reading(start + Duration::seconds(s), x));
        let r = calculate(&samples, start, at(0, 30));
        assert_eq!(r.current.mean(), Some(100.));
        assert_eq!(r.current.cv(), Some(20.));
        assert_eq!(r.current.share(1), Some(100.));
        assert_eq!(r.current.coverage(), Some(50.));
        assert_eq!(r.night.zones, r.current.zones);
    }
    #[test]
    fn missing_single_and_censored_samples() {
        let start = at(0, 0);
        let none = calculate(&[], start, at(6, 0));
        assert_eq!(none.current.coverage(), Some(0.));
        assert_eq!(none.current.share(1), None);
        assert_eq!(none.current.mean(), None);
        assert_eq!(none.current.cv(), None);
        let mut samples = [0, 5, 10, 15].map(|m| reading(at(0, m), 90));
        samples[0].limit = Some(Limit::Below(70));
        samples[1].limit = Some(Limit::Above(180));
        samples[2].limit = Some(Limit::Below(100));
        let r = calculate(&samples, start, at(0, 20));
        assert_eq!(r.current.zones, [300000, 0, 300000]);
        assert_eq!(r.current.mean(), Some(90.));
        assert_eq!(r.current.cv(), None);
        assert_eq!(r.current.count, 4);
        let single = calculate(&samples[3..], start, at(0, 20));
        assert_eq!(single.current.covered(), 0);
    }
    #[test]
    fn midnight_hour_and_night_splits_conserve_time() {
        let day = at(0, 0);
        let samples = [(-2, 50), (3, 110), (358, 190), (363, 120), (365, 90)]
            .map(|(m, x)| reading(day + Duration::minutes(m), x));
        let r = calculate(&samples, day - Duration::minutes(10), at(6, 5));
        assert_eq!(r.days.len(), 2);
        assert_eq!(r.days[0].1.zones, [120000, 0, 0]);
        assert_eq!(r.hours[0].zones, [180000, 0, 0]);
        assert_eq!(r.night.zones, [180000, 0, 120000]);
        assert_eq!(r.night.mean(), Some(150.));
        assert_eq!(r.hours[6].zones, [0, 120000, 180000]);
        assert_eq!(r.current.covered(), 720000);
        assert_eq!(r.current.count, 4);
        assert_eq!(
            r.hours.iter().map(Summary::covered).sum::<i64>(),
            r.current.covered()
        );
    }
    #[test]
    fn partial_comparison_uses_same_local_clock_and_custom_end_is_exclusive() {
        let now = at(13, 42).with_timezone(&Local);
        let today = now.date_naive();
        for n in [1, 7, 14, 30] {
            let windows = Window::dates(today - Duration::days(n - 1), today, now);
            let r = Report::new(&[], windows, 70, 180);
            assert_eq!(r.days.len(), n as usize);
            assert_eq!(windows[0].end, now.to_utc());
            assert_eq!(windows[1].end.with_timezone(&Local).time(), now.time());
            assert_eq!(
                windows[1].end.with_timezone(&Local).date_naive(),
                today - Duration::days(n)
            );
        }
        let [w, prev] = Window::dates(today - Duration::days(3), today - Duration::days(1), now);
        assert_eq!(w.end, at(0, 0));
        assert_eq!(prev.end, w.start);
    }
    #[test]
    fn calendar_days_use_elapsed_time_on_clock_changes() {
        for (month, day) in [(3, 29), (10, 25)] {
            let date = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
            let now = Local
                .with_ymd_and_hms(2026, month, day + 1, 10, 0, 0)
                .unwrap();
            let windows = Window::dates(date, date, now);
            let start = windows[0].start;
            let end = windows[0].end;
            let elapsed = (end - start).num_milliseconds();
            let samples = (0..=elapsed / 300000)
                .map(|i| reading(start + Duration::minutes(i * 5), 115))
                .collect::<Vec<_>>();
            let r = Report::new(&samples, windows, 70, 180);
            assert_eq!(r.current.elapsed, elapsed);
            assert_eq!(r.current.coverage(), Some(100.));
            assert_eq!(r.days.len(), 1);
            let six = Local
                .with_ymd_and_hms(2026, month, day, 6, 0, 0)
                .unwrap()
                .to_utc();
            assert_eq!(r.night.elapsed, (six - start).num_milliseconds());
            assert_eq!(r.hours.iter().map(|h| h.elapsed).sum::<i64>(), elapsed);
        }
    }

    #[test]
    fn demo_days_and_month_availability() {
        let now = at(12, 0).with_timezone(&Local);
        let readings = crate::core::demo_history(now.to_utc());
        assert!(
            readings
                .windows(2)
                .all(|p| p[0].measured_at < p[1].measured_at)
        );
        let today = now.date_naive();
        let r = Report::new(
            &readings,
            Window::dates(today - Duration::days(29), today, now),
            70,
            180,
        );
        assert_eq!(r.days.len(), 30);
        assert!(
            r.days
                .iter()
                .all(|(_, s)| s.coverage().is_some_and(|v| v > 75. && v <= 100.))
        );
        assert_eq!(
            r.days.iter().map(|(_, s)| s.count).sum::<usize>(),
            r.current.count
        );
    }
}
