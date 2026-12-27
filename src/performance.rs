//! Run with cargo test --locked --release --lib performance::history -- --ignored --nocapture
use crate::{
    core::{Reading, Trend},
    services::Snapshot,
    sources::{Credentials, libre},
    statistics::{Report, Window},
    storage::Store,
};
use chrono::{DateTime, Duration, Utc};
use std::{hint::black_box, time::Instant};
mod adapter;

fn median(mut f: impl FnMut(), n: usize) -> u128 {
    f();
    let mut times = Vec::new();
    for _ in 0..n {
        let start = Instant::now();
        f();
        times.push(start.elapsed().as_nanos());
    }
    times.sort_unstable();
    times[n / 2]
}

#[test]
#[ignore = "synthetic release benchmark with a temporary database"]
fn history() {
    println!("bench_build,{}", adapter::BUILD);
    let source = Credentials::LibreLinkUp(libre::Credentials {
        username: "bench@example.invalid".into(),
        password: zeroize::Zeroizing::new("synthetic".into()),
        patient_id: Some("fixture".into()),
    });
    let now = "2025-12-20T16:30:00Z".parse::<DateTime<Utc>>().unwrap();
    for days in [90, 365, 730, 1825] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store {
            directory: tmp.path().into(),
        };
        let data: Vec<_> = (0..days * 1440)
            .rev()
            .map(|i| Reading {
                mgdl: 100 + (i % 80) as u16,
                measured_at: now - Duration::minutes(i),
                trend: Trend::Flat,
                limit: None,
            })
            .collect();
        store.save_source_cache(&source, &data).unwrap();
        let mut preview = vec![];
        let load = median(
            || {
                let (count, first) = adapter::restore(&store, &source);
                assert_eq!(count, data.len());
                preview.push(first.as_nanos());
            },
            3,
        );
        preview.remove(0);
        preview.sort_unstable();
        let mut input = data[data.len() - 1440..].to_vec();
        let local = now.with_timezone(&chrono::Local);
        let today = local.date_naive();
        let windows = Window::dates(today - Duration::days(29), today, local);
        let stats = median(
            || {
                black_box(Report::new(&data, windows, 70, 180));
            },
            7,
        );
        let mut snapshot = Snapshot {
            readings: data.into(),
            ..Default::default()
        };
        let status = median(
            || {
                black_box(snapshot.clone());
            },
            21,
        );
        let mut writer = adapter::Writer::default();
        let mut cycle = |correct: bool| {
            let prior = black_box(snapshot.clone());
            if correct {
                input.last_mut().unwrap().mgdl ^= 1;
            }
            writer.sync(&store, &source, &mut snapshot, input.clone(), now);
            black_box(snapshot.clone());
            black_box(prior);
        };
        let unchanged = median(|| cycle(false), 9);
        let changed = median(|| cycle(true), 9);
        assert_eq!(
            store.load_source_cache(&source, 0, false).unwrap().last(),
            input.last()
        );
        let mut next = now;
        let append = median(
            || {
                next += Duration::minutes(1);
                let prior = black_box(snapshot.clone());
                let sample = Reading {
                    mgdl: 102,
                    measured_at: next,
                    trend: Trend::Flat,
                    limit: None,
                };
                writer.sync(&store, &source, &mut snapshot, vec![sample], next);
                black_box(snapshot.clone());
                black_box(prior);
            },
            9,
        );
        assert_eq!(snapshot.readings.len(), days as usize * 1440 + 10);
        assert_eq!(
            store.load_source_cache(&source, 0, false).unwrap().len(),
            snapshot.readings.len()
        );
        println!(
            "bench_ns,{days},{status},{unchanged},{changed},{},{load},{stats},{append}",
            preview[1]
        );
    }
}
