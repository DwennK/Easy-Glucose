//! Alert deadlines, audio and notifications stay on the sync worker,
//! independently of the UI statistics and export workers.
use super::*;
use crate::alerts::{Kind, Monitor, Rule, Settings};
pub(super) struct Notifications<'a> {
    pub monitor: Monitor,
    pub playback: crate::alert_audio::Playback,
    pub store: &'a Store,
    pub events: &'a mpsc::Sender<Event>,
    pub wake: &'a crate::app::Wake,
}
impl Notifications<'_> {
    pub fn play(&mut self, kinds: Vec<Kind>, rules: Vec<Rule>) {
        self.playback.dispatch(
            kinds,
            rules,
            self.store.directory.clone(),
            self.events.clone(),
            self.wake.clone(),
        );
    }
    pub fn dispatch(&mut self, generation: u64, kinds: Vec<Kind>, settings: &Settings) {
        if kinds.is_empty() {
            return;
        }
        emit(
            self.events,
            self.wake,
            Event::Alert(generation, kinds.clone()),
        );
        let rules = kinds
            .iter()
            .map(|&k| settings.rules[k as usize].clone())
            .collect();
        self.play(kinds, rules);
    }
    pub fn gap_deadline(
        &mut self,
        snapshot: &Snapshot,
        settings: &Settings,
        active: bool,
    ) -> Option<Instant> {
        if !active
            || (snapshot.state.needs_account() && snapshot.last_sync.is_none())
            || !settings.rules[Kind::SignalLoss as usize].enabled
        {
            return None;
        }
        let poll_time = snapshot.signal_loss_poll_time(settings.minutes);
        if self
            .monitor
            .missing(poll_time.unwrap_or_else(Utc::now), settings)
        {
            self.dispatch(snapshot.generation, vec![Kind::SignalLoss], settings);
        }
        self.monitor
            .missing_deadline(settings)
            .filter(|_| poll_time.is_none())
            .map(|time| Instant::now() + (time - Utc::now()).to_std().unwrap_or_default())
    }
}
