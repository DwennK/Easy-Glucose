mod pdf;
use crate::{
    core::{Limit, Reading, Unit},
    i18n::{Text, decimal},
    statistics::{Report, Summary},
};
use chrono::Local;
use std::sync::{Arc, mpsc};
use std::{fmt::Write as _, io::Write as _};

pub fn percent(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |x| decimal(format!("{x:.1} %")))
}
pub fn glucose(v: Option<f64>, unit: Unit) -> String {
    v.map_or_else(|| "—".into(), |x| unit.format(x))
}
pub fn duration(ms: i64) -> String {
    let minutes = (ms + 30000) / 60000;
    format!(
        "{} {} {:02} {}",
        minutes / 60,
        Text::Hour.get(),
        minutes % 60,
        Text::Minute.get()
    )
}

pub(crate) struct Selection {
    pub report: Arc<Report>,
    pub history: crate::history::History,
    pub until: chrono::DateTime<chrono::Utc>,
    pub unit: Unit,
    pub demo: bool,
}

pub(crate) struct Export {
    done: mpsc::Receiver<Text>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Export {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Export {
    pub fn result(&self) -> Option<Text> {
        match self.done.try_recv() {
            Ok(t) => Some(t),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Text::WriteError),
        }
    }
    pub fn start(
        selection: Selection,
        ext: &'static str,
        wake: crate::app::Wake,
    ) -> Result<Option<Self>, ()> {
        let date = selection.report.windows[0]
            .start
            .with_timezone(&Local)
            .format("%Y-%m-%d")
            .to_string();
        let suffix = ext.to_ascii_lowercase();
        let Some(path) = rfd::FileDialog::new()
            .add_filter(ext, &[&suffix])
            .set_file_name(format!("Easy-Glucose-{date}.{suffix}"))
            .save_file()
        else {
            return Ok(None);
        };
        Self::spawn(path, selection, ext, wake).map(Some)
    }

    fn spawn(
        path: std::path::PathBuf,
        selection: Selection,
        ext: &'static str,
        wake: crate::app::Wake,
    ) -> Result<Self, ()> {
        let (tx, done) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("easy-glucose-export".into())
            .spawn(move || {
                let Selection {
                    report: r,
                    history,
                    until,
                    unit,
                    demo,
                } = selection;
                let mut rows = Vec::new();
                if ext == "CSV" {
                    let w = r.windows[0];
                    rows = history.range(
                        w.start.timestamp() - crate::core::GAP_SECONDS,
                        w.end.timestamp() + crate::core::GAP_SECONDS,
                    );
                    rows.truncate(rows.partition_point(|r| r.measured_at <= until));
                }
                let _ = tx.send(save(&path, &r, &rows, unit, demo, ext));
                wake.wake();
            })
            .map_err(|_| ())?;
        Ok(Self {
            done,
            worker: Some(worker),
        })
    }
}
fn save(
    path: &std::path::Path,
    r: &Report,
    readings: &[Reading],
    unit: Unit,
    demo: bool,
    ext: &str,
) -> Text {
    let data = if ext == "PDF" {
        pdf::render(r, unit, demo)
    } else {
        csv(r, readings, unit, demo).into_bytes()
    };
    let write = || -> std::io::Result<()> {
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().unwrap_or(std::path::Path::new(".")))?;
        file.write_all(&data)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    };
    if write().is_ok() {
        Text::Saved
    } else {
        Text::WriteError
    }
}

// Stable, locale-independent columns. Never include credentials, names or URLs.
fn csv(r: &Report, readings: &[Reading], unit: Unit, demo: bool) -> String {
    let mut out = String::from(
        "type,local_start_or_label,local_end,demo,unit,low_mgdl,high_mgdl,count,mean,cv_pct,low_seconds,in_range_seconds,high_seconds,coverage_pct,elapsed_seconds,reading_mgdl,limit,covered_from,covered_until,zone\r\n",
    );
    let meta = format!("{demo},{},{},{}", unit.label(), r.low, r.high);
    let mut row = |kind: &str, start: String, end: String, s: &Summary| {
        let num = |n: Option<f64>| n.map(|v| format!("{v:.4}")).unwrap_or_default();
        let sec = |ms: i64| ms as f64 / 1000.;
        let _ = writeln!(
            out,
            "{kind},{start},{end},{meta},{},{},{},{},{},{},{},{},,,,,\r",
            s.count,
            num(s.mean().map(|m| unit.convert(m))),
            num(s.cv()),
            sec(s.zones[0]),
            sec(s.zones[1]),
            sec(s.zones[2]),
            num(s.coverage()),
            sec(s.elapsed)
        );
    };
    for (kind, w, s) in [
        ("selected", r.windows[0], &r.current),
        ("previous", r.windows[1], &r.previous),
        ("night_00_06", r.windows[0], &r.night),
    ] {
        row(
            kind,
            w.start.with_timezone(&Local).to_rfc3339(),
            w.end.with_timezone(&Local).to_rfc3339(),
            s,
        );
    }
    for (date, s) in &r.days {
        row("day", date.to_string(), String::new(), s);
    }
    for (h, s) in r.hours.iter().enumerate() {
        row("hour", format!("{h:02}:00"), String::new(), s);
    }
    let w = r.windows[0];
    for (j, reading) in readings.iter().enumerate() {
        if reading.measured_at >= w.end {
            break;
        }
        let interval = r.interval(readings, j, w);
        let (kind, time, value, limit) = if reading.measured_at < w.start {
            if interval.is_none() {
                continue;
            }
            ("carry_in", String::new(), String::new(), "")
        } else {
            let (value, limit) = match reading.limit {
                Some(Limit::Below(n)) => (n, "below"),
                Some(Limit::Above(n)) => (n, "above"),
                None => (reading.mgdl, ""),
            };
            (
                "reading",
                reading.measured_at.with_timezone(&Local).to_rfc3339(),
                value.to_string(),
                limit,
            )
        };
        let observed = interval.map_or_else(
            || ",,".into(),
            |(from, to, zone)| {
                format!(
                    "{},{},{}",
                    from.with_timezone(&Local).to_rfc3339(),
                    to.with_timezone(&Local).to_rfc3339(),
                    ["low", "in_range", "high"][zone]
                )
            },
        );
        let _ = writeln!(
            out,
            "{kind},{time},,{meta},,,,,,,,,{value},{limit},{observed}\r"
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{core::demo_history, statistics::Window};
    use chrono::{Duration, TimeZone};
    #[test]
    fn worker_exports_exact_selection_and_finishes_before_shutdown() {
        let temp = tempfile::tempdir().unwrap();
        let now = Local::now();
        let last = now.date_naive() - Duration::days(3);
        let data = demo_history(now.to_utc());
        let windows = Window::dates(last - Duration::days(6), last, now);
        let report = Arc::new(Report::new(&data, windows, 70, 180));
        let history = crate::history::History::from(data.clone());
        for ext in ["CSV", "PDF"] {
            let path = temp.path().join(ext);
            let selection = Selection {
                report: report.clone(),
                history: history.clone(),
                until: now.to_utc(),
                unit: Unit::Mgdl,
                demo: true,
            };
            let job = Export::spawn(path.clone(), selection, ext, Default::default()).unwrap();
            drop(job);
            let bytes = std::fs::read(path).unwrap();
            if ext == "CSV" {
                assert_eq!(bytes, csv(&report, &data, Unit::Mgdl, true).as_bytes());
            } else {
                assert!(bytes.starts_with(b"%PDF-"));
            }
        }
    }
    #[test]
    fn annual_report_paginates_every_date() {
        let now = Local.with_ymd_and_hms(2026, 12, 12, 16, 30, 0).unwrap();
        let day = now.date_naive();
        let r = Report::new(
            &[],
            Window::dates(day - Duration::days(364), day, now),
            70,
            180,
        );
        let bytes = pdf::render(&r, Unit::Mmol, true);
        assert!(String::from_utf8_lossy(&bytes).contains("/Count 14"));
        assert_eq!(
            csv(&r, &[], Unit::Mmol, true)
                .lines()
                .filter(|l| l.starts_with("day,"))
                .count(),
            365
        );
    }
    #[test]
    fn machine_readable_rows_and_unicode_pdf() {
        let now = Local.with_ymd_and_hms(2026, 12, 12, 16, 30, 0).unwrap();
        let day = now.date_naive();
        let readings = demo_history(now.to_utc());
        let w = Window::dates(day - Duration::days(29), day, now);
        let r = Report::new(&readings, w, 100, 125);
        let data = csv(&r, &readings, Unit::Mmol, true);
        assert!(data.lines().all(|row| row.split(',').count() == 20));
        let raw = data.lines().filter(|row| row.starts_with("reading,"));
        assert_eq!(raw.clone().count(), r.current.count);
        assert!(raw.clone().all(|row| row.contains(",true,mmol/L,100,125,")));
        assert_eq!(
            data.lines().filter(|row| row.starts_with("day,")).count(),
            30
        );
        let mut totals = [0; 3];
        for row in data.lines().skip(1) {
            let fields: Vec<_> = row.split(',').collect();
            if fields[19].is_empty() {
                continue;
            }
            let parse = |i: usize| chrono::DateTime::parse_from_rfc3339(fields[i]).unwrap();
            let start = parse(17);
            let end = parse(18);
            assert!(start >= w[0].start && end <= w[0].end);
            let zone = match fields[19] {
                "low" => 0,
                "in_range" => 1,
                "high" => 2,
                _ => panic!(),
            };
            totals[zone] += (end - start).num_milliseconds();
        }
        assert_eq!(totals, r.current.zones);
        let bytes = pdf::render(&r, Unit::Mmol, true);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(bytes.windows(10).any(|x| x == b"/ToUnicode"));
    }
}
