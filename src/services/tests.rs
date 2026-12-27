use super::*;
#[test]
fn current_delta_disappears_when_the_latest_reading_becomes_stale() {
    let now = Utc::now();
    let latest = Reading {
        mgdl: 105,
        measured_at: now,
        trend: crate::core::Trend::Flat,
        limit: None,
    };
    let previous = Reading {
        mgdl: 100,
        measured_at: now - chrono::Duration::minutes(5),
        ..latest.clone()
    };
    let data = Snapshot {
        readings: vec![previous, latest].into(),
        ..Snapshot::default()
    };
    let stale_at = now + chrono::Duration::seconds(crate::core::STALE_SECONDS);
    assert_eq!(
        data.current_delta(stale_at - chrono::Duration::seconds(1)),
        Some((5., 5))
    );
    assert_eq!(data.current_delta(stale_at), None);
}

#[test]
fn states_and_backoff() {
    assert_eq!(State::after_result(&Ok(vec![])), State::Empty);
    assert_eq!(
        State::after_result(&Err(Error::Credentials)),
        State::InvalidCredentials
    );
    assert_eq!(State::after_result(&Err(Error::Network)), State::Offline);
    assert_eq!(backoff(0, &Error::Network), 30);
    assert_eq!(backoff(99, &Error::Network), 900);
    assert_eq!(backoff(0, &Error::RateLimited), 1800);
}
#[test]
fn dexcom_confirms_a_five_minute_gap_at_the_next_poll() {
    use crate::alerts::{Kind, Monitor, Settings};
    use crate::core::Trend;
    let now = Utc::now();
    let mut settings = Settings {
        minutes: 5,
        ..Settings::default()
    };
    settings.rules[Kind::SignalLoss as usize].enabled = true;
    let mut monitor = Monitor::default();
    let mut sample = Reading {
        mgdl: 105,
        measured_at: now,
        trend: Trend::Flat,
        limit: None,
    };
    let mut snapshot = Snapshot {
        provider: Provider::Dexcom,
        state: State::Connected,
        last_sync: Some(now + chrono::Duration::minutes(1)),
        ..Snapshot::default()
    };
    monitor.reading(
        std::slice::from_ref(&sample),
        snapshot.last_sync.unwrap(),
        &settings,
    );
    let deadline = monitor.missing_deadline(&settings).unwrap();
    let check = |snapshot: &Snapshot, monitor: &mut Monitor, time| {
        monitor.missing(
            snapshot
                .signal_loss_poll_time(settings.minutes)
                .unwrap_or(time),
            &settings,
        )
    };
    assert!(!check(&snapshot, &mut monitor, deadline));
    let poll = deadline + chrono::Duration::seconds(10);
    snapshot.last_sync = Some(poll);
    sample.measured_at = deadline;
    monitor.reading(std::slice::from_ref(&sample), poll, &settings);
    assert!(!check(&snapshot, &mut monitor, poll));
    let missing_poll = poll + chrono::Duration::minutes(5);
    snapshot.last_sync = Some(missing_poll);
    monitor.reading(&[], missing_poll, &settings);
    assert!(check(&snapshot, &mut monitor, missing_poll));
    assert!(!check(&snapshot, &mut monitor, missing_poll));
    assert!(snapshot.signal_loss_poll_time(20).is_none());
    snapshot.state = State::Offline;
    assert!(snapshot.signal_loss_poll_time(5).is_none());
    snapshot.state = State::Connected;
    snapshot.provider = Provider::Nightscout;
    assert!(snapshot.signal_loss_poll_time(5).is_none());
}

#[derive(Clone, Default)]
struct MemoryVault(
    std::sync::Arc<std::sync::Mutex<std::collections::HashMap<Provider, Credentials>>>,
);
impl storage::CredentialStore for MemoryVault {
    fn load(&self, provider: Provider) -> Result<Option<(Credentials, bool)>, String> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&provider)
            .cloned()
            .map(|c| (c, false)))
    }
    fn save(&self, credentials: &Credentials) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .insert(credentials.provider(), credentials.clone());
        Ok(())
    }
    fn delete(&self, provider: Provider) -> Result<(), String> {
        self.0.lock().unwrap().remove(&provider);
        Ok(())
    }
}
async fn snapshot(service: &Service, generation: u64, state: State) -> Snapshot {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            while let Ok(event) = service.events.try_recv() {
                if let Event::Data(s) = event
                    && s.generation == generation
                    && s.state == state
                {
                    return s;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("service event")
}
#[tokio::test]
async fn reconnect_preserves_account_history_before_pruning_and_clearing() {
    use crate::sources::nightscout::{Auth, Credentials as NsCredentials};
    use storage::CredentialStore;
    let (url, requests) = crate::sources::test_support::server(vec![(
        200,
        serde_json::json!([{"sgv": 105, "date": Utc::now().timestamp_millis()}]),
    )])
    .await;
    let saved = Credentials::Nightscout(NsCredentials {
        url: format!("{url}/"),
        token: Default::default(),
        auth: Auth::Token,
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().into(),
    };
    let old = Reading {
        mgdl: 95,
        measured_at: Utc::now() - chrono::Duration::days(2),
        trend: crate::core::Trend::Flat,
        limit: None,
    };
    store
        .save_source_cache(&saved, std::slice::from_ref(&old))
        .unwrap();
    let vault = MemoryVault::default();
    vault.save(&saved).unwrap();
    let service = Service::start_with_credentials(
        store.clone(),
        Config::default(),
        crate::app::Wake::default(),
        Box::new(vault.clone()),
    )
    .unwrap();
    service.commands.send(Command::Connect(1, saved)).unwrap();
    let before = snapshot(&service, 1, State::Connected).await;
    assert_eq!(before.readings.len(), 2);
    assert_eq!(before.readings.to_vec()[0], old);
    let (credentials, _) = vault.load(Provider::Nightscout).unwrap().unwrap();
    assert_eq!(
        store.load_source_cache(&credentials, 7, false).unwrap(),
        before.readings.to_vec()
    );
    service
        .commands
        .send(Command::Save(Config {
            history_days: 1,
            ..Config::default()
        }))
        .unwrap();
    let pruned = snapshot(&service, 1, State::Connected).await;
    assert_eq!(pruned.readings.to_vec(), before.readings.to_vec()[1..]);
    assert_eq!(pruned.next_sync, before.next_sync);
    let (credentials, _) = vault.load(Provider::Nightscout).unwrap().unwrap();
    assert_eq!(
        store.load_source_cache(&credentials, 7, false).unwrap(),
        pruned.readings.to_vec()
    );
    service.commands.send(Command::Clear).unwrap();
    let after = snapshot(&service, 1, State::Connected).await;
    assert!(after.readings.is_empty());
    assert!(!after.state.needs_account());
    assert!(after.next_sync.is_some());
    assert_eq!(after.next_sync, before.next_sync);
    let (credentials, _) = vault.load(Provider::Nightscout).unwrap().unwrap();
    assert!(
        store
            .load_source_cache(&credentials, 7, false)
            .unwrap()
            .is_empty()
    );
    assert_eq!(requests.await.unwrap().len(), 1);
}

#[tokio::test]
async fn offline_restore_expires_disk_history_before_a_successful_sync() {
    use storage::CredentialStore;
    let (url, requests) =
        crate::sources::test_support::server(vec![(503, serde_json::json!({}))]).await;
    let credentials = Credentials::Nightscout(crate::sources::nightscout::Credentials {
        url: format!("{url}/"),
        token: Default::default(),
        auth: Default::default(),
    });
    let now = Utc::now();
    let fresh = Reading {
        mgdl: 108,
        measured_at: now,
        trend: crate::core::Trend::Flat,
        limit: None,
    };
    let expired = Reading {
        measured_at: now - chrono::Duration::days(8),
        ..fresh.clone()
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().into(),
    };
    store
        .save_source_cache(&credentials, &[expired, fresh.clone()])
        .unwrap();
    let vault = MemoryVault::default();
    vault.save(&credentials).unwrap();
    let service = Service::start_with_credentials(
        store.clone(),
        Config {
            history_days: 7,
            ..Config::default()
        },
        crate::app::Wake::default(),
        Box::new(vault),
    )
    .unwrap();
    service
        .commands
        .send(Command::Restore(1, Provider::Nightscout))
        .unwrap();
    assert_eq!(
        snapshot(&service, 1, State::Offline)
            .await
            .readings
            .to_vec()
            .as_slice(),
        std::slice::from_ref(&fresh)
    );
    drop(service);
    assert_eq!(
        store.load_source_cache(&credentials, 30, false).unwrap(),
        [fresh]
    );
    assert_eq!(requests.await.unwrap().len(), 1);
}

#[tokio::test]
async fn restored_cache_is_read_again_before_writing_live_samples() {
    use crate::sources::nightscout;
    use storage::CredentialStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let credentials = Credentials::Nightscout(nightscout::Credentials {
        url: format!("http://{}/", server.local_addr().unwrap()),
        token: Default::default(),
        auth: Default::default(),
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().into(),
    };
    let history = vec![Reading {
        measured_at: Utc::now() - chrono::Duration::days(2),
        mgdl: 95,
        trend: crate::core::Trend::Flat,
        limit: None,
    }];
    store.save_source_cache(&credentials, &history).unwrap();
    let path = dir.path().join("readings-nightscout.sqlite3");
    let saved = dir.path().join("saved");
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();

    let vault = MemoryVault::default();
    vault.save(&credentials).unwrap();
    let service = Service::start_with_credentials(
        store.clone(),
        Config::default(),
        crate::app::Wake::default(),
        Box::new(vault),
    )
    .unwrap();
    service
        .commands
        .send(Command::Restore(1, Provider::Nightscout))
        .unwrap();

    // The request starts after the first cache read. Restore the file before responding.
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), server.accept())
        .await
        .unwrap()
        .unwrap();
    socket.read_u8().await.unwrap();
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(saved, path).unwrap();
    let body = serde_json::json!([{"date":Utc::now().timestamp_millis(),"sgv":123}]).to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(response.as_bytes()).await.unwrap();
    let result = snapshot(&service, 1, State::Connected).await;
    assert_eq!(result.readings.len(), 2);
    assert_eq!(result.readings.to_vec()[0], history[0]);
    assert_eq!(
        store.load_source_cache(&credentials, 7, false).unwrap(),
        result.readings.to_vec()
    );
}

#[tokio::test]
async fn successful_reconnection_merges_only_the_authenticated_accounts_history() {
    use crate::sources::nightscout::{Auth, Credentials as NsCredentials};
    use storage::CredentialStore;

    for same_account in [true, false] {
        let now = Utc::now();
        let (url, requests) = crate::sources::test_support::server(vec![(
            200,
            serde_json::json!([{"sgv":110, "date":now.timestamp_millis()}]),
        )])
        .await;
        let credentials = |token: &str| {
            Credentials::Nightscout(NsCredentials {
                url: format!("{url}/"),
                token: token.to_owned().into(),
                auth: Auth::Token,
            })
        };
        let saved = credentials("saved");
        let login = credentials(if same_account { "saved" } else { "other" });
        let old = Reading {
            mgdl: 95,
            measured_at: now - chrono::Duration::days(2),
            trend: crate::core::Trend::Flat,
            limit: None,
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            directory: dir.path().into(),
        };
        store
            .save_source_cache(&saved, std::slice::from_ref(&old))
            .unwrap();
        let vault = MemoryVault::default();
        vault.save(&saved).unwrap();
        let service = Service::start_with_credentials(
            store.clone(),
            Config::default(),
            crate::app::Wake::default(),
            Box::new(vault),
        )
        .unwrap();
        service
            .commands
            .send(Command::Connect(1, login.clone()))
            .unwrap();
        let connected = snapshot(&service, 1, State::Connected).await;
        assert_eq!(connected.readings.last().unwrap().mgdl, 110);
        assert_eq!(connected.readings.iter().any(|r| r == &old), same_account);
        assert_eq!(
            store.load_source_cache(&login, 7, false).unwrap(),
            connected.readings.to_vec()
        );
        assert_eq!(requests.await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn a_locked_vault_cannot_restore_a_disconnected_account() {
    use storage::CredentialStore;
    #[derive(Clone, Default)]
    struct LockedVault {
        vault: MemoryVault,
        locked: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }
    impl CredentialStore for LockedVault {
        fn load(&self, provider: Provider) -> Result<Option<(Credentials, bool)>, String> {
            self.vault.load(provider)
        }
        fn save(&self, credentials: &Credentials) -> Result<(), String> {
            self.vault.save(credentials)
        }
        fn delete(&self, provider: Provider) -> Result<(), String> {
            if self.locked.load(std::sync::atomic::Ordering::SeqCst) {
                Err("locked vault".into())
            } else {
                self.vault.delete(provider)
            }
        }
    }
    let (url, requests) =
        crate::sources::test_support::server(vec![(200, serde_json::json!([]))]).await;
    let credentials = Credentials::Nightscout(crate::sources::nightscout::Credentials {
        url: format!("{url}/"),
        token: Default::default(),
        auth: Default::default(),
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().into(),
    };
    let vault = LockedVault::default();
    vault.save(&credentials).unwrap();
    store
        .save_source_cache(&credentials, &crate::core::demo_readings(Utc::now()))
        .unwrap();
    let start = || {
        Service::start_with_credentials(
            store.clone(),
            Config::default(),
            crate::app::Wake::default(),
            Box::new(vault.clone()),
        )
        .unwrap()
    };
    let service = start();
    vault
        .locked
        .store(true, std::sync::atomic::Ordering::SeqCst);
    service
        .commands
        .send(Command::Disconnect(1, Provider::Nightscout))
        .unwrap();
    assert!(
        snapshot(&service, 1, State::Disconnected)
            .await
            .error
            .is_some()
    );
    assert!(vault.load(Provider::Nightscout).unwrap().is_some());
    assert!(
        store
            .load_source_cache(&credentials, 7, false)
            .unwrap()
            .is_empty()
    );
    drop(service);
    let service = start();
    service
        .commands
        .send(Command::Restore(0, Provider::Nightscout))
        .unwrap();
    assert!(
        snapshot(&service, 0, State::Disconnected)
            .await
            .error
            .is_some()
    );
    vault
        .locked
        .store(false, std::sync::atomic::Ordering::SeqCst);
    service
        .commands
        .send(Command::Restore(1, Provider::Nightscout))
        .unwrap();
    assert!(
        snapshot(&service, 1, State::Disconnected)
            .await
            .error
            .is_none()
    );
    assert!(vault.load(Provider::Nightscout).unwrap().is_none());
    service
        .commands
        .send(Command::Connect(2, credentials))
        .unwrap();
    snapshot(&service, 2, State::Empty).await;
    assert_eq!(requests.await.unwrap().len(), 1);
}

#[tokio::test]
async fn switching_source_cancels_a_pending_request_before_it_can_dispatch() {
    use storage::CredentialStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let credentials = Credentials::Nightscout(crate::sources::nightscout::Credentials {
        url,
        token: Default::default(),
        auth: Default::default(),
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().into(),
    };
    let vault = MemoryVault::default();
    let mut config = Config::default();
    config.alerts.rules[crate::alerts::Kind::Low as usize].enabled = true;
    let service = Service::start_with_credentials(
        store.clone(),
        config.clone(),
        crate::app::Wake::default(),
        Box::new(vault.clone()),
    )
    .unwrap();
    service
        .commands
        .send(Command::Connect(1, credentials.clone()))
        .unwrap();
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    socket.read_u8().await.unwrap();
    config.history_days = 14;
    service.commands.send(Command::Save(config)).unwrap();
    service
        .commands
        .send(Command::Restore(2, Provider::Dexcom))
        .unwrap();
    // The switch and the queued save must finish while the old response is withheld.
    let switched = snapshot(&service, 2, State::Disconnected).await;
    assert_eq!(switched.provider, Provider::Dexcom);
    assert_eq!(store.load_config().unwrap().history_days, 14);
    let body = serde_json::json!([{"sgv":60,"date":Utc::now().timestamp_millis()}]).to_string();
    let _ = socket
        .write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await;
    drop(service);
    assert!(vault.load(Provider::Nightscout).unwrap().is_none());
    assert!(
        store
            .load_source_cache(&credentials, 7, false)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn failed_replacement_preserves_saved_source_and_switching_clears_visible_data() {
    use crate::sources::nightscout::{Auth, Credentials as NsCredentials};
    use storage::CredentialStore;
    let (base, requests) =
        crate::sources::test_support::server(vec![(401, serde_json::json!({}))]).await;
    let saved = Credentials::Nightscout(NsCredentials {
        url: format!("{base}/old/"),
        token: zeroize::Zeroizing::new("old-token".into()),
        auth: Auth::Token,
    });
    let attempted = Credentials::Nightscout(NsCredentials {
        url: format!("{base}/new/"),
        token: zeroize::Zeroizing::new("new-token".into()),
        auth: Auth::Token,
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store {
        directory: dir.path().into(),
    };
    let readings = crate::core::demo_readings(Utc::now());
    store.save_source_cache(&saved, &readings).unwrap();
    let vault = MemoryVault::default();
    vault.save(&saved).unwrap();
    let service = Service::start_with_credentials(
        store.clone(),
        Config::default(),
        crate::app::Wake::default(),
        Box::new(vault.clone()),
    )
    .unwrap();
    service
        .commands
        .send(Command::Connect(1, attempted))
        .unwrap();
    let failed = snapshot(&service, 1, State::InvalidCredentials).await;
    assert!(failed.readings.is_empty());
    assert!(failed.next_sync.is_none());
    service
        .commands
        .send(Command::Save(Config {
            history_days: 14,
            ..Config::default()
        }))
        .unwrap();
    service
        .commands
        .send(Command::Restore(2, Provider::Dexcom))
        .unwrap();
    let switched = snapshot(&service, 2, State::Disconnected).await;
    assert_eq!(switched.provider, Provider::Dexcom);
    assert!(switched.readings.is_empty());
    assert_eq!(
        vault
            .load(Provider::Nightscout)
            .unwrap()
            .unwrap()
            .0
            .cache_identity(),
        saved.cache_identity()
    );
    assert_eq!(store.load_source_cache(&saved, 7, false).unwrap(), readings);
    service
        .commands
        .send(Command::Restore(3, Provider::Nightscout))
        .unwrap();
    let restored = snapshot(&service, 3, State::Offline).await;
    assert_eq!(restored.readings.to_vec(), readings);
    assert_eq!(restored.provider, Provider::Nightscout);
    assert_eq!(requests.await.unwrap().len(), 1);
}
