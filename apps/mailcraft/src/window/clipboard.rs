//! The clipboard and MailCraft's own keys on the window's input.

use std::path::PathBuf;
use std::sync::Arc;
#[cfg(not(target_os = "macos"))]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(not(target_os = "macos"))]
use std::time::{Duration, Instant};

#[cfg(all(unix, not(target_os = "macos")))]
mod offered;

/// Runs MailCraft's own keys on each window's input: Cut, Copy and Paste
/// ([`mailcraft_ui_egui::clipboard_keys`]); on Windows, Alt+numpad character codes
/// ([`mailcraft_ui_egui::alt_codes`]); on a Mac, the menu bar's Edit items picked for the window
/// as their keys (before Cut, Copy and Paste's are run), and Control-click as the right-click
/// ([`mailcraft_ui_egui::control_click`]).
pub(crate) struct ClipboardKeys;

impl eframe::ViewportHooks for ClipboardKeys {
    /// No one-pixel offset of the window's contents: see `desktop/window_frame.rs`.
    #[cfg(windows)]
    fn window_created(&self, _viewport: egui::ViewportId, window: &winit::window::Window) {
        use winit::platform::windows::WindowExtWindows as _;
        window.set_undecorated_shadow(false);
    }

    fn raw_input(&self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        #[cfg(windows)]
        mailcraft_ui_egui::alt_codes(ctx, raw_input);
        #[cfg(target_os = "macos")]
        crate::platform::apple_events::feed(raw_input);
        mailcraft_ui_egui::clipboard_keys(ctx, raw_input, &mut SystemClipboard);
        mailcraft_ui_egui::control_click(ctx, raw_input, cfg!(target_os = "macos"));
    }
}

/// The system clipboard, read as egui-winit reads it for a paste: its text, else its picture.
struct SystemClipboard;

impl mailcraft_ui_egui::ClipboardRead for SystemClipboard {
    fn files(&mut self) -> Vec<PathBuf> {
        clipboard_files()
    }

    fn paste(&mut self) -> Option<egui::Event> {
        if may_hold(Kind::Text)
            && let Some(text) = read_clipboard(|c| c.get_text())
        {
            let text = text.replace("\r\n", "\n");
            return (!text.is_empty()).then_some(egui::Event::Paste(text));
        }
        let img = read_clipboard(arboard::Clipboard::get_image)?;
        // Its size and its bytes must agree (egui stops on a mismatch).
        if img.width.checked_mul(img.height).and_then(|n| n.checked_mul(4)) != Some(img.bytes.len()) {
            return None;
        }
        let image = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.bytes);
        Some(egui::Event::PasteImage(Arc::new(image)))
    }
}

/// A kind of content a paste reads besides a picture.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Files,
    Text,
    /// Windows' HTML is read as the program wrote it (`windows_html`).
    #[cfg(not(windows))]
    Html,
}

/// Whether the clipboard may hold `kind`: on Linux and the BSDs, what its owner offers, asked
/// first (`clipboard/offered.rs`: a request for what isn't there could spoil the picture's read);
/// elsewhere it's read to see.
#[cfg(all(unix, not(target_os = "macos")))]
fn may_hold(kind: Kind) -> bool {
    // Nothing more is asked of an app that hasn't answered yet.
    UNANSWERED.load(Ordering::Acquire) == 0 && offered::may_hold(kind)
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn may_hold(_: Kind) -> bool {
    true
}

/// How long a clipboard read may wait on the app that copied (not on a Mac).
#[cfg(not(target_os = "macos"))]
const CLIPBOARD_WAIT: Duration = Duration::from_secs(2);

/// How long a clipboard another program has open is tried for (Windows: a clipboard manager, a
/// remote desktop); arboard gives up after a few tens of milliseconds, and the paste did nothing.
#[cfg(not(target_os = "macos"))]
const OCCUPIED_WAIT: Duration = Duration::from_millis(500);

/// The clipboard reads still waiting on the app that copied.
#[cfg(not(target_os = "macos"))]
static UNANSWERED: AtomicUsize = AtomicUsize::new(0);

/// Read the clipboard on a thread of its own, given up after [`CLIPBOARD_WAIT`]: a Wayland or X11
/// read waits on the app that copied, with no time limit of its own, and so does Windows' for what
/// an app hands over only when asked, so an app that hangs would hang MailCraft's window too
/// (FigCraft found).
#[cfg(not(target_os = "macos"))]
pub(crate) fn read_clipboard<T: Send + 'static>(read: fn(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Option<T> {
    within(CLIPBOARD_WAIT, &UNANSWERED, move || {
        let until = Instant::now() + OCCUPIED_WAIT;
        loop {
            match arboard::Clipboard::new().and_then(|mut c| read(&mut c)) {
                Err(arboard::Error::ClipboardOccupied) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
                got => return got.ok(),
            }
        }
    })
}

/// What `read` gets on a thread of its own, if within `wait`. While one that wasn't is still
/// `unanswered`, the next give up at once: a paste asks for files, text and a picture in turn, and
/// each waited on the same stuck app, as did every Ctrl+V after it (PhotoCraft found).
#[cfg(not(target_os = "macos"))]
fn within<T: Send + 'static>(wait: Duration, unanswered: &'static AtomicUsize, read: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    /// A read under way, until it ends (or never starts).
    struct Waiting(&'static AtomicUsize);
    impl Drop for Waiting {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    if unanswered.load(Ordering::Acquire) > 0 {
        return None;
    }
    unanswered.fetch_add(1, Ordering::AcqRel);
    let waiting = Waiting(unanswered);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let got = read();
            // Over before it's answered: the read after it isn't turned away.
            drop(waiting);
            let _ = tx.send(got);
        })
        .ok()?;
    rx.recv_timeout(wait).ok().flatten()
}

/// HTML on the clipboard: what was copied with its look (`None`: none, or nothing in it).
pub(crate) fn clipboard_html() -> Option<String> {
    #[cfg(windows)]
    let html = within(CLIPBOARD_WAIT, &UNANSWERED, windows_html);
    #[cfg(not(windows))]
    let html = if may_hold(Kind::Html) { read_clipboard(|c| c.get().html()) } else { None };
    html.filter(|h| !h.trim().is_empty())
}

/// Windows' "HTML Format" as the program that copied wrote it, read
/// ([`mailcraft_engine::mime::windows_clipboard_html`]) for what was copied: arboard reads its
/// fragment alone, and cells copied in Excel lost the table they're in (issue #268).
#[cfg(windows)]
fn windows_html() -> Option<String> {
    let format = clipboard_win::register_format("HTML Format")?;
    let raw: Vec<u8> = clipboard_win::get_clipboard(clipboard_win::formats::RawData(format.get())).ok()?;
    mailcraft_engine::mime::windows_clipboard_html(&raw)
}

/// Files copied in a file manager. PCManFM ends its list with a NUL byte, which stayed on the
/// last file's name: of two files copied, one was pasted (issue #10).
pub(crate) fn clipboard_files() -> Vec<PathBuf> {
    if !may_hold(Kind::Files) {
        return Vec::new();
    }
    let files = read_clipboard(|c| c.get().file_list()).unwrap_or_default();
    let nul = char::from(0);
    files.into_iter().map(|p| p.to_str().filter(|s| s.ends_with(nul)).map_or(p.clone(), |s| PathBuf::from(s.trim_end_matches(nul)))).collect()
}

/// Read the clipboard (a Mac's, on the window's thread).
#[cfg(target_os = "macos")]
pub(crate) fn read_clipboard<T>(read: fn(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> Option<T> {
    arboard::Clipboard::new().and_then(|mut c| read(&mut c)).ok()
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests;
