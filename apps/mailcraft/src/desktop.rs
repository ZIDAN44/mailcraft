//! The desktop's side of the window: the network (the worker pool) and the platform's
//! services (`mailcraft_ui_egui::Services`): file dialogs, opening files and links, video frames,
//! notifications, the data folder, the updater, Craft apps, threads for slow work.

use super::*;

pub(crate) mod agents;
pub(crate) mod boot;
pub(crate) mod fonts;
mod lanes;
pub(crate) mod launch;
pub(crate) mod notified;
pub(crate) mod organisation;
pub(crate) mod start;
pub(crate) mod state_writer;
#[cfg(target_os = "windows")]
pub(crate) mod title_bars;
pub(crate) mod tray;
pub(crate) mod ui_font;
pub(super) mod video;
pub(crate) mod video_frames;
pub(crate) mod window_frame;

pub(crate) struct PoolBackend(pub(crate) Pool);

impl Backend for PoolBackend {
    fn submit(&mut self, job: Job) {
        self.0.submit(job);
    }
    fn poll(&mut self) -> Vec<Event> {
        self.0.poll()
    }
    fn shutdown(&mut self) {
        self.0.shutdown();
    }
}

#[derive(Default)]
pub(crate) struct Desktop {
    /// Video frames being made, a few at a time.
    pub(crate) frames: video_frames::VideoFrames,
    /// The data files' folder in use, and the app folder whose data files can be moved (`None`
    /// when the place was chosen at start: `--data`, `--sample`, `MAILCRAFT_DATA`).
    pub(crate) data: Option<PathBuf>,
    pub(crate) base: Option<PathBuf>,
    /// How a move carried out at this start went (told once).
    pub(crate) moved: Option<Result<PathBuf, String>>,
    /// Portable mode (`portable.rs`): MailCraft's name isn't written to Windows' registry, nor
    /// is an entry that starts it at sign-in made.
    pub(crate) portable: bool,
    /// Test builds' updater (`self_update.rs`), when this one has it.
    pub(crate) updater: Option<self_update::Updater>,
    /// The desktop's light or dark preference where winit doesn't report one (`appearance.rs`).
    pub(crate) dark: appearance::SystemDark,
    /// The text size and interface font the system asks for (`text_size.rs`, issue #306).
    pub(crate) text: text_size::SystemText,
    /// The folder of the last file picked or saved: the next file dialog opens there (attaching
    /// several files from one folder, saving attachments beside each other), as figcraft's do.
    pub(crate) last_dir: Option<PathBuf>,
    /// The threads slow work runs on (decoding pictures).
    pub(crate) lanes: lanes::Lanes,
    /// The window draws its own title bar (Windows, issue #22), and what keeps it borderless.
    pub(crate) own_title_bar: bool,
    pub(crate) frame_guard: Option<window_frame::FrameGuard>,
    /// The title bars Windows draws on the windows of their own (issue #561).
    #[cfg(target_os = "windows")]
    pub(crate) title_bars: title_bars::TitleBars,
    /// The window opened on X11 (Linux and the BSDs, `window/display.rs`): through XWayland on a
    /// Wayland desktop too, where attachments drag out as on X11 itself.
    pub(crate) x11: bool,
    /// A notification clicked, for the window's next frame (issue #273).
    pub(crate) clicks: notified::Clicks,
    /// The data folder this MailCraft runs on, which a launch hands what it opens to: a
    /// notification's link reaches this one when it starts on it (issue #273).
    pub(crate) root: Option<PathBuf>,
}

impl Desktop {
    /// A file dialog titled `title`, open at the folder last used when it's still there.
    fn dialog(&self, title: &str) -> rfd::FileDialog {
        let d = rfd::FileDialog::new().set_title(title);
        match self.last_dir.as_ref().filter(|d| d.is_dir()) {
            Some(dir) => d.set_directory(dir),
            None => d,
        }
    }

    /// Shows a file dialog (`show`), on a Mac with the Edit menu its fields take their keys from.
    #[cfg(target_os = "macos")]
    fn modal<T>(show: impl FnOnce() -> T) -> T {
        crate::platform::apple_events::with_edit_menu(show)
    }

    /// Shows a file dialog (`show`).
    #[cfg(not(target_os = "macos"))]
    fn modal<T>(show: impl FnOnce() -> T) -> T {
        show()
    }

    /// Notes where a dialog's answer was (a file's folder, or the folder picked); passes it on.
    fn used<T: AsRef<Path>>(&mut self, picked: Option<T>, is_folder: bool) -> Option<T> {
        if let Some(p) = &picked {
            let p = p.as_ref();
            self.last_dir = if is_folder { Some(p.to_path_buf()) } else { p.parent().map(Path::to_path_buf) }.or(self.last_dir.take());
        }
        picked
    }
}

/// A file dialog's title or kind of file, in the window's language (issue #292).
fn words(english: &str) -> String {
    mailcraft_ui_egui::i18n::file_dialog_word(english)
}

impl Services for Desktop {
    fn own_title_bar(&self) -> bool {
        self.own_title_bar
    }

    fn keep_frame(&mut self) {
        if let Some(guard) = &self.frame_guard {
            guard.keep();
        }
    }

    fn before_zoom(&mut self) {
        if let Some(guard) = &self.frame_guard {
            guard.before_zoom();
        }
    }

    #[cfg(target_os = "windows")]
    fn title_bars(&mut self, dark: bool) {
        self.title_bars.follow(dark);
    }

    /// The system's cursor, in physical pixels (winit makes MailCraft per-monitor DPI aware).
    #[cfg(target_os = "windows")]
    fn pointer_on_screen(&mut self) -> Option<[i32; 2]> {
        winsafe::GetCursorPos().ok().map(|p| [p.x, p.y])
    }

    fn clock(&self) -> (i64, i32) {
        let now = chrono::Local::now();
        (now.timestamp(), now.offset().local_minus_utc())
    }
    fn zone(&self) -> Option<String> {
        iana_time_zone::get_timezone().ok()
    }
    fn system_dark(&self) -> Option<bool> {
        self.dark.get()
    }
    fn text_scale(&self) -> f32 {
        #[cfg(windows)]
        self.text.read_windows();
        self.text.scale()
    }
    fn take_ui_font(&mut self) -> Option<mailcraft_ui_egui::theme::UiFont> {
        self.text.take_font()
    }
    fn pick_files(&mut self) -> Vec<PathBuf> {
        let files = Self::modal(|| self.dialog(&words("Attach files")).pick_files()).unwrap_or_default();
        self.used(files.first(), false);
        files
    }
    fn save_path(&mut self, suggested: &str) -> Option<PathBuf> {
        let mut d = self.dialog(&words("Save as")).set_file_name(suggested);
        // Save as type: the suggested name's kind first, so the system keeps its extension.
        if let Some((_, ext)) = suggested.rsplit_once('.').filter(|(_, e)| !e.is_empty() && e.len() <= 8) {
            d = d.add_filter(mailcraft_ui_egui::i18n::file_kind(ext), &[ext]).add_filter(words("All files"), &["*"]);
        }
        let saved = Self::modal(|| d.save_file());
        self.used(saved, false)
    }
    fn open_path(&mut self, path: &Path) -> Result<(), String> {
        shell_open(path.as_os_str())
    }
    fn paper(&mut self) -> Option<mailcraft_engine::Paper> {
        Some(crate::platform::paper::paper())
    }
    fn print_pdf(&mut self, path: &Path, title: &str, quick: bool) -> Result<mailcraft_ui_egui::Printed, String> {
        crate::platform::printing::print_pdf(path, title, quick, shell_open)
    }
    fn update_state(&mut self) -> mailcraft_ui_egui::UpdateState {
        self.updater.as_ref().map(self_update::Updater::state).unwrap_or_default()
    }
    fn update_outcome(&mut self) -> Option<mailcraft_ui_egui::UpdateOutcome> {
        self.updater.as_ref().and_then(self_update::Updater::take_outcome)
    }
    fn restart_to_update(&mut self) -> bool {
        self.updater.as_ref().is_some_and(self_update::Updater::restart_after_close)
    }
    fn keep_update_for_later(&mut self) {
        if let Some(u) = &self.updater {
            u.keep_for_later();
        }
    }
    fn update_now(&mut self) -> bool {
        self.updater.as_ref().inspect(|u| u.update_now()).is_some()
    }
    fn update_failed(&mut self) -> Option<String> {
        self.updater.as_ref().and_then(self_update::Updater::take_failed)
    }
    fn data_folder(&self) -> Option<(PathBuf, bool)> {
        self.data.clone().map(|d| (d, self.base.is_some()))
    }
    fn take_data_moved(&mut self) -> Option<Result<PathBuf, String>> {
        self.moved.take()
    }
    fn pending_data_move(&self) -> Option<PathBuf> {
        self.base.as_deref().and_then(location::pending_move)
    }
    fn carried_over_from(&self) -> Option<&'static str> {
        crate::self_update::renamed::carried_over().then_some(crate::self_update::renamed::OLD_ID)
    }
    fn move_data_folder(&mut self, to: Option<&Path>) -> Result<Option<PathBuf>, String> {
        let base = self.base.as_deref().ok_or("the data folder was chosen when MailCraft started")?;
        match to {
            Some(to) => location::schedule_move(base, to).map(Some),
            None => {
                location::cancel_move(base);
                Ok(None)
            }
        }
    }
    fn craft_app(&mut self, command: &str) -> Option<PathBuf> {
        let exe = if cfg!(windows) { format!("{command}.exe") } else { command.to_string() };
        // On the PATH (the CLI installers and Linux packages put it there)…
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                let p = dir.join(&exe);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        // …or where each platform's installer puts apps.
        let title = match command {
            "pdfcraft" => "PdfCraft",
            "wordcraft" => "WordCraft",
            "gridcraft" => "GridCraft",
            "deckcraft" => "DeckCraft",
            "photocraft" => "PhotoCraft",
            "filmcraft" => "FilmCraft",
            "soundcraft" => "SoundCraft",
            _ => return None,
        };
        let mut places: Vec<PathBuf> = Vec::new();
        if cfg!(windows) {
            for var in ["ProgramFiles", "LOCALAPPDATA"] {
                if let Some(base) = std::env::var_os(var) {
                    let base = PathBuf::from(base);
                    places.push(base.join(title).join(&exe));
                    places.push(base.join("Programs").join(title).join(&exe));
                }
            }
        } else if cfg!(target_os = "macos") {
            places.push(PathBuf::from(format!("/Applications/{title}.app")));
            // Installed for one user (an account that can't write /Applications).
            if let Some(home) = std::env::var_os("HOME") {
                places.push(PathBuf::from(home).join("Applications").join(format!("{title}.app")));
            }
        } else {
            places.push(PathBuf::from(format!("/opt/{command}/bin/{command}")));
        }
        places.into_iter().find(|p| p.exists())
    }
    fn open_with(&mut self, app: &Path, file: &Path) -> Result<(), String> {
        let mut cmd = if cfg!(target_os = "macos") && app.extension().is_some_and(|e| e == "app") {
            let mut c = std::process::Command::new("open");
            c.arg("-a").arg(app).arg(file);
            c
        } else {
            let mut c = std::process::Command::new(app);
            c.arg(file);
            c
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        start_again::without_ours(&mut cmd);
        cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    fn cjk_font(&mut self, lang: &str) -> Option<(Vec<u8>, u32)> {
        // The language's own font first (Chinese, Japanese and Korean draw shared characters
        // differently), then any that has the characters at all.
        let (windows, noto_index): (&[&str], u32) = match lang {
            "ja" => (&["YuGothM.ttc", "msgothic.ttc"], 0),
            "ko" => (&["malgun.ttf", "gulim.ttc"], 1),
            "zh-hant" => (&["msjh.ttc", "mingliu.ttc"], 3),
            _ => (&["msyh.ttc", "simsun.ttc"], 2),
        };
        let mut candidates: Vec<(PathBuf, u32)> = Vec::new();
        if cfg!(target_os = "windows") {
            let fonts = windows_fonts_dir();
            for f in windows.iter().chain(["msyh.ttc", "YuGothM.ttc", "malgun.ttf"].iter()) {
                candidates.push((fonts.join(f), 0));
            }
        } else if cfg!(target_os = "macos") {
            candidates.extend(macos_cjk_fonts(lang).into_iter().map(|p| (p, 0)));
        } else {
            // Noto Sans CJK collections hold Japanese, Korean, Simplified and Traditional faces.
            for p in [
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            ] {
                candidates.push((PathBuf::from(p), noto_index));
            }
            candidates.push((PathBuf::from("/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf"), 0));
        }
        fonts::first_readable(candidates)
    }
    fn rtl_font(&mut self) -> Option<mailcraft_ui_egui::theme::RtlFont> {
        ui_font::rtl_font()
    }
    fn emoji_font(&mut self) -> Option<egui::FontData> {
        fonts::colour_emoji()
    }
    fn keeps_running(&self) -> Option<mailcraft_ui_egui::KeptOnClose> {
        tray::offered()
    }
    fn kept_on_close(&self) -> Option<mailcraft_ui_egui::KeptOnClose> {
        tray::kept_on_close()
    }
    fn starts_at_sign_in(&self) -> Option<bool> {
        crate::platform::sign_in::offered(self.portable).then(crate::platform::sign_in::on)
    }
    fn set_start_at_sign_in(&mut self, on: bool) -> Result<(), String> {
        crate::platform::sign_in::set(on)
    }
    fn is_mail_app(&self) -> Option<bool> {
        crate::platform::mail_app::offered(self.portable).then(crate::platform::mail_app::on)
    }
    fn set_mail_app(&mut self, on: bool) -> Result<(), String> {
        crate::platform::mail_app::set(on)
    }
    fn can_drag_out(&self) -> bool {
        // Elsewhere, from a window on X11 only (a Wayland window isn't an X window). That's the
        // window's own: on a Wayland desktop it opens through XWayland, `WAYLAND_DISPLAY` still
        // set, and attachments didn't drag out there at all (#120).
        cfg!(any(target_os = "windows", target_os = "macos")) || self.x11
    }
    fn video_frame(&mut self, path: &Path) -> VideoFrame {
        self.frames.frame(path)
    }
    fn background(&mut self, lane: mailcraft_ui_egui::Lane, work: mailcraft_ui_egui::Work) -> Result<(), mailcraft_ui_egui::Work> {
        self.lanes.submit(lane, work)
    }
    fn has_background(&self) -> bool {
        self.lanes.available()
    }
    fn tend_background(&mut self) {
        self.lanes.tend();
    }
    fn pick_folder(&mut self) -> Option<PathBuf> {
        let folder = Self::modal(|| self.dialog(&words("Save attachments to")).pick_folder());
        self.used(folder, true)
    }
    fn pick_certificate(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Import certificate"))
                .add_filter(words("Certificate with its key"), &endings(&["p12", "pfx"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file, false)
    }
    fn pick_server_certificate(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Trust a certificate file"))
                .add_filter(words("Certificate"), &endings(&["pem", "crt", "cer", "der"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file, false)
    }
    fn pick_pgp_key(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Import OpenPGP key"))
                .add_filter(words("OpenPGP key"), &endings(&["asc", "gpg", "key", "pgp"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file, false)
    }
    fn pick_rules_file(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Import rules"))
                .add_filter(words("MailCraft rules"), &endings(&["json"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file, false)
    }
    fn pick_feeds_file(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Import feeds"))
                .add_filter(words("List of feeds (OPML)"), &endings(&["opml", "xml"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file, false)
    }
    fn pick_categories_file(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Import categories"))
                .add_filter(words("MailCraft categories"), &endings(&["json"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file, false)
    }
    fn pick_data_file(&mut self) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new();
        // Where the data files are (a removed account's stays there), as Outlook opens its own.
        if let Some(dir) = self.data.as_ref().filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        Self::modal(|| {
            d.set_title(words("Open data file"))
                .add_filter(words("Data files"), &endings(&["pst", "ost", "mailcraft"]))
                .add_filter(words("Outlook data files"), &endings(&["pst", "ost"]))
                .add_filter(words("MailCraft data files"), &endings(&["mailcraft"]))
                .pick_file()
        })
    }
    fn pick_mail_file(&mut self) -> Option<PathBuf> {
        let file = Self::modal(|| {
            self.dialog(&words("Open mail file"))
                .add_filter(words("Mail files"), &endings(&["eml", "msg"]))
                .add_filter(words("All files"), &["*"])
                .pick_file()
        });
        self.used(file.as_ref(), false);
        file
    }
    fn pick_pictures(&mut self) -> Vec<PathBuf> {
        let files = Self::modal(|| {
            self.dialog(&words("Insert pictures")).add_filter(words("Pictures"), &endings(&["png", "jpg", "jpeg", "gif", "webp", "bmp"])).pick_files()
        })
        .unwrap_or_default();
        self.used(files.first(), false);
        files
    }
    fn clipboard_picture(&mut self) -> Option<Vec<u8>> {
        let img = read_clipboard(arboard::Clipboard::get_image)?;
        let (w, h) = (u32::try_from(img.width).ok()?, u32::try_from(img.height).ok()?);
        let rgba = image::RgbaImage::from_raw(w, h, img.bytes.into_owned())?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(rgba).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        Some(png)
    }
    fn clipboard_files(&mut self) -> Vec<PathBuf> {
        crate::clipboard_files()
    }
    fn open_url(&mut self, url: &str) -> Result<(), String> {
        // Web addresses go to Windows' URL handler: ShellExec_RunDLL (right for files) started
        // and quietly showed nothing, so sign-in pages never reached the browser.
        #[cfg(windows)]
        if url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") {
            return std::process::Command::new(crate::windows_programs::path("rundll32.exe"))
                .arg("url.dll,FileProtocolHandler")
                .arg(url)
                .spawn()
                .map(drop)
                .map_err(|e| e.to_string());
        }
        shell_open(std::ffi::OsStr::new(url))
    }
    fn notify(&mut self, title: &str, body: &str) {
        self.notify_about(title, body, None, false);
    }
    fn notify_about(&mut self, title: &str, body: &str, opens: Option<mailcraft_engine::model::MessageKey>, sound: bool) {
        let (title, body) = (title.to_string(), body.to_string());
        let clicks = self.clicks.clone();
        let sending = notified::Sending { portable: self.portable, root: self.root.clone() };
        // Off the UI thread: the notification service can be slow, or missing. Clicked,
        // MailCraft comes forward at the message (issue #273).
        off_thread(std::thread::Builder::new().name("notify".into()), "notification", move || {
            let chime = if sound { notified::Chime::NewMail } else { notified::Chime::Silent };
            notified::send(&title, &body, opens, &clicks, &sending, chime);
        });
    }
    fn notify_reminder(&mut self, title: &str, body: &str) {
        let (title, body) = (title.to_string(), body.to_string());
        let clicks = self.clicks.clone();
        let sending = notified::Sending { portable: self.portable, root: self.root.clone() };
        // With a sound, each one (issue #239); clicked, MailCraft comes forward.
        off_thread(std::thread::Builder::new().name("notify".into()), "notification", move || {
            notified::send(&title, &body, None, &clicks, &sending, notified::Chime::Reminder);
        });
    }
    fn notification_clicked(&mut self) -> Option<Option<mailcraft_engine::model::MessageKey>> {
        self.clicks.take()
    }
}

/// Windows' Fonts folder, in the Windows folder (`%WINDIR%`), which needn't be `C:\Windows`.
pub(crate) fn windows_fonts_dir() -> PathBuf {
    windows_fonts_dir_in(std::env::var_os("WINDIR"))
}

/// [`windows_fonts_dir`] with `windir` for `%WINDIR%` (`C:\Windows` when it's unset, empty or
/// relative).
fn windows_fonts_dir_in(windir: Option<std::ffi::OsString>) -> PathBuf {
    windir.map(PathBuf::from).filter(|d| d.is_absolute()).unwrap_or_else(|| PathBuf::from("C:\\Windows")).join("Fonts")
}

/// The Mac's fonts for Chinese, Japanese or Korean (`lang`), first preferred: the language's own,
/// then any that has the characters at all. macOS 26 has no `PingFang.ttc`, and the PingFang it
/// keeps elsewhere (`PingFangUI.ttc`, 61 MB) isn't here: its letters are only in Apple's `hvgl`
/// table, which egui draws as blank space (issue #411).
fn macos_cjk_fonts(lang: &str) -> Vec<PathBuf> {
    let own: &[&str] = match lang {
        "ja" => &["ヒラギノ角ゴシック W3.ttc"],
        "ko" => &["AppleSDGothicNeo.ttc"],
        "zh-hant" => &["PingFang.ttc", "STHeiti Light.ttc", "STHeiti Medium.ttc"],
        _ => &["PingFang.ttc"],
    };
    let mut list: Vec<PathBuf> = Vec::new();
    for f in own.iter().chain(&["Hiragino Sans GB.ttc", "PingFang.ttc", "AppleSDGothicNeo.ttc"]) {
        let path = Path::new("/System/Library/Fonts").join(f);
        if !list.contains(&path) {
            list.push(path);
        }
    }
    list
}

/// Run `f` on a thread of its own made by `builder`: false, and `what` logged, when the system
/// won't start one (short of resources), where `std::thread::spawn` panicked on the window's
/// thread.
fn off_thread(builder: std::thread::Builder, what: &str, f: impl FnOnce() + Send + 'static) -> bool {
    match builder.spawn(f) {
        Ok(_) => true,
        Err(e) => {
            log::warn!("{what}: no thread to run it on ({e})");
            false
        }
    }
}

/// Open a file or a web address with the system's choice of app, as Explorer would.
///
/// On Windows this goes through `rundll32 shell32.dll,ShellExec_RunDLL`, a process of its own:
/// opening from MailCraft (directly, or through the hidden PowerShell the `open` crate starts)
/// silently did nothing for apps such as Acrobat, and a file no app opens gets Windows' "How do
/// you want to open this file?", as Outlook does.
pub(crate) fn shell_open(target: &std::ffi::OsStr) -> Result<(), String> {
    #[cfg(windows)]
    {
        // A folder opens in Explorer: ShellExec_RunDLL quietly does nothing with one (Options ›
        // Data files › Open folder never opened).
        if std::path::Path::new(target).is_dir() {
            return explorer(target).spawn().map(drop).map_err(|e| e.to_string());
        }
        std::process::Command::new(crate::windows_programs::path("rundll32.exe"))
            .arg("shell32.dll,ShellExec_RunDLL")
            .arg(target)
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    }
    // Started again on the software renderer, MailCraft's own settings for that aren't the opened
    // program's (`that_detached` passes the environment on as it is).
    #[cfg(all(unix, not(target_os = "macos")))]
    if start_again::has_ours() {
        let mut why = "nothing here opens it".to_string();
        for mut cmd in open::commands(target) {
            start_again::without_ours(&mut cmd);
            cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            match cmd.spawn() {
                Ok(mut child) => {
                    // Waited for where it holds nothing up, so it isn't left a zombie.
                    off_thread(std::thread::Builder::new().name("opened".into()), "opening", move || drop(child.wait()));
                    return Ok(());
                }
                Err(e) => why = e.to_string(),
            }
        }
        return Err(why);
    }
    #[cfg(not(windows))]
    {
        open::that_detached(target).map_err(|e| e.to_string())
    }
}

/// Explorer, to show the folder `target`: in quotes where a comma is in it and Rust adds none (it
/// quotes for a space alone), as Explorer takes what follows a comma for another argument, and
/// opened another folder.
#[cfg(windows)]
fn explorer(target: &std::ffi::OsStr) -> std::process::Command {
    use std::os::windows::process::CommandExt as _;
    let mut cmd = std::process::Command::new(crate::windows_programs::path("explorer.exe"));
    let text = target.to_string_lossy();
    if text.contains(',') && !text.contains([' ', '\t', '"']) {
        let mut quoted = std::ffi::OsString::from("\"");
        quoted.push(target);
        quoted.push("\"");
        cmd.raw_arg(quoted);
    } else {
        cmd.arg(target);
    }
    cmd
}

/// The endings of a kind of file as a file dialog is asked for them: on Linux and the BSDs, where
/// the dialogs match them letter for letter, in capitals too (a camera's `DSC_0001.JPG` wasn't
/// listed, with no "All files" to find it by).
fn endings(of: &[&str]) -> Vec<String> {
    endings_for(of, cfg!(all(unix, not(target_os = "macos"))))
}

fn endings_for(of: &[&str], by_letter: bool) -> Vec<String> {
    let capitals = of.iter().filter(|_| by_letter).map(|e| e.to_ascii_uppercase()).filter(|e| !of.contains(&e.as_str()));
    of.iter().map(|e| e.to_string()).chain(capitals).collect()
}

/// Most bytes a picture taken from Office's clipboard folder may have.
const OFFICE_PICTURE_MAX: u64 = 1 << 20;

/// Copied HTML with the pictures Office wrote as files of its own written into it instead
/// (`data:`): older Word and Outlook point a copied logo at `file:///…/msohtmlclip1/01/clip_image001.png`,
/// which the paste would leave out (issue #11). Only files in Office's clipboard folder, in the
/// temporary folder, are read, and only pictures up to 1 MB: copied HTML from anywhere else (a
/// web page) can't have a file of the user's attached.
pub(crate) fn office_pictures(html: String) -> String {
    office_pictures_in(html, &std::env::temp_dir())
}

fn office_pictures_in(html: String, temp: &Path) -> String {
    let Ok(temp) = temp.canonicalize() else { return html };
    mailcraft_engine::mime::local_pictures(&html, |src| {
        let path = office_file(src)?.canonicalize().ok()?;
        let rest = path.strip_prefix(&temp).ok()?;
        let first = rest.components().next()?.as_os_str().to_string_lossy().to_ascii_lowercase();
        let meta = std::fs::metadata(&path).ok()?;
        if !first.starts_with("msohtmlclip") || !meta.is_file() || meta.len() > OFFICE_PICTURE_MAX {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().to_string();
        Some((mailcraft_engine::mime::mime_from_name(&name).to_string(), std::fs::read(&path).ok()?))
    })
}

/// The file on this computer a `file:` address names (`file:///C:/Users/…/clip_image001.png`,
/// with `%20` and the like decoded), read as a `file:` link MailCraft is started with is;
/// `None` for any other address, or one to another computer.
fn office_file(src: &str) -> Option<PathBuf> {
    let src = src.trim();
    src.get(..5).filter(|s| s.eq_ignore_ascii_case("file:"))?;
    crate::args::from_file_link(src).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a comma in its name goes to Explorer in quotes.
    #[cfg(windows)]
    #[test]
    fn a_folder_with_a_comma_is_quoted_for_explorer() {
        let line = |folder: &str| format!("{:?}", explorer(std::ffi::OsStr::new(folder)));
        assert!(line(r"D:\Mail,old").ends_with(r#" "D:\Mail,old""#), "{}", line(r"D:\Mail,old"));
        assert!(!line(r"D:\Mail").contains("\"\""), "{}", line(r"D:\Mail"));
    }

    /// Linux's file dialogs match a file's ending letter for letter: capitals are asked for too.
    #[test]
    fn file_dialogs_list_endings_in_capitals() {
        assert_eq!(endings_for(&["png", "jpg"], true), ["png", "jpg", "PNG", "JPG"]);
        assert_eq!(endings_for(&["*"], true), ["*"]);
        assert_eq!(endings_for(&["png"], false), ["png"]);
    }

    /// Chinese on macOS 26, which has no `PingFang.ttc`, comes in another Chinese font, never in a
    /// Japanese or Korean one first, nor in the PingFang egui can't draw (issue #411). Each font
    /// is looked for once.
    #[test]
    fn the_macs_chinese_font_is_one_that_draws() {
        let names = |lang: &str| -> Vec<String> {
            macos_cjk_fonts(lang).iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names("zh-hans"), ["PingFang.ttc", "Hiragino Sans GB.ttc", "AppleSDGothicNeo.ttc"]);
        assert_eq!(names("zh-hant")[..3], ["PingFang.ttc", "STHeiti Light.ttc", "STHeiti Medium.ttc"]);
        assert_eq!(names("ko")[0], "AppleSDGothicNeo.ttc");
        for lang in ["ja", "ko", "zh-hans", "zh-hant"] {
            let list = names(lang);
            assert!(!list.iter().any(|n| n == "PingFangUI.ttc"), "{lang}: {list:?}");
            assert!(list.iter().enumerate().all(|(i, n)| !list[..i].contains(n)), "{lang}: {list:?}");
        }
    }

    /// A thread the system won't start (here a stack no system gives) is said, not a panic on
    /// the window's thread, as `std::thread::spawn` made it for each new-mail notification.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn a_thread_that_cant_start_isnt_a_panic() {
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(off_thread(std::thread::Builder::new(), "test", move || tx.send(()).unwrap_or_default()));
        assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(), "ran");
        assert!(!off_thread(std::thread::Builder::new().stack_size(1 << 50), "test", || {}));
    }

    /// Found in audit (#229): the UI and right-to-left fonts were looked for in `C:\Windows`
    /// whatever folder Windows is in (the CJK fonts in `%WINDIR%`). All three come from the
    /// Windows folder now; `C:\Windows` only when `%WINDIR%` says nothing usable.
    #[test]
    fn fonts_come_from_the_windows_folder() {
        let elsewhere = if cfg!(windows) { r"D:\Windows" } else { "/opt/windows" };
        assert_eq!(windows_fonts_dir_in(Some(elsewhere.into())), Path::new(elsewhere).join("Fonts"));
        for unusable in [None, Some("".into()), Some("Windows".into())] {
            assert_eq!(windows_fonts_dir_in(unusable), PathBuf::from("C:\\Windows").join("Fonts"));
        }
        #[cfg(windows)]
        assert!(windows_fonts_dir().is_dir(), "{}", windows_fonts_dir().display());
    }

    /// The next dialog opens where the last answer was: a file's folder, or the folder picked;
    /// a cancelled dialog leaves it, and a folder that's gone isn't offered.
    #[test]
    fn dialogs_open_where_the_last_one_was() {
        let root = std::env::temp_dir().join(format!("mailcraft-dialogs-{}", std::process::id()));
        let (docs, out) = (root.join("Docs"), root.join("Out"));
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        let mut d = Desktop::default();
        assert_eq!(d.used(Some(docs.join("plan.pdf")), false), Some(docs.join("plan.pdf")));
        assert_eq!(d.last_dir.as_deref(), Some(docs.as_path()));
        d.used(None::<PathBuf>, false);
        assert_eq!(d.last_dir.as_deref(), Some(docs.as_path()), "cancelled: kept");
        d.used(Some(out.clone()), true);
        assert_eq!(d.last_dir.as_deref(), Some(out.as_path()));
        let _ = d.dialog("Attach files");
        std::fs::remove_dir_all(&root).unwrap();
        assert!(d.last_dir.as_ref().is_some_and(|p| !p.is_dir()), "gone: the dialog opens where the system says");
        let _ = d.dialog("Attach files");
    }

    /// Issue #120: on a Wayland desktop the window opens through XWayland, where attachments drag
    /// out as on X11, but they didn't drag at all: dragging was told from `WAYLAND_DISPLAY`, which
    /// is still set there. It follows the window: on X11 they drag out, on Wayland not (winit can't
    /// start a drag there), and on Windows and macOS always.
    #[test]
    fn attachments_drag_out_of_a_window_on_x11() {
        let drags = |x11| Desktop { x11, ..Default::default() }.can_drag_out();
        assert!(drags(true));
        assert_eq!(drags(false), cfg!(any(target_os = "windows", target_os = "macos")));
    }

    /// Issue #11: a logo older Word and Outlook copy as a file of their own comes along as a
    /// picture written into the HTML; one anywhere else, or not a picture, or too big, doesn't.
    #[test]
    fn office_pictures_from_its_clipboard_folder_come_along() {
        let temp = std::env::temp_dir().join(format!("mailcraft-office-{}", std::process::id()));
        let clip = temp.join("msohtmlclip1").join("01");
        std::fs::create_dir_all(&clip).unwrap();
        let png = mailcraft_engine::sample::sample_png();
        std::fs::write(clip.join("clip image001.png"), &png).unwrap();
        std::fs::write(clip.join("notes.txt"), b"hello").unwrap();
        std::fs::write(clip.join("big.png"), vec![0u8; (OFFICE_PICTURE_MAX + 1) as usize]).unwrap();
        std::fs::write(temp.join("secret.png"), &png).unwrap();
        let url = |p: &Path| format!("file:///{}", p.to_string_lossy().replace('\\', "/").trim_start_matches('/').replace(' ', "%20"));
        let html = format!(
            "<p><img width=180 height=54\r\nsrc=\"{}\" v:shapes=x><img src='{}'><img src={}><img src=\"{}\"><b>Riley</b></p>",
            url(&clip.join("clip image001.png")),
            url(&temp.join("secret.png")),
            url(&clip.join("notes.txt")),
            url(&clip.join("big.png")),
        );
        let out = office_pictures_in(html, &temp);
        assert_eq!(out.matches("data:image/png;base64,").count(), 1, "{out}");
        assert!(out.contains("<img width=180 height=54\r\nsrc=\"data:image/png;base64,"), "{out}");
        assert!(out.contains("secret.png") && out.contains("notes.txt") && out.contains("big.png"), "the others left as they were: {out}");
        let (text, styles, pictures) = mailcraft_engine::mime::signature_html(&out);
        assert_eq!((text.as_str(), pictures.len()), ("\u{FFFC}Riley", 1));
        assert_eq!((pictures[0].data.clone(), styles.style(0).picture_width), (png, Some(180)));
        // Nothing to do: as it was.
        assert_eq!(
            office_pictures_in("<p>hi <img src=\"https://x.example/a.png\"></p>".into(), &temp),
            "<p>hi <img src=\"https://x.example/a.png\"></p>"
        );
        assert_eq!(office_file("http://x/a.png"), None);
        std::fs::remove_dir_all(&temp).unwrap();
    }

    /// Found in audit (#225): a picture's `file:` address is read as the `file:` links MailCraft
    /// is started with are. One to another computer was taken as a path from the folder
    /// MailCraft runs in (`server.example/share/x.png`).
    #[test]
    fn office_pictures_are_read_from_this_computer_only() {
        assert_eq!(office_file("file://server.example/share/x.png"), None);
        assert_eq!(office_file("FILE://Server/msohtmlclip1/01/a.png"), None);
        let (link, path) = if cfg!(windows) {
            (
                "file:///C:/Users/Zoe/AppData/Local/Temp/msohtmlclip1/01/clip%20image001.png",
                "C:/Users/Zoe/AppData/Local/Temp/msohtmlclip1/01/clip image001.png",
            )
        } else {
            ("file:///tmp/msohtmlclip1/01/clip%20image001.png", "/tmp/msohtmlclip1/01/clip image001.png")
        };
        assert_eq!(office_file(link), Some(PathBuf::from(path)));
        assert_eq!(office_file(&link.replace("file:///", "  File://localhost/")), Some(PathBuf::from(path)));
        assert_eq!(office_file("file:"), None);
        assert_eq!(office_file("files:///tmp/a.png"), None);
    }
}
