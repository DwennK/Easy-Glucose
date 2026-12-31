//! Opt-in native credential store check. Always run the worker in a fresh profile.
use easy_glucose::{
    core::{Reading, Trend},
    sources::{Credentials, nightscout},
    storage::Store,
};

#[test]
#[ignore = "uses an isolated native keyring entry"]
fn encrypted_history_with_native_keyring() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let service = format!(
        "ch.peaks.easy-glucose.qa.{}",
        hex::encode(Sha256::digest(dir.path().to_string_lossy().as_bytes()))
    );
    let entry = keyring::Entry::new(&service, "history-v1-nightscout").unwrap();
    assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
    let run = |phase| {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "keyring_worker"])
            .env("EASY_GLUCOSE_DATA_DIR", dir.path())
            .env("EG_TEST_PHASE", phase)
            .status()
            .unwrap()
            .success()
    };
    let ok = run("create") && run("reopen");
    entry.delete_credential().unwrap();
    assert!(ok);
    assert!(run("missing"));
    assert!(matches!(entry.get_secret(), Err(keyring::Error::NoEntry)));
}

#[test]
#[ignore = "child process of the isolated keyring test"]
fn keyring_worker() {
    let Some(phase) = std::env::var_os("EG_TEST_PHASE") else {
        return;
    };
    assert!(std::env::var_os("EASY_GLUCOSE_DATA_DIR").is_some());
    let store = Store::open().unwrap();
    let credentials = Credentials::Nightscout(nightscout::Credentials {
        url: "https://fixture.invalid/".into(),
        token: Default::default(),
        auth: Default::default(),
    });
    if phase == "create" {
        store
            .save_source_cache(
                &credentials,
                &[Reading {
                    measured_at: chrono::Utc::now(),
                    mgdl: 111,
                    trend: Trend::Flat,
                    limit: None,
                }],
            )
            .unwrap();
    } else if phase == "reopen" {
        assert_eq!(
            store.load_source_cache(&credentials, 90, false).unwrap()[0].mgdl,
            111
        );
    } else {
        assert!(store.load_source_cache(&credentials, 90, false).is_err());
    }
}
