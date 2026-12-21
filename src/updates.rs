use crate::i18n::Text;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, sources::GithubSource};

const REPO: &str = "https://github.com/DwennK/Easy-Glucose";
const DAY: i64 = 24 * 60 * 60;

enum Status {
    Idle,
    Checking,
    Current,
    Available(Box<UpdateInfo>),
    Installing,
    InstallFailed,
    Restart,
    Failed,
}

pub(crate) struct Updates {
    manager: Option<UpdateManager>,
    status: Status,
    pending: Option<Receiver<Status>>,
}

impl Updates {
    pub fn new() -> Self {
        let source = GithubSource::new(REPO, None, false);
        Self {
            manager: UpdateManager::new(source, None, None).ok(),
            status: Status::Idle,
            pending: None,
        }
    }

    pub fn managed(&self) -> bool {
        self.manager.is_some()
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some() || matches!(self.status, Status::Restart)
    }

    pub fn has_update(&self) -> bool {
        matches!(
            self.status,
            Status::Available(_) | Status::Installing | Status::InstallFailed
        )
    }

    pub fn auto_check_due(&self, now: i64, previous: i64) -> bool {
        self.managed()
            && !self.busy()
            && !self.has_update()
            && (previous > now || now.saturating_sub(previous) >= DAY)
    }

    fn start(
        &mut self,
        ctx: &crate::app::Wake,
        status: Status,
        work: impl FnOnce(UpdateManager) -> Result<Status, velopack::Error> + Send + 'static,
    ) -> bool {
        if self.busy() {
            return false;
        }
        let Some(manager) = self.manager.clone() else {
            return false;
        };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.status = status;
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work(manager).unwrap_or(Status::Failed));
            ctx.wake();
        });
        true
    }

    pub fn check(&mut self, ctx: &crate::app::Wake) -> bool {
        self.start(ctx, Status::Checking, |manager| {
            Ok(match manager.check_for_updates()? {
                UpdateCheck::UpdateAvailable(info) => Status::Available(info),
                UpdateCheck::NoUpdateAvailable => Status::Current,
                UpdateCheck::RemoteIsEmpty => Status::Failed,
            })
        })
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        self.status = match rx.try_recv() {
            Ok(Status::Failed) if matches!(self.status, Status::Installing) => {
                Status::InstallFailed
            }
            Ok(status) => status,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Status::Failed,
        };
        self.pending = None;
        matches!(self.status, Status::Restart)
    }

    pub fn message(&self) -> String {
        match &self.status {
            Status::Idle | Status::Restart => String::new(),
            Status::Available(info) => format!(
                "{} {}",
                Text::UpdateAvailable.get(),
                info.TargetFullRelease.Version
            ),
            Status::Checking => Text::CheckingUpdate.get().into(),
            Status::Current => Text::AppCurrent.get().into(),
            Status::Installing => Text::InstallingUpdate.get().into(),
            _ => Text::UpdateFailed.get().into(),
        }
    }
    pub fn available(&self) -> bool {
        matches!(self.status, Status::Available(_))
    }
    pub fn install(&mut self, ctx: &crate::app::Wake) {
        if let Status::Available(info) = &self.status {
            let info = info.clone();
            self.start(ctx, Status::Installing, move |manager| {
                manager.download_updates(&info, None)?;
                manager.wait_exit_then_apply_updates(
                    &*info,
                    false,
                    true,
                    std::iter::empty::<&str>(),
                )?;
                Ok(Status::Restart)
            });
        }
    }
}
