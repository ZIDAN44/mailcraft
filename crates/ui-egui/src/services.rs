//! What the window needs from where it runs: the network side (`Backend`) and the platform's services.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mailcraft_engine::model::{Event, Job};

use crate::VideoFrame;

/// What the window's state needs to be shared with the windows of its own, which the desktop
/// draws each in a pass of its own (`MailApp::shared`): `Send`. Not in the browser, whose
/// windows are drawn inside the page's pass and whose services hold the page's objects.
#[cfg(not(target_arch = "wasm32"))]
pub trait Sendable: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + ?Sized> Sendable for T {}
#[cfg(target_arch = "wasm32")]
pub trait Sendable {}
#[cfg(target_arch = "wasm32")]
impl<T: ?Sized> Sendable for T {}

/// The network side: the desktop app plugs in `mailcraft-net`'s worker pool.
pub trait Backend: Sendable {
    fn submit(&mut self, job: Job);
    fn poll(&mut self) -> Vec<Event>;
    /// MailCraft is closing: work that writes to the data files (an import) is paused, and
    /// waited for a few seconds at most.
    fn shutdown(&mut self) {}
}

/// No network (the sample mailbox, tests).
pub struct NullBackend;

impl Backend for NullBackend {
    fn submit(&mut self, _job: Job) {}
    fn poll(&mut self) -> Vec<Event> {
        Vec::new()
    }
}

/// What became of a PDF handed to the system to print (issue #329).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Printed {
    /// On its way to the printer.
    Sent,
    /// The system's print dialog has it: printed from there, or not.
    Asked,
    /// The system has no way to print it from here: it's opened in the PDF viewer instead.
    NotHere,
}

/// Where a build that updates itself is with the next version (`apps/mailcraft/src/self_update.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    #[default]
    None,
    /// Being downloaded: the version (`0.25.0`), the bytes so far and the size (0 if unknown).
    Downloading { version: String, done: u64, total: u64 },
    /// Downloaded and checked: installed as MailCraft closes; `asks` says what the system asks
    /// on the way.
    Ready { version: String, asks: InstallAsks },
}

/// How the install the updater started as MailCraft last closed ended, said at the next start
/// (`apps/mailcraft/src/self_update.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// This is the version (`0.43.0`) it installed.
    Updated { version: String },
    /// That version didn't install: this one is still running, and it's offered again.
    NotInstalled { version: String },
}

/// What the system asks as an update installs, for the window to say so first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InstallAsks {
    /// Nothing: it replaces this copy by itself.
    #[default]
    Nothing,
    /// Windows asks for an administrator (the MSI installs for everyone).
    Administrator,
    /// The system asks for a password (a `.deb` or `.rpm` installs for everyone).
    Password,
    /// The system's software installer opens with it (a Flatpak installs through it).
    Installer,
}

impl InstallAsks {
    /// What to say of it, if anything.
    pub fn say(self) -> Option<&'static str> {
        match self {
            InstallAsks::Nothing => None,
            InstallAsks::Administrator => Some(tl!("Windows asks for an administrator's permission.")),
            InstallAsks::Password => Some(tl!("The system asks for your password to install it.")),
            InstallAsks::Installer => Some(tl!("Your software installer opens to install it.")),
        }
    }
}

impl UpdateState {
    /// The version waiting to be installed.
    pub fn ready(&self) -> Option<&str> {
        match self {
            UpdateState::Ready { version, .. } => Some(version),
            _ => None,
        }
    }
}

/// Where slow work runs without holding up the window ([`Services::background`]): each lane
/// does its work in order, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Decoding a message's pictures and PDF pages.
    Pictures,
    /// Getting a message ready to read.
    Reading,
    /// Reading mail for AI agents.
    Agents,
}

/// Work handed to a lane.
pub struct Work {
    pub run: Box<dyn FnOnce() + Send + 'static>,
    /// Set when what it makes is no longer wanted (the work looks at it between its steps).
    /// Work that goes on 30 seconds after (a decoder caught in a loop) is left to finish alone,
    /// and the lane carries on in a new thread.
    pub cancelled: Arc<AtomicBool>,
    /// Goes before the lane's work waiting (a picture opened big, a PDF's pages on screen).
    pub first: bool,
}

/// What files are chosen for, where the picker answers later (the browser:
/// [`Services::pick_later`]), handed back with them ([`Services::take_picked`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    /// Attached to the message being written.
    Attach,
    /// Put in the message being written, at its cursor.
    Picture,
    /// A backup to bring back (issue #83).
    Backup,
    /// Rules to bring in.
    Rules,
    /// Categories to bring in.
    Categories,
    /// A list of news feeds to follow (OPML, issue #543).
    Feeds,
    /// An account's certificate with its key (`.p12` / `.pfx`), by the account's id.
    Certificate(String),
    /// The picture of the contact being edited (issue #307).
    ContactPicture,
    /// Nothing: the file was larger than this many MB, the most for what it was picked for
    /// ([`Picked::most_mb`]), and wasn't read.
    TooLarge(u32),
}

impl Picked {
    /// The most MB a file picked for this may have, asked before it's read: the browser read a
    /// file of gigabytes whole, and its page ended, before it was found too large to attach.
    pub fn most_mb(&self) -> u32 {
        match self {
            Picked::Backup => 1024,
            _ => mailcraft_engine::cmd::ATTACH_MAX_MB as u32,
        }
    }

    /// Whether a file of `bytes` may be read for this.
    pub fn takes(&self, bytes: f64) -> bool {
        bytes <= f64::from(self.most_mb()) * 1024.0 * 1024.0
    }
}

/// What becomes of the window when it's closed and MailCraft is kept running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptOnClose {
    /// Hidden: MailCraft's icon in the system's notification area brings it back.
    Hidden,
    /// Minimized: where a hidden window couldn't be brought back (Wayland, no notification
    /// area), the taskbar does.
    Minimized,
}

/// Platform services the UI needs.
pub trait Services: Sendable {
    /// Unix seconds and the local UTC offset in seconds.
    fn clock(&self) -> (i64, i32);
    /// Whether the window has no title bar of the system's and MailCraft's top bar is its title
    /// bar, with the window's buttons, its drag and its resize edges (Windows; issue #22).
    fn own_title_bar(&self) -> bool {
        false
    }
    /// Once a frame while [`Services::own_title_bar`]: keep the window borderless.
    fn keep_frame(&mut self) {}
    /// MailCraft's own title bar is about to maximize or restore the window, in this frame.
    fn before_zoom(&mut self) {}
    /// As each window draws: the title bars the system draws are to be dark or light, where winit
    /// alone doesn't see to it (Windows, issue #561).
    fn title_bars(&mut self, _dark: bool) {}
    /// Where the system's cursor is on the screen, in physical pixels, while a pen or a finger
    /// drags the window by MailCraft's own title bar (Windows): the window follows it where it
    /// follows the pen. `None`: not known.
    fn pointer_on_screen(&mut self) -> Option<[i32; 2]> {
        None
    }
    /// The local time zone's IANA name (`Europe/Berlin`), when the system says.
    fn zone(&self) -> Option<String> {
        None
    }
    /// Files to attach (an empty list when cancelled).
    fn pick_files(&mut self) -> Vec<PathBuf>;
    /// Where to save a file (`None` when cancelled).
    fn save_path(&mut self, suggested: &str) -> Option<PathBuf>;
    /// Open a file with the system's default app.
    fn open_path(&mut self, path: &std::path::Path) -> Result<(), String>;
    /// Print a PDF, `title` its name to the printer: at once on the default printer (`quick`,
    /// Quick print), else through the system's print dialog. The default: [`Printed::NotHere`].
    /// The paper PDFs are laid out on: the system's default, else its region's (Letter in the US,
    /// A4 in Germany). The default: none known (A4).
    fn paper(&mut self) -> Option<mailcraft_engine::Paper> {
        None
    }
    fn print_pdf(&mut self, path: &std::path::Path, title: &str, quick: bool) -> Result<Printed, String> {
        let _ = (path, title, quick);
        Ok(Printed::NotHere)
    }
    /// Where a build that updates itself is with the next version. The default: nowhere.
    fn update_state(&mut self) -> UpdateState {
        UpdateState::None
    }
    /// How the update installed as MailCraft last closed ended, the first time it's asked after
    /// (once). The default: nothing to say.
    fn update_outcome(&mut self) -> Option<UpdateOutcome> {
        None
    }
    /// Install the waiting version as MailCraft closes, then open it. False when there's none.
    fn restart_to_update(&mut self) -> bool {
        false
    }
    /// Leave the waiting version for later: not installed as MailCraft closes this time.
    fn keep_update_for_later(&mut self) {}
    /// File › About's Download (issue #386): the newest version downloaded now, checked and
    /// offered with Restart now, as an automatic update is, whatever the setting says. False
    /// where this copy can't update itself (the default): the release's page opens instead.
    fn update_now(&mut self) -> bool {
        false
    }
    /// Why the version asked for with [`Services::update_now`] couldn't be had, once.
    fn update_failed(&mut self) -> Option<String> {
        None
    }
    /// Show a desktop notification (new mail). The default does nothing.
    fn notify(&mut self, _title: &str, _body: &str) {}
    /// [`Services::notify`] for new mail: clicked, MailCraft comes forward and shows `opens`
    /// (issue #273), as [`Services::notification_clicked`] says; `sound`: with the system's new
    /// mail sound (issue #308). The default: a notification alone.
    fn notify_about(&mut self, title: &str, body: &str, opens: Option<mailcraft_engine::model::MessageKey>, sound: bool) {
        let _ = (opens, sound);
        self.notify(title, body);
    }
    /// A calendar reminder on the desktop: a notification that sounds each time, as Outlook's
    /// reminders do (issue #239: the second of two came silent). The default: as [`Services::notify`].
    fn notify_reminder(&mut self, title: &str, body: &str) {
        self.notify(title, body);
    }
    /// A notification clicked since last asked: the message it was about (`Some(None)`: nothing
    /// in particular). The default: none ever is.
    fn notification_clicked(&mut self) -> Option<Option<mailcraft_engine::model::MessageKey>> {
        None
    }
    /// Where an installed Craft app is (`pdfcraft`, `wordcraft`…), if it is.
    fn craft_app(&mut self, _command: &str) -> Option<PathBuf> {
        None
    }
    /// Open a file with a given app.
    fn open_with(&mut self, _app: &std::path::Path, _file: &std::path::Path) -> Result<(), String> {
        Err("not available".into())
    }
    /// A rules file to import (`None` when cancelled, or where there's no file picker).
    fn pick_rules_file(&mut self) -> Option<PathBuf> {
        None
    }
    /// A categories file to import (`None` when cancelled, or where there's no file picker).
    fn pick_categories_file(&mut self) -> Option<PathBuf> {
        None
    }
    /// A list of news feeds (OPML) to import (`None` when cancelled, or where there's no file picker).
    fn pick_feeds_file(&mut self) -> Option<PathBuf> {
        None
    }
    /// A certificate file (`.p12`, `.pfx`) to import (`None` when cancelled, or where there's no
    /// file picker).
    fn pick_certificate(&mut self) -> Option<PathBuf> {
        None
    }
    /// A server's certificate, or an authority's, to trust for an account's mail servers (`.pem`,
    /// `.crt`, `.cer`; `None` when cancelled, or where there's no file picker).
    fn pick_server_certificate(&mut self) -> Option<PathBuf> {
        None
    }
    /// An OpenPGP key file (`.asc`, `.gpg`, `.key`) to import (`None` when cancelled, or where
    /// there's no file picker).
    fn pick_pgp_key(&mut self) -> Option<PathBuf> {
        None
    }
    /// A folder to save into (`None` when cancelled).
    fn pick_folder(&mut self) -> Option<PathBuf> {
        None
    }
    /// An installed font for a Chinese, Japanese or Korean interface language (`ja`, `ko`,
    /// `zh-hans`, `zh-hant`): its bytes and the index in a collection.
    fn cjk_font(&mut self, _lang: &str) -> Option<(Vec<u8>, u32)> {
        None
    }
    /// A Chinese, Japanese or Korean font is wanted now (the interface is in that language, or
    /// shown text has characters no font has): where fonts are downloaded (the browser), fetch it.
    fn want_font(&mut self, _lang: &str) {}
    /// A font asked for is still on its way ([`Services::cjk_font`] has it later).
    fn font_pending(&self) -> bool {
        false
    }
    /// An installed font with Arabic and Hebrew, for when the main font hasn't them: its Regular
    /// and its Bold.
    fn rtl_font(&mut self) -> Option<crate::theme::RtlFont> {
        None
    }
    /// The computer's colour emoji font (issue #423), drawn ahead of egui's black-and-white
    /// emoji. None in the browser, which draws egui's.
    fn emoji_font(&mut self) -> Option<egui::FontData> {
        None
    }
    /// A picture on the clipboard, as PNG bytes (`None` when there is none).
    fn clipboard_picture(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// The files copied to the clipboard (in a file manager), to attach; empty when there are none.
    fn clipboard_files(&mut self) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Pictures to insert (an empty list when cancelled). The default offers the file picker.
    fn pick_pictures(&mut self) -> Vec<PathBuf> {
        self.pick_files()
    }
    /// Open a web address in the browser. The default can't.
    fn open_url(&mut self, _url: &str) -> Result<(), String> {
        Err("not available".into())
    }
    /// Open a message (its key) in a browser window of its own, as web mail does; `false` when windows are
    /// windows here.
    fn open_message_window(&mut self, _key: &str) -> bool {
        false
    }
    /// Close this page (a message's own window, when it's done).
    fn close_page(&mut self) {}
    /// An Outlook data file to open (`None` when cancelled).
    fn pick_data_file(&mut self) -> Option<PathBuf> {
        None
    }
    /// A saved message to look at, `.eml` or `.msg` (`None` when cancelled).
    fn pick_mail_file(&mut self) -> Option<PathBuf> {
        None
    }
    /// The folder MailCraft keeps its data in, and whether it can be moved from here (not when
    /// it was chosen at start, or in the browser).
    fn data_folder(&self) -> Option<(PathBuf, bool)> {
        None
    }
    /// How a move carried out at this start went: the new folder, or why nothing moved.
    fn take_data_moved(&mut self) -> Option<Result<PathBuf, String>> {
        None
    }
    /// Where the data moves when MailCraft next starts, if a move was asked for.
    fn pending_data_move(&self) -> Option<PathBuf> {
        None
    }
    /// The id of MailCraft's earlier Flatpak when this start brought its mail over (it stays
    /// installed until it's removed).
    fn carried_over_from(&self) -> Option<&'static str> {
        None
    }
    /// Ask for the data to move into `to` when MailCraft next starts (`None` forgets the move);
    /// the folder it will be in.
    fn move_data_folder(&mut self, _to: Option<&std::path::Path>) -> Result<Option<PathBuf>, String> {
        Err("not available".into())
    }
    /// A frame of a video file for its thumbnail. Called each frame until it isn't
    /// [`VideoFrame::Pending`], so slow work belongs on another thread.
    fn video_frame(&mut self, _path: &std::path::Path) -> VideoFrame {
        VideoFrame::Unavailable
    }
    /// Run `work` on `lane`'s thread. `Err` gives it back (no threads here: the browser, the
    /// tests, a thread that couldn't start), and the caller does it a step a frame instead.
    fn background(&mut self, _lane: Lane, work: Work) -> Result<(), Work> {
        Err(work)
    }
    /// Whether [`Services::background`] takes work (only asked: see [`Services::tend_background`]).
    fn has_background(&self) -> bool {
        false
    }
    /// Look after the threads [`Services::background`] runs work on: called each frame that
    /// work is out there, which is when a lane caught on cancelled work is given a new thread.
    fn tend_background(&mut self) {}
    /// Whether this app can keep running with its window closed, and what becomes of the window
    /// then, as the option says of itself (none: the option isn't offered).
    fn keeps_running(&self) -> Option<KeptOnClose> {
        None
    }
    /// What a close does to the window now, with the option on (none: it closes).
    fn kept_on_close(&self) -> Option<KeptOnClose> {
        None
    }
    /// Whether MailCraft starts as the user signs in to the computer (issue #87), as the system
    /// has it; none: it can't be set from here (the browser, a portable copy, a sandbox).
    fn starts_at_sign_in(&self) -> Option<bool> {
        None
    }
    /// MailCraft made to start as the user signs in, or not.
    fn set_start_at_sign_in(&mut self, _on: bool) -> Result<(), String> {
        Err("MailCraft can't start at sign-in from here".into())
    }
    /// Whether Word, Excel and the computer's other programs send files with MailCraft (issue
    /// #409), as the system has it; none: it can't be set from here (only Windows has it, for the
    /// MailCraft installed there).
    fn is_mail_app(&self) -> Option<bool> {
        None
    }
    /// The computer's programs made to send with MailCraft, or as they did before.
    fn set_mail_app(&mut self, _on: bool) -> Result<(), String> {
        Err("MailCraft can't be chosen from here".into())
    }
    /// Whether files can be dragged out of the window to other apps (see
    /// [`MailApp::take_drag_out`](crate::MailApp::take_drag_out)).
    fn can_drag_out(&self) -> bool {
        false
    }
    /// Whether files are handed over as downloads (the browser, which has no files) instead of
    /// saved through [`Services::save_path`].
    fn downloads(&self) -> bool {
        false
    }
    /// Hand `bytes` to the user as a download named `name`.
    fn download(&mut self, _name: &str, _bytes: &[u8]) {}
    /// 28 bytes from the system's source of randomness, for what locks a backup (issue #83);
    /// `None` where the window has none to give.
    fn random_bytes(&mut self) -> Option<[u8; 28]> {
        None
    }
    /// Put a backup's files and settings in the place of what MailCraft keeps, and start again
    /// from them (the browser: the page loads anew). The default has nowhere to.
    fn restore(&mut self, _files: Vec<(String, Vec<u8>)>, _state: serde_json::Value) -> Result<(), String> {
        Err("a backup is brought in where MailCraft runs in the browser".into())
    }
    /// Start choosing files for `_purpose` without waiting (the browser): they arrive through
    /// [`Services::take_picked`]. `false` (the default) means [`Services::pick_files`] answers
    /// at once.
    fn pick_later(&mut self, _purpose: &Picked) -> bool {
        false
    }
    /// Files chosen since the last call: (purpose, name, bytes).
    fn take_picked(&mut self) -> Vec<(Picked, String, Vec<u8>)> {
        Vec::new()
    }
    /// Whether the desktop prefers dark, where the window system doesn't say (Linux and the BSDs
    /// read it from the desktop portal); `None` when not known.
    fn system_dark(&self) -> Option<bool> {
        None
    }
    /// How much larger the system asks text to be (issue #306): Windows' Accessibility › Text
    /// size, the desktop's interface font size on Linux; 1 for none. MailCraft's own Text size
    /// scales it again.
    fn text_scale(&self) -> f32 {
        1.0
    }
    /// The interface font the desktop asks for, once it's known and found (Linux and the BSDs: the
    /// one chosen in the desktop's settings), for the window to draw in from then on.
    fn take_ui_font(&mut self) -> Option<crate::theme::UiFont> {
        None
    }
}

/// Services for tests: a fixed clock, no dialogs.
pub struct NullServices(pub i64);

impl Services for NullServices {
    fn clock(&self) -> (i64, i32) {
        (self.0, 0)
    }
    fn pick_files(&mut self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn save_path(&mut self, _: &str) -> Option<PathBuf> {
        None
    }
    fn open_path(&mut self, _: &std::path::Path) -> Result<(), String> {
        Err("not available".into())
    }
}

#[cfg(test)]
mod tests {
    use super::Picked;

    /// A file too large to attach is known by its size, before the browser reads it; a backup may
    /// be larger.
    #[test]
    fn a_picked_file_is_known_to_be_too_large_by_its_size() {
        let mb = |n: f64| n * 1024.0 * 1024.0;
        assert!(Picked::Attach.takes(mb(25.0)) && !Picked::Attach.takes(mb(25.0) + 1.0));
        assert!(Picked::Backup.takes(mb(900.0)) && !Picked::Backup.takes(mb(3000.0)));
    }
}
