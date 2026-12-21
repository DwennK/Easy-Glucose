#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use easy_glucose::storage::Store;
use fs2::FileExt;
use std::fs::OpenOptions;
use tracing_subscriber::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    velopack::VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .run();
    // Fixed filter: dependencies cannot accidentally log HTTP requests or authentication URLs.
    let started = std::time::Instant::now();
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(false)
                .with_filter(tracing_subscriber::filter::filter_fn(|metadata| {
                    metadata.target().starts_with("easy_glucose")
                        && *metadata.level() <= tracing::Level::WARN
                })),
        )
        .init();
    easy_glucose::i18n::activate(None);
    let store = Store::open().map_err(|e| easy_glucose::i18n::notice(&e).to_owned())?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(store.directory.join("instance.lock"))?;
    if let Err(error) = lock.try_lock_exclusive() {
        if error.raw_os_error() != fs2::lock_contended_error().raw_os_error() {
            return Err(error.into());
        }
        #[cfg(windows)]
        if !std::env::args().any(|arg| arg == "--background")
            && easy_glucose::platform::dashboard::activate_existing(&store.directory)
        {
            return Ok(());
        }
        eprintln!("{}", easy_glucose::i18n::Text::AlreadyOpen.get());
        return Ok(());
    }
    let (config, notice) = match store.load_config() {
        Ok(c) => (c, None),
        Err(e) => (Default::default(), Some(e)),
    };
    let args: Vec<_> = std::env::args().collect();
    let demo = args.iter().any(|s| s == "--demo");
    let background = args.iter().any(|s| s == "--background");
    let diagnostics = args.iter().any(|s| s == "--diagnostics");
    easy_glucose::ui::run(
        store,
        config,
        notice,
        demo,
        background,
        diagnostics.then_some(started),
    );
    drop(lock);
    Ok(())
}
