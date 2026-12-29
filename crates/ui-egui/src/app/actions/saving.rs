//! The open message and its attachments (and a note's files) to files: printed, saved where
//! asked, handed to another app; in the browser, downloaded.

use super::PrintTo;
use crate::*;

/// Most numbered folders a file to be opened in another app is tried in, while its name's file in
/// the one before is held by an app.
const OPEN_COPIES: usize = 20;

impl MailApp {
    /// The message printed (in the browser, downloaded as a PDF): through the system's print
    /// dialog, at once on the default printer (Quick print), or opened as it prints in the PDF
    /// viewer (Print preview), as `to` says.
    pub(super) fn print(&mut self, to: PrintTo) {
        self.paper_for_pdfs();
        if self.services.downloads() {
            self.download_message(true);
            return;
        }
        let name = self.message_file_name();
        self.print_with(&name, "message.exportPdf", json!({}), to);
    }

    /// The message being written printed (in the browser, downloaded as a PDF), as it stands.
    pub(super) fn print_written(&mut self, to: PrintTo) {
        self.paper_for_pdfs();
        let subject: String = self.session.compose.as_ref().map(|c| c.subject.trim().chars().take(80).collect()).unwrap_or_default();
        let name = if subject.is_empty() { tl!("New message").to_string() } else { subject };
        if self.services.downloads() {
            match self.session.compose_pdf() {
                Ok(b) => self.services.download(&mailcraft_engine::mime::title_filename_as(&name, ".pdf"), &b),
                Err(e) => self.session.notice(e.to_string(), true),
            }
            return;
        }
        self.print_with(&name, "compose.exportPdf", json!({}), to);
    }

    /// What the command `id` writes as a PDF (its `params` and the path), printed as `name`: handed
    /// to the system's printing ([`Self::hand_to_printer`]). Not asked where to save it first
    /// (that's Save as PDF): a copy of MailCraft's own, in its scratch folder.
    pub(super) fn print_with(&mut self, name: &str, id: &str, mut params: Value, to: PrintTo) {
        let title = name.to_string();
        let name = mailcraft_engine::mime::title_filename_as(name, ".pdf");
        let Some(dir) = crate::scratch_dir("print") else {
            self.session.notice(tl!("There's no folder to put the PDF in for the viewer"), true);
            return;
        };
        // The viewer may still have the one printed before open, which Windows won't let be
        // written (issue #291): then in a numbered folder beside it, under the same name.
        let mut first_error = None;
        for sub in std::iter::once(None).chain((2..=OPEN_COPIES).map(Some)) {
            let folder = match sub {
                Some(n) => dir.join(n.to_string()),
                None => dir.clone(),
            };
            if std::fs::create_dir_all(&folder).is_err() {
                continue;
            }
            let path = folder.join(&name);
            params["path"] = json!(path.to_string_lossy());
            match self.session.run(id, &params) {
                Ok(_) => {
                    self.hand_to_printer(&path, &title, to);
                    return;
                }
                // One that's there and couldn't be written over: held.
                Err(mailcraft_engine::CmdError::Failed(e)) if path.is_file() => {
                    first_error.get_or_insert(e);
                }
                Err(e) => {
                    first_error = Some(e.to_string());
                    break;
                }
            }
        }
        if let Some(e) = first_error {
            self.session.notice(e, true);
        }
    }

    /// The message saved where asked, as a PDF or as its `.eml` source (in the browser,
    /// downloaded).
    pub(super) fn save_message(&mut self, pdf: bool) {
        if pdf {
            self.paper_for_pdfs();
        }
        if self.services.downloads() {
            self.download_message(pdf);
            return;
        }
        let (ext, id) = if pdf { ("pdf", "message.exportPdf") } else { ("eml", "message.saveAs") };
        if let Some(path) = self.services.save_path(&format!("{}.{ext}", self.message_file_name())) {
            match self.session.run(id, &json!({"path": path.to_string_lossy()})) {
                Ok(_) => self.session.notice(tf!("Saved {path}", path = path.display()), false),
                Err(e) => self.session.notice(e.to_string(), true),
            }
        }
    }

    /// The message downloaded (the browser's), as a PDF or as its `.eml` source.
    fn download_message(&mut self, pdf: bool) {
        let (name, bytes) = if pdf {
            (format!("{}.pdf", self.message_file_name()), self.session.message_pdf())
        } else {
            (format!("{}.eml", self.message_file_name()), self.session.message_source())
        };
        match bytes {
            Ok(b) => self.services.download(&name, &b),
            Err(e) => self.session.notice(e.to_string(), true),
        }
    }

    pub(super) fn open_in_craft(&mut self, i: usize, cmd: &str) {
        let Some(app) = self.ui.craft_apps.iter().find(|(c, _)| *c == cmd).map(|(_, p)| p.clone()) else { return };
        if let Some(path) = self.attachment_to_temp(i, true)
            && let Err(e) = self.services.open_with(&app, &path)
        {
            self.session.notice(tf!("{app} couldn't open it: {error}", app = app.display(), error = e), true);
        }
    }

    /// The attachments `v` dragged out together (those selected, or the one dragged), each as a
    /// file for the system's drag and drop. Two of the same name keep it, the second in a folder
    /// of its own (`open/2`), rather than one written over the other.
    pub(super) fn drag_out(&mut self, v: Vec<usize>) {
        if !self.services.can_drag_out() {
            return;
        }
        let mut names: Vec<String> = Vec::new();
        let mut files = Vec::new();
        for i in v {
            let name = mailcraft_engine::mime::sanitize_filename(&self.attachment_name(i)).to_lowercase();
            let before = names.iter().filter(|n| **n == name).count();
            names.push(name);
            if let Some(path) = self.attachment_to_temp_in(i, false, (before > 0).then_some(before.saturating_add(1))) {
                files.push(path);
            }
        }
        self.ui.drag_out = files;
    }

    /// An attachment downloaded (the browser's, to save or open it).
    fn download_attachment(&mut self, i: usize) {
        let name = mailcraft_engine::mime::sanitize_filename(&self.attachment_name(i));
        match self.session.attachment_bytes(i) {
            Ok(b) => self.services.download(&name, &b),
            Err(e) => self.session.notice(e.to_string(), true),
        }
    }

    pub(super) fn save_attachment(&mut self, i: usize) {
        if self.services.downloads() {
            self.download_attachment(i);
            return;
        }
        let name = self.attachment_name(i);
        if let Some(path) = self.services.save_path(&name) {
            self.run("attachment.save", json!({"index": i, "path": path.to_string_lossy()}));
        }
    }

    /// A picture of an open message saved as a file (issue #110); in the browser, downloaded.
    pub(super) fn save_picture(&mut self, key: &MessageKey, src: &str) {
        let name = self.session.picture_name(key, src);
        if self.services.downloads() {
            match self.session.picture_bytes(key, src) {
                Some(b) => self.services.download(&name, &b),
                None => self.session.notice(tl!("The picture couldn't be saved").to_string(), true),
            }
            return;
        }
        if let Some(path) = self.services.save_path(&name) {
            self.run("picture.save", json!({"key": key.to_id(), "src": src, "path": path.to_string_lossy()}));
        }
    }

    pub(super) fn open_attachment(&mut self, i: usize) {
        // A message attached to a message: in a message window of MailCraft's own, as Outlook
        // opens one (issue #434), not the system's mail app.
        if self.session.is_attached_message(i) {
            self.run("attachment.openMessage", json!({"index": i}));
            return;
        }
        // An Outlook message file too, as one opened with MailCraft is (read from a file).
        if self.session.is_attached_outlook_message(i)
            && !self.services.downloads()
            && let Some(path) = self.attachment_to_temp(i, false)
        {
            self.open_handed(&path.to_string_lossy());
            return;
        }
        if self.services.downloads() {
            self.download_attachment(i);
            return;
        }
        let name = self.attachment_name(i);
        if let Some(path) = self.attachment_to_temp(i, true)
            && let Err(e) = self.services.open_path(&path)
        {
            self.session.notice(tf!("{name} could not be opened: {error}", name = name, error = e), true);
        }
    }

    /// A file of the message being written, opened in another app as one read is (saved for it
    /// first, never when it could run a program); in the browser, downloaded.
    pub(super) fn open_compose_attachment(&mut self, i: usize) {
        let Some((id, name, data)) = self.session.compose.as_ref().and_then(|c| c.attachments.get(i).map(|a| (c.id, a.name.clone(), a.data.clone())))
        else {
            return;
        };
        let file = mailcraft_engine::mime::sanitize_filename(&name);
        if self.services.downloads() {
            self.services.download(&file, &data);
            return;
        }
        if !self.ui.has_files {
            return;
        }
        let from = Some(format!("compose:{id}#{i}:{}", data.len()));
        if let Some(path) = self.write_for_app(&file, "compose.saveAttachment", json!({"index": i, "open": true}), from, None)
            && let Err(e) = self.services.open_path(&path)
        {
            self.session.notice(tf!("{name} could not be opened: {error}", name = name, error = e), true);
        }
    }

    /// Every attachment (`None`), or some (by index), saved into a folder picked; in the
    /// browser, every one downloaded.
    pub(super) fn save_attachments(&mut self, some: Option<Vec<usize>>) {
        if some.is_none() && self.services.downloads() {
            let files: Vec<(usize, String)> = self
                .session
                .reading
                .as_ref()
                .and_then(|r| r.parsed.as_ref())
                .map(|p| p.attachments.iter().filter(|a| !a.inline).map(|a| (a.index, a.name.clone())).collect())
                .unwrap_or_default();
            // One that can't be had is said, not skipped unseen (the rest looked like all).
            for (i, name) in files {
                match self.session.attachment_bytes(i) {
                    Ok(b) => self.services.download(&mailcraft_engine::mime::sanitize_filename(&name), &b),
                    Err(e) => self.session.notice(tf!("{name} couldn't be downloaded: {error}", name = name, error = e), true),
                }
            }
            return;
        }
        let indices = match &some {
            Some(v) => json!(v),
            None => Value::Null,
        };
        if let Some(dir) = self.services.pick_folder() {
            match self.session.run("attachment.saveAll", &json!({"dir": dir.to_string_lossy(), "indices": indices})) {
                Ok(v) => {
                    let n = v.get("saved").and_then(Value::as_array).map_or(0, Vec::len);
                    let saved = if n == 1 {
                        tf!("Saved 1 attachment in {folder}", folder = dir.display())
                    } else {
                        tf!("Saved {n} attachments in {folder}", n = n, folder = dir.display())
                    };
                    self.session.notice(saved, false);
                }
                Err(e) => self.session.notice(e.to_string(), true),
            }
        }
    }

    /// A file name for the open message (its subject, made safe).
    pub(crate) fn message_file_name(&self) -> String {
        let subject = self.session.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.subject.clone()).unwrap_or_default();
        let name = mailcraft_engine::mime::title_filename(if subject.trim().is_empty() { "message" } else { &subject });
        name.chars().take(80).collect()
    }

    /// Write an attachment to a temporary file to hand to another app: dragged out (a copy, as
    /// saving), or to be opened (never a program, script or shortcut: the engine refuses).
    pub(crate) fn attachment_to_temp(&mut self, i: usize, open: bool) -> Option<PathBuf> {
        self.attachment_to_temp_in(i, open, None)
    }

    /// [`Self::attachment_to_temp`], in the numbered folder `sub` of the temporary one when given.
    fn attachment_to_temp_in(&mut self, i: usize, open: bool, sub: Option<usize>) -> Option<PathBuf> {
        if !self.ui.has_files {
            return None;
        }
        let name = mailcraft_engine::mime::sanitize_filename(&self.attachment_name(i));
        let from = self.session.reading.as_ref().map(|r| format!("{}#{i}", r.key.to_id())).filter(|_| open);
        self.write_for_app(&name, "attachment.save", json!({"index": i, "open": open}), from, sub)
    }

    /// The file `name` written by the command `id` (its `params` and the path) into the folder for
    /// files handed to other apps, or its numbered folder `sub`. `from` says what it's written
    /// from (an attachment, a note's file) when it's to be opened.
    ///
    /// One to be opened may find its name's file held by the app it was opened in before: Word
    /// keeps the file it shows, and Windows won't let it be written ("being used by another
    /// process", issue #260). When that file was written from the same thing, it's opened as it is
    /// (its app comes to it); when from another of the same name, this one goes in a numbered
    /// folder of its own.
    fn write_for_app(&mut self, name: &str, id: &str, mut params: Value, from: Option<String>, sub: Option<usize>) -> Option<PathBuf> {
        let tries: Vec<Option<usize>> =
            if from.is_some() && sub.is_none() { std::iter::once(None).chain((2..=OPEN_COPIES).map(Some)).collect() } else { vec![sub] };
        let mut first_error = None;
        for sub in tries {
            let dir = crate::scratch_dir("open").and_then(|d| match sub {
                Some(n) => std::fs::create_dir_all(d.join(n.to_string())).ok().map(|()| d.join(n.to_string())),
                None => Some(d),
            });
            let Some(dir) = dir else {
                self.session.notice(tl!("There's no folder to put the attachment in for another app"), true);
                return None;
            };
            let path = dir.join(name);
            params["path"] = json!(path.to_string_lossy());
            match self.session.run(id, &params) {
                Ok(_) => {
                    if let Some(from) = &from {
                        self.ui.opened_files.insert(path.clone(), from.clone());
                    }
                    return Some(path);
                }
                // Not written over a file that's there: one its app holds.
                Err(mailcraft_engine::CmdError::Failed(e)) if from.is_some() && path.is_file() => {
                    if self.ui.opened_files.get(&path) == from.as_ref() {
                        return Some(path);
                    }
                    first_error.get_or_insert(e);
                }
                Err(e) => {
                    first_error = Some(first_error.unwrap_or_else(|| e.to_string()));
                    break;
                }
            }
        }
        if let Some(e) = first_error {
            self.session.notice(e, true);
        }
        None
    }

    /// A note's file `index`, opened in another app (saved for it first, never when it could run
    /// a program) or saved where asked; in the browser, downloaded.
    pub(super) fn note_file(&mut self, uid: &str, index: usize, open: bool) {
        if self.services.downloads() {
            match self.session.note_file(uid, index) {
                Ok((name, b)) => self.services.download(&name, &b),
                Err(e) => self.session.notice(e.to_string(), true),
            }
            return;
        }
        let name = self
            .session
            .notes("")
            .iter()
            .find(|n| n.note.uid == uid)
            .and_then(|n| n.note.kept_files().get(index).map(|f| mailcraft_engine::mime::sanitize_filename(f.file_name())))
            .unwrap_or_else(|| "attachment".into());
        if open {
            let from = Some(format!("note:{uid}#{index}"));
            if let Some(path) = self.write_for_app(&name, "note.saveFile", json!({"uid": uid, "index": index, "open": true}), from, None)
                && let Err(e) = self.services.open_path(&path)
            {
                self.session.notice(tf!("{name} could not be opened: {error}", name = name, error = e), true);
            }
            return;
        }
        let Some(path) = self.services.save_path(&name) else { return };
        match self.session.run("note.saveFile", &json!({"uid": uid, "index": index, "path": path.to_string_lossy(), "open": false})) {
            Ok(_) => self.session.notice(tf!("Saved {path}", path = path.display()), false),
            Err(e) => self.session.notice(e.to_string(), true),
        }
    }

    pub(crate) fn attachment_name(&self, i: usize) -> String {
        self.session
            .reading
            .as_ref()
            .and_then(|r| r.parsed.as_ref())
            .and_then(|p| p.attachments.iter().find(|a| a.index == i))
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "attachment".into())
    }

    /// Every attachment of the message being read, selected (Ctrl+A in its attachments).
    pub(crate) fn select_all_attachments(&mut self) {
        let Some(r) = self.session.reading.as_ref() else { return };
        let all: Vec<usize> = r.parsed.as_ref().map(|p| p.attachments.iter().filter(|a| !a.inline).map(|a| a.index).collect()).unwrap_or_default();
        self.ui.attachment_selected = Some((r.key.clone(), all));
    }
}
