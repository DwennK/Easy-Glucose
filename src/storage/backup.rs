//! Portable readings only. The passphrase and the OS-protected database key
//! never travel with the file. Bind each archive to the original source.
use super::{
    history::{cipher, open, random, seal},
    *,
};
use ring::pbkdf2;
use std::num::NonZeroU32;
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"EGHIST01";
const MAX_BYTES: u64 = 512 * 1024 * 1024;

pub struct Transfer {
    pub(crate) generation: u64,
    pub(crate) restore: bool,
    pub(crate) path: PathBuf,
    pub(crate) password: Zeroizing<String>,
}

fn key(password: &str, salt: &[u8]) -> ring::aead::LessSafeKey {
    let mut bytes = Zeroizing::new([0; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(600_000).unwrap(),
        salt,
        password.as_bytes(),
        bytes.as_mut(),
    );
    cipher(&bytes)
}

impl Transfer {
    pub(crate) fn execute(
        &self,
        store: &Store,
        credentials: &Credentials,
        readings: &mut Vec<Reading>,
        days: u16,
    ) -> Result<Text, String> {
        if self.password.chars().count() < 12 {
            return Err(Text::BackupHint.english().into());
        }
        let context = format!("EGHIST01/{}", credentials.cache_identity());
        if self.restore {
            let error = Text::RestoreError.english();
            let file = fs::File::open(&self.path).map_err(|_| error)?;
            let len = file.metadata().map_err(|_| error)?.len();
            if !(52..=MAX_BYTES).contains(&len) {
                return Err(error.into());
            }
            use std::io::Read;
            let mut bytes = Zeroizing::new(Vec::new());
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| error)?;
            if bytes.len() as u64 != len || !bytes.starts_with(MAGIC) {
                return Err(error.into());
            }
            let (header, body) = bytes.split_at_mut(24);
            let clear = open(&key(&self.password, &header[8..]), context.as_bytes(), body)
                .map_err(|_| error)?;
            let mut restored: Vec<Reading> = serde_json::from_slice(clear).map_err(|_| error)?;
            let now = Utc::now();
            if restored.is_empty() || restored.iter().any(|r| !r.valid(now)) {
                return Err(error.into());
            }
            if restored
                .iter()
                .any(|r| r.measured_at < crate::core::history_cutoff(now, days))
            {
                return Err(Text::ExtendHistory.english().into());
            }
            // Existing readings win ties, including corrections since the backup.
            merge_readings(&mut restored, readings.clone(), now, days);
            store.save_source_cache(credentials, &restored)?;
            *readings = restored;
            Ok(Text::Restored)
        } else {
            if readings.is_empty() {
                return Err(Text::NoData.english().into());
            }
            let salt = random::<16>()?;
            let data = serde_json::to_vec(readings).map_err(|_| Text::SaveError.english())?;
            if data.len() as u64 + 52 > MAX_BYTES {
                return Err(Text::TooLarge.english().into());
            }
            let bytes = seal(&key(&self.password, &salt), context.as_bytes(), data)?;
            let write = || -> std::io::Result<()> {
                let mut temp = tempfile::NamedTempFile::new_in(
                    self.path.parent().ok_or(std::io::ErrorKind::InvalidInput)?,
                )?;
                temp.write_all(MAGIC)?;
                temp.write_all(&salt)?;
                temp.write_all(&bytes)?;
                temp.as_file().sync_all()?;
                temp.persist_noclobber(&self.path)?;
                Ok(())
            };
            write().map_err(|_| Text::WriteError.english())?;
            Ok(Text::Saved)
        }
    }
}
