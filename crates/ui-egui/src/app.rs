//! The window (`MailApp`), in parts: each continues `impl MailApp` with what it draws or does.

mod actions;
pub(crate) mod agents;
mod alt_code;
mod bodies;
pub(crate) mod boot;
mod chrome;
mod control_click;
mod data_files;
mod files;
pub(crate) mod frame;
pub(crate) mod keys;
pub(crate) mod source;
mod state;
mod updates;
mod windows;

use crate::*;

pub(crate) use chrome::{activity, caption, send_receive};
use chrome::{bars, ribbon, search_box};
pub(crate) use data_files::{compacting, importing};
use files::dropped;

pub use actions::{Action, PrintWhat};
pub use agents::{AGENTS_OFF, AgentAnswer, AgentBegins, Agents};
pub use alt_code::alt_codes;
pub(crate) use bodies::Bodies;
pub use boot::BootCard;
pub use control_click::control_click;
pub(crate) use dropped::pasted_plain;
pub use dropped::{ClipboardRead, clipboard_keys};
pub use frame::FramePart;
pub use keys::{EditItem, browser_claims_key, edit_item_input, window_close_input};
pub(crate) use keys::{Pane, close_on_cmd_w, own_menu, text_box_menu};
pub use ribbon::RibbonTab;
pub(crate) use ribbon::{customize_menu, junk_menu, toolbar_icon};
pub(crate) use search_box::{SearchDrop, SearchTimes, scope_label};
pub(crate) use state::use_editor;
pub use state::{PaneSizes, SettingsTrouble, UiState};
#[cfg(not(target_arch = "wasm32"))]
pub use windows::SharedApp;
#[cfg(test)]
pub(crate) use windows::{Draw, item_viewport, module_viewport, work_area};
pub(crate) use windows::{MainWindow, ModuleView, at_zoom, forget_open, opening, track_place, window_title};
pub use windows::{Monitors, WindowPlace, after_open, set_monitors};

pub struct MailApp {
    pub session: Session,
    pub backend: Box<dyn Backend>,
    pub services: Box<dyn Services>,
    pub ui: UiState,
}

impl MailApp {
    pub fn new(session: Session, backend: Box<dyn Backend>, mut services: Box<dyn Services>) -> MailApp {
        let seen = session.notices.len();
        let has_files = !services.downloads();
        let keeps_running = services.keeps_running();
        let at_sign_in = services.starts_at_sign_in();
        let mail_app = services.is_mail_app();
        let (data_folder, pending_move) = (services.data_folder(), services.pending_data_move());
        let old_flatpak = services.carried_over_from();
        let update_outcome = services.update_outcome();
        let mut session = session;
        session.set_zone(services.zone().as_deref());
        // The window's network side keeps each account's search index up, and the window steps
        // searches a little each frame rather than waiting for them: none of a search in the
        // command that starts it, after the frame was drawn, but in the next frame's share.
        session.set_indexing(true);
        session.set_background_search(true);
        session.set_search_first_units(0);
        // A PDF draws what its font lacks with the fonts the window does (issue #291).
        session.print_fallbacks = crate::theme::print_fallbacks();
        match services.take_data_moved() {
            Some(Ok(to)) => session.notice(tf!("Your mail is now kept in {folder}", folder = to.display().to_string()), false),
            Some(Err(e)) => session.notice(tf!("Your mail couldn't be moved, so it stays where it was: {error}", error = e), true),
            None => {}
        }
        // The user's own keyboard shortcuts, beside the account list and settings (not in the data
        // files' folder). A cache kept in memory, the browser's, has no folder ("memory").
        let folder = session.store.as_ref().map(|s| s.root().to_path_buf()).filter(|r| r.is_absolute());
        let (keymap, said) = folder.map(|f| keys::keymap::Keymap::read(&f, &session.registry())).unwrap_or_default();
        if let Some(said) = said {
            session.notice(said, true);
        }
        let craft_apps: Vec<(&'static str, PathBuf)> = ["pdfcraft", "wordcraft", "gridcraft", "deckcraft", "photocraft", "filmcraft", "soundcraft"]
            .into_iter()
            .filter_map(|c| services.craft_app(c).map(|p| (c, p)))
            .collect();
        let ui = UiState {
            has_files,
            keeps_running,
            at_sign_in,
            mail_app,
            data_folder,
            pending_move,
            old_flatpak,
            update_outcome,
            seen_notices: seen,
            craft_apps,
            can_drag_out: services.can_drag_out(),
            // Until the ribbon and the list are first drawn: every button labelled, a page of ten.
            ribbon_icons_from: usize::MAX,
            list_page: 10,
            keymap,
            language: i18n::AUTO.into(),
            title_base: "MailCraft".into(),
            ..UiState::default()
        };
        MailApp { session, backend, services, ui }
    }

    /// The files the user started dragging out of the window (none when no drag started), for
    /// the app to hand to the system's drag and drop (egui can't).
    pub fn take_drag_out(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.ui.drag_out)
    }

    /// Register the UI fonts, preferring an installed system font (call before the first frame).
    pub fn install_fonts(&mut self, ctx: &egui::Context, font: theme::UiFont) {
        let (regular, bold) = font.pair();
        self.ui.fonts = (regular.map(std::sync::Arc::new), bold.map(std::sync::Arc::new));
        bidi::set_coverage(font.regular.as_deref());
        if !bidi::covers_rtl() {
            self.ui.rtl_font = self.services.rtl_font();
        }
        self.ui.emoji_font = self.services.emoji_font();
        theme::install_fonts_with(ctx, &font, Vec::new(), self.ui.rtl_font.clone(), self.ui.emoji_font.clone());
        self.ui.ui_font = font;
        self.ui.fonts_ready = true;
        // Every path into the window comes here first, with its context: from now on a screen
        // reader's update always carries its focus (`a11y`; added once, however often called).
        ctx.add_plugin(a11y::FocusGuard);
    }

    /// The chosen language (or the system's) in use, the interface's words and the mail
    /// MailCraft writes (meeting mail, a reply's header over the original), and the default
    /// categories, untouched, named in it (issue #235). Each frame does it first; what runs
    /// before the first frame calls it too: start-up commands (`--cmd mail.reply`) wrote their
    /// mail in English.
    pub fn settle_language(&mut self) -> i18n::Lang {
        let lang = i18n::Lang::from_pref(&self.ui.language);
        i18n::set_current(lang);
        if self.ui.words_lang != Some(lang.code()) {
            self.ui.words_lang = Some(lang.code());
            self.session.mail_words = i18n::mail_words();
            self.session.name_default_categories();
        }
        lang
    }

    /// Draw in the chosen language. Chinese, Japanese and Korean fonts are always there as
    /// fallbacks (the language menu names them in their own script, and mail may be in them),
    /// the chosen language's own first: they draw shared characters differently.
    pub(super) fn apply_language(&mut self, ctx: &egui::Context) {
        let lang = self.settle_language();
        // egui's own parts mirrored for Arabic and Hebrew (the Craft apps' egui): submenus open
        // to the left, scroll bars on the left, closed arrows pointing left.
        if ctx.global_style().right_to_left != lang.rtl() {
            ctx.all_styles_mut(|s| s.right_to_left = lang.rtl());
            // The Schedule's hours scrolled to the working day again, from the side the day
            // now starts at (where it's scrolled to is counted from the left).
            self.ui.cal_scrolled[2] = false;
        }
        let first = if lang.cjk() { lang.code() } else { "zh-hans" };
        // Shown text with Chinese characters no font has (the browser has only the fonts it
        // brought; Simplified Chinese's is too large to bring, so it's fetched when wanted).
        if std::mem::take(&mut self.ui.han_missing) {
            self.services.want_font("zh-hans");
            self.ui.cjk_loaded = None;
        }
        if lang.code() == "zh-hans" {
            self.services.want_font("zh-hans");
        }
        if self.ui.cjk_loaded != Some(first) {
            self.ui.cjk_loaded = Some(first);
            // Korean has its own font; Simplified Chinese's covers Japanese kana too.
            let second = if first == "ko" { "zh-hans" } else { "ko" };
            let mut cjk: Vec<(Vec<u8>, u32)> = Vec::new();
            for code in [first, second] {
                if let Some(f) = self.services.cjk_font(code)
                    && !cjk.iter().any(|(b, i)| *i == f.1 && b.len() == f.0.len())
                {
                    cjk.push(f);
                }
            }
            if !cjk.is_empty() {
                theme::install_fonts_with(ctx, &self.ui.ui_font, cjk, self.ui.rtl_font.clone(), self.ui.emoji_font.clone());
                ctx.request_repaint();
            } else if self.services.font_pending() {
                // Asked again once it has come.
                self.ui.cjk_loaded = None;
            } else if lang.cjk() && !(craft_fonts::has_script("Jpan") || craft_fonts::has_script("Hans")) {
                // (Otherwise the built-in fallbacks, installed with the other fonts, draw them.)
                log::warn!("no Chinese/Japanese/Korean font found: those characters can't be drawn");
            }
        }
    }

    /// Run a command, reporting failures in a toast.
    pub fn run(&mut self, id: &str, params: Value) {
        self.answer(id, params);
    }

    /// Say `why` the message acted on couldn't go, over that one: another's window, where one
    /// is open, shows nothing of it.
    pub(crate) fn alert_over_this(&mut self, why: reading::ComposeAlert) {
        self.ui.compose_alert = self.session.compose.as_ref().map(|c| (c.id, why));
    }

    /// Run a command as [`MailApp::run`] does: its answer, when it worked.
    pub(crate) fn answer(&mut self, id: &str, params: Value) -> Option<Value> {
        use mailcraft_engine::CmdError;
        let ran = self.session.run(id, &params);
        let answer = ran.as_ref().ok().cloned();
        match ran {
            // Held to be looked at first: said in the message's window when it has one.
            Ok(v) if id == "compose.send" && v.get("check").is_some() => {
                // One that can't be read (none ever should) still holds the message, the dialog
                // saying so rather than nothing.
                let found = serde_json::from_value(v["check"].clone()).unwrap_or_else(|e| {
                    log::warn!("what the check before sending found couldn't be read: {e}");
                    Vec::new()
                });
                self.open_over_this(Dialog::SendCheck(found));
            }
            // A message opened by a command (a script's, a conversation's row in the reading
            // pane) is brought into view in the list: it could be opened out of sight.
            Ok(_) if id == "list.open" => self.ui.scroll_to_focus = true,
            // Done at once (Delete All, a folder deleted, into Deleted Items), with Undo where
            // it's said: nothing asked first, as a message deleted.
            Ok(v) if id == "folder.empty" && v.get("to").is_some() => {
                let n = v["moved"].as_u64().unwrap_or(0);
                if n > 0 {
                    let text =
                        if n == 1 { tl!("1 message moved to Deleted Items").to_string() } else { tf!("{n} messages moved to Deleted Items", n = n) };
                    self.said_with_undo(text);
                }
            }
            Ok(v) if id == "folder.delete" && v.get("moved").is_some() => {
                let account = params["account"].as_str().unwrap_or_default();
                let at = v["moved"].as_str().unwrap_or_default();
                let name = self.session.folder(account, at).map(crate::i18n::folder).unwrap_or_default();
                self.said_with_undo(tf!("“{folder}” moved to Deleted Items", folder = name));
            }
            // Off Favorites: said by name, with Undo (issue #408).
            Ok(v)
                if matches!(id, "view.allInboxes" | "view.allSent" | "view.allDeleted" | "view.allJunk" | "folder.favorite")
                    && v["removed"] == true =>
            {
                let at = |key: &str| params[key].as_str().unwrap_or_default();
                let name = match id {
                    "view.allInboxes" => tl!("All Inboxes").to_string(),
                    "view.allSent" => tl!("All Sent").to_string(),
                    "view.allDeleted" => tl!("All Deleted Items").to_string(),
                    "view.allJunk" => tl!("All Junk Email").to_string(),
                    _ => self.session.folder(at("account"), at("folder")).map_or_else(|| at("folder").to_string(), crate::i18n::folder),
                };
                self.said_with_undo(tf!("“{name}” removed from Favorites", name = name));
            }
            Ok(_) => {}
            // Not from an account that can't send: said over the message, as why it didn't go.
            Err(CmdError::Disabled(_))
                if id == "compose.send"
                    && let Some(b) = self.session.compose_send_block() =>
            {
                self.alert_over_this(reading::ComposeAlert::Blocked(b));
            }
            Err(CmdError::Disabled(_)) => {}
            // What went wrong with the message being written is said over it, in its own
            // window if it has one, as Outlook does (not in the main window's corner). Sent to
            // no one: said in the window's own words (the engine's are for scripts).
            Err(CmdError::Params(_)) if id == "compose.send" && self.session.compose_has_no_recipient() => {
                self.alert_over_this(reading::ComposeAlert::NoRecipient);
            }
            Err(CmdError::Params(m) | CmdError::Failed(m)) if id.starts_with("compose.") && self.session.compose.is_some() => {
                self.alert_over_this(reading::ComposeAlert::Other(m));
            }
            Err(CmdError::Params(m) | CmdError::Failed(m)) => self.session.notice(m, true),
            Err(e) => self.session.notice(e.to_string(), true),
        }
        answer
    }

    /// `text` said in the corner with Undo, which undoes what was just done.
    fn said_with_undo(&mut self, text: String) {
        self.session.notice(text, false);
        self.ui.toast_undo = Some((self.session.notices.len(), self.session.undo_given, self.session.undo.len()));
    }

    /// A `mailto:` link or a mail file the system handed MailCraft (as its mail app, or through
    /// Open with): a new message to write, the message shown, or the events or people added and
    /// shown; or a notification's `mailcraft:` link, the message it names shown. Nothing is sent
    /// and nothing is attached.
    pub fn open_handed(&mut self, what: &str) {
        use mailcraft_engine::model::app_link;
        // A notification's own link (issue #273): MailCraft shown, at its message. Another
        // `mailcraft:` link asks for nothing MailCraft does.
        if app_link::is_app_link(what) {
            if let Some(shows) = app_link::parse(what) {
                self.ui.backstage = None;
                self.ui.link_shows = Some(shows);
            }
            return;
        }
        // A calendar file, with more than one calendar it could go to: asked first (issue #506; it
        // went to the account's whose folder was last open, with nothing said).
        let account = self.opened_from(what);
        if self.session.prefs.ask_calendar_file
            && let Some(f) = crate::dialogs::CalendarFileForm::of(&self.session, what, account.as_deref())
        {
            self.ui.backstage = None;
            self.ui.dialog = Some(Dialog::CalendarFile(Box::new(f)));
            return;
        }
        self.open_file(what, json!({"path": what, "account": account}));
    }

    /// The account of the message the file at `path` was opened from (an attachment, handed back
    /// as MailCraft is the system's app for it).
    fn opened_from(&self, path: &str) -> Option<String> {
        let from = self.ui.opened_files.get(std::path::Path::new(path))?;
        let key = mailcraft_engine::model::MessageKey::from_id(from.rsplit_once('#')?.0)?;
        self.session.account(&key.account).map(|a| a.config.id.clone())
    }

    /// [`MailApp::open_handed`] for a link or a file, run with `params`.
    pub(crate) fn open_file(&mut self, what: &str, params: Value) {
        use mailcraft_engine::CmdError;
        let mailto = mailcraft_engine::model::mailto::is_mailto(what);
        let r = if mailto { self.session.run("mail.mailto", &json!({"url": what})) } else { self.session.run("file.open", &params) };
        let name = mailcraft_engine::model::file_name(what);
        // How many the answer says were added or left out (none when it doesn't say).
        let tally = |answer: &Value, field: &str| answer[field].as_u64().unwrap_or(0);
        match r {
            Ok(_) if mailto => self.ui.backstage = None,
            Ok(v) => {
                self.ui.backstage = None;
                let left_out = tally(&v, "skipped");
                let left_out =
                    if left_out > 0 { format!(" {}", tf!("Left out because they couldn't be read: {n}", n = left_out)) } else { String::new() };
                match v.get("kind").and_then(Value::as_str) {
                    Some("calendar") => {
                        self.run("view.calendar", json!({}));
                        let added = tf!("Added to your calendar from {file}: {n}", file = name, n = tally(&v, "added"));
                        let stayed = tally(&v, "stayed");
                        let stayed = if stayed > 0 {
                            format!(" {}", tf!("Changed where they were, as they couldn't be moved: {n}", n = stayed))
                        } else {
                            String::new()
                        };
                        let older = tally(&v, "older");
                        let older = if older > 0 {
                            format!(" {}", tf!("Left as they are, as the calendar has a later version: {n}", n = older))
                        } else {
                            String::new()
                        };
                        self.session.notice(format!("{added}{stayed}{older}{left_out}"), false);
                    }
                    Some("contacts") => {
                        self.run("view.people", json!({}));
                        let added = tf!("Added to your contacts from {file}: {n}", file = name, n = tally(&v, "added"));
                        self.session.notice(format!("{added}{left_out}"), false);
                    }
                    // An Outlook message file: shown once it's read (`pump`).
                    Some("reading") => {}
                    // A message file: in a message window of its own, as one double-clicked is.
                    Some("message") if v.get("key").is_some() => {}
                    _ => self.ui.dialog = Some(Dialog::preview(&v, &self.session.clock)),
                }
            }
            Err(CmdError::Disabled(_)) if mailto => {
                self.session.notice(tl!("Add an account first: a new message needs an account to send from.").to_string(), true)
            }
            Err(CmdError::Disabled(_)) => {
                self.session.notice(tl!("Add an account first: events and people are kept with an account.").to_string(), true)
            }
            // One that names the file says all there is to say, by its name and not its whole path.
            Err(CmdError::Params(m) | CmdError::Failed(m)) if m.contains(what) || m.contains(name) => {
                self.session.notice(m.replace(what, name), true);
            }
            Err(e) => self.session.notice(tf!("Couldn't open {file}: {error}", file = name, error = e.to_string()), true),
        }
    }

    /// Files handed to MailCraft to send (issue #96: Windows' Send to › MailCraft, the file
    /// managers' Send with MailCraft, files dropped on its Dock icon): a new message with them
    /// attached, as files dropped on the window start one. A `mailto:` link first says who it's
    /// to, its subject and its text (issue #409: Word's and Excel's). A folder isn't attached; one
    /// that can't be read is said over the message.
    pub fn attach_handed(&mut self, files: &[String]) {
        use mailcraft_engine::CmdError;
        let message = files.first().filter(|f| mailcraft_engine::model::mailto::is_mailto(f));
        let files = files.get(usize::from(message.is_some())..).unwrap_or_default();
        let (folders, files): (Vec<&String>, Vec<&String>) = files.iter().partition(|f| std::path::Path::new(f.as_str()).is_dir());
        for f in folders.iter().take(3) {
            self.session.notice(tf!("{folder} isn't attached: it's a folder", folder = mailcraft_engine::model::file_name(f)), true);
        }
        if files.is_empty() && message.is_none() {
            return;
        }
        let started = match message {
            Some(link) => self.session.run("mail.mailto", &json!({"url": link})),
            None => self.session.run("mail.new", &json!({})),
        };
        match started {
            Ok(_) => {
                self.ui.backstage = None;
                self.ui.compose_to_front = self.session.compose.as_ref().map(|c| c.id);
            }
            Err(CmdError::Disabled(_)) => {
                return self.session.notice(tl!("Add an account first: a new message needs an account to send from.").to_string(), true);
            }
            Err(e) => return self.session.notice(e.to_string(), true),
        }
        for f in files {
            self.run("compose.attach", json!({"path": f}));
        }
    }

    pub(super) fn pump(&mut self) {
        let (now, offset) = self.services.clock();
        let before = self.session.clock.offset;
        self.session.set_clock(now, offset);
        // The offset changed (summer time, or the system's zone did): which zone it is, again.
        if offset != before {
            self.session.set_zone(self.services.zone().as_deref());
        }
        for e in self.backend.poll() {
            self.session.apply(e);
        }
        self.files_filed();
        self.feed_files_came();
        self.ask_new_accounts_calendars();
        // Sign-in pages go to the browser.
        for url in std::mem::take(&mut self.session.open_urls) {
            if let Err(e) = self.services.open_url(&url) {
                self.session.notice(tf!("The sign-in page couldn't be opened: {error}", error = e), true);
            }
        }
        for url in std::mem::take(&mut self.session.open_pages) {
            if let Err(e) = self.services.open_url(&url) {
                self.session.notice(tf!("The link couldn't be opened: {error}", error = e), true);
            }
        }
        // Files chosen in the browser's picker.
        for (purpose, name, data) in self.services.take_picked() {
            match purpose {
                Picked::Certificate(account) => {
                    self.ui.dialog = Some(Dialog::Certificate { account, path: name, data: Some(data), password: String::new() });
                }
                Picked::Backup => self.backup_picked(name, data),
                Picked::Rules => self.rules_picked(&data),
                Picked::Feeds => self.feeds_picked(&data),
                Picked::Categories => self.categories_picked(&data),
                Picked::Picture => {
                    let size = rich_edit::own_size(&data);
                    let (width, line) = (rich_edit::fitted_width(size), rich_edit::own_line(size));
                    // Handed over as they are, not as a JSON list (a value per byte).
                    let handed = self.session.hand(data);
                    let params = self.picture_place(json!({"name": name, "handed": handed, "width": width, "line": line}));
                    let r = self.session.run("compose.insertPicture", &params);
                    self.place_picture(r);
                }
                Picked::TooLarge(most) => {
                    self.session.notice(tf!("{file} is larger than {n} MB, the most that can be opened here", file = name, n = most), true)
                }
                Picked::ContactPicture => self.contact_picture_picked(&name, &data),
                Picked::Attach => {
                    let handed = self.session.hand(data);
                    self.run("compose.attach", json!({"name": name, "handed": handed}));
                }
            }
        }
        // Snoozed mail that is due comes back.
        self.session.tick();
        // Spelling as you type, and the words added to the dictionary (issue #174), with the
        // user's own names and their contacts' (their name was underlined in their signature):
        // made again when one of those changes.
        let key = (
            self.session.pim_revision,
            self.session.accounts.iter().map(|a| a.config.name.len() + 1).sum::<usize>(),
            self.session.prefs.dictionary.len(),
        );
        if self.ui.spelling_words.0 != Some(key) {
            let mut words = self.session.name_words();
            words.extend(self.session.prefs.dictionary.iter().cloned());
            self.ui.spelling_words = (Some(key), words);
        }
        rich_edit::spelling::follow(self.session.prefs.spelling, &self.ui.spelling_words.1);
    }

    pub(super) fn flush_jobs(&mut self) {
        for j in self.session.take_jobs() {
            self.backend.submit(j);
        }
    }

    /// As MailCraft closes: the jobs handed out, and what's said of them already taken in. A
    /// draft to be encrypted is encrypted as it's handed out, and its refusal is said at once:
    /// taken in now, the message is kept on this computer before the window goes (found in
    /// review: it was kept there in plain text at every quit, the encrypted copy filed too).
    /// Whether one of those couldn't be kept either: the window then stays open.
    pub(super) fn flush_jobs_closing(&mut self) -> bool {
        self.flush_jobs();
        for e in self.backend.poll() {
            self.session.apply(e);
        }
        self.flush_jobs();
        self.session.take_unkept_on_close()
    }
}
