// Adapter for the unmodified v2.4.1 sync path, compiled only in an exported tree.
use super::*;
pub(super) const BUILD: &str = "before";
#[derive(Default)]
pub(super) struct Writer;
impl Writer {
    pub(super) fn sync(
        &mut self,
        store: &Store,
        source: &Credentials,
        s: &mut Snapshot,
        incoming: Vec<Reading>,
        now: DateTime<Utc>,
    ) {
        black_box(s.readings.iter().map(|r| r.measured_at).max());
        let day = incoming
            .iter()
            .map(|r| r.measured_at.timestamp().div_euclid(86400))
            .min()
            .unwrap();
        crate::core::merge_readings(&mut s.readings, incoming, now, 0);
        store.sync_history(source, &s.readings, day).unwrap();
    }
}
pub(super) fn restore(store: &Store, source: &Credentials) -> (usize, std::time::Duration) {
    let start = Instant::now();
    let data = store.load_source_cache(source, 0, false).unwrap();
    (data.len(), start.elapsed())
}
