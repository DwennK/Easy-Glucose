use crate::i18n::Text;
use crate::{
    platform::tray::{Action, Tray},
    services::{Command, Event, Service, Snapshot, State},
    sources::{Credentials, Provider, libre, nightscout},
    storage::{Config, Store},
    ui,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use zeroize::Zeroize;

/// Bounded notifications coalesce bursts from the sync, audio and tray threads.
/// Event payloads remain in their original queues.
#[derive(Clone, Default)]
pub struct Wake {
    sender: Option<async_channel::Sender<()>>,
    content: Arc<AtomicBool>,
}
impl Wake {
    pub fn channel() -> (Self, async_channel::Receiver<()>) {
        let (tx, rx) = async_channel::bounded(1);
        (
            Self {
                sender: Some(tx),
                ..Default::default()
            },
            rx,
        )
    }
    pub fn wake(&self) {
        self.content.store(true, Ordering::Release);
        self.layout();
    }
    // A layout signal must never swallow a service notification in the one-slot channel.
    pub(crate) fn take_content(&self) -> bool {
        self.content.swap(false, Ordering::AcqRel)
    }
    pub(crate) fn layout(&self) {
        if let Some(tx) = &self.sender {
            let _ = tx.try_send(());
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Dashboard,
    Statistics,
    Settings,
    Onboarding,
}
pub struct App {
    pub diagnostics_start: Option<Instant>,
    pub ctx: Wake,
    #[cfg(all(target_os = "macos", feature = "widgetkit"))]
    widgetkit: crate::platform::widgetkit::Publisher,
    on_battery: bool,
    next_power_check: Instant,
    pub config: Config,
    pub snapshot: Snapshot,
    pub(crate) chart: ui::dashboard::ChartCache,
    pub(crate) data_revision: u64,
    pub page: Page,
    pub account_open: bool,
    pub(crate) languages_open: bool,
    pub settings_tab: usize,
    pub(crate) statistics: ui::statistics::View,
    pub(crate) alert_kind: crate::alerts::Kind,
    pub(crate) data_dir: std::path::PathBuf,
    pub(crate) active_alerts: Option<(u64, Vec<crate::alerts::Kind>)>,
    pub username: String,
    pub password: String,
    pub source_url: String,
    pub(crate) invalid_site_address: bool,
    pub nightscout_auth: nightscout::Auth,
    pub last_refresh: Instant,
    pub confirm_clear: bool,
    pub(crate) history_busy: bool,
    pub(crate) pending_retention: Option<u16>,
    pub reset_widget: bool,
    pub popover: ui::popover::Popover,
    pub(crate) updates: crate::updates::Updates,
    service: Service,
    pub(crate) tray: Option<Tray>,
    pub(crate) generation: u64,
    dirty: Option<Instant>,
    pub(crate) notice: Option<String>,
    pub(crate) quit: bool,
    pub(crate) hidden: bool,
    pub(crate) focus_requested: bool,
    #[cfg(target_os = "macos")]
    pub(crate) notch: ui::notch::Notch,
    pub(crate) widget: ui::widget::Widget,
    #[cfg(windows)]
    pub(crate) clock_drag: Option<(emath::Vec2, emath::Pos2)>,
    #[cfg(windows)]
    pub(crate) clock_monitor: Option<crate::platform::clock::ClockMonitor>,
    #[cfg(windows)]
    pub(crate) root_window: Option<crate::platform::dashboard::DashboardWindow>,
}
impl App {
    pub fn new(
        ctx: Wake,
        store: Store,
        config: Config,
        notice: Option<String>,
        demo: bool,
        background: bool,
    ) -> Result<Self, String> {
        crate::i18n::activate(config.language.as_deref());
        let data_dir = store.directory.clone();
        let service = Service::start(store, config.clone(), ctx.clone())?;
        let (tray, notice) = match Tray::new(ctx.clone(), &config) {
            Ok(tray) => (Some(tray), notice),
            Err(e) => (None, Some(e)),
        };
        let page = if config.onboarding_done {
            Page::Dashboard
        } else {
            Page::Onboarding
        };
        let provider = config.provider;
        let mut app = Self {
            diagnostics_start: None,
            #[cfg(all(target_os = "macos", feature = "widgetkit"))]
            widgetkit: Default::default(),
            on_battery: false,
            next_power_check: Instant::now(),
            ctx,
            config,
            chart: Default::default(),
            data_revision: 0,
            snapshot: Snapshot {
                provider,
                state: State::Connecting,
                ..Snapshot::default()
            },
            page,
            account_open: false,
            languages_open: false,
            settings_tab: 0,
            statistics: Default::default(),
            alert_kind: crate::alerts::Kind::UrgentLow,
            data_dir,
            active_alerts: None,
            username: String::new(),
            password: String::new(),
            source_url: String::new(),
            invalid_site_address: false,
            nightscout_auth: nightscout::Auth::Token,
            last_refresh: Instant::now() - Duration::from_secs(31),
            confirm_clear: false,
            history_busy: false,
            pending_retention: None,
            reset_widget: false,
            popover: ui::popover::Popover::default(),
            updates: crate::updates::Updates::new(),
            service,
            tray,
            generation: 0,
            dirty: None,
            notice,
            quit: false,
            hidden: false,
            focus_requested: false,
            #[cfg(target_os = "macos")]
            notch: Default::default(),
            widget: Default::default(),
            #[cfg(windows)]
            clock_drag: None,
            #[cfg(windows)]
            clock_monitor: None,
            #[cfg(windows)]
            root_window: None,
        };
        app.hidden = !demo
            && (background || app.config.start_minimized)
            && app.tray.is_some()
            && app.config.onboarding_done;
        if demo {
            app.demo();
        } else {
            app.send(Command::Restore(0, app.config.provider));
        }
        Ok(app)
    }
    pub fn apply_language(&mut self) {
        crate::i18n::activate(self.config.language.as_deref());
        if let Some(tray) = &self.tray {
            tray.localize();
        }
        self.ctx.wake();
    }
    pub fn send(&mut self, command: Command) {
        if self.service.commands.send(command).is_err() {
            self.history_busy = false;
            self.notice = Some(Text::ServiceStopped.english().into());
        }
    }
    pub(crate) fn report(&mut self, message: Text) {
        self.notice = Some(message.english().into());
    }
    // Placement runs inside the scheduler. Re-enqueuing a wake here would bypass
    // the frame limit during a drag, or repaint the dashboard for a position save.
    pub(crate) fn mark_placement(&mut self, next: &mut Duration) {
        self.dirty = Some(Instant::now());
        *next = (*next).min(Duration::from_millis(500));
    }
    pub fn mark_config(&mut self) {
        self.dirty = Some(Instant::now());
        self.ctx.wake();
    }
    pub(crate) fn check_updates(&mut self) {
        if self.updates.check(&self.ctx) {
            self.config.last_update_check = chrono::Utc::now().timestamp();
            self.mark_config();
        }
    }
    pub fn can_refresh(&self) -> bool {
        matches!(
            self.snapshot.state,
            State::Connected | State::Empty | State::Offline | State::Simulation
        ) && self.last_refresh.elapsed() >= Duration::from_secs(30)
    }
    pub fn refresh(&mut self) {
        if self.can_refresh() {
            self.last_refresh = Instant::now();
            self.send(Command::Refresh);
        }
    }
    pub fn connect(&mut self) {
        let mut take_password = || zeroize::Zeroizing::new(std::mem::take(&mut self.password));
        let credentials = match self.config.provider {
            Provider::Dexcom => Credentials::Dexcom(crate::dexcom::Credentials {
                username: self.username.trim().into(),
                password: take_password(),
                region: self.config.region,
            }),
            Provider::LibreLinkUp => Credentials::LibreLinkUp(libre::Credentials {
                username: self.username.trim().into(),
                password: take_password(),
                patient_id: None,
            }),
            Provider::Nightscout => match nightscout::Credentials::from_form(
                &self.source_url,
                self.nightscout_auth,
                &mut self.password,
            ) {
                Ok(credentials) => Credentials::Nightscout(credentials),
                Err(_) => {
                    self.invalid_site_address = true;
                    return;
                }
            },
        };
        self.invalid_site_address = false;
        self.account_open = false;
        self.generation += 1;
        self.snapshot = Snapshot {
            generation: self.generation,
            provider: self.config.provider,
            state: State::Connecting,
            ..Snapshot::default()
        };
        self.send(Command::Connect(self.generation, credentials));
    }
    pub fn disconnect(&mut self) {
        if let Some(scope) = &self.snapshot.habit_scope
            && self.config.followed_habits.remove(scope).is_some()
        {
            self.mark_config();
        }
        self.invalid_site_address = false;
        self.account_open = false;
        self.generation += 1;
        self.snapshot = Snapshot {
            generation: self.generation,
            provider: self.config.provider,
            ..Snapshot::default()
        };
        self.password.zeroize();
        self.username.clear();
        self.send(Command::Disconnect(self.generation, self.config.provider));
    }
    pub fn demo(&mut self) {
        self.invalid_site_address = false;
        self.confirm_clear = false;
        self.generation += 1;
        self.snapshot = Snapshot {
            generation: self.generation,
            provider: self.config.provider,
            state: State::Simulation,
            ..Snapshot::default()
        };
        self.send(Command::Demo(self.generation));
        self.config.onboarding_done = true;
        self.page = Page::Dashboard;
        self.mark_config();
    }
    pub fn restore(&mut self) {
        self.invalid_site_address = false;
        self.confirm_clear = false;
        self.generation += 1;
        self.snapshot = Snapshot {
            generation: self.generation,
            provider: self.config.provider,
            state: State::Connecting,
            ..Snapshot::default()
        };
        self.send(Command::Restore(self.generation, self.config.provider));
    }
    pub fn select_source(&mut self, provider: Provider) {
        self.account_open = false;
        self.config.provider = provider;
        self.username.clear();
        self.password.zeroize();
        self.source_url.clear();
        self.nightscout_auth = nightscout::Auth::Token;
        self.restore();
        self.mark_config();
    }
    pub fn select_patient(&mut self, id: String) {
        self.generation += 1;
        self.snapshot = Snapshot {
            generation: self.generation,
            provider: self.config.provider,
            state: State::Connecting,
            ..Snapshot::default()
        };
        self.send(Command::SelectPatient(self.generation, id));
    }
    pub(crate) fn close_dashboard(&mut self, minimized: bool) {
        if self.tray.is_some()
            && (if minimized {
                self.config.minimize_to_tray
            } else {
                self.config.close_to_tray
            })
        {
            self.hidden = true;
        } else if !minimized {
            self.quit = true;
        } else {
            return;
        }
        self.ctx.wake();
    }
    pub fn show_dashboard(&mut self) {
        self.popover.close(Instant::now());
        self.hidden = false;
        self.focus_requested = true;
        self.page = Page::Dashboard;
        self.ctx.wake();
    }
    pub(crate) fn reduce_effects(&self) -> bool {
        self.config.reduce_effects(self.on_battery)
    }
    pub(crate) fn drag_interval(&self) -> Duration {
        Duration::from_millis(if self.reduce_effects() { 33 } else { 16 })
    }
    pub(crate) fn tick(&mut self) -> Duration {
        if let Some(result) = self.statistics.export.as_ref().and_then(|job| job.result()) {
            self.statistics.export = None;
            self.report(result);
        }
        // Use the existing scheduler instead of introducing another wake timer.
        if Instant::now() >= self.next_power_check {
            self.on_battery = crate::platform::widget::on_battery();
            self.next_power_check = Instant::now() + Duration::from_secs(30);
        }
        let mut delay = Duration::from_secs(30);
        while let Ok(event) = self.service.events.try_recv() {
            match event {
                Event::Alert(generation, kinds) if generation == self.generation => {
                    #[cfg(target_os = "macos")]
                    if self.config.notch.alerts {
                        self.notch.alert(Instant::now());
                    }
                    self.active_alerts = Some((generation, kinds))
                }
                Event::HistoryResult(e) => {
                    self.history_busy = false;
                    self.notice = Some(e);
                }
                Event::Notice(e) => self.notice = Some(e),
                Event::Autostart(value) => self.config.autostart = value,
                Event::Data(s) if s.generation == self.generation => {
                    if matches!(s.state, State::Connected | State::Empty)
                        && !self.config.onboarding_done
                    {
                        self.config.onboarding_done = true;
                        self.page = Page::Dashboard;
                        self.mark_config();
                    }
                    if s.generation != self.snapshot.generation
                        || !s.readings.same(&self.snapshot.readings)
                    {
                        self.statistics.invalidate();
                        self.data_revision = self.data_revision.wrapping_add(1);
                    }
                    self.snapshot = s;
                }
                _ => {}
            }
        }
        let mut actions = vec![];
        if let Some(tray) = &self.tray {
            while let Ok(a) = tray.events.try_recv() {
                actions.push(a);
            }
        }
        for action in actions {
            match action {
                Action::Dashboard => self.show_dashboard(),
                Action::Settings => {
                    self.show_dashboard();
                    self.page = Page::Settings;
                }
                #[cfg(target_os = "macos")]
                Action::Refresh => self.refresh(),
                #[cfg(target_os = "macos")]
                Action::Popover => {
                    if let Some(position) = self
                        .tray
                        .as_ref()
                        .and_then(|t| t.popover_position(ui::popover::SIZE))
                    {
                        self.popover.toggle(position, Instant::now());
                    }
                }
                #[cfg(windows)]
                Action::ClockWidget => {
                    self.config.clock_widget = !self.config.clock_widget;
                    self.mark_config();
                }
                Action::Passthrough => {
                    self.config.widget.passthrough = !self.config.widget.passthrough;
                    self.mark_config();
                }
                Action::Widget => {
                    self.config.widget_open = !self.config.widget_open;
                    self.mark_config();
                }
                Action::Quit => {
                    self.quit = true;
                }
            }
        }
        #[cfg(all(target_os = "macos", feature = "widgetkit"))]
        if self.widgetkit.sync(&self.config, &self.snapshot).is_err() {
            self.report(Text::SyncFile);
        }
        if let Some(changed) = self.dirty {
            let remaining = Duration::from_millis(500).saturating_sub(changed.elapsed());
            if remaining.is_zero() {
                self.send(Command::Save(self.config.clone()));
                self.dirty = None;
            } else {
                delay = delay.min(remaining);
            }
        }
        if self.updates.poll() {
            self.quit = true;
        }
        if self.updates.auto_check_due(
            chrono::Utc::now().timestamp(),
            self.config.last_update_check,
        ) {
            self.check_updates();
        }
        #[cfg(windows)]
        if self
            .root_window
            .as_ref()
            .is_some_and(|w| w.take_open_request())
        {
            self.show_dashboard();
        }
        #[cfg(windows)]
        self.sync_tray(crate::display::Active::MenuBar);
        delay
    }

    pub(crate) fn sync_tray(&mut self, active: crate::display::Active) {
        use crate::display::{Active, MenuFormat};
        #[cfg(target_os = "macos")]
        let can_refresh = self.can_refresh();
        let Some(tray) = &mut self.tray else { return };
        tray.sync_widget_checks(&self.config);
        #[cfg(target_os = "macos")]
        {
            if tray.refresh.is_enabled() != can_refresh {
                tray.refresh.set_enabled(can_refresh);
            }
            if !tray.set_visible(active != Active::Notch) {
                // A failed status-item recreation must not strand a hidden app.
                self.tray = None;
                self.report(Text::TrayUnavailable);
                self.show_dashboard();
                return;
            }
            if active == Active::Notch {
                return;
            }
            tray.highlight_preview(self.popover.open);
        }
        if active == Active::Icon {
            tray.update("", "Easy Glucose");
            return;
        }
        let now = chrono::Utc::now();
        let unit = self.config.unit;
        #[cfg(target_os = "macos")]
        let format = self.config.menu_format;
        #[cfg(windows)]
        let format = MenuFormat::Trend;
        let title = format.title(unit, &self.snapshot, now);
        let tooltip = format!(
            "Easy Glucose · {}\n{}\n{}",
            MenuFormat::Unit.title(unit, &self.snapshot, now),
            self.snapshot.state.label(),
            self.snapshot
                .readings
                .last()
                .map(ui::dashboard::freshness)
                .unwrap_or_default()
        );
        tray.update(&title, &tooltip);
    }
    pub(crate) fn shutdown(&mut self) {
        self.password.zeroize();
        self.send(Command::Save(self.config.clone()));
        self.send(Command::Shutdown);
        // Let an accepted file save finish its atomic rename before exiting.
        drop(self.statistics.export.take());
    }
}

#[cfg(test)]
mod tests {
    use super::Wake;
    #[test]
    fn movement_and_data_wakes_can_share_one_slot() {
        let (wake, events) = Wake::channel();
        wake.layout();
        assert!(!wake.take_content());
        wake.clone().wake();
        wake.layout();
        assert_eq!(events.len(), 1);
        events.try_recv().unwrap();
        assert!(wake.take_content());
        assert!(!wake.take_content());
    }
    #[test]
    fn burst_notifications_coalesce_and_rearm() {
        let (wake, events) = Wake::channel();
        for _ in 0..100 {
            wake.wake();
        }
        assert_eq!(events.len(), 1);
        events.try_recv().unwrap();
        wake.wake();
        events.try_recv().unwrap();
        drop(events);
        wake.wake();
    }
}
