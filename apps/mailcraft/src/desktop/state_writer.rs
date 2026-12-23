//! The window's settings written on a thread of their own ([`App::keep_state`](crate::App)).
//!
//! Each write is flushed to the disk before it replaces the file (`write_atomic`): on the
//! window's thread that took 5–15 ms of a frame every few seconds, and 197 ms while the disk was
//! busy flushing a 38 GB data file. The window hands over the settings as they are now; the
//! thread writes the latest of them when they differ from what it wrote last (older ones handed
//! over meanwhile are skipped), in order. Closing waits for the last one. What AI agents did is
//! written the same way (`agents.rs`).

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use mailcraft_ui_egui::SettingsTrouble;
use serde_json::Value;

/// How often, and how far apart, settings another program holds (a backup, an antivirus) are
/// tried again as MailCraft starts.
const TRIES: u32 = 5;
const TRY_AGAIN: std::time::Duration = std::time::Duration::from_millis(100);

/// The settings in `path` as MailCraft starts, and what's wrong with them, if anything: a damaged
/// file is set aside (`ui.json.bad`), and one that's there but can't be read isn't to be written
/// over. Both were taken for a first start, and MailCraft's own settings saved over the user's.
pub(crate) fn read(path: &std::path::Path) -> (Option<Value>, Option<SettingsTrouble>) {
    let mut tried = 1;
    let bytes = loop {
        match std::fs::read(path) {
            Ok(bytes) => break bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (None, None),
            Err(_) if tried < TRIES => {
                tried += 1;
                std::thread::sleep(TRY_AGAIN);
            }
            Err(e) => {
                log::warn!("the settings couldn't be read, and are left as they are: {e}");
                return (None, Some(SettingsTrouble::NotRead { error: e.to_string() }));
            }
        }
    };
    // A byte order mark some editors save (`keymap.rs` reads past it too).
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let wrong = match serde_json::from_slice::<Value>(text) {
        Ok(v) if v.is_object() => return (Some(v), None),
        Ok(_) => "not a JSON object".to_string(),
        Err(e) => e.to_string(),
    };
    let aside = path.with_extension("json.bad");
    if let Err(e) = std::fs::rename(path, &aside) {
        log::warn!("the settings are damaged ({wrong}), and couldn't be set aside: {e}");
        return (None, Some(SettingsTrouble::NotRead { error: wrong }));
    }
    log::warn!("the settings are damaged ({wrong}): set aside as {}", aside.display());
    let file = aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    (None, Some(SettingsTrouble::Damaged { file }))
}

/// What the window hands over, and what the thread has done with it.
#[derive(Default)]
struct Next {
    /// The settings to write next (`None`: nothing new).
    state: Option<Value>,
    closing: bool,
    /// Handed over, and of them looked at by the thread (written, or the same as before).
    handed: u64,
    done: u64,
    /// The last write failed, and why; and whether that was asked for ([`StateWriter::trouble`]).
    failed: Option<String>,
    told: bool,
    /// Draws a frame, for one that failed to be said ([`StateWriter::on_trouble`]).
    wake: Option<Box<dyn Fn() + Send>>,
}

impl Next {
    /// What became of a write (`None`: nothing was written).
    fn wrote(&mut self, result: Option<Result<(), String>>) {
        match result {
            Some(Ok(())) => (self.failed, self.told) = (None, false),
            Some(Err(e)) => {
                self.failed = Some(e);
                if let Some(wake) = self.wake.as_ref().filter(|_| !self.told) {
                    wake();
                }
            }
            None => {}
        }
    }
}

#[derive(Default)]
struct Shared {
    next: Mutex<Next>,
    /// Something was handed over, or done.
    changed: Condvar,
    /// Held by a test to keep the thread from writing.
    #[cfg(test)]
    pause: Mutex<()>,
}

impl Shared {
    fn next(&self) -> std::sync::MutexGuard<'_, Next> {
        self.next.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Writes the settings to `path` on its thread (or, when there's none, as they're handed over).
pub(crate) struct StateWriter {
    path: PathBuf,
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// What was written last, when it's written here (no thread).
    written: Vec<u8>,
}

impl StateWriter {
    pub(crate) fn new(path: PathBuf) -> StateWriter {
        let shared = Arc::new(Shared::default());
        let (to, theirs) = (path.clone(), shared.clone());
        let thread = std::thread::Builder::new()
            .name("settings".into())
            .spawn(move || write_on(&to, &theirs))
            .inspect_err(|e| log::warn!("the settings will be saved on the window's thread: {e}"))
            .ok();
        StateWriter { path, shared, thread, written: Vec::new() }
    }

    /// Hand over the settings as they are now: written soon, if they changed.
    pub(crate) fn keep(&mut self, state: Value) {
        if self.thread.is_none() {
            let result = write_changed(&self.path, &state, &mut self.written);
            self.shared.next().wrote(result);
            return;
        }
        let mut next = self.shared.next();
        next.state = Some(state);
        next.handed = next.handed.saturating_add(1);
        self.shared.changed.notify_all();
    }

    /// Call `wake` when the settings can't be saved: with nothing else to draw, it wasn't said.
    pub(crate) fn on_trouble(&self, wake: impl Fn() + Send + 'static) {
        self.shared.next().wake = Some(Box::new(wake));
    }

    /// Why the settings can't be saved (a full disk, a folder that can't be written), once until
    /// they are again: changes seemed to work, and were gone at the next start.
    pub(crate) fn trouble(&self) -> Option<String> {
        let mut next = self.shared.next();
        if next.told {
            return None;
        }
        let failed = next.failed.clone()?;
        next.told = true;
        Some(failed)
    }

    /// Closing: the settings handed over last are written before this returns.
    pub(crate) fn close(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        self.shared.next().closing = true;
        self.shared.changed.notify_all();
        if thread.join().is_err() {
            log::warn!("the settings weren't saved on closing");
        }
    }

    /// Wait until what was handed over has been looked at (tests).
    #[cfg(test)]
    fn settle(&self) {
        let mut next = self.shared.next();
        while next.done < next.handed {
            next = self.shared.changed.wait(next).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for StateWriter {
    fn drop(&mut self) {
        self.close();
    }
}

/// The thread: the latest settings handed over written, until closing (the last ones first).
fn write_on(path: &std::path::Path, shared: &Shared) {
    let mut written = Vec::new();
    loop {
        let (state, handed, closing) = {
            let mut next = shared.next();
            while next.state.is_none() && !next.closing {
                next = shared.changed.wait(next).unwrap_or_else(PoisonError::into_inner);
            }
            (next.state.take(), next.handed, next.closing)
        };
        #[cfg(test)]
        drop(shared.pause.lock().unwrap_or_else(PoisonError::into_inner));
        let result = state.and_then(|state| write_changed(path, &state, &mut written));
        let mut next = shared.next();
        next.wrote(result);
        next.done = next.done.max(handed);
        shared.changed.notify_all();
        if closing && next.state.is_none() {
            return;
        }
    }
}

/// Write `state` to `path` when it isn't what was `written` last; how that went, if it was.
fn write_changed(path: &std::path::Path, state: &Value, written: &mut Vec<u8>) -> Option<Result<(), String>> {
    let bytes = serde_json::to_vec_pretty(state).ok()?;
    if bytes == *written {
        return None;
    }
    Some(match mailcraft_engine::store::write_atomic(path, &bytes) {
        Ok(()) => {
            *written = bytes;
            Ok(())
        }
        Err(e) => {
            log::warn!("not saved: {e}");
            // Why alone, not the file's path once or twice before it.
            let (why, file) = (e.to_string(), path.display().to_string());
            Err(why.rsplit(&format!("{file}: ")).next().unwrap_or(&why).to_string())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mailcraft-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Settings that don't read back are the user's all the same: damaged, they're set aside and
    /// said so; unreadable, they stay where they are. No file at all is a first start.
    #[test]
    fn settings_that_dont_read_back_are_kept() {
        let dir = folder("settings-read");
        let path = dir.join("ui.json");
        assert_eq!(read(&path), (None, None), "a first start");
        std::fs::write(&path, b"\xef\xbb\xbf{\"dark\": true}").unwrap();
        assert_eq!(read(&path), (Some(json!({"dark": true})), None), "a byte order mark is read past");
        for damaged in ["{\"dark\": tr", "", "[]"] {
            std::fs::write(&path, damaged).unwrap();
            assert_eq!(read(&path), (None, Some(SettingsTrouble::Damaged { file: "ui.json.bad".into() })), "{damaged:?}");
            assert_eq!(std::fs::read_to_string(dir.join("ui.json.bad")).unwrap(), damaged, "set aside as it was");
            assert!(!path.exists());
        }
        // There, and not to be read (a folder stands in for a file another program holds).
        std::fs::create_dir(&path).unwrap();
        assert!(matches!(read(&path), (None, Some(SettingsTrouble::NotRead { .. }))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Settings that can't be saved are said once, and again only when they fail after a save.
    #[test]
    fn settings_that_cant_be_saved_are_said_once() {
        let dir = folder("settings-unsaved");
        let path = dir.join("ui.json");
        // Nothing can be written in place of a folder with something in it.
        std::fs::create_dir_all(path.join("in the way")).unwrap();
        let mut w = StateWriter::new(path.clone());
        let woken = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let count = Arc::clone(&woken);
        w.on_trouble(move || {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        for n in 0..3 {
            w.keep(json!({ "n": n }));
            w.settle();
            let said = w.trouble();
            assert_eq!(said.is_some(), n == 0, "{n}");
            assert!(said.is_none_or(|e| !e.contains("ui.json")), "why, without the path");
        }
        assert_eq!(woken.load(std::sync::atomic::Ordering::Relaxed), 1, "a frame drawn to say it, once");
        std::fs::remove_dir_all(&path).unwrap();
        w.keep(json!({ "n": 3 }));
        w.settle();
        assert_eq!(w.trouble(), None);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(path.join("in the way")).unwrap();
        w.keep(json!({ "n": 4 }));
        w.settle();
        assert!(w.trouble().is_some(), "failing again after a save");
        w.close();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Handing the settings over never waits for the disk (the thread held, as a busy disk would):
    /// the latest of them is written once it's free, and closing writes the last ones handed over.
    #[test]
    fn settings_are_written_off_the_window() {
        let dir = std::env::temp_dir().join(format!("mailcraft-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("ui.json");
        let read = || std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let w = StateWriter::new(path.clone());
        // The thread kept from writing.
        let shared = w.shared.clone();
        let held = shared.pause.lock().unwrap_or_else(PoisonError::into_inner);
        // Handed over from another thread, as the window would: all of it while the writing is
        // held, or never (a minute: a wait for the disk fails the test, not a busy computer).
        let (handed, back) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut w = w;
            for n in 0..100 {
                w.keep(json!({ "n": n }));
            }
            let _ = handed.send(w);
        });
        let mut w = back.recv_timeout(std::time::Duration::from_secs(60)).expect("handing over waited for the disk");
        drop(held);
        w.settle();
        assert_eq!(read(), Some(json!({ "n": 99 })), "the latest");
        w.keep(json!({ "n": 100 }));
        w.close();
        assert_eq!(read(), Some(json!({ "n": 100 })), "the last, written on closing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
