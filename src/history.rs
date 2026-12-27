//! Immutable snapshots share the day index and every unmodified UTC day.
//! Only the sync worker edits the live history.
use crate::core::{Reading, history_cutoff, merge_readings};
use chrono::{DateTime, Utc};
use std::{collections::BTreeMap, sync::Arc};

type Blocks = BTreeMap<i64, Arc<Vec<Reading>>>;

#[derive(Clone, Default)]
pub struct History {
    days: Arc<Blocks>,
    count: usize,
}

pub(crate) fn day(r: &Reading) -> i64 {
    r.measured_at.timestamp().div_euclid(86400)
}

impl From<Vec<Reading>> for History {
    // Input has already been normalized by the provider/cache merge.
    fn from(readings: Vec<Reading>) -> Self {
        let mut h = Self::default();
        for group in readings.chunk_by(|a, b| day(a) == day(b)) {
            h.replace(day(&group[0]), group.to_vec());
        }
        h
    }
}

impl History {
    pub fn first(&self) -> Option<&Reading> {
        self.days.first_key_value()?.1.first()
    }
    pub fn last(&self) -> Option<&Reading> {
        self.days.last_key_value()?.1.last()
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Reading> {
        self.days.values().flat_map(|v| v.iter())
    }
    pub(crate) fn blocks(&self) -> impl Iterator<Item = (i64, &[Reading])> {
        self.days.iter().map(|(&d, v)| (d, v.as_slice()))
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.days, &other.days)
    }
    pub(crate) fn same_day(&self, other: &Self, d: i64) -> bool {
        self.days
            .get(&d)
            .zip(other.days.get(&d))
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }
    pub(crate) fn to_vec(&self) -> Vec<Reading> {
        let mut out = Vec::with_capacity(self.count);
        for (_, v) in self.blocks() {
            out.extend_from_slice(v);
        }
        out
    }
    pub(crate) fn range(&self, start: i64, end: i64) -> Vec<Reading> {
        let mut out = Vec::new();
        if start <= end {
            for (_, block) in self
                .days
                .range(start.div_euclid(86400)..=end.div_euclid(86400))
            {
                let i = block.partition_point(|r| r.measured_at.timestamp() < start);
                let j = block.partition_point(|r| r.measured_at.timestamp() <= end);
                out.extend_from_slice(&block[i..j]);
            }
        }
        out
    }
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn replace(&mut self, d: i64, readings: Vec<Reading>) {
        let days = Arc::make_mut(&mut self.days);
        let old = if readings.is_empty() {
            days.remove(&d)
        } else {
            self.count += readings.len();
            days.insert(d, Arc::new(readings))
        };
        if let Some(old) = old {
            self.count -= old.len();
        }
    }
    pub(crate) fn merge(&mut self, mut incoming: Vec<Reading>, now: DateTime<Utc>, days: u16) {
        // A moving cutoff or a clock rollback can invalidate either edge.
        let cutoff = history_cutoff(now, days);
        while let Some(first) = self.first().filter(|r| r.measured_at < cutoff) {
            let d = day(first);
            let block = &self.days[&d];
            self.replace(
                d,
                block[block.partition_point(|r| r.measured_at < cutoff)..].to_vec(),
            );
        }
        while let Some(last) = self.last().filter(|r| !r.valid(now)) {
            let d = day(last);
            let block = &self.days[&d];
            self.replace(d, block[..block.partition_point(|r| r.valid(now))].to_vec());
        }
        merge_readings(&mut incoming, Vec::new(), now, days);
        for group in incoming.chunk_by(|a, b| day(a) == day(b)) {
            let date = day(&group[0]);
            if let Some(old) = self.days.get(&date) {
                let i = old.partition_point(|r| r.measured_at < group[0].measured_at);
                if old[i..].starts_with(group) {
                    continue;
                }
                let mut updated = old.as_ref().clone();
                merge_readings(&mut updated, group.to_vec(), now, days);
                if updated != **old {
                    self.replace(date, updated);
                }
            } else {
                self.replace(date, group.to_vec());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    #[test]
    fn incremental_matches_full_merge_across_days_and_clock_changes() {
        let now = Utc::now();
        let mut reference = Vec::new();
        let mut h = History::default();
        for i in 0..80 {
            let t = now + Duration::minutes(if i % 11 == 0 { -120 } else { i });
            let keep = if i % 13 == 0 { 3 } else { 0 };
            let mut batch: Vec<_> = (0..100)
                .map(|j| Reading {
                    mgdl: if j == 20 { 0 } else { 100 + (i % 50) as u16 },
                    measured_at: now - Duration::minutes((i * 123 + j * 173) % 12000),
                    limit: None,
                    trend: crate::core::Trend::Flat,
                })
                .collect();
            batch.push(Reading {
                mgdl: 156,
                ..batch[0].clone()
            });
            let prior = h.clone();
            let saved = prior.to_vec();
            merge_readings(&mut reference, batch.clone(), t, keep);
            h.merge(batch.clone(), t, keep);
            assert_eq!(reference, h.to_vec());
            assert_eq!(reference.len(), h.len());
            assert_eq!(saved, prior.to_vec());
            let stable = h.clone();
            h.merge(batch, t, keep);
            assert!(stable.same(&h));
        }
    }
}
