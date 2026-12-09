//! MailCraft keeps itself up to date: test builds and release builds alike.
//!
//! A build made by MailCraft's own release workflow has this: `MAILCRAFT_UPDATE_CHANNEL=test`
//! (a test build, `v0.33.0-test.31`) follows test builds and releases, whichever is newer, and
//! `MAILCRAFT_UPDATE_CHANNEL=stable` (a release, `v0.33.0`) follows releases only. A developer's
//! build never changes itself. `MAILCRAFT_NO_AUTO_UPDATE=1` turns it off for a run.
//!
//! The steps, the way browsers and code editors update themselves (fetch quietly, say when it's
//! ready, install on restart or as the app closes):
//!
//! 1. **Check** a minute after start (ten seconds when a download was left part way) and then
//!    about hourly while MailCraft stays open, with jitter; asking GitHub with the last `ETag`
//!    so an unchanged list costs nothing against its anonymous quota. A check that fails is
//!    tried again sooner: 5 minutes, doubling up to the hour.
//! 2. **Pick** the newest release newer than this build ([`newer_release`]: never an older or
//!    the same one; a version's release comes after its test builds), and its file of the kind
//!    this copy was installed from ([`Kind`]).
//! 3. **Download** it into `<data>/updates`, resumably (`mailcraft_net::updates::download`): the
//!    bytes go to a partial file as they come, a download cut off carries on from there with a
//!    range request (in this run, or the next one when MailCraft was closed first), and the file
//!    is kept only if its SHA-256 matches GitHub's record of it (or the release's
//!    `SHA256SUMS.txt`) and its size the release's.
//! 4. **Say so**: the window shows a bar with Restart now, and the system a notification when
//!    MailCraft isn't in front (`crates/ui-egui/src/app/updates.rs`), and what the system will
//!    ask on the way. Closing asks first what becomes of it (installed as MailCraft closes, or
//!    kept for the next time), and says when a download is still going (it carries on).
//! 5. **Install** as MailCraft closes, or at once with Restart now: a small detached helper waits
//!    for this process to end, puts the new version in place the way this copy was installed,
//!    and (when restarting) opens it (`self_update/install.rs`).
//!
//! A marker remembers the version just installed for a day, so a release whose binary reports
//! something else can't make it install itself over and over.
//!
//! To try it, run a test or release build with `MAILCRAFT_UPDATE_PRETEND_VERSION=0.20.0` (it
//! counts as that version, for this run only, and the sample mailbox's run updates too) and
//! `MAILCRAFT_UPDATE_FIRST_CHECK=5` (seconds before the first check). A debug build also takes
//! `MAILCRAFT_UPDATE_FEED=http://127.0.0.1:<port>/`, releases made up and served on this computer
//! (`mailcraft_net::updates::Feed`).
//!
//! | Installed from | Installed by the helper |
//! |---|---|
//! | Windows `.msi` (Program Files) | `msiexec /i … /passive` (Windows asks for an administrator) |
//! | Windows portable `.zip` | unzipped over the app's folder; `MailCraftData` stays |
//! | macOS `.dmg` | `MailCraft.app` copied out of it in place of this one, where this user may write (`/Applications` for an administrator's account, `~/Applications`) |
//! | Linux `.AppImage` | the new file renamed over this one, where this user may write |
//! | Linux `.deb`, `.rpm` | the system's package tool installs the new package, after asking for a password (`pkexec`); without `pkexec`, the package opens in the software installer |
//! | Linux and FreeBSD `.tar.gz` | unpacked over the folder it was unpacked into, where this user may write |
//! | Flatpak | the new bundle opens in the software installer, as MailCraft closes (Flatpak installs it; from inside its sandbox MailCraft can't) |
//!
//! Anything else (a package in a folder this user can't write, an app macOS runs from a
//! read-only translocated copy) keeps File › About's Download link.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use mailcraft_engine::model::job::Release;
use mailcraft_engine::newer_release;
use mailcraft_net::updates::{self, Listing, Progress};
use mailcraft_ui_egui::{InstallAsks, UpdateOutcome, UpdateState};

mod detect;
#[cfg(test)]
mod end_to_end;
mod install;
pub mod renamed;
#[cfg(test)]
mod tests;

/// Set at compile time by the test-build workflow.
const CHANNEL: Option<&str> = option_env!("MAILCRAFT_UPDATE_CHANNEL");
/// The first check, after start; sooner when a download waits to be carried on.
const FIRST_CHECK: Duration = Duration::from_secs(60);
const FIRST_RESUME: Duration = Duration::from_secs(10);
/// Between checks (give or take [`JITTER_SECS`]).
const EVERY: Duration = Duration::from_secs(60 * 60);
const JITTER_SECS: u64 = 10 * 60;
/// After a check fails: this, doubling each time, up to [`EVERY`].
const RETRY: Duration = Duration::from_secs(5 * 60);
/// How long the version just installed isn't offered again.
const JUST_INSTALLED_FOR: u64 = 24 * 3600;
/// The marker recording it, in the data folder.
const MARKER: &str = "update-installed.txt";
/// The marker's last line once [`outcome`] has said how the install ended.
const TOLD: &str = "told";
/// How long after an install started a start of the same build counts it as failed: one sooner
/// may come while it's still installing (MailCraft opened again at once).
const INSTALL_TIME: u64 = 5 * 60;
/// Where downloads wait, in the data folder.
const DOWNLOADS: &str = "updates";

/// Whether this build updates itself.
pub fn enabled() -> bool {
    matches!(CHANNEL, Some("test" | "stable")) && std::env::var_os("MAILCRAFT_NO_AUTO_UPDATE").is_none_or(|v| v.is_empty() || v == "0")
}

/// Whether this is a build of a release (`MAILCRAFT_UPDATE_CHANNEL=stable`): it's offered
/// releases only, never test builds.
pub fn stable() -> bool {
    CHANNEL == Some("stable")
}

/// Whether this run tries the updater out (`MAILCRAFT_UPDATE_PRETEND_VERSION`): the sample
/// mailbox's run then updates too.
pub fn trying_out() -> bool {
    std::env::var_os("MAILCRAFT_UPDATE_PRETEND_VERSION").is_some_and(|v| !v.is_empty())
}

/// How this copy was installed, among the kinds the updater can replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The Windows Installer package, in Program Files: the exe.
    Msi(PathBuf),
    /// The Windows portable zip: the exe, with `portable.txt` beside it.
    Portable(PathBuf),
    /// `MailCraft.app`, somewhere this user may replace it.
    MacApp(PathBuf),
    /// The AppImage file.
    AppImage(PathBuf),
    /// A system package (`.deb`, `.rpm`) the package tool installed: its exe (`/usr/bin/mailcraft`).
    Package(Package, PathBuf),
    /// The `.tar.gz` (Linux, FreeBSD), unpacked into a folder this user may write: that folder
    /// (`bin/mailcraft` in it).
    Tarball(PathBuf),
    /// The Flatpak bundle, installed by Flatpak: MailCraft runs in its sandbox.
    Flatpak,
}

/// A system package's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    Deb,
    Rpm,
}

impl Kind {
    /// How the release names this kind's file for this machine (the end of its name).
    pub fn suffix(&self) -> String {
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else if cfg!(target_arch = "x86") {
            "x86"
        } else {
            "x64"
        };
        match self {
            Kind::Msi(_) => format!("-windows-{arch}.msi"),
            Kind::Portable(_) => format!("-windows-{arch}-portable.zip"),
            Kind::MacApp(_) => "-macos-universal.dmg".into(),
            Kind::AppImage(_) => format!("-linux-{}.AppImage", unix_arch()),
            Kind::Package(Package::Deb, _) => format!("-linux-{}.deb", unix_arch()),
            Kind::Package(Package::Rpm, _) => format!("-linux-{}.rpm", unix_arch()),
            Kind::Tarball(_) => format!("-{}-{}.tar.gz", if cfg!(target_os = "freebsd") { "freebsd" } else { "linux" }, unix_arch()),
            Kind::Flatpak => format!("-linux-{}.flatpak", unix_arch()),
        }
    }

    /// What the system asks as this kind installs.
    pub fn asks(&self) -> InstallAsks {
        match self {
            // The MSI installs for everyone.
            Kind::Msi(_) => InstallAsks::Administrator,
            Kind::Package(..) => InstallAsks::Password,
            Kind::Flatpak => InstallAsks::Installer,
            Kind::Portable(_) | Kind::MacApp(_) | Kind::AppImage(_) | Kind::Tarball(_) => InstallAsks::Nothing,
        }
    }
}

/// The machine as the Linux and FreeBSD packages name it.
fn unix_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "riscv64") {
        "riscv64"
    } else {
        "x86_64"
    }
}

/// How the running copy was installed, if the updater can replace it.
pub fn detect() -> Option<Kind> {
    let exe = std::env::current_exe().ok()?;
    let exe = plain(exe.canonicalize().unwrap_or(exe));
    detect_at(&exe, &|k| std::env::var_os(k).map(PathBuf::from))
}

/// A path without Windows' `\\?\` prefix, which `canonicalize` adds and PowerShell's archive
/// commands (and many programs) don't take.
fn plain(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => p,
    }
}

/// [`detect`] for an exe at `exe`, with environment variables from `env`.
fn detect_at(exe: &Path, env: &dyn Fn(&str) -> Option<PathBuf>) -> Option<Kind> {
    let dir = exe.parent()?;
    if cfg!(windows) {
        if crate::portable::MARKERS.iter().any(|m| dir.join(m).is_file()) {
            return Some(Kind::Portable(exe.to_path_buf()));
        }
        // The MSI installs into Program Files\MailCraft (packaging/windows/mailcraft.wxs).
        let same = |a: &Path, b: &Path| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
        let installed = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|k| env(k)).any(|p| same(dir, &p.join("MailCraft")));
        return installed.then(|| Kind::Msi(exe.to_path_buf()));
    }
    if cfg!(target_os = "macos") {
        let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))?;
        // Run from where it was downloaded, macOS runs a read-only copy of it elsewhere.
        if bundle.to_string_lossy().contains("/AppTranslocation/") {
            log::info!("updates: macOS runs this MailCraft from a read-only copy; moved to Applications, it updates itself");
            return None;
        }
        // Replacing the bundle needs its folder to be ours to write.
        let parent = bundle.parent()?;
        return writable(parent).then(|| Kind::MacApp(bundle.to_path_buf()));
    }
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        let probe = detect::Probe {
            env,
            file: &|p: &Path| p.is_file(),
            canonical: &|p: &Path| p.canonicalize().ok(),
            writable: &|p: &Path| writable(p),
            package: &detect::installed_package,
            freebsd: cfg!(target_os = "freebsd"),
        };
        return detect::unix_kind(exe, &probe);
    }
    None
}

/// Whether a file can be made in `dir` (made and removed again to find out, never through
/// anything already at its name).
fn writable(dir: &Path) -> bool {
    crate::portable::probe(dir, ".mailcraft-update-probe").is_ok()
}

/// Where the updater is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Waiting,
    /// A newer version is downloading: its tag.
    Downloading { tag: String },
    /// A newer version is downloaded and checked: its tag and file.
    Ready { tag: String, file: PathBuf },
}

/// What the window and the updater's thread share.
#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    progress: Progress,
    /// The helper has been started (once per run).
    started: AtomicBool,
    /// Restart now was chosen: the new version opens once installed.
    restart: AtomicBool,
    /// Close without updating was chosen: not installed as MailCraft closes this time.
    later: AtomicBool,
    /// MailCraft is closing: a download stops between reads (what came is kept).
    stop: AtomicBool,
    /// Wakes the thread from its wait between checks as MailCraft closes.
    asleep: Mutex<()>,
    wake: Condvar,
    /// Wakes the window when where the updater is changes: an idle window draws no frames, and a
    /// minimized one only looks (`eframe::App::logic`) when woken.
    waker: Mutex<Option<Waker>>,
    /// What the settings say of updating (issue #207, an organisation's #245): [`CHOICE_ON`] and
    /// the rest. Read at each check, and as MailCraft closes.
    choice: std::sync::atomic::AtomicU8,
    /// File › About's Download was clicked (issue #386): the update is looked for and downloaded
    /// at once, and installed as an automatic one is, whatever the settings say.
    asked: AtomicBool,
    /// Looked for at once: the thread's next check is now, not at its time.
    now: AtomicBool,
    /// Why the update asked for couldn't be had, until the window takes it.
    failed: Mutex<Option<String>>,
}

/// Updating as the copy was installed, releases only, never; and not known yet (the settings
/// still being read: nothing is asked or installed until they are, so an organisation's "never"
/// holds from the start).
const CHOICE_ON: u8 = 0;
const CHOICE_STABLE: u8 = 1;
const CHOICE_OFF: u8 = 2;
const CHOICE_UNKNOWN: u8 = 3;

/// What wakes the window.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The updater, shared by the window (to show and start it) and its own thread.
#[derive(Clone)]
pub struct Updater {
    kind: Kind,
    data: PathBuf,
    /// Where releases are listed (GitHub's, or a debug build's local copy).
    feed: updates::Feed,
    /// The version this build counts as, and whether it follows releases only.
    version: String,
    stable: bool,
    /// The commit this build was made from, when known.
    build_sha: Option<String>,
    shared: Arc<Shared>,
    /// How the install started as MailCraft last closed ended ([`outcome`]), until the window takes it.
    outcome: Arc<Mutex<Option<UpdateOutcome>>>,
    /// The public keys a release's checksums must be signed with ([`updates::signed::KEYS`];
    /// a test's own).
    keys: &'static [&'static str],
}

impl Updater {
    /// Start checking in the background, when this build updates itself and knows how this copy
    /// was installed. `data` is MailCraft's data folder; `build_sha` the commit it was built from.
    pub fn start(data: PathBuf, build_sha: Option<String>) -> Option<Updater> {
        if !enabled() {
            return None;
        }
        let Some(kind) = detect() else {
            log::info!("updates: this copy wasn't installed in a way MailCraft can update by itself");
            return None;
        };
        let first = std::env::var("MAILCRAFT_UPDATE_FIRST_CHECK").ok().and_then(|v| v.trim().parse::<u64>().ok()).map(Duration::from_secs);
        let mut updater = Updater::new(kind, data, updates::Feed::current(), current_version(), stable());
        updater.build_sha.clone_from(&build_sha);
        let said = outcome(&updater.data, &updater.version, &updater.build(), now());
        *updater.outcome.lock().unwrap_or_else(PoisonError::into_inner) = said;
        updater.launch(build_sha, first)
    }

    /// How the install started as MailCraft last closed ended, the first time it's asked.
    pub fn take_outcome(&self) -> Option<UpdateOutcome> {
        self.outcome.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// An updater for a copy installed as `kind`, counting as `version` (following releases only
    /// when `stable`), its downloads in `data`, its releases from `feed`; not started.
    fn new(kind: Kind, data: PathBuf, feed: updates::Feed, version: String, stable: bool) -> Updater {
        let shared = Shared { choice: CHOICE_UNKNOWN.into(), ..Shared::default() };
        Updater { kind, data, feed, version, stable, build_sha: None, shared: Arc::new(shared), outcome: Arc::default(), keys: updates::signed::KEYS }
    }

    /// Start its thread: the first check after `first` (by default a minute, or ten seconds when
    /// a download was left part way).
    fn launch(mut self, build_sha: Option<String>, first: Option<Duration>) -> Option<Updater> {
        self.build_sha.clone_from(&build_sha);
        let worker = self.clone();
        let spawned = std::thread::Builder::new().name("updates".into()).spawn(move || worker.run(build_sha.as_deref(), first));
        if let Err(e) = spawned {
            log::warn!("updates: {e}");
            return None;
        }
        Some(self)
    }

    fn status(&self) -> Status {
        self.shared.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_status(&self, status: Status) {
        *self.shared.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
        self.wake_window();
    }

    fn wake_window(&self) {
        let waker = self.shared.waker.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(wake) = waker {
            wake();
        }
    }

    /// What wakes the window when the update starts downloading, is ready, or goes.
    pub fn set_waker(&self, waker: Waker) {
        *self.shared.waker.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker);
    }

    /// Where it is, for the window.
    pub fn state(&self) -> UpdateState {
        let version = |tag: &str| tag.trim_start_matches('v').to_string();
        match self.status() {
            Status::Waiting => UpdateState::None,
            Status::Downloading { tag } => {
                let (done, total) = self.shared.progress.get();
                UpdateState::Downloading { version: version(&tag), done, total }
            }
            // The MSI installs for everyone: Windows asks for an administrator.
            Status::Ready { tag, .. } => UpdateState::Ready { version: version(&tag), asks: self.kind.asks() },
        }
    }

    /// Restart now: the waiting version is installed as MailCraft closes and then opened. False
    /// when nothing is waiting.
    pub fn restart_after_close(&self) -> bool {
        let ready = matches!(self.status(), Status::Ready { .. });
        if ready {
            self.shared.later.store(false, Ordering::SeqCst);
            self.shared.restart.store(true, Ordering::SeqCst);
        }
        ready
    }

    /// Close without updating: not installed as MailCraft closes this time (the next time is
    /// asked again).
    pub fn keep_for_later(&self) {
        self.shared.later.store(true, Ordering::SeqCst);
    }

    /// What the settings say of updating (issue #207), for the next check: as installed,
    /// releases only, or never.
    pub fn follow_choice(&self, u: mailcraft_engine::policy::Updates) {
        use mailcraft_engine::policy::Updates;
        let n = match u {
            Updates::On => CHOICE_ON,
            Updates::Stable => CHOICE_STABLE,
            Updates::Off => CHOICE_OFF,
        };
        self.shared.choice.store(n, Ordering::Release);
    }

    /// Whether updates are asked for and installed: the settings read, and not "never".
    fn updating(&self) -> bool {
        matches!(self.shared.choice.load(Ordering::Acquire), CHOICE_ON | CHOICE_STABLE)
    }

    /// File › About's Download (issue #386): the newest release looked for and downloaded now,
    /// checked, and offered with Restart now, as an automatic update is, whatever the settings
    /// say (they decide only whether MailCraft does it by itself). The window shows its progress
    /// ([`Updater::state`]), or why it couldn't be had ([`Updater::take_failed`]).
    pub fn update_now(&self) {
        *self.shared.failed.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.shared.asked.store(true, Ordering::SeqCst);
        self.shared.now.store(true, Ordering::SeqCst);
        let _held = self.shared.asleep.lock().unwrap_or_else(PoisonError::into_inner);
        self.shared.wake.notify_all();
    }

    /// Why the update asked for with [`Updater::update_now`] couldn't be had, once.
    pub fn take_failed(&self) -> Option<String> {
        self.shared.failed.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Whether what's waiting is installed as MailCraft closes: updating is on, or the update was
    /// asked for by hand (issue #386); and it wasn't kept for later.
    fn installs_on_close(&self) -> bool {
        (self.updating() || self.shared.asked.load(Ordering::SeqCst)) && !self.shared.later.load(Ordering::SeqCst)
    }

    /// MailCraft is closing: install what's waiting (unless kept for later, or updating is off),
    /// and stop a download (what came of it is carried on from next time).
    pub fn closing(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.wake.notify_all();
        // Downloaded before updating was turned off (here, or by an organisation), and not asked
        // for by hand: it stays put.
        if !self.installs_on_close() {
            if self.shared.later.load(Ordering::SeqCst) {
                log::info!("updates: the update waits for the next time MailCraft closes");
            }
            return;
        }
        if let Err(e) = self.install(self.shared.restart.load(Ordering::SeqCst)) {
            log::warn!("updates: {e}");
        }
    }

    fn run(&self, build_sha: Option<&str>, first: Option<Duration>) {
        let dir = self.data.join(DOWNLOADS);
        let first = first.unwrap_or(if has_part(&dir) { FIRST_RESUME } else { FIRST_CHECK });
        if !self.sleep(first) {
            return;
        }
        let mut etag: Option<String> = None;
        let mut failed = 0u32;
        loop {
            // Asked for by hand: looked for whatever the settings say, the list asked for whole.
            let asked = self.shared.now.swap(false, Ordering::SeqCst);
            if asked {
                etag = None;
            }
            match self.check_asked(build_sha, &mut etag, asked) {
                Ok(()) => {
                    failed = 0;
                    if asked && self.status() == Status::Waiting {
                        self.say_failed("there's no newer version to update to".into());
                    }
                }
                Err(e) => {
                    log::info!("updates: {e}");
                    if asked {
                        self.say_failed(e);
                    }
                    failed = failed.saturating_add(1);
                    // The list is asked for whole again: its ETag would say "unchanged" and the
                    // download that failed would never be tried again in this run.
                    etag = None;
                }
            }
            let wait = if failed > 0 { retry_wait(failed) } else { next_wait(seed()) };
            if !self.sleep(wait) {
                return;
            }
        }
    }

    /// Why the update asked for couldn't be had, for the window.
    fn say_failed(&self, why: String) {
        *self.shared.failed.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
        self.wake_window();
    }

    /// Wait `d`, or until an update is asked for: false when MailCraft is closing.
    fn sleep(&self, d: Duration) -> bool {
        let deadline = std::time::Instant::now() + d;
        let mut asleep = self.shared.asleep.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if self.shared.stop.load(Ordering::SeqCst) {
                return false;
            }
            let now = std::time::Instant::now();
            if now >= deadline || self.shared.now.load(Ordering::SeqCst) {
                return true;
            }
            asleep = match self.shared.wake.wait_timeout(asleep, deadline - now) {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
        }
    }

    /// One look at the releases, and the download of a newer one, as the thread takes it.
    #[cfg(test)]
    fn check(&self, build_sha: Option<&str>, etag: &mut Option<String>) -> Result<(), String> {
        self.check_asked(build_sha, etag, false)
    }

    /// [`Updater::check`]; `asked`: by hand, whatever the settings say (issue #386).
    fn check_asked(&self, build_sha: Option<&str>, etag: &mut Option<String>, asked: bool) -> Result<(), String> {
        // Turned off in the settings (or by the organisation), or the settings not read yet:
        // nothing asked, unless asked for by hand.
        if !self.updating() && !asked {
            return Ok(());
        }
        let choice = self.shared.choice.load(Ordering::Acquire);
        let releases = match updates::releases_since(&self.feed, Some(&self.kind.suffix()), etag.as_deref()).map_err(|e| e.to_string())? {
            Listing::Unchanged => return Ok(()),
            Listing::Changed(list, tag) => {
                *etag = tag;
                list
            }
        };
        let Some(release) = newer_release(&self.version, build_sha, &releases, self.stable || choice == CHOICE_STABLE) else { return Ok(()) };
        if release.download.is_empty() {
            return Err(format!("{} has no {} to update with", release.tag, self.kind.suffix().trim_start_matches('-')));
        }
        if just_installed(&self.data, &release.tag, now(), &self.build()) {
            return Ok(());
        }
        if let Status::Ready { tag, .. } = self.status()
            && tag == release.tag
        {
            return Ok(());
        }
        self.download(release)
    }

    /// Fetch and check `release`'s installer into the downloads folder, carrying on from what an
    /// earlier try left there.
    fn download(&self, release: &Release) -> Result<(), String> {
        let dir = self.data.join(DOWNLOADS);
        let expected = updates::expected_sum_with(self.keys, release).map_err(|e| e.to_string())?;
        // An older version ready to install stays so while a newer one downloads.
        let ready = self.status();
        if !matches!(ready, Status::Ready { .. }) {
            self.set_status(Status::Downloading { tag: release.tag.clone() });
        }
        let fetched = updates::download_installer(&self.feed, release, &expected, &dir, &self.shared.progress, &self.shared.stop);
        match fetched {
            Ok(Some(file)) => {
                // Under the status's lock, so that closing (which reads it) either finds the older
                // version still ready with its file, or this one: never an older one whose file is
                // gone. Once MailCraft is closing, what's ready stays as it is.
                let mut status = self.shared.status.lock().unwrap_or_else(PoisonError::into_inner);
                if self.shared.stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                // Anything older waiting there goes.
                if let Ok(list) = std::fs::read_dir(&dir) {
                    for e in list.flatten().filter(|e| e.path() != file) {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
                log::info!("updates: {} is downloaded and checked; it installs when MailCraft closes", release.tag);
                *status = Status::Ready { tag: release.tag.clone(), file };
                drop(status);
                self.wake_window();
                Ok(())
            }
            // MailCraft is closing: carried on from next time.
            Ok(None) => Ok(()),
            Err(e) => {
                // Whatever was ready before still is.
                self.set_status(if matches!(ready, Status::Ready { .. }) { ready } else { Status::Waiting });
                Err(e.to_string())
            }
        }
    }

    /// This build, as the marker names it: its version and commit.
    fn build(&self) -> String {
        format!("{} {}", self.version, self.build_sha.as_deref().unwrap_or("-"))
    }

    /// Install what's waiting once this process has ended; `restart` opens the new version then.
    /// Nothing waiting, or started already: nothing to do.
    pub fn install(&self, restart: bool) -> Result<bool, String> {
        self.install_after(restart, std::process::id())
    }

    /// [`Updater::install`] once process `pid` has ended (this one's, but for tests).
    fn install_after(&self, restart: bool, pid: u32) -> Result<bool, String> {
        let Status::Ready { tag, file } = self.status() else { return Ok(false) };
        if self.shared.started.swap(true, Ordering::SeqCst) {
            return Ok(false);
        }
        // With the build that wrote it: that build, still running later (the install refused,
        // failed, or put off while MailCraft still ran), isn't held back by it.
        let marker = format!("{tag}\n{}\n{}\n", now(), self.build());
        if let Err(e) = mailcraft_engine::store::write_atomic(&self.data.join(MARKER), marker.as_bytes()) {
            log::warn!("updates: couldn't note the update: {e}");
        }
        let log = self.data.join(DOWNLOADS).join("install.log");
        let result = install::helper(&self.kind, &file, pid, restart, &log);
        if result.is_err() {
            self.shared.started.store(false, Ordering::SeqCst);
        }
        result.map(|()| {
            log::info!("updates: installing {tag}{}", if restart { " and restarting" } else { " as MailCraft closes" });
            true
        })
    }
}

/// The version this build counts as: its own, or `MAILCRAFT_UPDATE_PRETEND_VERSION` (to try the
/// updater against the newest release; the restarted copy reports its own again).
fn current_version() -> String {
    std::env::var("MAILCRAFT_UPDATE_PRETEND_VERSION")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| v.split('.').count() == 3 && v.split('.').all(|p| !p.is_empty() && p.len() < 7 && p.bytes().all(|b| b.is_ascii_digit())))
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

/// Whether a download was left part way in `dir`.
fn has_part(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|l| l.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".part")))
}

/// Whether `tag` was installed by the updater within [`JUST_INSTALLED_FOR`] of `now`, as build
/// `me` ([`Updater::build`]) sees it. The marker is written as the install starts: when the
/// build that wrote it is the one running, the install didn't take, and `tag` is offered again
/// (its download, kept, is taken as it is) rather than a day later.
fn just_installed(data: &Path, tag: &str, now: u64, me: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(data.join(MARKER)) else { return false };
    let mut lines = text.lines();
    let (Some(done), Some(at)) = (lines.next(), lines.next().and_then(|a| a.trim().parse::<u64>().ok())) else { return false };
    let by = lines.next().map(str::trim).filter(|b| !b.is_empty());
    done.trim() == tag && by != Some(me) && now.checked_sub(at).is_some_and(|age| age < JUST_INSTALLED_FOR)
}

/// How the install the marker in `data` names ended, as build `me` (version `version`) sees it,
/// once: a marker under a day old written by another build that named this version means this
/// is what it installed; one this very build wrote (at least [`INSTALL_TIME`] ago) means the
/// install didn't take, and the version is offered again ([`just_installed`]). The marker then
/// notes it was said, so it's said the once (as EffectCraft's updater says at its first start
/// after an update how it ended).
fn outcome(data: &Path, version: &str, me: &str, now: u64) -> Option<UpdateOutcome> {
    let path = data.join(MARKER);
    let text = std::fs::read_to_string(&path).ok()?;
    let mut lines = text.lines().map(str::trim);
    let (tag, at) = (lines.next()?, lines.next()?.parse::<u64>().ok()?);
    let by = lines.next().unwrap_or_default();
    if lines.next() == Some(TOLD) {
        return None;
    }
    let age = now.checked_sub(at).filter(|age| *age < JUST_INSTALLED_FOR)?;
    let named = tag.trim_start_matches('v');
    let said = if named == version && by != me {
        UpdateOutcome::Updated { version: named.to_string() }
    } else if by == me && named != version && age >= INSTALL_TIME {
        UpdateOutcome::NotInstalled { version: named.to_string() }
    } else {
        return None;
    };
    if let Err(e) = mailcraft_engine::store::write_atomic(&path, format!("{tag}\n{at}\n{by}\n{TOLD}\n").as_bytes()) {
        log::warn!("updates: couldn't note the update was told: {e}");
    }
    Some(said)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Something different each time, to spread checks out.
fn seed() -> u64 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    u64::from(t) ^ u64::from(std::process::id()).rotate_left(17)
}

/// The wait before the next check: [`EVERY`], give or take [`JITTER_SECS`], from `seed`.
fn next_wait(seed: u64) -> Duration {
    let spread = seed % (2 * JITTER_SECS + 1);
    Duration::from_secs((EVERY.as_secs() + spread).saturating_sub(JITTER_SECS))
}

/// The wait after `failed` checks in a row failed: [`RETRY`], doubling, at most [`EVERY`].
fn retry_wait(failed: u32) -> Duration {
    RETRY.saturating_mul(1 << failed.saturating_sub(1).min(6)).min(EVERY)
}
