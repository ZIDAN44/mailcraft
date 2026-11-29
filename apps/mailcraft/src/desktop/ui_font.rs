//! The interface's font: the system's own UI typeface, read from where the system keeps it (never
//! bundled), with a Semibold for the interface's emphasis as Windows' and Apple's guidelines have
//! it (a premium look: one UI face, Regular and Semibold, no Bold in the interface).
//!
//! - Windows 11: Segoe UI Variable, one variable font drawn at each weight; Windows 10: Segoe UI's
//!   Regular, Semibold and Bold files.
//! - macOS: the system font (SF), a variable font; Arial where it can't be read.
//! - Linux and the BSDs: Noto Sans with its SemiBold; DejaVu Sans, which has none, after it.
//!
//! PDFs keep embedding the static faces they always have (`system_fonts`). Arabic and Hebrew,
//! which Segoe UI Variable, SF and Noto Sans haven't, come from another of the system's fonts,
//! its Regular and its Bold ([`rtl_font`]).

use std::path::{Path, PathBuf};

use mailcraft_ui_egui::theme::{RtlFont, UiFont};

/// The weights a variable UI font is drawn at: Regular, Semibold and Bold (its `wght` axis).
const WEIGHTS: [f32; 3] = [400.0, 600.0, 700.0];

/// The size, in points, the Mac's system font's letters are drawn for (its `opsz` axis): the
/// interface's text.
const MAC_OPTICAL_SIZE: f32 = 13.0;

/// The systems whose fonts are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Windows,
    Mac,
    Other,
}

impl System {
    pub(crate) fn this() -> System {
        if cfg!(target_os = "windows") {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::Mac
        } else {
            System::Other
        }
    }
}

/// The interface's font on this computer.
pub(crate) fn ui_font() -> UiFont {
    let windows = super::windows_fonts_dir();
    choose(System::this(), &windows, &|path| super::fonts::first_readable([(path.to_path_buf(), 0)]).map(|(bytes, _)| bytes))
}

/// The font for `system`, its files read with `read` (`None`: missing or not a font egui reads);
/// `windows` is Windows' font folder.
pub(crate) fn choose(system: System, windows: &Path, read: &dyn Fn(&Path) -> Option<Vec<u8>>) -> UiFont {
    // With a static Bold face beside it, for pictures of PDF pages (they don't vary a weight).
    let variable = |path: PathBuf, opsz: Option<f32>, bold: &Path| {
        read(&path).map(|bytes| UiFont { regular: Some(bytes), bold: read(bold), weights: Some(WEIGHTS), opsz, ..UiFont::default() })
    };
    let faces = |files: [&Path; 3]| {
        let [regular, semibold, bold] = files.map(read);
        regular.map(|r| UiFont { regular: Some(r), semibold, bold, ..UiFont::default() })
    };
    let found = match system {
        System::Windows => variable(windows.join("SegUIVar.ttf"), None, &windows.join("segoeuib.ttf"))
            .or_else(|| faces([&windows.join("segoeui.ttf"), &windows.join("seguisb.ttf"), &windows.join("segoeuib.ttf")])),
        // At the interface's size (its optical-size axis): left at its default, a larger size's,
        // SF's small letters were drawn squeezed together (seen on macOS 26).
        System::Mac => variable(
            PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
            Some(MAC_OPTICAL_SIZE),
            Path::new("/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
        )
        .or_else(|| {
            faces([
                Path::new("/System/Library/Fonts/Supplemental/Arial.ttf"),
                Path::new("/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
                Path::new("/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
            ])
        }),
        System::Other => ["/usr/share/fonts/truetype/noto", "/usr/share/fonts/noto", "/usr/share/fonts/google-noto"]
            .iter()
            .map(Path::new)
            .find_map(|dir| faces([&dir.join("NotoSans-Regular.ttf"), &dir.join("NotoSans-SemiBold.ttf"), &dir.join("NotoSans-Bold.ttf")]))
            .or_else(|| {
                let dir = Path::new("/usr/share/fonts/truetype/dejavu");
                faces([&dir.join("DejaVuSans.ttf"), &dir.join("DejaVuSans-Bold.ttf"), &dir.join("DejaVuSans-Bold.ttf")])
            }),
    };
    found.unwrap_or_default()
}

/// The font for Arabic and Hebrew on this computer, for when the interface's hasn't them.
pub(crate) fn rtl_font() -> Option<RtlFont> {
    let windows = super::windows_fonts_dir();
    choose_rtl(System::this(), &windows, &|path| super::fonts::first_readable([(path.to_path_buf(), 0)]).map(|(bytes, _)| bytes))
}

/// The first of `system`'s fonts with Arabic and Hebrew (both first) whose Regular can be read,
/// with that font's own Bold beside it: the interface's Semibold and Bold draw those letters with
/// it (a Bold of another font would change their look within a word).
pub(crate) fn choose_rtl(system: System, windows: &Path, read: &dyn Fn(&Path) -> Option<Vec<u8>>) -> Option<RtlFont> {
    let pairs: Vec<(PathBuf, PathBuf)> = match system {
        System::Windows => {
            [("tahoma.ttf", "tahomabd.ttf"), ("arial.ttf", "arialbd.ttf")].iter().map(|(r, b)| (windows.join(r), windows.join(b))).collect()
        }
        System::Mac => [
            ("/System/Library/Fonts/Supplemental/Arial.ttf", "/System/Library/Fonts/Supplemental/Arial Bold.ttf"),
            ("/Library/Fonts/Arial.ttf", "/Library/Fonts/Arial Bold.ttf"),
            ("/System/Library/Fonts/Supplemental/Tahoma.ttf", "/System/Library/Fonts/Supplemental/Tahoma Bold.ttf"),
        ]
        .iter()
        .map(|(r, b)| (PathBuf::from(r), PathBuf::from(b)))
        .collect(),
        System::Other => {
            let dejavu = ["/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/dejavu", "/usr/share/fonts/TTF"]
                .map(|d| (Path::new(d).join("DejaVuSans.ttf"), Path::new(d).join("DejaVuSans-Bold.ttf")));
            let noto = ["/usr/share/fonts/truetype/noto", "/usr/share/fonts/noto"]
                .map(|d| (Path::new(d).join("NotoSansArabic-Regular.ttf"), Path::new(d).join("NotoSansArabic-Bold.ttf")));
            dejavu.into_iter().chain(noto).collect()
        }
    };
    pairs.iter().find_map(|(regular, bold)| read(regular).map(|regular| RtlFont { regular, bold: read(bold) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files a computer has, each read as its own name's bytes.
    fn computer(files: &'static [&'static str]) -> impl Fn(&Path) -> Option<Vec<u8>> {
        move |p: &Path| {
            let name = p.to_string_lossy().replace('\\', "/");
            files.iter().find(|f| name.ends_with(*f)).map(|f| f.as_bytes().to_vec())
        }
    }

    fn named(f: &Option<Vec<u8>>) -> Option<&str> {
        f.as_deref().and_then(|b| std::str::from_utf8(b).ok())
    }

    /// Windows 11's Segoe UI Variable at three weights; Windows 10's Segoe UI files with their
    /// Semibold; nothing found, egui's own (all `None`).
    #[test]
    fn windows_draws_in_segoe_ui_with_a_semibold() {
        let dir = Path::new("C:/Windows/Fonts");
        let eleven = choose(System::Windows, dir, &computer(&["SegUIVar.ttf", "segoeui.ttf", "seguisb.ttf", "segoeuib.ttf"]));
        assert_eq!((named(&eleven.regular), eleven.weights, named(&eleven.bold)), (Some("SegUIVar.ttf"), Some(WEIGHTS), Some("segoeuib.ttf")));
        let ten = choose(System::Windows, dir, &computer(&["segoeui.ttf", "seguisb.ttf", "segoeuib.ttf"]));
        assert_eq!(
            (named(&ten.regular), named(&ten.semibold), named(&ten.bold), ten.weights),
            (Some("segoeui.ttf"), Some("seguisb.ttf"), Some("segoeuib.ttf"), None)
        );
        assert_eq!(choose(System::Windows, dir, &computer(&[])), UiFont::default());
    }

    /// A Mac draws in its system font, a variable one, at the interface's optical size; Arial
    /// where that can't be read.
    #[test]
    fn a_mac_draws_in_its_system_font() {
        let mac = choose(System::Mac, Path::new(""), &computer(&["SFNS.ttf", "Arial.ttf", "Arial Bold.ttf"]));
        assert_eq!((named(&mac.regular), mac.weights, mac.opsz), (Some("SFNS.ttf"), Some(WEIGHTS), Some(MAC_OPTICAL_SIZE)));
        let old = choose(System::Mac, Path::new(""), &computer(&["Arial.ttf", "Arial Bold.ttf"]));
        assert_eq!((named(&old.regular), named(&old.bold)), (Some("Arial.ttf"), Some("Arial Bold.ttf")));
    }

    /// Arabic and Hebrew's font comes with its own Bold (Tahoma's on Windows 11, Arial's on a Mac,
    /// DejaVu Sans's on Linux), for the interface's bold text; one whose Bold is missing still
    /// gives its Regular, and none is found on a computer with none of them.
    #[test]
    fn arabic_and_hebrew_come_with_their_bold() {
        let dir = Path::new("C:/Windows/Fonts");
        let windows = choose_rtl(System::Windows, dir, &computer(&["tahoma.ttf", "tahomabd.ttf", "arial.ttf", "arialbd.ttf"]));
        assert_eq!(
            windows.as_ref().map(|f| (named(&Some(f.regular.clone())).map(str::to_string), named(&f.bold).map(str::to_string))),
            Some((Some("tahoma.ttf".into()), Some("tahomabd.ttf".into())))
        );
        let no_bold = choose_rtl(System::Windows, dir, &computer(&["tahoma.ttf", "arialbd.ttf"])).unwrap();
        assert_eq!((named(&Some(no_bold.regular)), no_bold.bold), (Some("tahoma.ttf"), None), "never another font's Bold");
        let mac = choose_rtl(System::Mac, Path::new(""), &computer(&["Supplemental/Arial.ttf", "Supplemental/Arial Bold.ttf"])).unwrap();
        assert_eq!(named(&mac.bold), Some("Supplemental/Arial Bold.ttf"));
        let linux = choose_rtl(System::Other, Path::new(""), &computer(&["dejavu/DejaVuSans.ttf", "dejavu/DejaVuSans-Bold.ttf"])).unwrap();
        assert_eq!(named(&linux.bold), Some("dejavu/DejaVuSans-Bold.ttf"));
        assert_eq!(choose_rtl(System::Windows, dir, &computer(&[])), None);
    }

    /// Linux: Noto Sans with its SemiBold, wherever the distribution keeps it; DejaVu Sans, which
    /// has none (its Bold is the emphasis), after it.
    #[test]
    fn linux_draws_in_noto_sans_with_its_semibold() {
        let fedora = choose(
            System::Other,
            Path::new(""),
            &computer(&["google-noto/NotoSans-Regular.ttf", "google-noto/NotoSans-SemiBold.ttf", "google-noto/NotoSans-Bold.ttf"]),
        );
        assert_eq!(named(&fedora.semibold), Some("google-noto/NotoSans-SemiBold.ttf"));
        let dejavu = choose(System::Other, Path::new(""), &computer(&["dejavu/DejaVuSans.ttf", "dejavu/DejaVuSans-Bold.ttf"]));
        assert_eq!((named(&dejavu.regular), named(&dejavu.semibold)), (Some("dejavu/DejaVuSans.ttf"), Some("dejavu/DejaVuSans-Bold.ttf")));
    }
}
