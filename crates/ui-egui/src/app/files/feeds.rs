//! News feeds (issue #543) to a file and back (OPML), the files their items come with, and what
//! one just added asks. In the browser, which has no paths, a list is a download, and a file of an
//! item is opened where it is on the web.

use crate::*;
use mailcraft_engine::CmdResult;
use mailcraft_engine::mime::feed::file_name;

const FEEDS: &str = "MailCraft feeds.opml";
/// Files of one name opened from different items at once: each in a folder of its own.
const COPIES: usize = 9;

impl MailApp {
    /// The feed just added (or signed in to) that waits for the user, asked about.
    pub(crate) fn ask_about_feed(&mut self) {
        if let Some(id) = self.session.take_feed_waiting() {
            self.ui.dialog = self.session.feeds().iter().find(|f| f.id == id).and_then(|f| Dialog::for_waiting_feed(&self.session, f));
        }
    }

    pub(crate) fn export_feeds(&mut self) {
        let said = if self.services.downloads() {
            self.session.feeds_file().map(|(list, n)| {
                self.services.download(FEEDS, list.as_bytes());
                (n as u64, FEEDS.to_string())
            })
        } else if let Some(path) = self.services.save_path(FEEDS) {
            let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            self.session
                .run("feed.export", &json!({"path": path.to_string_lossy()}))
                .map(|v| (v.get("feeds").and_then(Value::as_u64).unwrap_or(0), file))
        } else {
            return;
        };
        match said {
            Ok((n, file)) => self.session.notice(tf!("Feeds saved in {file}: {n}", n = n, file = file), false),
            Err(e) => self.session.notice(e.to_string(), true),
        }
    }

    pub(crate) fn import_feeds(&mut self) {
        // As the rules: the browser's picker answers later ([`MailApp::feeds_picked`]).
        if self.services.pick_later(&crate::Picked::Feeds) {
            return;
        }
        if let Some(path) = self.services.pick_feeds_file() {
            let r = self.session.run("feed.import", &json!({"path": path.to_string_lossy()}));
            self.feeds_imported(r);
        }
    }

    /// A list of feeds the browser's picker handed over.
    pub(crate) fn feeds_picked(&mut self, data: &[u8]) {
        let r = self.session.import_feeds(data);
        self.feeds_imported(r);
    }

    fn feeds_imported(&mut self, r: CmdResult) {
        match r {
            Ok(v) => {
                let n = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
                let mut said = vec![tf!("Feeds added: {n}", n = n("added"))];
                if n("already") > 0 {
                    said.push(tf!("Followed already: {n}", n = n("already")));
                }
                if n("leftOut") > 0 {
                    said.push(tf!("Left out: {n}", n = n("leftOut")));
                }
                self.ui.backstage = None;
                self.session.notice(said.join(" · "), n("leftOut") > 0);
            }
            Err(e) => self.session.notice(e.to_string(), true),
        }
    }

    /// File `index` the item `key` comes with, downloaded: to open it (`open`), or where the user
    /// picks.
    pub(crate) fn feed_file(&mut self, key: &MessageKey, index: usize, open: bool) {
        let Some(file) = self.session.feed_files(key).into_iter().nth(index) else { return };
        if self.services.downloads() {
            if let Err(e) = self.services.open_url(&file.url) {
                self.session.notice(tf!("The link couldn't be opened: {error}", error = e), true);
            }
            return;
        }
        let name = file_name(&file);
        let path = if open {
            match self.place_to_open(&name, &file.url) {
                Some(Ok(path)) => path,
                // Downloaded before, and opened then: opened again.
                Some(Err(there)) => return self.open_feed_file(&there),
                None => return self.session.notice(tl!("There's no folder to put the attachment in for another app"), true),
            }
        } else {
            match self.services.save_path(&name) {
                Some(path) => path,
                None => return,
            }
        };
        let params = json!({"key": key.to_id(), "index": index, "path": path.to_string_lossy(), "open": open});
        if let Err(e) = self.session.run("feed.saveFile", &params) {
            self.session.notice(e.to_string(), true);
        }
    }

    /// Where a file from `url` called `name` is put to be opened, never over another's: `Err` for
    /// the file itself, when it's there already.
    fn place_to_open(&self, name: &str, url: &str) -> Option<Result<PathBuf, PathBuf>> {
        let dir = crate::scratch_dir("open")?;
        let from = opened_from(url);
        for n in 1..=COPIES {
            let dir = if n == 1 { dir.clone() } else { dir.join(n.to_string()) };
            let path = dir.join(name);
            if path.is_file() {
                if self.ui.opened_files.get(&path) == Some(&from) {
                    return Some(Err(path));
                }
                continue;
            }
            if self.session.feed_downloads().iter().any(|d| std::path::Path::new(&d.path) == path && d.url != url) {
                continue;
            }
            std::fs::create_dir_all(&dir).ok()?;
            return Some(Ok(path));
        }
        None
    }

    fn open_feed_file(&mut self, path: &std::path::Path) {
        if let Err(e) = self.services.open_path(path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            self.session.notice(tf!("{name} could not be opened: {error}", name = name, error = e), true);
        }
    }

    /// The files downloaded since the last frame: those asked for to open are opened, the others
    /// said.
    pub(crate) fn feed_files_came(&mut self) {
        while let Some(d) = self.session.take_feed_file() {
            let path = PathBuf::from(&d.path);
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            match &d.end {
                Some(Err(e)) => self.session.notice(tf!("{name} couldn't be downloaded: {error}", name = name, error = crate::i18n::error(e)), true),
                _ if d.open => {
                    self.ui.opened_files.insert(path.clone(), opened_from(&d.url));
                    self.open_feed_file(&path);
                }
                _ => self.session.notice(tf!("Downloaded {name}", name = name), false),
            }
        }
    }
}

/// What a file to open was made from, as [`UiState::opened_files`] keeps it.
fn opened_from(url: &str) -> String {
    format!("feed file {url}")
}
