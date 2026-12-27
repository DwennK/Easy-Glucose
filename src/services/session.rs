//! A replacement login must not touch the saved history until authentication
//! succeeds. If the cache was unreadable, retry before any write, even offline.
use super::*;

#[derive(Default)]
pub(super) struct Session {
    pub persist_login: bool,
    retry_cache_read: Option<bool>,
    pub writer: storage::HistoryWriter,
}
impl Session {
    pub fn writable(&self) -> bool {
        !self.persist_login && self.retry_cache_read.is_none()
    }

    pub fn restore(
        &mut self,
        store: &Store,
        credentials: &Credentials,
        days: u16,
        legacy: bool,
        preview: impl FnOnce(&History),
    ) -> Result<History, String> {
        self.retry_cache_read = Some(legacy);
        let h = store.load_history(credentials, days, legacy, preview)?;
        self.writer.remember(credentials, &h);
        self.retry_cache_read = None;
        Ok(h)
    }

    pub fn authenticated(
        &mut self,
        store: &Store,
        vault: &dyn storage::CredentialStore,
        credentials: &Credentials,
        readings: &mut History,
        days: u16,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        if self.writable() {
            return Ok(());
        }
        let legacy = self.retry_cache_read.unwrap_or(false);
        let mut cached = self.restore(store, credentials, days, legacy, |_| {})?;
        cached.merge(readings.to_vec(), now, days);
        *readings = cached;
        if self.persist_login {
            vault.save(credentials)?;
            self.persist_login = false;
        }
        Ok(())
    }
}
