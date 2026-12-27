//! The SQLite file contains only random row IDs and authenticated ciphertext.
//! One encrypted index binds an account to its ordered UTC day blocks. Incoming
//! provider corrections can replace a day without rewriting years of history.
use super::*;
use crate::history::{History, day};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

type Key = Zeroizing<[u8; 32]>;
type Result<T> = std::result::Result<T, String>;

fn corrupt() -> String {
    Text::Corrupt.english().into()
}
fn sql(_: rusqlite::Error) -> String {
    Text::HistoryError.english().into()
}

pub(super) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Text::HistoryError.english())?;
    Ok(bytes)
}

pub(super) fn cipher(key: &[u8; 32]) -> aead::LessSafeKey {
    aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).expect("32-byte key"))
}

pub(super) fn seal(key: &aead::LessSafeKey, context: &[u8], mut data: Vec<u8>) -> Result<Vec<u8>> {
    let nonce = random()?;
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(context),
        &mut data,
    )
    .map_err(|_| corrupt())?;
    data.extend(nonce);
    Ok(data)
}

pub(super) fn open<'a>(
    key: &aead::LessSafeKey,
    context: &[u8],
    bytes: &'a mut [u8],
) -> Result<&'a [u8]> {
    let (body, nonce) = bytes.split_last_chunk_mut::<12>().ok_or_else(corrupt)?;
    key.open_in_place(
        aead::Nonce::assume_unique_for_key(*nonce),
        aead::Aad::from(context),
        body,
    )
    .map(|v| &*v)
    .map_err(|_| corrupt())
}

#[cfg(not(test))]
fn database_key(provider: Provider, create: bool) -> Result<Key> {
    let entry = key_entry(&format!("history-v1-{}", provider.key()))?;
    let read = || entry.get_secret().map(Zeroizing::new);
    let bytes = match read() {
        Ok(secret) => secret,
        Err(keyring::Error::NoEntry) if create => {
            let fresh = Zeroizing::new(random::<32>()?);
            entry
                .set_secret(fresh.as_slice())
                .map_err(|_| Text::KeyringSave.english())?;
            let stored = read().map_err(|_| Text::KeyringRead.english())?;
            if stored.as_slice() != fresh.as_slice() {
                return Err(corrupt());
            }
            stored
        }
        Err(_) => return Err(Text::KeyringRead.english().into()),
    };
    Ok(Zeroizing::new(
        bytes.as_slice().try_into().map_err(|_| corrupt())?,
    ))
}

#[cfg(test)]
fn database_key(_: Provider, _: bool) -> Result<Key> {
    Ok(Zeroizing::new([42; 32]))
}

#[derive(Serialize, Deserialize)]
struct Index {
    identity: String,
    days: BTreeMap<i64, i64>,
}

struct Database {
    db: Connection,
    key: aead::LessSafeKey,
    provider: Provider,
}

impl Database {
    fn read<T: DeserializeOwned>(&self, id: i64) -> Result<T> {
        let mut bytes: Vec<u8> = self
            .db
            .prepare_cached("SELECT body FROM blocks WHERE id=?1")
            .map_err(sql)?
            .query_row([id], |r| r.get(0))
            .map_err(sql)?;
        let context = format!("eg-v1/{}/{id}", self.provider.key());
        let data = open(&self.key, context.as_bytes(), &mut bytes)?;
        serde_json::from_slice(data).map_err(|_| corrupt())
    }

    fn contents(
        &self,
        identity: &str,
        days: u16,
        preview: impl FnOnce(&History),
    ) -> Result<Option<(History, BTreeSet<i64>)>> {
        let index: Index = self.read(0)?;
        if index.identity != identity {
            return Ok(None);
        }
        let now = Utc::now();
        let mut history = History::default();
        let mut changed = BTreeSet::new();
        let mut preview = Some(preview);
        let total = index.days.len();
        for (i, (date, id)) in index.days.into_iter().rev().enumerate() {
            let mut block: Vec<Reading> = self.read(id)?;
            if block.is_empty() || block.iter().any(|r| day(r) != date) {
                return Err(corrupt());
            }
            let count = block.len();
            merge_readings(&mut block, vec![], now, days);
            if count != block.len() {
                changed.insert(date);
            }
            if !block.is_empty() {
                history.replace(date, block);
            }
            // Two UTC days cover the longest dashboard window. No partial
            // snapshot is ever passed back to the writer.
            if i == 1
                && total > 2
                && !history.is_empty()
                && let Some(f) = preview.take()
            {
                f(&history);
            }
        }
        Ok(Some((history, changed)))
    }

    fn write(&mut self, identity: String, readings: &[Reading]) -> Result<()> {
        self.write_blocks(
            identity,
            readings
                .chunk_by(|a, b| day(a) == day(b))
                .map(|g| (day(&g[0]), g)),
            |_| false,
        )
    }

    fn write_blocks<'a>(
        &mut self,
        identity: String,
        blocks: impl Iterator<Item = (i64, &'a [Reading])>,
        reuse: impl Fn(i64) -> bool,
    ) -> Result<()> {
        let exists = self
            .db
            .query_row("SELECT id FROM blocks WHERE id=0", [], |_| Ok(()))
            .optional()
            .map_err(sql)?
            .is_some();
        let mut old = if exists {
            Some(self.read::<Index>(0)?)
        } else {
            None
        };
        let tx = self.db.transaction().map_err(sql)?;
        let put = |id: i64, bytes: Vec<u8>| -> Result<()> {
            let context = format!("eg-v1/{}/{id}", self.provider.key());
            let body = seal(&self.key, context.as_bytes(), bytes)?;
            tx.execute(
                "INSERT INTO blocks VALUES (?1, ?2)",
                rusqlite::params![id, body],
            )
            .map_err(sql)?;
            Ok(())
        };
        let mut index = Index {
            identity,
            days: BTreeMap::new(),
        };
        for (date, group) in blocks {
            let id = if reuse(date)
                && let Some(prior) = &mut old
                && prior.identity == index.identity
                && let Some(id) = prior.days.remove(&date)
            {
                id
            } else {
                let id = i64::from_le_bytes(random()?);
                if id == 0 {
                    return Err(corrupt());
                }
                put(id, serde_json::to_vec(group).map_err(|_| corrupt())?)?;
                id
            };
            if index.days.insert(date, id).is_some() {
                return Err(corrupt());
            }
        }
        if let Some(old) = old {
            for id in old.days.into_values().chain([0]) {
                tx.execute("DELETE FROM blocks WHERE id=?1", [id])
                    .map_err(sql)?;
            }
        }
        put(0, serde_json::to_vec(&index).map_err(|_| corrupt())?)?;
        tx.commit().map_err(sql)
    }
}

impl Store {
    fn database_path(&self, provider: Provider) -> PathBuf {
        self.directory
            .join(format!("readings-{}.sqlite3", provider.key()))
    }

    fn database(&self, provider: Provider) -> Result<Database> {
        self.open_database(provider, &self.database_path(provider), false)
    }

    fn open_database(&self, provider: Provider, path: &Path, create: bool) -> Result<Database> {
        let key = cipher(&*database_key(provider, create)?);
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(sql)?;
        db.execute_batch("PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS blocks(id INTEGER PRIMARY KEY, body BLOB NOT NULL);").map_err(sql)?;
        Ok(Database { db, key, provider })
    }

    pub(super) fn clear_database(&self, provider: Provider) -> Result<()> {
        let path = self.database_path(provider);
        for suffix in ["-journal", "-wal", "-shm", ""] {
            let mut file = path.as_os_str().to_os_string();
            file.push(suffix);
            match fs::remove_file(file) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return Err(Text::ClearSource.english().into()),
            }
        }
        Ok(())
    }

    pub fn load_source_cache(
        &self,
        credentials: &Credentials,
        days: u16,
        legacy: bool,
    ) -> Result<Vec<Reading>> {
        self.load_history(credentials, days, legacy, |_| {})
            .map(|h| h.to_vec())
    }

    pub(crate) fn load_history(
        &self,
        credentials: &Credentials,
        days: u16,
        legacy: bool,
        preview: impl FnOnce(&History),
    ) -> Result<History> {
        let provider = credentials.provider();
        let identity = credentials.cache_identity();
        let json = format!("readings-{}.json", provider.key());
        let mut source = None;
        let mut history = if self
            .database_path(provider)
            .try_exists()
            .map_err(|_| corrupt())?
        {
            let mut db = self.database(provider)?;
            let Some((history, dirty)) = db.contents(&identity, days, preview)? else {
                return Ok(History::default());
            };
            if !dirty.is_empty() {
                db.write_blocks(identity.clone(), history.blocks(), |d| !dirty.contains(&d))?;
            }
            history
        } else {
            History::default()
        };
        // A crash between commit and unlink can leave both formats. Prefer the
        // database on duplicate timestamps and verify the migration before unlink.
        if let Some(mut cache) = self.read::<SourceCache>(&json)? {
            if cache.identity == identity {
                cache.readings.extend(history.iter().cloned());
                merge_readings(&mut cache.readings, vec![], Utc::now(), days);
                history = cache.readings.into();
                source = Some(json);
            }
        } else if legacy
            && provider == Provider::Dexcom
            && self
                .directory
                .join("readings.json")
                .try_exists()
                .map_err(|_| corrupt())?
        {
            let mut old = self.load_cache(days)?;
            old.extend(history.iter().cloned());
            merge_readings(&mut old, vec![], Utc::now(), days);
            history = old.into();
            source = Some("readings.json".into());
        }
        if let Some(name) = source {
            self.save_source_cache(credentials, &history.to_vec())?;
            let (check, _) = self
                .database(provider)?
                .contents(&identity, 0, |_| {})?
                .ok_or_else(corrupt)?;
            if !check.iter().eq(history.iter()) {
                return Err(corrupt());
            }
            fs::remove_file(self.directory.join(name)).map_err(|_| Text::ClearSource.english())?;
        }
        Ok(history)
    }

    pub fn save_source_cache(&self, credentials: &Credentials, readings: &[Reading]) -> Result<()> {
        if matches!(credentials, Credentials::LibreLinkUp(c) if c.patient_id.is_none()) {
            return Ok(());
        }
        let provider = credentials.provider();
        let path = self.database_path(provider);
        if path.try_exists().map_err(|_| corrupt())? {
            return self
                .database(provider)?
                .write(credentials.cache_identity(), readings);
        }
        // Publish the first database only after a complete transaction. A
        // failed initial migration must not leave an empty DB hiding the JSON.
        let temp = tempfile::NamedTempFile::new_in(&self.directory)
            .map_err(|_| Text::WriteError.english())?;
        {
            let mut db = self.open_database(provider, temp.path(), true)?;
            db.write(credentials.cache_identity(), readings)?;
        }
        temp.persist_noclobber(path)
            .map_err(|_| Text::WriteError.english())?;
        Ok(())
    }
}

// Scoped to one worker and reset before account changes, deletion, or restore.
// The previous snapshot is advanced only after commit, so a failed write retries.
#[derive(Default)]
pub(crate) struct HistoryWriter {
    db: Option<Database>,
    saved: Option<(String, History)>,
}
impl HistoryWriter {
    pub(crate) fn remember(&mut self, credentials: &Credentials, history: &History) {
        self.db = None;
        self.saved = Some((credentials.cache_identity(), history.clone()));
    }
    pub(crate) fn sync(
        &mut self,
        store: &Store,
        credentials: &Credentials,
        history: &History,
    ) -> Result<()> {
        if matches!(credentials, Credentials::LibreLinkUp(c) if c.patient_id.is_none()) {
            return Ok(());
        }
        let identity = credentials.cache_identity();
        let provider = credentials.provider();
        let previous = self
            .saved
            .as_ref()
            .filter(|(id, _)| *id == identity)
            .map(|(_, h)| h);
        let exists = store
            .database_path(provider)
            .try_exists()
            .map_err(|_| corrupt())?;
        if !exists || previous.is_none() {
            self.db = None;
        }
        if exists && previous.is_some_and(|p| p.same(history)) {
            return Ok(());
        }
        if !exists {
            store.save_source_cache(credentials, &history.to_vec())?;
        } else {
            if self.db.is_none() {
                self.db = Some(store.database(provider)?);
            }
            let db = self.db.as_mut().unwrap();
            if let Err(error) = db.write_blocks(identity.clone(), history.blocks(), |d| {
                previous.is_some_and(|p| p.same_day(history, d))
            }) {
                self.db = None;
                return Err(error);
            }
        }
        self.saved = Some((identity, history.clone()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::libre;
    use chrono::Duration;

    fn account(id: &str) -> Credentials {
        Credentials::LibreLinkUp(libre::Credentials {
            username: "tester@example.invalid".into(),
            password: Zeroizing::new("synthetic".into()),
            patient_id: Some(id.into()),
        })
    }
    #[test]
    fn writes_only_the_corrected_day_and_retries_after_rollback() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store {
            directory: temp.path().into(),
        };
        let source = account("a");
        let now = Utc::now();
        let samples: Vec<_> = (0..8)
            .rev()
            .map(|d| Reading {
                mgdl: 120,
                measured_at: now - Duration::days(d),
                trend: crate::core::Trend::Flat,
                limit: None,
            })
            .collect();
        let mut history = History::from(samples.clone());
        let mut writer = HistoryWriter::default();
        writer.sync(&store, &source, &history).unwrap();
        let path = store.database_path(source.provider());
        let initial = fs::read(&path).unwrap();
        let mut preview = None;
        let loaded = store
            .load_history(&source, 0, false, |recent| preview = Some(recent.clone()))
            .unwrap();
        assert_eq!(preview.unwrap().to_vec(), samples[6..]);
        assert_eq!(loaded.to_vec(), samples);
        assert!(
            store
                .load_history(&account("b"), 0, false, |_| panic!("wrong patient"))
                .unwrap()
                .is_empty()
        );
        let db = store.database(source.provider()).unwrap();
        let index: Index = db.read(0).unwrap();
        history.merge(samples[5..].to_vec(), now, 0);
        writer.sync(&store, &source, &history).unwrap();
        assert_eq!(initial, fs::read(&path).unwrap());
        assert!(writer.db.is_none());
        let correction = Reading {
            mgdl: 133,
            ..samples[2].clone()
        };
        history.merge(vec![correction.clone()], now, 0);
        db.db.execute_batch("CREATE TRIGGER reject BEFORE INSERT ON blocks BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        assert!(writer.sync(&store, &source, &history).is_err());
        db.db.execute_batch("DROP TRIGGER reject").unwrap();
        assert_eq!(store.load_source_cache(&source, 0, false).unwrap(), samples);
        writer.sync(&store, &source, &history).unwrap();
        let after: Index = db.read(0).unwrap();
        for (date, id) in index.days {
            assert_eq!(id != after.days[&date], date == day(&correction));
        }
        assert_eq!(
            store.load_source_cache(&source, 0, false).unwrap(),
            history.to_vec()
        );
        let count = writer.db.as_ref().unwrap().db.total_changes();
        writer.sync(&store, &source, &history).unwrap();
        assert_eq!(count, writer.db.as_ref().unwrap().db.total_changes());
        history.merge(Vec::new(), now, 3);
        writer.sync(&store, &source, &history).unwrap();
        assert_eq!(
            store.load_source_cache(&source, 0, false).unwrap(),
            samples[4..]
        );
    }
}
