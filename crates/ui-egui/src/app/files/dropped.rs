//! Files from the desktop: copied in a file manager and pasted into a message (attached, as
//! Outlook attaches them), or dropped on the main window where nothing is being written (a new
//! message with them attached, as Outlook starts one; message files, `.eml` and Outlook's `.msg`,
//! go into the folder open instead, as Outlook files them, issue #38). Files dropped on a message
//! being written are its own (`reading::compose`).

use crate::*;

/// Most files taken from one paste or drop.
const MAX_FILES: usize = 100;

/// Of the paths pasted or dropped, the files (not folders, nor a path relative to nowhere), as
/// many as are taken at once.
fn real_files(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().filter(|p| p.is_absolute() && p.is_file()).take(MAX_FILES).collect()
}

/// The name of the first of `paths` a sandboxed MailCraft (the Flatpak) can't see: one outside
/// the `home` folder it may read, which isn't there for it. One in the home folder that isn't
/// there was deleted or moved.
fn out_of_reach(paths: &[PathBuf], home: Option<&std::path::Path>) -> Option<String> {
    let hidden = |p: &&PathBuf| p.is_absolute() && home.is_none_or(|h| !p.starts_with(h)) && !p.exists();
    paths.iter().find(hidden).map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned())
}

/// Set while the text of a message being written has the keyboard in a window: Ctrl+V there looks
/// for files first ([`clipboard_keys`]).
fn files_wanted(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::unique("paste-files-wanted").with(viewport)
}

/// Files Ctrl+V found on the clipboard in a window that wants them, for [`pasted_files`] to take.
fn files_pasted(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::unique("files-pasted").with(viewport)
}

/// Set for a window's frame whose paste is the clipboard's text alone (Ctrl+Shift+V, issue #464):
/// the message's text takes it as typed there, not with the look it had where it was copied.
fn plain_pasted(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::unique("pasted as plain text").with(viewport)
}

/// Whether this frame's paste is the clipboard's text alone ([`clipboard_keys`]).
pub(crate) fn pasted_plain(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(plain_pasted(ctx.viewport_id()))).unwrap_or(false)
}

/// What the desktop's clipboard holds, read when a key pastes.
pub trait ClipboardRead {
    /// Files copied in a file manager.
    fn files(&mut self) -> Vec<PathBuf>;
    /// Its text, else its picture, as egui's paste events (`None`: neither).
    fn paste(&mut self) -> Option<egui::Event>;
}

/// The desktop's Cut, Copy and Paste keys, taken from egui-winit (the app turns eframe's
/// `clipboard_shortcuts` off) and run on each window's input before egui reads it. egui-winit
/// read only text and pictures for Ctrl+V, and with neither on the clipboard did nothing: files
/// copied in Explorer or PCManFM, which put no text with them, were never pasted (issue #10).
/// The same keys make the same events here (the clipboard's text or picture read as egui-winit
/// reads it), except Ctrl+V in the text of a message being written: files on the clipboard
/// first, attached by [`pasted_files`]. Shift+Delete, Windows' other Cut, is one only in a text
/// box: elsewhere it deletes mail for good (issue #495). Ctrl+Shift+V in a text box pastes its text alone
/// ([`pasted_plain`]); elsewhere it's Move to a folder's.
pub fn clipboard_keys(ctx: &egui::Context, raw: &mut egui::RawInput, clipboard: &mut dyn ClipboardRead) {
    use egui::Key;
    let viewport = raw.viewport_id;
    // An item picked in a text box's right-click menu, as its key typed.
    super::super::keys::picked_input(ctx, raw);
    let windows = cfg!(target_os = "windows");
    let (wanted_id, files_id) = (files_wanted(viewport), files_pasted(viewport));
    let wanted = ctx.data(|d| d.get_temp::<bool>(wanted_id)).unwrap_or(false);
    // A text box has the keyboard (each keeps its state under its own id; nothing else does).
    let focused = ctx.memory(|m| m.focused());
    let typing = focused.is_some_and(|id| egui::text_edit::TextEditState::load(ctx, id).is_some());
    let mut plain = false;
    let mut out = Vec::with_capacity(raw.events.len());
    for e in raw.events.drain(..) {
        let egui::Event::Key { key, pressed: true, modifiers: m, .. } = e else {
            out.push(e);
            continue;
        };
        if key == Key::Cut || (m.command_only() && key == Key::X) || (windows && typing && m.shift && key == Key::Delete) {
            out.push(egui::Event::Cut);
        } else if key == Key::Copy || (m.command_only() && key == Key::C) || (windows && m.ctrl && key == Key::Insert) {
            out.push(egui::Event::Copy);
        } else if key == Key::Paste || (m.command_only() && key == Key::V) || (windows && m.shift && key == Key::Insert) {
            let files: Vec<PathBuf> = if wanted { real_files(clipboard.files()) } else { Vec::new() };
            if files.is_empty() {
                out.extend(clipboard.paste());
            } else {
                ctx.data_mut(|d| d.insert_temp(files_id, files));
            }
        } else if typing && m.command && m.shift && !m.alt && key == Key::V {
            // Paste as plain text: text only (a picture or files aren't).
            if let Some(text @ egui::Event::Paste(_)) = clipboard.paste() {
                out.push(text);
                plain = true;
            }
        } else {
            out.push(e);
        }
    }
    raw.events = out;
    ctx.data_mut(|d| d.insert_temp(plain_pasted(viewport), plain));
}

/// Files copied in a file manager and pasted into the text of the message being written: the
/// paths to attach. Ctrl+V there finds them first ([`clipboard_keys`]). A paste that comes with
/// the files' names as text (the browser's; or the right-click Paste's, which pastes the text) is
/// taken out of this frame's input, so the names don't go into the text as well. The text's
/// right-click Paste attaches them too ([`MailApp::paste_files`]).
pub(crate) fn pasted_files(ctx: &egui::Context, services: &mut dyn Services, s: &Session) -> Vec<PathBuf> {
    let viewport = ctx.viewport_id();
    let (wanted, files_id) = (files_wanted(viewport), files_pasted(viewport));
    let focused = s.compose.as_ref().map(rich_edit::body_id).is_some_and(|body| ctx.memory(|m| m.has_focus(body)));
    ctx.data_mut(|d| d.insert_temp(wanted, focused));
    let keyed: Vec<PathBuf> = ctx.data_mut(|d| d.remove_temp::<Vec<PathBuf>>(files_id)).unwrap_or_default();
    if !keyed.is_empty() {
        return keyed;
    }
    if !focused || !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)))) {
        return Vec::new();
    }
    let files = real_files(services.clipboard_files());
    if !files.is_empty() {
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_))));
    }
    files
}

/// Forget that a window wants files on Ctrl+V (it shows no message being written now).
pub(crate) fn no_files_wanted(ctx: &egui::Context) {
    let id = files_wanted(ctx.viewport_id());
    ctx.data_mut(|d| d.insert_temp(id, false));
}

impl MailApp {
    /// The main window's files from the desktop: pasted into a message written in it, or dropped
    /// on it with none being written there (a new message with them attached). While files are
    /// held over it, it says so.
    pub(crate) fn files_from_desktop(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let inline = self.session.module == Module::Mail && self.session.compose.as_ref().is_some_and(|c| compose_inline(c, ctx));
        if inline {
            for p in pasted_files(ctx, self.services.as_mut(), &self.session) {
                acts.push(Action::Run("compose.attach", json!({"path": p.to_string_lossy()})));
            }
            return;
        }
        no_files_wanted(ctx);
        // Somewhere else to put them first: the File page, a dialog, no account yet.
        if self.session.module != Module::Mail || self.ui.backstage.is_some() || self.ui.dialog.is_some() || !self.session.has_mail_account() {
            return;
        }
        let (held, dropped) = ctx.input(|i| (i.raw.hovered_files.clone(), i.raw.dropped_files.clone()));
        // Message files go into the folder open, as Outlook files them; others are attached.
        let open = match &self.session.view {
            // (A news feed's holds its items alone.)
            mailcraft_engine::View::Folder { account, folder } if self.session.feeds_account() != Some(account.as_str()) => {
                self.session.folder(account, folder).map(|f| (f.path.clone(), crate::i18n::folder(f)))
            }
            _ => None,
        };
        let message = |p: &std::path::Path| mailcraft_engine::cmd::is_message_file(&p.to_string_lossy());
        let filing = open.as_ref().filter(|_| !held.is_empty() && held.iter().all(|f| f.path.as_deref().is_some_and(message)));
        if !held.is_empty() {
            let says = match filing {
                Some((_, name)) => tf!("Drop to add them to {folder}", folder = name),
                None => tl!("Drop to attach them to a new message").to_string(),
            };
            let rect = ctx.content_rect();
            let t = self.ui.tokens;
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("files-held-over")));
            p.rect_stroke(rect.shrink(3.0), f32::from(crate::sizes::CONTROL_RADIUS), egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
            let g = p.layout_no_wrap(says, theme::regular(crate::sizes::BODY), t.text);
            let card = egui::Rect::from_center_size(rect.center(), g.size() + vec2(32.0, 20.0));
            p.rect(card, 8.0, t.surface, egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            p.galley(card.center() - g.size() / 2.0, g, t.text);
        }
        let dropped: Vec<PathBuf> = dropped.iter().map(|f| f.path().to_path_buf()).collect();
        // Files dragged from another drive onto the Flatpak did nothing, and nothing said why.
        if cfg!(target_os = "linux") && !dropped.is_empty() && std::path::Path::new("/.flatpak-info").exists() {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            if let Some(file) = out_of_reach(&dropped, home.as_deref()) {
                self.session
                    .notice(tf!("MailCraft's Flatpak can't open {file} where it is. Use Attach file in a message instead.", file = file), true);
            }
        }
        let files: Vec<String> = real_files(dropped).iter().map(|p| p.to_string_lossy().to_string()).collect();
        let (messages, files): (Vec<String>, Vec<String>) =
            files.into_iter().partition(|f| open.is_some() && mailcraft_engine::cmd::is_message_file(f));
        if !messages.is_empty() {
            acts.push(Action::Run("file.addToFolder", json!({"paths": messages})));
        }
        // Folders aren't attached: none, no message.
        if files.is_empty() {
            return;
        }
        acts.push(Action::Run("mail.new", json!({})));
        for f in files {
            acts.push(Action::Run("compose.attach", json!({"path": f})));
        }
    }

    /// What message files dropped on a folder did, said; and an Outlook message file opened with
    /// MailCraft, shown once it's read (issue #38).
    pub(crate) fn files_filed(&mut self) {
        for f in self.session.take_filed() {
            let folder = self.session.folder(&f.account, &f.folder).map(crate::i18n::folder).unwrap_or_else(|| f.folder.clone());
            if f.added > 0 {
                self.session.notice(tf!("Added to {folder}: {n}", folder = folder, n = f.added), false);
            }
            for (file, why) in f.failed.iter().take(3) {
                self.session.notice(tf!("Couldn't add {file} to {folder}: {error}", file = file, folder = folder, error = why), true);
            }
        }
        match self.session.opened_file.take() {
            Some(Ok(v)) => {
                self.ui.backstage = None;
                // In a message window of its own already, as one double-clicked is.
                if v.get("key").is_none() {
                    self.ui.dialog = Some(Dialog::preview(&v, &self.session.clock));
                }
            }
            Some(Err(e)) => self.session.notice(e.to_string(), true),
            None => {}
        }
    }

    /// The text's right-click Paste in a message: files copied in a file manager are attached
    /// (the text paste that follows is called off), as Outlook attaches them.
    pub(crate) fn paste_files(&mut self) {
        let files = real_files(self.services.clipboard_files());
        if files.is_empty() {
            return;
        }
        if let Some(ed) = self.ui.editor.as_mut() {
            ed.paste = false;
        }
        for p in files {
            self.run("compose.attach", json!({"path": p.to_string_lossy()}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a file the sandbox hides is said to be out of reach: not one that's there, nor one
    /// deleted from the home folder, nor a path to nowhere.
    #[test]
    fn a_file_the_sandbox_hides_is_told_from_one_deleted() {
        let home = std::env::temp_dir().join(format!("mailcraft-reach-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let other = home.with_extension("drive");
        let there = std::env::current_exe().unwrap();
        let said = |paths: &[PathBuf]| out_of_reach(paths, Some(&home));
        assert_eq!(said(&[there.clone(), other.join("scan.pdf")]), Some("scan.pdf".into()));
        assert_eq!(said(&[there, home.join("deleted.pdf"), PathBuf::from("scan.pdf")]), None);
        let _ = std::fs::remove_dir_all(&home);
    }
}
