use super::*;
pub(super) const BUILD: &str = "after";
#[derive(Default)]
pub(super) struct Writer(crate::storage::HistoryWriter);
impl Writer {
    pub(super) fn sync(
        &mut self,
        store: &Store,
        source: &Credentials,
        s: &mut Snapshot,
        incoming: Vec<Reading>,
        now: DateTime<Utc>,
    ) {
        black_box(s.readings.last().map(|r| r.measured_at));
        s.readings.merge(incoming, now, 0);
        self.0.sync(store, source, &s.readings).unwrap();
    }
}
pub(super) fn restore(store: &Store, source: &Credentials) -> (usize, std::time::Duration) {
    let start = Instant::now();
    let mut first = None;
    let data = store
        .load_history(source, 0, false, |recent| {
            black_box(recent.clone());
            first = Some(start.elapsed());
        })
        .unwrap();
    (data.len(), first.unwrap())
}
