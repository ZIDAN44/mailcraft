//! The title bars Windows draws on MailCraft's windows of their own (a message, one being
//! written, an event), in MailCraft's light or dark (issue #561).
//!
//! winit opens a window in the system's light or dark and sets MailCraft's over it by a call of
//! Windows' it found (`WCA_USEDARKMODECOLORS`), which leaves what's already drawn as it was: on
//! some computers a message opened with a black bar on a light MailCraft, its buttons black on
//! it, until the window was left and come back to. Said here as Windows documents it, and the
//! frame drawn again once the window shows.

use winsafe::{HWND, HwndPlace, POINT, SIZE, co};

/// The windows told, with what each was told last.
#[derive(Default)]
pub(crate) struct TitleBars {
    told: Vec<(isize, Told)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Told {
    dark: bool,
    /// It was on the screen by then: one told before it was is told again once it is.
    shown: bool,
}

impl TitleBars {
    /// Every window of this thread's with a title bar of the system's, in light or dark. Cheap
    /// enough for each frame: a window told already is left alone.
    pub(crate) fn follow(&mut self, dark: bool) {
        let mut open = Vec::new();
        // An error is only no window at all.
        let _ = winsafe::EnumThreadWindows(winsafe::GetCurrentThreadId(), |hwnd| {
            if has_title_bar(&hwnd) {
                open.push(hwnd);
            }
            true
        });
        self.told.retain(|(at, _)| open.iter().any(|h| h.ptr() as isize == *at));
        for hwnd in open {
            let (at, now) = (hwnd.ptr() as isize, Told { dark, shown: hwnd.IsWindowVisible() });
            let was = self.told.iter_mut().find(|(a, _)| *a == at);
            if !due(was.as_ref().map(|(_, t)| *t), now) {
                continue;
            }
            match was {
                Some((_, t)) => *t = now,
                None => self.told.push((at, now)),
            }
            tell(&hwnd, now);
        }
    }
}

/// Whether a window told `was` is told `now`.
fn due(was: Option<Told>, now: Told) -> bool {
    was.is_none_or(|w| w.dark != now.dark || (now.shown && !w.shown))
}

/// Whether Windows draws a title bar on it: what's MailCraft's starts well below its top. (The
/// main window has a caption's style too, and none drawn; so have the unseen windows winit and
/// the tray keep.)
fn has_title_bar(hwnd: &HWND) -> bool {
    if !hwnd.style().has(co::WS::CAPTION) {
        return false;
    }
    let (Ok(window), Ok(inside)) = (hwnd.GetWindowRect(), hwnd.ClientToScreen(POINT::new())) else { return false };
    // A title bar is about 30 pixels at 100 %, the resize border of a maximized window about 8.
    i64::from(inside.y) - i64::from(window.top) > i64::from(hwnd.GetDpiForWindow()) * 20 / 96
}

fn tell(hwnd: &HWND, now: Told) {
    // Windows 10 before 2004 doesn't know it: the bar is as winit left it.
    if hwnd.DwmSetWindowAttribute(winsafe::DwmAttr::UseImmersiveDarkMode(now.dark)).is_err() || !now.shown {
        return;
    }
    let same = co::SWP::NOMOVE | co::SWP::NOSIZE | co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::NOOWNERZORDER;
    let _ = hwnd.SetWindowPos(HwndPlace::None, POINT::new(), SIZE::new(), co::SWP::FRAMECHANGED | same);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told when it opens, again once it's on the screen (what was said before that is what some
    /// computers didn't draw, #561), and when MailCraft goes light or dark; never each frame.
    #[test]
    fn a_window_is_told_once_it_shows_and_when_the_theme_changes() {
        let t = |dark, shown| Told { dark, shown };
        assert!(due(None, t(false, false)), "opening");
        assert!(!due(Some(t(false, false)), t(false, false)));
        assert!(due(Some(t(false, false)), t(false, true)), "on the screen now");
        assert!(!due(Some(t(false, true)), t(false, true)), "each frame after");
        assert!(due(Some(t(false, true)), t(true, true)), "dark chosen");
        assert!(!due(Some(t(true, true)), t(true, false)), "hidden (minimized to the tray)");
    }
}
