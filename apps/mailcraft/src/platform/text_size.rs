//! The text size the system asks for (issue #306), under MailCraft's own Text size (File ›
//! Options › General), which scales it again: Windows' Accessibility › Text size, and on Linux
//! and the BSDs the desktop's interface font, its family and its size against the size that
//! desktop has unchanged (GNOME's times its text scaling factor; KDE's). The desktop's answers
//! come through the settings portal (`appearance.rs`). A Mac has no such setting.

#[cfg(any(test, not(target_os = "macos")))]
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mailcraft_ui_egui::theme::UiFont;

/// The scales taken: one past them is no setting a desktop makes (Windows' goes from 100 % to
/// 225 %, GNOME's factor from 0.5 to 3).
#[cfg(any(test, not(target_os = "macos")))]
const SCALES: RangeInclusive<f32> = 0.5..=3.0;
/// The interface font's size on a GNOME desktop left as it came (Cantarell 11, Adwaita Sans 11):
/// one chosen larger is text that much larger.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) const GNOME_POINTS: f32 = 11.0;
/// KDE Plasma's (Noto Sans 10).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) const KDE_POINTS: f32 = 10.0;

/// What the system asks of the window's text, shared with the thread that follows the desktop.
#[derive(Clone, Default)]
pub(crate) struct SystemText(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// The scale's `f32` bits; 0 for none said (1).
    scale: AtomicU32,
    /// The desktop's interface font, found, for the window to take.
    font: Mutex<Option<UiFont>>,
    /// The family that font is of, so the same one isn't looked for again.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    family: Mutex<Option<String>>,
    /// The window is an X11 one, whose scale has GNOME's text scaling factor in it already
    /// ([`chosen`]).
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    x11: std::sync::atomic::AtomicBool,
    /// When Windows' setting was last read: again two seconds on at most.
    #[cfg(windows)]
    read_at: Mutex<Option<std::time::Instant>>,
}

impl SystemText {
    /// How much larger text is to be: 1 for none said.
    pub(crate) fn scale(&self) -> f32 {
        match self.0.scale.load(Ordering::Relaxed) {
            0 => 1.0,
            bits => f32::from_bits(bits),
        }
    }

    /// The scale, as the system said it (`None`, or one out of range: as it comes). Whether it
    /// changed. (A Mac has no system text size: nothing sets it there.)
    #[cfg(any(test, not(target_os = "macos")))]
    pub(crate) fn set_scale(&self, scale: Option<f32>) -> bool {
        let bits = scale.filter(|s| SCALES.contains(s) && (s - 1.0).abs() > f32::EPSILON).map_or(0, f32::to_bits);
        self.0.scale.swap(bits, Ordering::Relaxed) != bits
    }

    /// The desktop's interface font family, as it said it: looked for with `find` unless it's the
    /// one found already. Whether one was found for the window to take.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    pub(crate) fn set_family(&self, family: &str, find: impl FnOnce(&str) -> Option<UiFont>) -> bool {
        let mut known = self.0.family.lock().unwrap_or_else(PoisonError::into_inner);
        if known.as_deref() == Some(family) {
            return false;
        }
        *known = Some(family.to_string());
        let Some(font) = find(family) else {
            log::info!("interface font: the desktop's {family} isn't one MailCraft can draw in; its own is kept");
            return false;
        };
        *self.0.font.lock().unwrap_or_else(PoisonError::into_inner) = Some(font);
        true
    }

    /// The window is drawn through X11 (`display.rs`): set before the desktop is followed.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    pub(crate) fn drawn_through_x11(&self, x11: bool) {
        self.0.x11.store(x11, Ordering::Relaxed);
    }

    /// Whether the window is drawn through X11.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    pub(crate) fn x11(&self) -> bool {
        self.0.x11.load(Ordering::Relaxed)
    }

    /// The desktop's interface font, once found, for the window to draw in from now on.
    pub(crate) fn take_font(&self) -> Option<UiFont> {
        self.0.font.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Windows' Text size, read again unless it was a moment ago (it's asked each frame: a
    /// change in Settings is followed while MailCraft runs).
    #[cfg(windows)]
    pub(crate) fn read_windows(&self) {
        {
            let mut at = self.0.read_at.lock().unwrap_or_else(PoisonError::into_inner);
            if at.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
                return;
            }
            *at = Some(std::time::Instant::now());
        }
        let percent = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Accessibility").and_then(|k| k.get_u32("TextScaleFactor")).ok();
        self.set_scale(from_windows(percent));
    }
}

/// Windows' Text size, kept as a percent (`TextScaleFactor`, 100 to 225; missing until it's
/// changed).
#[cfg(any(test, windows))]
pub(crate) fn from_windows(percent: Option<u32>) -> Option<f32> {
    percent.filter(|p| (100..=225).contains(p)).map(|p| p as f32 / 100.0)
}

/// GNOME's interface font, a Pango description: its family, any style words, then its size in
/// points (`Cantarell 11`, `Noto Sans Bold 10`). The family and the size; `None` for one without
/// a size.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) fn pango_font(description: &str) -> Option<(String, f32)> {
    const STYLES: [&str; 14] = [
        "Thin",
        "Light",
        "Book",
        "Regular",
        "Medium",
        "Semi-Bold",
        "SemiBold",
        "Bold",
        "Heavy",
        "Black",
        "Italic",
        "Oblique",
        "Condensed",
        "Expanded",
    ];
    let (rest, size) = description.trim().rsplit_once(' ')?;
    let size: f32 = size.trim_end_matches("px").parse().ok().filter(|s: &f32| s.is_finite() && *s > 0.0)?;
    let mut words: Vec<&str> = rest.split_whitespace().collect();
    while words.len() > 1 && words.last().is_some_and(|w| STYLES.iter().any(|s| s.eq_ignore_ascii_case(w))) {
        words.pop();
    }
    let family = words.join(" ").trim_end_matches(',').to_string();
    (!family.is_empty()).then_some((family, size))
}

/// KDE's general font, as `kdeglobals` keeps it: `Noto Sans,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1`
/// (its family, then its size in points).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) fn kde_font(value: &str) -> Option<(String, f32)> {
    let mut fields = value.split(',');
    let family = fields.next()?.trim();
    let size: f32 = fields.next()?.trim().parse().ok().filter(|s: &f32| s.is_finite() && *s > 0.0)?;
    (!family.is_empty()).then(|| (family.to_string(), size))
}

/// KDE's general font from its `kdeglobals` file's text, `[General]`'s `font`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) fn kdeglobals_font(text: &str) -> Option<(String, f32)> {
    let mut general = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            general = line == "[General]";
        } else if general && let Some(value) = line.strip_prefix("font=") {
            return kde_font(value);
        }
    }
    None
}

/// The desktop's interface font family and text scale, from what it said (`None` where it said
/// nothing): KDE's font against KDE's own size; else GNOME's against GNOME's, times its text
/// scaling factor, but in an X11 window (`x11`): GNOME's and Cinnamon's settings daemons put the
/// factor in `Xft.dpi`, which winit makes an X11 window's scale of, so the text was made larger
/// twice (issue #287: magnified on Linux Mint's Cinnamon, right at 80 to 90 %).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) fn chosen(gnome_font: Option<&str>, factor: Option<f64>, kde: Option<&str>, x11: bool) -> (Option<String>, Option<f32>) {
    let (font, base) = match kde.and_then(kde_font) {
        Some(font) => (Some(font), KDE_POINTS),
        None => (gnome_font.and_then(pango_font), GNOME_POINTS),
    };
    let factor = factor.filter(|f| f.is_finite() && !x11).map_or(1.0, |f| f as f32);
    let scale = font.as_ref().map_or(1.0, |(_, points)| points / base) * factor;
    (font.map(|(family, _)| family), Some(scale))
}

#[cfg(test)]
mod tests;
