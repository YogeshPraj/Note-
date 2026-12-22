//! Help > Check for Updates / Update Automatically and the toolbar pill: a signed release is looked for, downloaded and
//! verified by the core updater, and installed on request or at the next start.
use super::{Application, error::ServiceError};
use gpui_kit::{Context, Window};
use notepp_core::{
    commands::ID_UPDATE_AUTO,
    error::Error as CoreError,
    update::{self, Release},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicU32},
    time::Duration,
};

pub(super) const RELEASES_URL: &str = "https://github.com/YogeshPraj/Note-preview/releases/latest";
const FIRST_CHECK: Duration = Duration::from_secs(10);
const RECHECK: Duration = Duration::from_hours(6);

/// The release source. The real one talks to GitHub; tests substitute a fake so that no network is used.
pub(super) trait Releases: Send + Sync {
    /// # Errors
    /// The network, parsing or GitHub error.
    fn check(&self) -> Result<Option<Release>, CoreError>;
    /// # Errors
    /// Download, signature or checksum failure.
    fn fetch(&self, release: &Release, progress: &mut dyn FnMut(u32)) -> Result<PathBuf, CoreError>;
}

#[derive(Debug)]
pub(super) struct Github;

impl Releases for Github {
    fn check(&self) -> Result<Option<Release>, CoreError> {
        update::check(update::VERSION)
    }

    fn fetch(&self, release: &Release, progress: &mut dyn FnMut(u32)) -> Result<PathBuf, CoreError> {
        update::download(release, progress)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum State {
    #[default]
    Idle,
    Checking,
    Available(Release),
    Downloading(Release),
    Ready(String, PathBuf),
}

pub(super) struct Updates {
    pub(super) state: State,
    pub(super) user_asked: bool,
    /// Download percentage for a chrome that wants to show it.
    pub(super) progress: Arc<AtomicU32>,
    pub(super) releases: Arc<dyn Releases>,
}

impl std::fmt::Debug for Updates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updates").field("state", &self.state).finish_non_exhaustive()
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self { state: State::Idle, user_asked: false, progress: Arc::new(AtomicU32::new(0)), releases: Arc::new(Github) }
    }
}

/// Only an installed Windows release replaces its own folder; a development build or a test profile never does.
pub(super) fn self_updating() -> bool {
    cfg!(windows)
        && !cfg!(debug_assertions)
        && !notepp_core::session::standalone()
        && std::env::current_exe().is_ok_and(|exe| !exe.components().any(|part| part.as_os_str().eq_ignore_ascii_case("target")))
}

/// The pill text for the state, or none while nothing is to be said.
pub(super) fn pill(state: &State, automatic: bool, percent: u32) -> Option<String> {
    match state {
        State::Available(release) => Some(format!("New update available (v{})", release.version)),
        State::Downloading(_) if percent > 0 => Some(format!("Downloading the update... {}%", percent.min(100))),
        State::Downloading(_) => Some("Downloading the update...".into()),
        State::Ready(version, _) if automatic => Some(format!("v{version} installs on next start (click to install now)")),
        State::Ready(version, _) => Some(format!("Click to update to v{version}")),
        State::Idle | State::Checking => None,
    }
}

impl Application {
    /// Call once at start: report a finished update, offer a staged one, and begin the background checks.
    pub(crate) fn update_startup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(version) = update::take_applied(update::VERSION) {
            self.report(format!("Note++ was updated to v{version}"), cx);
        }
        if let Some((version, folder)) = update::staged(update::VERSION) {
            self.services.update.state = State::Ready(version, folder);
        }
        if self_updating() {
            cx.spawn_in(window, async move |entity, cx| {
                cx.background_executor().timer(FIRST_CHECK).await;
                loop {
                    let alive = cx.update(|window, cx| entity.update(cx, |app, cx| app.update_background(window, cx))).and_then(std::convert::identity);
                    if alive.is_err() {
                        break;
                    }
                    cx.background_executor().timer(RECHECK).await;
                }
            })
            .detach();
        }
    }

    fn update_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.auto_update && matches!(self.services.update.state, State::Idle | State::Available(_)) {
            self.update_check(false, window, cx);
        }
    }

    pub(super) fn update_check(&mut self, manual: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(windows) {
            if manual {
                self.open_link(RELEASES_URL, cx);
            }
            return;
        }
        if !matches!(self.services.update.state, State::Idle | State::Available(_)) {
            if manual {
                let text = match self.services.update.state {
                    State::Ready(..) => "An update is ready: use the update notice to install it.",
                    _ => "An update check or download is already running.",
                };
                self.report(text, cx);
            }
            return;
        }
        self.services.update.user_asked = manual;
        self.services.update.state = State::Checking;
        if manual {
            self.report("Checking for updates...", cx);
        }
        let releases = self.services.update.releases.clone();
        self.spawn_job(move || releases.check(), move |app, result, window, cx| app.update_checked(manual, result, window, cx), window, cx);
    }

    fn update_checked(&mut self, manual: bool, result: Result<Option<Release>, CoreError>, window: &mut Window, cx: &mut Context<Self>) {
        self.services.update.state = State::Idle;
        match result {
            Ok(Some(release)) => {
                self.services.update.state = State::Available(release.clone());
                if manual || self.settings.auto_update {
                    self.update_download(release, window, cx);
                }
            }
            Ok(None) if manual => self.report(format!("You have the latest version of Note++ (v{}).", update::VERSION), cx),
            Err(error) if manual => self.report(format!("Cannot check for updates: {error}"), cx),
            Ok(None) | Err(_) => {}
        }
    }

    fn update_download(&mut self, release: Release, window: &mut Window, cx: &mut Context<Self>) {
        self.services.update.state = State::Downloading(release.clone());
        self.services.update.progress.store(0, std::sync::atomic::Ordering::Relaxed);
        let (releases, progress) = (self.services.update.releases.clone(), self.services.update.progress.clone());
        let work = {
            let release = release.clone();
            move || releases.fetch(&release, &mut |percent| progress.store(percent, std::sync::atomic::Ordering::Relaxed))
        };
        self.spawn_job(work, move |app, result, _, cx| app.update_downloaded(&release, result, cx), window, cx);
    }

    fn update_downloaded(&mut self, release: &Release, result: Result<PathBuf, CoreError>, cx: &mut Context<Self>) {
        match result {
            Ok(folder) => {
                let text = if self.settings.auto_update {
                    format!("Update v{} downloaded: it is installed the next time you start Note++.", release.version)
                } else {
                    "Update downloaded: use the update notice to install it.".to_string()
                };
                self.services.update.state = State::Ready(release.version.clone(), folder);
                self.report(text, cx);
            }
            Err(error) => {
                self.services.update.state = State::Idle;
                let text = if self.services.update.user_asked {
                    format!("The update could not be downloaded: {error}")
                } else {
                    "An update could not be downloaded; Note++ will try again later.".to_string()
                };
                self.report(text, cx);
            }
        }
    }

    /// The toolbar pill: download, install or check, by state.
    pub(in crate::application) fn update_pill_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.services.update.state.clone() {
            State::Available(release) => {
                self.services.update.user_asked = true;
                self.update_download(release, window, cx);
            }
            State::Ready(version, folder) => self.update_install(&version, folder, window, cx),
            State::Downloading(_) | State::Checking => self.report("The update is still downloading.", cx),
            State::Idle => self.update_check(true, window, cx),
        }
    }

    fn update_install(&mut self, version: &str, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self_updating() {
            self.report(ServiceError::Unavailable("Only an installed release can replace itself; this build was not changed."), cx);
            return;
        }
        let text = format!("Install Note++ v{version} now?\n\nNote++ closes and starts again with the new version. Unsaved work is asked about first.");
        self.confirm(
            "Update Note++",
            &text,
            move |app, window, cx| match update::launch_apply(&folder, &[]) {
                Ok(()) => app.request_exit(window, cx),
                Err(error) => app.report(format!("Cannot install the update: {error}"), cx),
            },
            window,
            cx,
        );
    }

    pub(super) fn update_toggle_auto(&mut self, cx: &mut Context<Self>) {
        self.settings.auto_update = !self.settings.auto_update;
        let text = if self.settings.auto_update {
            "Updates download in the background and install the next time you start Note++."
        } else {
            "Automatic updates are off."
        };
        self.save_preferences(cx);
        self.report(text, cx);
    }

    /// The menu tick of Update Automatically.
    pub(in crate::application) fn update_checked_state(&self, id: usize) -> Option<bool> {
        (id == ID_UPDATE_AUTO).then_some(self.settings.auto_update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        Release { version: "9.9.9".into(), zip_url: "z".into(), sha_url: "s".into(), sig_url: "g".into() }
    }

    #[test]
    fn the_pill_follows_the_state() {
        assert_eq!(pill(&State::Idle, true, 0), None);
        assert_eq!(pill(&State::Checking, false, 0), None);
        assert!(pill(&State::Available(release()), false, 0).is_some_and(|text| text.contains("9.9.9")));
        assert!(pill(&State::Ready("9.9.9".into(), PathBuf::new()), true, 0).is_some_and(|text| text.contains("next start")));
        assert!(pill(&State::Ready("9.9.9".into(), PathBuf::new()), false, 0).is_some_and(|text| text.starts_with("Click to update")));
        assert_eq!(pill(&State::Downloading(release()), false, 42).as_deref(), Some("Downloading the update... 42%"));
    }

    struct Fake;

    impl Releases for Fake {
        fn check(&self) -> Result<Option<Release>, CoreError> {
            Ok(Some(release()))
        }

        fn fetch(&self, _: &Release, progress: &mut dyn FnMut(u32)) -> Result<PathBuf, CoreError> {
            progress(100);
            Ok(PathBuf::from("staged"))
        }
    }

    #[test]
    fn a_fake_source_needs_no_network() {
        let updates = Updates { releases: Arc::new(Fake), ..Updates::default() };
        let mut seen = 0;
        assert_eq!(updates.releases.check().ok().flatten(), Some(release()));
        assert!(updates.releases.fetch(&release(), &mut |percent| seen = percent).is_ok());
        assert_eq!(seen, 100);
    }
}
