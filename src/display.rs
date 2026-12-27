//! Persistent display preferences and the single active macOS presentation.
use crate::{
    core::Unit,
    i18n::Text,
    services::{Snapshot, State},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Primary {
    #[default]
    Automatic,
    MenuBar,
    Notch,
    Icon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Active {
    MenuBar,
    Notch,
    Icon,
}

impl Primary {
    pub fn resolve(self, notch_ready: bool) -> Active {
        match self {
            Self::Automatic | Self::Notch if notch_ready => Active::Notch,
            Self::MenuBar | Self::Automatic => Active::MenuBar,
            Self::Icon | Self::Notch => Active::Icon,
        }
    }

    // Existing profiles predating the notch used the menu bar exclusively.
    pub(crate) fn legacy() -> Self {
        Self::MenuBar
    }

    pub(crate) fn migrate<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved {
            Mode(Primary),
            ShowNotch(bool),
        }
        Ok(match Saved::deserialize(d)? {
            Saved::Mode(mode) => mode,
            // Keep glucose visible on external-only displays for existing notch users.
            Saved::ShowNotch(true) => Self::Automatic,
            Saved::ShowNotch(false) => Self::MenuBar,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MenuFormat {
    Value,
    #[default]
    Trend,
    Unit,
    Delta,
}

impl MenuFormat {
    pub fn format(
        self,
        unit: Unit,
        value: String,
        trend: &str,
        delta: Option<f64>,
        stale: bool,
    ) -> String {
        let mut parts = vec![value];
        if stale {
            parts.push(Text::Stale.get().into());
        } else {
            if self == Self::Delta
                && let Some(change) = delta
            {
                parts.push(unit.delta(change));
            }
            if self != Self::Value {
                parts.push(trend.into());
            }
        }
        if self == Self::Unit {
            parts.push(unit.label().into());
        }
        parts.join(" ")
    }

    pub fn title(self, unit: Unit, snapshot: &Snapshot, now: DateTime<Utc>) -> String {
        let Some(r) = snapshot.readings.last() else {
            return "—".into();
        };
        let mut title = self.format(
            unit,
            r.display(unit),
            r.trend.arrow(),
            snapshot.current_delta(now).map(|(change, _)| change),
            r.stale(now),
        );
        if snapshot.state == State::Simulation {
            title.push(' ');
            title.push_str(Text::Demo.get());
        }
        title
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotchOptions {
    pub trend: bool,
    pub delta: bool,
    pub color: bool,
    pub hover: bool,
    pub alerts: bool,
}
impl Default for NotchOptions {
    fn default() -> Self {
        Self {
            trend: true,
            delta: false,
            color: false,
            hover: true,
            alerts: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Config;

    #[test]
    fn preferences_survive_display_changes_and_migration() {
        use Active::*;
        for (mode, connected, detached) in [
            (Primary::Automatic, Notch, MenuBar),
            (Primary::MenuBar, MenuBar, MenuBar),
            (Primary::Notch, Notch, Icon),
            (Primary::Icon, Icon, Icon),
        ] {
            for available in [true, false, true] {
                assert_eq!(
                    mode.resolve(available),
                    if available { connected } else { detached }
                );
            }
            let mut c = Config {
                primary_display: mode,
                menu_format: MenuFormat::Delta,
                ..Config::default()
            };
            c.notch.hover = false;
            let saved = serde_json::to_string(&c).unwrap();
            assert!(!saved.contains("show_notch"));
            assert_eq!(serde_json::from_str::<Config>(&saved).unwrap(), c);
        }
        assert_eq!(Config::default().primary_display, Primary::Automatic);
        for (old, expected) in [(true, Primary::Automatic), (false, Primary::MenuBar)] {
            let c: Config =
                serde_json::from_value(serde_json::json!({"show_notch":old,"widget_open":true}))
                    .unwrap();
            assert_eq!(c.primary_display, expected);
            assert!(c.widget_open && c.notch.hover && c.notch.alerts);
        }
    }

    #[test]
    fn formats_never_suggest_a_current_trend_for_old_data() {
        let now = Utc::now();
        let mut s = Snapshot::default();
        let title = |format: MenuFormat, s: &Snapshot| format.title(Unit::Mgdl, s, now);
        assert_eq!(title(MenuFormat::Delta, &s), "—");
        let reading = crate::core::Reading {
            mgdl: 104,
            measured_at: now,
            trend: crate::core::Trend::SlightUp,
            limit: None,
        };
        s.readings = vec![reading.clone()].into();
        assert_eq!(title(MenuFormat::Delta, &s), "104 ↗");
        s.readings = vec![
            crate::core::Reading {
                mgdl: 97,
                measured_at: now - chrono::Duration::minutes(5),
                ..reading.clone()
            },
            reading,
        ]
        .into();
        for (format, expected) in [
            (MenuFormat::Value, "104"),
            (MenuFormat::Trend, "104 ↗"),
            (MenuFormat::Unit, "104 ↗ mg/dL"),
            (MenuFormat::Delta, "104 +7 ↗"),
        ] {
            assert_eq!(title(format, &s), expected);
            let stale = format.title(Unit::Mgdl, &s, now + chrono::Duration::minutes(10));
            assert!(
                stale.contains(Text::Stale.get()) && !stale.contains('↗') && !stale.contains("+7")
            );
        }
        s.state = State::Simulation;
        assert!(title(MenuFormat::Value, &s).contains(Text::Demo.get()));
    }
}
