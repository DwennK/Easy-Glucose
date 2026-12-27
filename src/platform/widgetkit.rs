//! Only the signed host publishes to its team-scoped App Group.
use crate::{
    core::STALE_SECONDS,
    i18n::Text,
    services::{Snapshot, State},
    storage::Config,
};
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn eg_widget_publish(bytes: *const u8, len: usize) -> bool;
    fn eg_widget_available() -> bool;
}

pub(crate) fn available() -> bool {
    // Never let a benchmark or isolated profile replace the user's reading.
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        std::env::var_os("EASY_GLUCOSE_DATA_DIR").is_none() && unsafe { eg_widget_available() }
    })
}

#[derive(serde::Serialize, PartialEq)]
struct Reading {
    measured: i64,
    expires: i64,
    value: String,
    unit: &'static str,
    trend: &'static str,
    stale: &'static str,
    demo: Option<&'static str>,
}
fn payload(c: &Config, s: &Snapshot) -> Option<Reading> {
    if !c.share_widgetkit || s.state.needs_account() || c.provider != s.provider {
        return None;
    }
    let sample = s.readings.last()?;
    let measured = sample.measured_at.timestamp();
    Some(Reading {
        measured,
        expires: measured + STALE_SECONDS,
        value: sample.display(c.unit),
        unit: c.unit.label(),
        trend: sample.trend.arrow(),
        stale: Text::Stale.get(),
        demo: (s.state == State::Simulation).then(|| Text::Demo.get()),
    })
}
#[derive(Default)]
pub(crate) struct Publisher {
    last: Option<Option<Reading>>,
    retry: Option<Instant>,
}
impl Publisher {
    pub fn sync(&mut self, c: &Config, s: &Snapshot) -> Result<(), ()> {
        if !available() || self.retry.is_some_and(|until| until > Instant::now()) {
            return Ok(());
        }
        let next = payload(c, s);
        if self.last.as_ref() == Some(&next) {
            return Ok(());
        }
        let bytes = match &next {
            Some(reading) => serde_json::to_vec(reading).map_err(|_| ())?,
            None => vec![],
        };
        // Swift copies the byte slice synchronously and never retains this pointer.
        if unsafe { eg_widget_publish(bytes.as_ptr(), bytes.len()) } {
            self.last = Some(next);
            self.retry = None;
            Ok(())
        } else {
            self.retry = Some(Instant::now() + Duration::from_secs(30));
            Err(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Limit, Trend, Unit};
    #[test]
    fn sharing_is_opt_in_and_never_exports_patient_data_or_history() {
        let mut c = Config {
            unit: Unit::Mgdl,
            ..Default::default()
        };
        let mut s = Snapshot {
            state: State::Simulation,
            patient_name: Some("PRIVATE".into()),
            ..Default::default()
        };
        s.readings = vec![crate::core::Reading {
            measured_at: chrono::Utc::now(),
            trend: Trend::Flat,
            mgdl: 40,
            limit: Some(Limit::Below(40)),
        }]
        .into();
        assert!(payload(&c, &s).is_none());
        c.share_widgetkit = true;
        let r = payload(&c, &s).unwrap();
        assert!(r.demo.is_some());
        assert_eq!(r.value, "< 40");
        assert_eq!(r.expires - r.measured, 600);
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains("PRIVATE"));
        s.state = State::Disconnected;
        assert!(payload(&c, &s).is_none());
        s.state = State::Connected;
        s.readings.clear();
        assert!(payload(&c, &s).is_none());
    }
}
