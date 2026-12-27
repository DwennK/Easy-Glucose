//! The SQLite file contains only random row IDs and authenticated ciphertext.
//! One encrypted index binds an account to its ordered UTC day blocks. Incoming
//! provider corrections can replace a day without rewriting years of history.
use super::*;
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;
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

fn day(r: &Reading) -> i64 {
    r.measured_at.timestamp().div_euclid(86400)
}

impl Database {
    fn read<T: DeserializeOwned>(&self, id: i64) -> Result<T> {
        let mut bytes: Vec<u8> = self
            .db
            .query_row("SELECT body FROM blocks WHERE id=?1", [id], |r| r.get(0))
            .map_err(sql)?;
        let context = format!("eg-v1/{}/{id}", self.provider.key());
        let data = open(&self.key, context.as_bytes(), &mut bytes)?;
        serde_json::from_slice(data).map_err(|_| corrupt())
    }

    fn contents(&self) -> Result<SourceCache> {
        let index: Index = self.read(0)?;
        let mut readings = vec![];
        for (date, id) in index.days {
            let block: Vec<Reading> = self.read(id)?;
            if block.is_empty() || block.iter().any(|r| day(r) != date) {
                return Err(corrupt());
            }
            readings.extend(block);
        }
        Ok(SourceCache {
            identity: index.identity,
            readings,
        })
    }

    fn write(&mut self, identity: String, readings: &[Reading], changed_from: i64) -> Result<()> {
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
        let first = readings.first().map(day);
        for group in readings.chunk_by(|a, b| day(a) == day(b)) {
            let date = day(&group[0]);
            // The oldest retained day may have lost samples at the cutoff.
            let id = if Some(date) != first
                && date < changed_from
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
        let provider = credentials.provider();
        let identity = credentials.cache_identity();
        let json = format!("readings-{}.json", provider.key());
        let mut source = None;
        let mut readings = vec![];
        if self
            .database_path(provider)
            .try_exists()
            .map_err(|_| corrupt())?
        {
            let db = self.database(provider)?;
            let cache = db.contents()?;
            if cache.identity != identity {
                return Ok(vec![]);
            }
            readings = cache.readings;
        }
        // A crash between commit and unlink can leave both formats. Prefer the
        // database on duplicate timestamps and verify the migration before unlink.
        if let Some(mut cache) = self.read::<SourceCache>(&json)? {
            if cache.identity == identity {
                cache.readings.append(&mut readings);
                readings = cache.readings;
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
            old.append(&mut readings);
            readings = old;
            source = Some("readings.json".into());
        }
        let before = readings.len();
        merge_readings(&mut readings, vec![], Utc::now(), days);
        if source.is_some() || before != readings.len() {
            self.save_source_cache(credentials, &readings)?;
            if let Some(name) = source {
                let check = self.database(provider)?.contents()?;
                if check.identity != identity || check.readings != readings {
                    return Err(corrupt());
                }
                fs::remove_file(self.directory.join(name))
                    .map_err(|_| Text::ClearSource.english())?;
            }
        }
        Ok(readings)
    }

    pub fn save_source_cache(&self, credentials: &Credentials, readings: &[Reading]) -> Result<()> {
        self.sync_history(credentials, readings, i64::MIN)
    }

    pub(crate) fn sync_history(
        &self,
        credentials: &Credentials,
        readings: &[Reading],
        changed_from: i64,
    ) -> Result<()> {
        if matches!(credentials, Credentials::LibreLinkUp(c) if c.patient_id.is_none()) {
            return Ok(());
        }
        let provider = credentials.provider();
        let path = self.database_path(provider);
        if path.try_exists().map_err(|_| corrupt())? {
            return self.database(provider)?.write(
                credentials.cache_identity(),
                readings,
                changed_from,
            );
        }
        // Publish the first database only after a complete transaction. A
        // failed initial migration must not leave an empty DB hiding the JSON.
        let temp = tempfile::NamedTempFile::new_in(&self.directory)
            .map_err(|_| Text::WriteError.english())?;
        {
            let mut db = self.open_database(provider, temp.path(), true)?;
            db.write(credentials.cache_identity(), readings, i64::MIN)?;
        }
        temp.persist_noclobber(path)
            .map_err(|_| Text::WriteError.english())?;
        Ok(())
    }
}
