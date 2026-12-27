mod notifications;
mod session;
use crate::i18n::Text;
use crate::{
    core::{Reading, demo_history},
    history::History,
    sources::{Client, Credentials, Error, Patient, Provider},
    storage::{self, Config, Store},
};
use chrono::{DateTime, Utc};
use std::{sync::mpsc, time::Duration};
use tokio::{sync::mpsc as channel, time::Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Disconnected,
    Connecting,
    Syncing,
    Connected,
    Empty,
    Offline,
    InvalidCredentials,
    ActionRequired,
    SelectingPatient,
    Simulation,
}
impl State {
    pub fn needs_account(&self) -> bool {
        matches!(
            self,
            Self::Disconnected
                | Self::InvalidCredentials
                | Self::ActionRequired
                | Self::SelectingPatient
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Disconnected => Text::Disconnected.get(),
            Self::Connecting => Text::Connecting.get(),
            Self::Syncing => Text::Syncing.get(),
            Self::Connected => Text::Connected.get(),
            Self::Empty => Text::NoShared.get(),
            Self::Offline => Text::Offline.get(),
            Self::InvalidCredentials => Text::Denied.get(),
            Self::ActionRequired => Text::ActionRequired.get(),
            Self::SelectingPatient => Text::SelectPerson.get(),
            Self::Simulation => Text::Simulation.get(),
        }
    }
    pub fn after_result(result: &Result<Vec<Reading>, Error>) -> Self {
        match result {
            Ok(v) if v.is_empty() => Self::Empty,
            Ok(_) => Self::Connected,
            Err(Error::Credentials) => Self::InvalidCredentials,
            Err(Error::SelectPatient) => Self::SelectingPatient,
            Err(e) if e.requires_action() => Self::ActionRequired,
            Err(_) => Self::Offline,
        }
    }
}
#[derive(Clone)]
pub struct Snapshot {
    pub habit_scope: Option<String>,
    pub generation: u64,
    pub provider: Provider,
    pub patients: Vec<Patient>,
    pub patient_name: Option<String>,
    pub readings: History,
    pub partial: bool,
    pub state: State,
    pub last_sync: Option<DateTime<Utc>>,
    pub next_sync: Option<DateTime<Utc>>,
    pub error: Option<String>,
}
impl Snapshot {
    pub fn current_delta(&self, now: DateTime<Utc>) -> Option<(f64, i64)> {
        if self.readings.last()?.stale(now) {
            return None;
        }
        let mut readings = self.readings.iter().rev();
        let last = readings.next()?;
        crate::core::delta_pair(readings.next()?, last)
    }

    // At a threshold as short as the provider's sampling interval, check the
    // result of the scheduled poll before declaring its sample missing.
    fn signal_loss_poll_time(&self, minutes: u16) -> Option<DateTime<Utc>> {
        if u64::from(minutes) * 60 <= self.provider.interval()
            && matches!(self.state, State::Connected | State::Empty | State::Syncing)
        {
            self.last_sync
        } else {
            None
        }
    }
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            habit_scope: None,
            generation: 0,
            provider: Provider::default(),
            patients: vec![],
            patient_name: None,
            readings: History::default(),
            partial: false,
            state: State::Disconnected,
            last_sync: None,
            next_sync: None,
            error: None,
        }
    }
}
pub enum Command {
    Connect(u64, Credentials),
    Disconnect(u64, Provider),
    Demo(u64),
    Restore(u64, Provider),
    SelectPatient(u64, String),
    Retry,
    Refresh,
    Save(Config),
    History(storage::backup::Transfer),
    Preview(crate::alerts::Rule),
    Clear,
    Shutdown,
}
impl Command {
    fn generation(&self) -> Option<u64> {
        match self {
            Self::Connect(g, _)
            | Self::Disconnect(g, _)
            | Self::Demo(g)
            | Self::Restore(g, _)
            | Self::SelectPatient(g, _) => Some(*g),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct Commands {
    queue: channel::UnboundedSender<Command>,
    active: tokio::sync::watch::Sender<Option<u64>>,
}
impl Commands {
    pub fn send(&self, command: Command) -> Result<(), Box<channel::error::SendError<Command>>> {
        let generation = command.generation();
        if generation.is_some() || matches!(command, Command::Shutdown) {
            self.active.send_replace(generation);
        }
        self.queue.send(command).map_err(Box::new)
    }
}

pub enum Event {
    Data(Snapshot),
    Alert(u64, Vec<crate::alerts::Kind>),
    Notice(String),
    HistoryResult(String),
    Autostart(bool),
}
pub struct Service {
    pub commands: Commands,
    pub events: mpsc::Receiver<Event>,
    join: Option<std::thread::JoinHandle<()>>,
}
impl Service {
    pub fn start(store: Store, config: Config, ctx: crate::app::Wake) -> Result<Self, String> {
        Self::start_with_credentials(store, config, ctx, Box::new(storage::SystemCredentials))
    }
    fn start_with_credentials(
        store: Store,
        config: Config,
        ctx: crate::app::Wake,
        vault: Box<dyn storage::CredentialStore>,
    ) -> Result<Self, String> {
        let (tx, rx) = channel::unbounded_channel();
        let (active, generation) = tokio::sync::watch::channel(Some(0));
        let (events, receiver) = mpsc::channel();
        let join = std::thread::Builder::new()
            .name("easy-glucose-sync".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match runtime {
                    Ok(rt) => rt.block_on(run(store, config, rx, events, ctx, generation, vault)),
                    Err(_) => {
                        let _ = events.send(Event::Notice(Text::ServiceStart.english().into()));
                        ctx.wake();
                    }
                }
            })
            .map_err(|_| Text::CannotStartSync.english())?;
        Ok(Self {
            commands: Commands { queue: tx, active },
            events: receiver,
            join: Some(join),
        })
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
fn emit(tx: &mpsc::Sender<Event>, ctx: &crate::app::Wake, event: Event) {
    let _ = tx.send(event);
    ctx.wake();
}
pub fn backoff(failures: u32, error: &Error) -> u64 {
    if *error == Error::RateLimited {
        1800
    } else {
        (30_u64.saturating_mul(1_u64 << failures.min(5))).min(900)
    }
}

struct RateLimit {
    failures: u32,
    last_attempt: Option<Instant>,
    cooldown: Instant,
}
impl RateLimit {
    fn new() -> Self {
        Self {
            failures: 0,
            last_attempt: None,
            cooldown: Instant::now(),
        }
    }
}

async fn run(
    store: Store,
    mut config: Config,
    mut commands: channel::UnboundedReceiver<Command>,
    events: mpsc::Sender<Event>,
    ctx: crate::app::Wake,
    mut generation: tokio::sync::watch::Receiver<Option<u64>>,
    vault: Box<dyn storage::CredentialStore>,
) {
    let mut snapshot = Snapshot::default();
    let mut client: Option<Client> = None;
    let mut due = Instant::now() + Duration::from_secs(86400);
    let mut demo = false;
    let mut provider = config.provider;
    let mut rate_limits = std::collections::HashMap::<Provider, RateLimit>::new();
    let mut session = session::Session::default();
    let mut alerts = notifications::Notifications {
        monitor: Default::default(),
        playback: Default::default(),
        store: &store,
        events: &events,
        wake: &ctx,
    };
    loop {
        let active = *generation.borrow() == Some(snapshot.generation) && client.is_some() && !demo;
        let gap_due = alerts.gap_deadline(&snapshot, &config.alerts, active);
        let wake = gap_due.unwrap_or(due);
        let command = tokio::select! {
            c=commands.recv()=>c,
            _=tokio::time::sleep_until(due)=>Some(Command::Refresh),
            _=tokio::time::sleep_until(wake), if gap_due.is_some() => continue
        };
        let Some(command) = command else {
            break;
        };
        if command.generation().is_some() {
            alerts.monitor = crate::alerts::Monitor::default();
            alerts.playback.cancel();
        }
        match command {
            Command::Shutdown => {
                alerts.playback.cancel();
                break;
            }
            Command::Preview(rule) => {
                alerts.play(Vec::new(), vec![rule]);
                continue;
            }
            Command::History(transfer) => {
                let result = if !demo
                    && session.writable()
                    && transfer.generation == snapshot.generation
                    && *generation.borrow() == Some(snapshot.generation)
                    && let Some(credentials) = client.as_ref().map(Client::credentials)
                    && snapshot.habit_scope.as_deref()
                        == Some(credentials.cache_identity().as_str())
                    && !snapshot.state.needs_account()
                {
                    let mut all = snapshot.readings.to_vec();
                    let result =
                        transfer.execute(&store, &credentials, &mut all, config.history_days);
                    if result.is_ok() && transfer.restore {
                        snapshot.readings = all.into();
                        session.writer.remember(&credentials, &snapshot.readings);
                    }
                    result
                } else {
                    Err(Text::HistoryError.english().into())
                };
                if result.is_ok() && transfer.restore {
                    emit(&events, &ctx, Event::Data(snapshot.clone()));
                }
                emit(
                    &events,
                    &ctx,
                    Event::HistoryResult(result.map(|t| t.english().into()).unwrap_or_else(|e| e)),
                );
                continue;
            }
            Command::Save(mut c) => {
                c.normalize();
                if c.autostart != config.autostart
                    && let Err(e) = crate::platform::set_autostart(c.autostart)
                {
                    emit(&events, &ctx, Event::Notice(e));
                    c.autostart = config.autostart;
                    emit(&events, &ctx, Event::Autostart(c.autostart));
                }
                let retention_changed = config.history_days != c.history_days;
                #[cfg(target_os = "macos")]
                if !config.alerts.rules.iter().any(|r| r.enabled)
                    && c.alerts.rules.iter().any(|r| r.enabled)
                {
                    let sender = events.clone();
                    let context = ctx.clone();
                    std::thread::spawn(move || {
                        if !matches!(notify_rust::request_auth_blocking(), Ok(true)) {
                            emit(
                                &sender,
                                &context,
                                Event::Notice(Text::NotificationError.english().into()),
                            );
                        }
                    });
                }
                alerts.monitor.settings_changed(&c.alerts);
                config = c;
                if let Err(e) = store.save_config(&config) {
                    emit(&events, &ctx, Event::Notice(e));
                }
                if !demo
                    && session.writable()
                    && retention_changed
                    && let Some(c) = client.as_ref()
                {
                    snapshot
                        .readings
                        .merge(vec![], Utc::now(), config.history_days);
                    if let Err(e) =
                        session
                            .writer
                            .sync(&store, &c.credentials(), &snapshot.readings)
                    {
                        emit(&events, &ctx, Event::Notice(e));
                    }
                    emit(&events, &ctx, Event::Data(snapshot.clone()));
                }
                continue;
            }
            Command::Clear => {
                session.writer = storage::HistoryWriter::default();
                if !demo && let Err(e) = store.clear_source_cache(provider) {
                    emit(&events, &ctx, Event::Notice(e));
                    continue;
                }
                snapshot.readings.clear();
                emit(&events, &ctx, Event::Data(snapshot.clone()));
                continue;
            }
            Command::Demo(g) => {
                session = Default::default();
                client = None;
                demo = true;
                snapshot = Snapshot {
                    generation: g,
                    provider,
                    state: State::Simulation,
                    habit_scope: Some("demo".into()),
                    readings: demo_history(Utc::now()).into(),
                    ..Snapshot::default()
                };
                due = Instant::now() + Duration::from_secs(300);
                emit(&events, &ctx, Event::Data(snapshot.clone()));
                continue;
            }
            Command::Disconnect(g, source) => {
                if let Err(error) = store.begin_disconnect(source) {
                    snapshot.generation = g;
                    snapshot.error = Some(error);
                    emit(&events, &ctx, Event::Data(snapshot.clone()));
                    continue;
                }
                session = Default::default();
                provider = source;
                client = None;
                demo = false;
                snapshot = Snapshot {
                    generation: g,
                    provider,
                    ..Snapshot::default()
                };
                snapshot.error = store
                    .finish_pending_disconnect(provider, vault.as_ref())
                    .err();
                due = Instant::now() + Duration::from_secs(86400);
                emit(&events, &ctx, Event::Data(snapshot.clone()));
                continue;
            }
            Command::Restore(g, source) => {
                session = Default::default();
                provider = source;
                demo = false;
                client = None;
                snapshot = Snapshot {
                    generation: g,
                    provider,
                    ..Snapshot::default()
                };
                snapshot.state = State::Connecting;
                emit(&events, &ctx, Event::Data(snapshot.clone()));
                match store
                    .finish_pending_disconnect(provider, vault.as_ref())
                    .and_then(|()| vault.load(provider))
                {
                    Ok(Some((credentials, legacy))) => {
                        snapshot.habit_scope = Some(credentials.cache_identity());
                        session.persist_login = legacy;

                        match session.restore(
                            &store,
                            &credentials,
                            config.history_days,
                            legacy,
                            |recent| {
                                let mut preview = snapshot.clone();
                                preview.partial = true;
                                preview.readings = recent.clone();
                                emit(&events, &ctx, Event::Data(preview));
                            },
                        ) {
                            Ok(h) => {
                                snapshot.readings = h;
                            }
                            Err(e) => {
                                emit(&events, &ctx, Event::Notice(e));
                            }
                        }
                        match Client::new(credentials) {
                            Ok(c) => client = Some(c),
                            Err(e) => snapshot.error = Some(e.to_string()),
                        }
                    }
                    Ok(None) => {}
                    Err(e) => snapshot.error = Some(e),
                }
                if client.is_none() {
                    snapshot.state = State::Disconnected;
                    due = Instant::now() + Duration::from_secs(86400);
                    emit(&events, &ctx, Event::Data(snapshot.clone()));
                    continue;
                }
                snapshot.state = State::Connecting;
            }
            Command::Connect(g, credentials) => {
                session = Default::default();
                provider = credentials.provider();
                demo = false;
                session.persist_login = true;
                client = None;
                snapshot = Snapshot {
                    generation: g,
                    provider,
                    state: State::Connecting,
                    ..Snapshot::default()
                };
                if let Err(error) = store.finish_pending_disconnect(provider, vault.as_ref()) {
                    snapshot.state = State::Disconnected;
                    snapshot.error = Some(error);
                    due = Instant::now() + Duration::from_secs(86400);
                    emit(&events, &ctx, Event::Data(snapshot.clone()));
                    continue;
                }
                // A new attempt starts with no readings. The previous saved login is only
                // replaced after successful authentication; each cache verifies account identity.
                match Client::new(credentials) {
                    Ok(c) => client = Some(c),
                    Err(e) => {
                        snapshot.error = Some(e.to_string());
                        snapshot.state = State::after_result(&Err(e));
                        due = Instant::now() + Duration::from_secs(86400);
                        emit(&events, &ctx, Event::Data(snapshot.clone()));
                        continue;
                    }
                }
            }
            Command::SelectPatient(g, id) => {
                let Some(c) = client.as_mut() else {
                    continue;
                };
                if c.select_patient(&id).is_err() {
                    continue;
                }
                session = Default::default();
                snapshot = Snapshot {
                    generation: g,
                    provider,
                    state: State::Connecting,
                    ..Snapshot::default()
                };
                session.persist_login = true;
                if let Some(rate) = rate_limits.get_mut(&provider) {
                    rate.last_attempt = None;
                    rate.cooldown = Instant::now();
                }
            }
            Command::Retry => {
                if client.is_none() {
                    continue;
                }
                snapshot.state = State::Connecting;
            }
            Command::Refresh => {
                if demo {
                    snapshot.readings = demo_history(Utc::now()).into();
                    snapshot.state = State::Simulation;
                    due = Instant::now() + Duration::from_secs(300);
                    emit(&events, &ctx, Event::Data(snapshot.clone()));
                    continue;
                }
                if client.is_none()
                    || matches!(
                        snapshot.state,
                        State::InvalidCredentials | State::ActionRequired | State::SelectingPatient
                    )
                {
                    due = Instant::now() + Duration::from_secs(86400);
                    continue;
                }
                snapshot.state = State::Syncing;
            }
        }
        let rate = rate_limits.entry(provider).or_insert_with(RateLimit::new);
        if Instant::now() < rate.cooldown {
            due = rate.cooldown;
            snapshot.error = Some(Text::RefreshLimit.english().into());
            snapshot.state = State::Offline;
            snapshot.next_sync = Some(Utc::now() + due.saturating_duration_since(Instant::now()));
            emit(&events, &ctx, Event::Data(snapshot.clone()));
            continue;
        }
        if let Some(last) = rate.last_attempt
            && last.elapsed() < Duration::from_secs(30)
        {
            due = last + Duration::from_secs(30);
            snapshot.next_sync = Some(Utc::now() + due.saturating_duration_since(Instant::now()));
            emit(&events, &ctx, Event::Data(snapshot.clone()));
            continue;
        }
        emit(&events, &ctx, Event::Data(snapshot.clone()));
        let Some(c) = client.as_mut() else {
            continue;
        };
        if *generation.borrow_and_update() != Some(snapshot.generation) {
            continue;
        }
        rate.last_attempt = Some(Instant::now());
        alerts.monitor.start(Utc::now());
        let result = tokio::select! {
            biased;
            _ = generation.changed() => continue,
            result = c.fetch() => result,
        };
        snapshot.state = State::after_result(&result);
        snapshot.patients = c.patients();
        snapshot.patient_name = c.selected_patient();
        match result {
            Ok(readings) => {
                rate.failures = 0;
                snapshot.error = None;
                let now = Utc::now();
                snapshot.last_sync = Some(now);
                let credentials = c.credentials();
                snapshot.habit_scope = Some(credentials.cache_identity());
                if let Err(e) = session.authenticated(
                    &store,
                    vault.as_ref(),
                    &credentials,
                    &mut snapshot.readings,
                    config.history_days,
                    now,
                ) {
                    emit(&events, &ctx, Event::Notice(e));
                }
                let latest_known = snapshot.readings.last().map(|r| r.measured_at);
                let kinds = alerts.monitor.reading_from(
                    provider,
                    &readings,
                    latest_known,
                    now,
                    &config.alerts,
                );
                if *generation.borrow() == Some(snapshot.generation) {
                    alerts.dispatch(snapshot.generation, kinds, &config.alerts);
                }
                snapshot.readings.merge(readings, now, config.history_days);
                if session.writable()
                    && let Err(e) = session
                        .writer
                        .sync(&store, &credentials, &snapshot.readings)
                {
                    emit(&events, &ctx, Event::Notice(e));
                }
                let delay = snapshot
                    .readings
                    .last()
                    .map(|r| {
                        (r.measured_at + chrono::Duration::seconds(provider.interval() as i64 + 10)
                            - Utc::now())
                        .num_seconds()
                        .clamp(60, provider.interval() as i64) as u64
                    })
                    .unwrap_or(provider.interval());
                due = Instant::now() + Duration::from_secs(delay);
            }
            Err(error) => {
                tracing::warn!("source_sync_failed");
                let now = Utc::now();
                let cutoff = crate::core::history_cutoff(now, config.history_days);
                if snapshot
                    .readings
                    .first()
                    .is_some_and(|r| r.measured_at < cutoff)
                {
                    snapshot
                        .readings
                        .merge(Vec::new(), now, config.history_days);
                    if session.writable()
                        && let Err(e) =
                            session
                                .writer
                                .sync(&store, &c.credentials(), &snapshot.readings)
                    {
                        session.writer = storage::HistoryWriter::default();
                        emit(&events, &ctx, Event::Notice(e));
                    }
                }
                if error == Error::SelectPatient {
                    snapshot.readings.clear();
                }
                snapshot.error = Some(error.to_string());
                rate.failures = rate.failures.saturating_add(1);
                let delay = if error.requires_action() {
                    86400
                } else {
                    backoff(rate.failures - 1, &error)
                };
                due = Instant::now() + Duration::from_secs(delay);
                rate.cooldown = if error.requires_action() {
                    Instant::now() + Duration::from_secs(30)
                } else {
                    due
                };
            }
        }
        snapshot.next_sync = if matches!(
            snapshot.state,
            State::InvalidCredentials | State::ActionRequired | State::SelectingPatient
        ) {
            None
        } else {
            Some(
                Utc::now()
                    + chrono::Duration::seconds(
                        due.saturating_duration_since(Instant::now()).as_secs() as i64,
                    ),
            )
        };
        emit(&events, &ctx, Event::Data(snapshot.clone()));
    }
}
#[cfg(test)]
mod tests;
