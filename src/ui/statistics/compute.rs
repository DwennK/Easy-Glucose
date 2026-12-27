//! At most one calculation is active. Rapid date changes are coalesced:
//! when the worker finishes, only the current selection can enter the cache.
use crate::{
    app::Wake,
    core::GAP_SECONDS,
    habits::{Analysis, Key},
    history::History,
    statistics::{Report, Window},
};
use chrono::{DateTime, NaiveDate, Utc};
use std::sync::{Arc, mpsc};

#[derive(PartialEq, Clone)]
pub(super) struct Request {
    pub generation: u64,
    pub revision: u64,
    pub dates: (NaiveDate, NaiveDate),
    pub guides: (u16, u16),
    pub followed: Vec<Key>,
    pub windows: [Window; 2],
}
impl Request {
    fn compatible(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.revision == other.revision
            && self.dates == other.dates
            && self.guides == other.guides
            && self.followed == other.followed
            && self
                .windows
                .iter()
                .zip(other.windows)
                .all(|(a, b)| a.start == b.start)
    }
    fn matches(&self, other: &Self) -> bool {
        self.compatible(other)
            && self
                .windows
                .iter()
                .zip(other.windows)
                .all(|(a, b)| a.end.timestamp().div_euclid(30) == b.end.timestamp().div_euclid(30))
    }
}
pub(super) struct Computed {
    pub request: Request,
    pub report: Arc<Report>,
    pub analysis: Analysis,
    pub until: DateTime<Utc>,
}
impl Computed {
    fn calculate(request: Request, history: &History, until: DateTime<Utc>) -> Self {
        let [current, previous] = request.windows;
        // Include carry-in/out samples and four weeks of tracked habits.
        let first = previous
            .start
            .timestamp()
            .min(current.end.timestamp() - 29 * 86400);
        let end = (current.end.timestamp() + GAP_SECONDS).min(until.timestamp());
        let mut data = history.range(first - GAP_SECONDS, end);
        data.truncate(data.partition_point(|r| r.measured_at <= until));
        let report = Arc::new(Report::new(
            &data,
            request.windows,
            request.guides.0,
            request.guides.1,
        ));
        let analysis = Analysis::new(&report, &data, &request.followed, request.dates.1);
        Self {
            request,
            report,
            analysis,
            until,
        }
    }
}
#[derive(Default)]
pub(super) struct Cache {
    pub ready: Option<Computed>,
    pending: Option<mpsc::Receiver<Computed>>,
}
impl Cache {
    pub fn get(
        &mut self,
        request: Request,
        history: &History,
        until: DateTime<Utc>,
        wake: &Wake,
    ) -> Result<Option<&Computed>, ()> {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    if result.request.compatible(&request) {
                        self.ready = Some(result);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    return Err(());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.pending.is_none()
            && !self
                .ready
                .as_ref()
                .is_some_and(|v| v.request.matches(&request))
        {
            let (tx, rx) = mpsc::channel();
            let work = request.clone();
            let data = history.clone();
            let wake = wake.clone();
            std::thread::Builder::new()
                .name("easy-glucose-statistics".into())
                .spawn(move || {
                    let _ = tx.send(Computed::calculate(work, &data, until));
                    wake.wake();
                })
                .map_err(|_| ())?;
            self.pending = Some(rx);
        }
        Ok(self
            .ready
            .as_ref()
            .filter(|v| v.request.compatible(&request)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Local};
    #[test]
    fn worker_discards_obsolete_account_and_reuses_unchanged_result() {
        let now = Local::now();
        let date = now.date_naive();
        let req = Request {
            generation: 1,
            revision: 1,
            dates: (date, date),
            guides: (70, 180),
            followed: vec![],
            windows: Window::dates(date, date, now),
        };
        let history = History::default();
        let mut cache = Cache::default();
        let (wake, rx) = Wake::channel();
        let empty = |cache: &mut Cache, query: Request| {
            cache
                .get(query, &history, now.to_utc(), &wake)
                .unwrap()
                .is_none()
        };
        assert!(empty(&mut cache, req.clone()));
        rx.recv_blocking().unwrap();
        let mut current = req;
        current.generation += 1;
        assert!(empty(&mut cache, current.clone()));
        rx.recv_blocking().unwrap();
        assert!(!empty(&mut cache, current.clone()));
        assert!(!empty(&mut cache, current.clone()));
        assert!(cache.pending.is_none());
        current.revision += 1;
        assert!(empty(&mut cache, current));
        rx.recv_blocking().unwrap();
    }
    #[test]
    fn bounded_input_preserves_calendar_and_carry_in() {
        let now = Local::now();
        let last = now.date_naive() - Duration::days(1);
        let first = last - Duration::days(6);
        let req = Request {
            generation: 1,
            revision: 1,
            dates: (first, last),
            guides: (70, 180),
            followed: vec![],
            windows: Window::dates(first, last, now),
        };
        let all = crate::core::demo_history(now.to_utc());
        let expected = Report::new(&all, req.windows, 70, 180);
        let computed = Computed::calculate(req, &all.into(), now.to_utc());
        for (a, b) in [
            (&expected.current, &computed.report.current),
            (&expected.previous, &computed.report.previous),
        ] {
            assert_eq!(a.zones, b.zones);
            assert_eq!(a.count, b.count);
            assert_eq!(a.mean(), b.mean());
        }
    }
}
