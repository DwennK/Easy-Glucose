pub(crate) mod backup;
mod history;
use crate::display::{MenuFormat, NotchOptions, Primary};
use crate::i18n::Text;
use crate::{
    core::{Limit, Reading, Unit, merge_readings},
    dexcom::Region,
    sources::{Credentials, Provider},
};
use chrono::Utc;
pub(crate) use history::HistoryWriter;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetSize {
    Compact,
    #[default]
    Normal,
    Extended,
}
impl WidgetSize {
    pub fn dimensions(self) -> [f32; 2] {
        match self {
            Self::Compact => [256.0, 154.0],
            Self::Normal => [320.0, 240.0],
            Self::Extended => [410.0, 300.0],
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => Text::Small.get(),
            Self::Normal => Text::Medium.get(),
            Self::Extended => Text::Large.get(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// Offset in logical points from the display work area, independent of desktop origin.
    pub offset: [f32; 2],
    pub size: WidgetSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetFields {
    pub header: bool,
    pub trend: bool,
    pub unit: bool,
    pub age: bool,
    pub time: bool,
    pub delta: bool,
    pub graph: bool,
}

impl Default for WidgetFields {
    fn default() -> Self {
        Self {
            header: true,
            trend: true,
            unit: true,
            age: true,
            time: true,
            delta: true,
            graph: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetOptions {
    pub minimal: bool,
    pub opacity: u8,
    pub blur: bool,
    pub passthrough: bool,
    pub hover: bool,
    pub snap: bool,
    pub fields: WidgetFields,
    pub display: String,
    pub placements: std::collections::BTreeMap<String, Placement>,
}

impl Default for WidgetOptions {
    fn default() -> Self {
        Self {
            minimal: false,
            opacity: 100,
            blur: false,
            passthrough: false,
            hover: false,
            snap: true,
            fields: WidgetFields::default(),
            display: String::new(),
            placements: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub alerts: Box<crate::alerts::Settings>,
    pub theme: Theme,
    pub language: Option<String>,
    pub unit: Unit,
    pub region: Region,
    pub provider: Provider,
    pub widget: Box<WidgetOptions>,
    pub widget_size: WidgetSize,
    pub widget_position: Option<[f32; 2]>,
    pub widget_open: bool,
    pub clock_widget: bool,
    pub clock_widget_position: Option<[f32; 2]>,
    #[serde(
        alias = "show_notch",
        default = "Primary::legacy",
        deserialize_with = "Primary::migrate"
    )]
    pub primary_display: Primary,
    pub menu_format: MenuFormat,
    pub notch: NotchOptions,
    pub share_widgetkit: bool,
    pub battery_saver: bool,
    pub always_on_top: bool,
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub minimize_to_tray: bool,
    pub autostart: bool,
    pub history_days: u16,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub followed_habits: std::collections::BTreeMap<String, Vec<crate::habits::Key>>,
    pub low: u16,
    pub high: u16,
    pub period_hours: u8,
    pub onboarding_done: bool,
    pub last_update_check: i64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            alerts: Box::default(),
            theme: Theme::System,
            language: None,
            unit: Unit::Mmol,
            region: Region::International,
            provider: Provider::Dexcom,
            widget: Box::default(),
            widget_size: WidgetSize::Normal,
            widget_position: None,
            widget_open: false,
            clock_widget: false,
            clock_widget_position: None,
            primary_display: Primary::default(),
            menu_format: MenuFormat::default(),
            notch: NotchOptions::default(),
            share_widgetkit: false,
            battery_saver: true,
            always_on_top: true,
            start_minimized: false,
            close_to_tray: true,
            minimize_to_tray: false,
            autostart: false,
            history_days: 90,
            followed_habits: Default::default(),
            low: 70,
            high: 180,
            period_hours: 6,
            onboarding_done: false,
            last_update_check: 0,
        }
    }
}
impl Config {
    pub(crate) fn reduce_effects(&self, on_battery: bool) -> bool {
        self.battery_saver && on_battery
    }
    pub const HISTORY_PERIODS: [u8; 4] = [3, 6, 12, 24];

    pub fn normalize(&mut self) {
        self.alerts.normalize();
        self.followed_habits.retain(|_, keys| {
            keys.retain(|key| key.valid());
            !keys.is_empty()
        });
        self.widget.opacity = self.widget.opacity.min(100);
        self.widget
            .placements
            .retain(|_, p| p.offset.iter().all(|v| v.is_finite() && v.abs() < 50000.0));
        self.low = self.low.clamp(40, 200);
        self.high = self.high.clamp(self.low + 1, 400);
        if !Self::HISTORY_PERIODS.contains(&self.period_hours) {
            self.period_hours = if self.period_hours == 1 { 3 } else { 6 };
        }
        for position in [&mut self.widget_position, &mut self.clock_widget_position] {
            if position.is_some_and(|p| !p.iter().all(|v| v.is_finite() && v.abs() < 50000.0)) {
                *position = None;
            }
        }
    }
}
#[derive(Clone)]
pub struct Store {
    pub directory: PathBuf,
}
impl Store {
    pub fn open() -> Result<Self, String> {
        let directory = if let Some(p) = std::env::var_os("EASY_GLUCOSE_DATA_DIR") {
            PathBuf::from(p)
        } else {
            directories::ProjectDirs::from("ch", "Peaks", "Easy Glucose")
                .ok_or(Text::NoUserDir.english())?
                .data_local_dir()
                .to_owned()
        };
        fs::create_dir_all(&directory).map_err(|_| Text::CreateDir.english())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
                .map_err(|_| Text::DirPerm.english())?;
        }
        Ok(Self { directory })
    }
    fn read<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, String> {
        let path = self.directory.join(name);
        match fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Text::ReadError.english().into()),
            Ok(m) if m.len() > 16_777_216 => return Err(Text::TooLarge.english().into()),
            _ => {}
        }
        let bytes = fs::read(path).map_err(|_| Text::ReadError.english())?;
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| Text::Corrupt.english().into())
    }
    pub fn load_config(&self) -> Result<Config, String> {
        let mut c: Config = self.read("settings.json")?.unwrap_or_default();
        c.normalize();
        Ok(c)
    }
    pub fn save_config(&self, c: &Config) -> Result<(), String> {
        // Keep corrupt configuration available for diagnosis, even after a later save.
        if self.read::<Config>("settings.json").is_err() {
            let source = self.directory.join("settings.json");
            let backup = self.directory.join(format!(
                "settings-corrupt-{}.json",
                Utc::now().timestamp_millis()
            ));
            fs::rename(source, backup).map_err(|_| Text::Preserve.english())?;
        }
        atomic_json(&self.directory.join("settings.json"), c)
    }
    fn disconnect_marker(&self, provider: Provider) -> PathBuf {
        self.directory
            .join(format!("disconnect-{}.json", provider.key()))
    }
    pub(crate) fn begin_disconnect(&self, provider: Provider) -> Result<(), String> {
        atomic_json(&self.disconnect_marker(provider), &true)
    }
    pub(crate) fn finish_pending_disconnect(
        &self,
        provider: Provider,
        vault: &dyn CredentialStore,
    ) -> Result<(), String> {
        let marker = self.disconnect_marker(provider);
        if !marker.try_exists().map_err(|_| Text::ReadError.english())? {
            return Ok(());
        }
        // Both cleanup steps are idempotent. The marker blocks restore until both succeed.
        let credentials = vault.delete(provider);
        let history = self.clear_source_cache(provider);
        credentials.and(history)?;
        fs::remove_file(marker).map_err(|_| Text::WriteError.english().into())
    }
    pub fn clear_source_cache(&self, provider: Provider) -> Result<(), String> {
        self.clear_database(provider)?;
        let file = self
            .directory
            .join(format!("readings-{}.json", provider.key()));
        match fs::remove_file(file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(Text::ClearSource.english().into()),
        }
        if provider == Provider::Dexcom {
            self.clear_cache()?;
        }
        Ok(())
    }

    pub fn load_cache(&self, days: u16) -> Result<Vec<Reading>, String> {
        let mut h: Vec<Reading> = self.read("readings.json")?.unwrap_or_default();
        // This untagged file was only ever produced by the original Dexcom client.
        for reading in &mut h {
            if reading.limit.is_none() {
                reading.limit = match reading.mgdl {
                    39 => Some(Limit::Below(40)),
                    401 => Some(Limit::Above(400)),
                    _ => None,
                };
            }
        }
        merge_readings(&mut h, vec![], Utc::now(), days);
        Ok(h)
    }
    pub fn clear_cache(&self) -> Result<(), String> {
        match fs::remove_file(self.directory.join("readings.json")) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(Text::ClearLocal.english().into()),
        }
    }
}
#[derive(Serialize, Deserialize)]
struct SourceCache {
    identity: String,
    readings: Vec<Reading>,
}

fn atomic_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().ok_or(Text::StoragePath.english())?;
    let mut temp =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| Text::WriteError.english())?;
    serde_json::to_writer(&mut temp, value).map_err(|_| Text::SaveError.english())?;
    temp.flush().map_err(|_| Text::IncompleteWrite.english())?;
    temp.as_file()
        .sync_all()
        .map_err(|_| Text::SyncFile.english())?;
    temp.persist(path)
        .map_err(|_| Text::ReplaceFile.english())?;
    Ok(())
}
pub trait CredentialStore: Send {
    fn load(&self, provider: Provider) -> Result<Option<(Credentials, bool)>, String>;
    fn save(&self, credentials: &Credentials) -> Result<(), String>;
    fn delete(&self, provider: Provider) -> Result<(), String>;
}
pub struct SystemCredentials;
impl CredentialStore for SystemCredentials {
    fn load(&self, provider: Provider) -> Result<Option<(Credentials, bool)>, String> {
        load_credentials(provider)
    }
    fn save(&self, credentials: &Credentials) -> Result<(), String> {
        save_credentials(credentials)
    }
    fn delete(&self, provider: Provider) -> Result<(), String> {
        delete_credentials(provider)
    }
}

fn entry(provider: Provider) -> Result<keyring::Entry, String> {
    key_entry(provider.key())
}
fn key_entry(name: &str) -> Result<keyring::Entry, String> {
    // An isolated data directory also gets an isolated vault. QA never touches real logins.
    let service = if let Some(directory) = std::env::var_os("EASY_GLUCOSE_DATA_DIR") {
        use sha2::{Digest, Sha256};
        format!(
            "ch.peaks.easy-glucose.qa.{}",
            hex::encode(Sha256::digest(directory.to_string_lossy().as_bytes()))
        )
    } else {
        "ch.peaks.easy-glucose".into()
    };
    keyring::Entry::new(&service, name).map_err(|_| Text::Keyring.english().into())
}
pub fn save_credentials(c: &Credentials) -> Result<(), String> {
    let json = zeroize::Zeroizing::new(
        serde_json::to_string(c).map_err(|_| Text::InvalidCredentials.english())?,
    );
    entry(c.provider())?
        .set_password(&json)
        .map_err(|_| Text::KeyringSave.english().into())
}
pub fn load_credentials(provider: Provider) -> Result<Option<(Credentials, bool)>, String> {
    match entry(provider)?.get_password() {
        Ok(value) => {
            let value = zeroize::Zeroizing::new(value);
            decode_credentials(&value, provider).map(Some)
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(Text::KeyringRead.english().into()),
    }
}
fn decode_credentials(value: &str, provider: Provider) -> Result<(Credentials, bool), String> {
    if let Ok(credentials) = serde_json::from_str::<Credentials>(value) {
        if credentials.provider() == provider {
            return Ok((credentials, false));
        }
    } else if provider == Provider::Dexcom
        && let Ok(c) = serde_json::from_str::<crate::dexcom::Credentials>(value)
    {
        return Ok((Credentials::Dexcom(c), true));
    }
    Err(Text::KeyringInvalid.english().into())
}
pub fn delete_credentials(provider: Provider) -> Result<(), String> {
    match entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(Text::KeyringDelete.english().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_mode_preserves_preferences_and_existing_profiles_do_not_share_data() {
        let mut c: Config =
            serde_json::from_str(r#"{"widget":{"blur":true,"opacity":55}}"#).unwrap();
        assert!(!c.share_widgetkit);
        assert_eq!(c.primary_display, Primary::MenuBar);
        assert!(c.reduce_effects(true));
        assert!(!c.reduce_effects(false));
        assert!(c.widget.blur);
        assert_eq!(c.widget.opacity, 55);
        c.battery_saver = false;
        assert!(!c.reduce_effects(true));
    }
    #[test]
    fn config_cache_round_trip() {
        let dir = tempfile::tempdir().expect("directory");
        let s = Store {
            directory: dir.path().into(),
        };
        let c = Config::default();
        s.save_config(&c).expect("save");
        assert_eq!(s.load_config().expect("load"), c);
        let h = crate::core::demo_readings(Utc::now());
        atomic_json(&dir.path().join("readings.json"), &h).unwrap();
        assert_eq!(s.load_cache(7).expect("load"), h);
        s.clear_cache().expect("clear");
        assert!(s.load_cache(7).expect("empty").is_empty());
    }
    #[test]
    fn legacy_one_hour_history_opens_at_three_hours() {
        let dir = tempfile::tempdir().expect("directory");
        let store = Store {
            directory: dir.path().into(),
        };
        fs::write(dir.path().join("settings.json"), r#"{"period_hours":1}"#).expect("fixture");
        assert_eq!(store.load_config().expect("load").period_hours, 3);
    }
    #[test]
    fn corrupt_data_not_silently_erased() {
        let dir = tempfile::tempdir().expect("directory");
        let s = Store {
            directory: dir.path().into(),
        };
        fs::write(dir.path().join("settings.json"), "broken").expect("fixture");
        assert!(s.load_config().is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("settings.json")).expect("preserved"),
            "broken"
        );
    }
    #[test]
    fn guide_bounds_preserve_long_retention() {
        let mut c = Config {
            low: 400,
            high: 20,
            history_days: 255,
            widget_position: Some([f32::NAN, 0.0]),
            ..Config::default()
        };
        c.normalize();
        assert_eq!((c.low, c.high, c.history_days), (200, 201, 255));
        assert!(c.widget_position.is_none());
    }
    fn libre_credentials(person: &str) -> Credentials {
        Credentials::LibreLinkUp(crate::sources::libre::Credentials {
            username: "fixture@example.invalid".into(),
            password: zeroize::Zeroizing::new("fixture-password".into()),
            patient_id: Some(person.into()),
        })
    }
    #[test]
    fn source_caches_are_bound_to_account_and_person() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        let a = libre_credentials("person-a");
        let b = libre_credentials("person-b");
        let mut other_account = a.clone();
        if let Credentials::LibreLinkUp(c) = &mut other_account {
            c.username = "other@example.invalid".into();
        }
        let ns = Credentials::Nightscout(crate::sources::nightscout::Credentials {
            url: "https://fixture.invalid/".into(),
            token: zeroize::Zeroizing::new("fixture-token".into()),
            auth: crate::sources::nightscout::Auth::Token,
        });
        let readings = crate::core::demo_readings(Utc::now());
        store.save_source_cache(&a, &readings).unwrap();
        store.save_source_cache(&ns, &readings).unwrap();
        assert_eq!(store.load_source_cache(&a, 7, false).unwrap(), readings);
        assert!(store.load_source_cache(&b, 7, false).unwrap().is_empty());
        assert!(
            store
                .load_source_cache(&other_account, 7, false)
                .unwrap()
                .is_empty()
        );
        let mut pending = a.clone();
        if let Credentials::LibreLinkUp(c) = &mut pending {
            c.patient_id = None;
        }
        store.save_source_cache(&pending, &[]).unwrap();
        assert_eq!(store.load_source_cache(&a, 14, false).unwrap(), readings);
        let bytes = fs::read(dir.path().join("readings-librelinkup.sqlite3")).unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        for secret in [
            "fixture@example.invalid",
            "fixture-password",
            "person-a",
            "measured_at",
            "mgdl",
            &a.cache_identity(),
        ] {
            assert!(!raw.contains(secret));
        }
        store.clear_source_cache(Provider::LibreLinkUp).unwrap();
        assert!(store.load_source_cache(&a, 7, false).unwrap().is_empty());
        assert_eq!(store.load_source_cache(&ns, 7, false).unwrap(), readings);
    }
    #[test]
    fn ninety_days_of_minute_readings_survive_restart_and_compare_two_full_months() {
        use chrono::Duration;
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        let source = libre_credentials("fixture");
        let now = Utc::now();
        let days = store.load_config().unwrap().history_days;
        assert_eq!(days, 90);
        let mut readings: Vec<_> = (0..90 * 1440)
            .rev()
            .map(|i| Reading {
                mgdl: 110,
                measured_at: now - Duration::minutes(i),
                trend: crate::core::Trend::Flat,
                limit: None,
            })
            .collect();
        merge_readings(&mut readings, vec![], now, days);
        assert_eq!(readings.len(), 129600);
        store.save_source_cache(&source, &readings).unwrap();
        let mut writer = HistoryWriter::default();
        let mut history = crate::history::History::from(readings.clone());
        writer.remember(&source, &history);
        let last = readings.last_mut().unwrap();
        last.mgdl = 115;
        history.merge(vec![last.clone()], now, days);
        writer.sync(&store, &source, &history).unwrap();
        let loaded = store.load_source_cache(&source, days, false).unwrap();
        assert_eq!(loaded, readings);
        let local = now.with_timezone(&chrono::Local);
        let today = local.date_naive();
        let windows = crate::statistics::Window::dates(
            today - Duration::days(30),
            today - Duration::days(1),
            local,
        );
        let r = crate::statistics::Report::new(&loaded, windows, 70, 180);
        assert_eq!(r.current.coverage(), Some(100.));
        assert_eq!(r.previous.coverage(), Some(100.));
    }

    #[test]
    fn indefinite_history_and_legacy_profile_preferences_survive_normalization() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        for days in [0, 7, 14, 30, 90, 183, 365, 731] {
            store
                .save_config(&Config {
                    history_days: days,
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(store.load_config().unwrap().history_days, days);
        }
        let now = Utc::now();
        let mut h = crate::core::demo_readings(now);
        h[0].measured_at = now - chrono::Duration::days(2000);
        let n = h.len();
        merge_readings(&mut h, vec![], now, 0);
        assert_eq!(h.len(), n);
        merge_readings(&mut h, vec![], now, 365);
        assert_eq!(h.len(), n - 1);
    }

    #[test]
    fn migration_requires_matching_identity_and_authenticated_storage() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        let source = libre_credentials("fixture-a");
        let legacy = dir.path().join("readings-librelinkup.json");
        let db = dir.path().join("readings-librelinkup.sqlite3");
        let readings = crate::core::demo_readings(Utc::now());
        atomic_json(
            &legacy,
            &SourceCache {
                identity: source.cache_identity(),
                readings: readings.clone(),
            },
        )
        .unwrap();
        assert!(
            store
                .load_source_cache(&libre_credentials("fixture-b"), 90, false)
                .unwrap()
                .is_empty()
        );
        assert!(legacy.exists());
        fs::create_dir(&db).unwrap();
        assert!(store.load_source_cache(&source, 90, false).is_err());
        assert!(legacy.exists());
        fs::remove_dir(&db).unwrap();
        assert_eq!(
            store.load_source_cache(&source, 90, false).unwrap(),
            readings
        );
        assert!(!legacy.exists());
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute(
            "UPDATE blocks SET body=zeroblob(length(body)) WHERE id!=0",
            [],
        )
        .unwrap();
        drop(conn);
        assert!(store.load_source_cache(&source, 90, false).is_err());
    }

    #[test]
    fn encrypted_backup_roundtrip_is_account_bound_and_preserves_live_corrections() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        let target = Store {
            directory: other.path().into(),
        };
        let source = libre_credentials("fixture-a");
        let mut readings = crate::core::demo_readings(Utc::now());
        readings[0].measured_at -= chrono::Duration::days(100);
        let mut transfer = backup::Transfer {
            generation: 0,
            restore: false,
            path: dir.path().join("test.egbackup"),
            password: "long fixture password".to_string().into(),
        };
        transfer.execute(&store, &source, &mut readings, 0).unwrap();
        let bytes = fs::read(&transfer.path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("measured_at"));
        transfer.restore = true;
        let mut data = Vec::new();
        assert!(
            transfer
                .execute(&target, &libre_credentials("fixture-b"), &mut data, 0)
                .is_err()
        );
        assert!(transfer.execute(&target, &source, &mut data, 90).is_err());
        let pass = std::mem::replace(
            &mut transfer.password,
            "incorrect password".to_string().into(),
        );
        assert!(transfer.execute(&target, &source, &mut data, 0).is_err());
        transfer.password = pass;
        assert!(data.is_empty());
        assert_eq!(other.path().read_dir().unwrap().count(), 0);
        transfer.execute(&target, &source, &mut data, 0).unwrap();
        assert_eq!(data, readings);
        assert_eq!(
            target.load_source_cache(&source, 0, false).unwrap(),
            readings
        );
        data[1].mgdl = 198;
        transfer.execute(&target, &source, &mut data, 0).unwrap();
        assert_eq!(data[1].mgdl, 198);
        assert_eq!(data.len(), readings.len());
        let mut damaged = bytes;
        damaged[25] ^= 1;
        fs::write(&transfer.path, damaged).unwrap();
        assert!(transfer.execute(&target, &source, &mut data, 0).is_err());
        assert_eq!(target.load_source_cache(&source, 0, false).unwrap(), data);
    }

    #[test]
    fn legacy_dexcom_migration_is_explicit_and_provider_specific() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        let old =
            r#"{"username":"fixture","password":"fixture-password","region":"International"}"#;
        let (credentials, legacy) = decode_credentials(old, Provider::Dexcom).unwrap();
        assert!(legacy);
        assert!(decode_credentials(old, Provider::LibreLinkUp).is_err());
        let tagged = serde_json::to_string(&credentials).unwrap();
        assert!(!decode_credentials(&tagged, Provider::Dexcom).unwrap().1);
        assert!(decode_credentials(&tagged, Provider::Nightscout).is_err());
        let reading = serde_json::json!([{"mgdl":39,"measured_at":Utc::now(),"trend":"Flat"}]);
        fs::write(dir.path().join("readings.json"), reading.to_string()).unwrap();
        assert!(
            store
                .load_source_cache(&credentials, 7, false)
                .unwrap()
                .is_empty()
        );
        let migrated = store.load_source_cache(&credentials, 7, true).unwrap();
        assert_eq!(migrated[0].limit, Some(Limit::Below(40)));
        assert!(
            store
                .load_source_cache(&libre_credentials("person-a"), 7, true)
                .unwrap()
                .is_empty()
        );
        fs::write(
            dir.path().join("settings.json"),
            r#"{"unit":"Mgdl","region":"Us","history_days":14}"#,
        )
        .unwrap();
        let config = store.load_config().unwrap();
        assert_eq!(config.provider, Provider::Dexcom);
        assert_eq!(config.region, Region::Us);
        assert_eq!(config.unit, Unit::Mgdl);
        assert_eq!(config.history_days, 14);
    }
}
