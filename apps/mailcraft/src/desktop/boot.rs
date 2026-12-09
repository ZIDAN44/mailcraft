//! The window comes before the data files are open. They open on a `data-open` thread, and the
//! session is made from them there; meanwhile the window draws `BootCard`, which says so when a
//! data file not closed properly is checked (a full read of it: 305 s for a 37 GB file, which
//! used to pass with no window at all). Launches handed over and closing are answered meanwhile.

use std::sync::{Mutex, mpsc};

use mailcraft_engine::store::{OpenProgress, OpenStage};
use mailcraft_ui_egui::BootCard;

use super::*;

/// What MailCraft opens with, from the `data-open` thread.
pub(crate) struct Opened {
    pub(crate) store: Option<Store>,
    /// `None` when opening failed altogether: MailCraft then runs without its cache.
    pub(crate) session: Option<Session>,
    /// A data-file folder moved at start-up, or folders from before that couldn't come in.
    pub(crate) moved: Option<Result<PathBuf, String>>,
}

fn take<T>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// What's said of a panic: that it happened. Where is in the log (`logfile.rs`); what it said
/// is written nowhere, as it can quote what was being read.
fn panic_text(_: &(dyn std::any::Any + Send)) -> String {
    "it stopped unexpectedly (the log says where)".into()
}

/// Open `store`'s data files on a thread of their own, then the session (`session` makes it). A
/// cache whose folders from before couldn't come into data files is opened as it was, from
/// `root`. Returns how it goes, and where what MailCraft opens with comes.
pub(crate) fn open(
    store: Option<Store>,
    root: Option<PathBuf>,
    moved: Option<Result<PathBuf, String>>,
    session: impl FnOnce(Option<Store>) -> Session + Send + 'static,
) -> (Arc<OpenProgress>, mpsc::Receiver<Opened>) {
    let progress = store.as_ref().map_or_else(|| Arc::new(OpenProgress::finished()), Store::open_progress);
    let (tx, rx) = mpsc::channel();
    let told = progress.clone();
    let body = move || {
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let (mut store, mut moved) = (store, moved);
            if let Some(Err(e)) = store.as_ref().map(Store::open_data_files) {
                // Folders from before that couldn't come into data files stay as they are.
                moved = Some(Err(e.to_string()));
                store = root.and_then(|r| Store::open_alone(r).ok());
            }
            let session = session(store.clone());
            Opened { store, session: Some(session), moved }
        }));
        // Told as the whole opening failing (no file name): the card says so in its own words,
        // and that MailCraft runs without its cache this time; what the panic said is logged.
        let opened = ran.unwrap_or_else(|p| {
            let why = panic_text(p.as_ref());
            log::error!("opening the data files: {why}");
            told.fail("", why);
            Opened { store: None, session: None, moved: None }
        });
        told.finish();
        let _ = tx.send(opened);
    };
    // Opened here, before the window, when no thread can be started.
    let slot = Arc::new(Mutex::new(Some(body)));
    let theirs = slot.clone();
    let spawned = std::thread::Builder::new().name("data-open".into()).spawn(move || {
        if let Some(body) = take(&theirs) {
            body();
        }
    });
    if let Err(e) = spawned {
        log::warn!("no thread to open the data files on ({e}): opened before the window");
        if let Some(body) = take(&slot) {
            body();
        }
    }
    (progress, rx)
}

/// Makes MailCraft's window content once its data files are open: from what they opened with,
/// and the single-instance server (kept by [`Booting`] meanwhile).
pub(crate) type Start = Box<dyn FnOnce(&egui::Context, Opened, Option<single_instance::Server>) -> App>;

/// How often a window that isn't drawn (minimized or hidden) looks whether MailCraft can come
/// into it.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(250);

/// The window until MailCraft is in it.
pub(crate) struct Booting {
    pub(crate) card: BootCard,
    pub(crate) progress: Arc<OpenProgress>,
    pub(crate) opened: mpsc::Receiver<Opened>,
    /// What MailCraft opens with, once it has come.
    pub(crate) came: Option<Opened>,
    pub(crate) start: Option<Start>,
    pub(crate) instance: Option<single_instance::Server>,
    /// Installs a downloaded update if MailCraft is closed meanwhile.
    pub(crate) updater: Option<self_update::Updater>,
    /// What later launches handed over meanwhile, opened once MailCraft is in the window.
    pub(crate) handed: args::Handed,
    pub(crate) native_wayland: bool,
    /// Keeps the window borderless while it draws its own title bar (Windows, issue #22), on the
    /// start-up screen too.
    pub(crate) frame_guard: Option<super::window_frame::FrameGuard>,
    /// To start with the window put away (issue #116), done in the first frame.
    pub(crate) put_away: bool,
    /// Put away as it started: hidden (true) or minimized; none once it's been brought up.
    pub(crate) away: Option<bool>,
}

impl Booting {
    /// Take what MailCraft opens with, once it has come. A thread that ended without it (it
    /// couldn't have: its panics are caught) leaves MailCraft running without its cache.
    fn look(&mut self) {
        if self.came.is_some() {
            return;
        }
        match self.opened.try_recv() {
            Ok(o) => self.came = Some(o),
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.progress.fail("", "it stopped unexpectedly".into());
                self.progress.finish();
                self.came = Some(Opened { store: None, session: None, moved: None });
            }
        }
    }

    /// Draw the card; MailCraft, once it can be in the window.
    fn ui(&mut self, ui: &mut egui::Ui) -> Option<App> {
        self.look();
        if !self.card.ui(ui, &self.progress, self.came.is_some()) {
            return None;
        }
        self.start(ui.ctx())
    }

    /// Each pass, the window drawn or not: put away as it started, brought forward when started
    /// again, and MailCraft once it can be in the window.
    fn follow(&mut self, ctx: &egui::Context) -> Option<App> {
        if let Some(guard) = &self.frame_guard {
            guard.keep();
        }
        // Started put away (issue #116): hidden from its first frame (eframe shows a window once
        // it has drawn, and this comes after), or minimized where a hidden window couldn't be
        // brought back.
        if std::mem::take(&mut self.put_away) {
            let hidden = super::tray::hides_at_start(self.native_wayland);
            ctx.send_viewport_cmd(if hidden { egui::ViewportCommand::Visible(false) } else { egui::ViewportCommand::Minimized(true) });
            self.away = Some(hidden);
        }
        // Started again meanwhile: this window comes forward, and opens what was handed over
        // once MailCraft is in it.
        if let Some(handed) = self.instance.as_ref().and_then(single_instance::Server::take) {
            self.away = None;
            single_instance::show(ctx, self.native_wayland);
            self.handed.open.extend(handed.open);
            self.handed.attach.extend(handed.attach);
        }
        self.look();
        // A data file that couldn't be opened is said on the card, and MailCraft waits for
        // Continue: put away, the window comes up for it (#260). Hidden, it waited unseen for
        // good, with no icon in the notification area (MailCraft makes it once it's in the
        // window), and only Task Manager could end it.
        if self.asks_while_away() {
            self.away = None;
            single_instance::show(ctx, self.native_wayland);
            ctx.request_repaint();
        }
        // On a Mac a close quits through AppKit (`terminate:`, craft-quit), as MailCraft's does
        // (nothing here asks a question that could hold the window).
        craft_quit::on_close_request(ctx);
        // Minimized or hidden, the window draws nothing (no `ui`, which asks for the next frame
        // while it draws the card): MailCraft comes into it here all the same, so mail syncs and
        // reminders come, looked for every so often until opening ends. Continue for a problem
        // is pressed in `ui`.
        if self.card.may_go(&self.progress, self.came.is_some()) {
            return self.start(ctx);
        }
        if self.came.is_none() || self.progress.stage() != OpenStage::Done {
            ctx.request_repaint_after(LOOK_AGAIN);
        }
        None
    }

    /// Whether the card asks something (Continue, for a data file that couldn't be opened) while
    /// the window is put away.
    fn asks_while_away(&self) -> bool {
        self.away.is_some() && self.came.is_some() && self.progress.stage() == OpenStage::Done && !self.card.may_go(&self.progress, true)
    }

    /// MailCraft, from what it opens with (once that has come).
    fn start(&mut self, ctx: &egui::Context) -> Option<App> {
        let (opened, start) = (self.came.take()?, self.start.take()?);
        let app = start(ctx, opened, self.instance.take());
        if let Some(hidden) = self.away.take() {
            MailApp::lock(&app.app).started_away(hidden);
        }
        std::mem::take(&mut self.handed).give(&mut MailApp::lock(&app.app));
        Some(app)
    }
}

/// The window: the card while the data files open, then MailCraft.
pub(crate) enum Window {
    Booting(Box<Booting>),
    Running(Box<App>),
}

impl eframe::App for Window {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match self {
            Window::Running(app) => eframe::App::logic(app.as_mut(), ctx, frame),
            Window::Booting(b) => {
                if let Some(app) = b.follow(ctx) {
                    *self = Window::Running(Box::new(app));
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Window::Booting(b) = self
            && let Some(app) = b.ui(ui)
        {
            *self = Window::Running(Box::new(app));
        }
        if let Window::Booting(b) = self
            && mailcraft_ui_egui::take_zooming(ui.ctx())
            && let Some(guard) = &b.frame_guard
        {
            guard.before_zoom();
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        if let Window::Running(app) = self {
            eframe::App::ui(app.as_mut(), ui, frame);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn on_exit(&mut self) {
        self.exiting(|app| eframe::App::on_exit(app));
    }

    // A Mac's eframe has OpenGL too (`window/graphics.rs`), and hands its context to `on_exit`.
    #[cfg(target_os = "macos")]
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.exiting(|app| eframe::App::on_exit(app, gl));
    }
}

impl Window {
    /// The window closing: MailCraft's own `on_exit` (`running`) once it's in it.
    fn exiting(&mut self, running: impl FnOnce(&mut dyn eframe::App)) {
        match self {
            Window::Running(app) => running(app.as_mut()),
            // Closed before MailCraft was in it: the data files are left to the thread opening
            // them (a check stopped part-way is done again next time).
            Window::Booting(b) => {
                if let Some(server) = &b.instance {
                    server.close();
                }
                if let Some(u) = &b.updater {
                    u.closing();
                }
                // macOS: ended here, before eframe tears the window down, as MailCraft's own
                // `on_exit` does (that teardown ends a quit in a crash report there). The lines
                // logged while booting, written on the log's thread, are written first.
                #[cfg(target_os = "macos")]
                {
                    log::logger().flush();
                    std::process::exit(0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
