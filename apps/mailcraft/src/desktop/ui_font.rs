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

/// What fontconfig answered for a pattern: the family it found (another than the one asked for,
/// when that's missing), its file, the face in it, and whether it's a variable font.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Matched {
    pub(crate) family: String,
    pub(crate) file: PathBuf,
    pub(crate) index: u32,
    pub(crate) variable: bool,
}

/// The interface font family the desktop chose (Linux and the BSDs, issue #306), as fontconfig
/// finds it: its Regular, Semibold and Bold, or one variable file at each weight. `None` when the
/// family isn't installed (fontconfig answers with another, which isn't taken) or egui can't read
/// it: the window keeps the font it has. None elsewhere, where the system's font is fixed.
pub(crate) fn desktop_family(family: &str) -> Option<UiFont> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let read = |path: &Path| super::fonts::first_readable([(path.to_path_buf(), 0)]).map(|(bytes, _)| bytes);
        family_faces(family, &fc_match, &read)
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = family;
        None
    }
}

/// [`desktop_family`] with fontconfig asked through `matched` and files read with `read`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
pub(crate) fn family_faces(family: &str, matched: &dyn Fn(&str) -> Option<Matched>, read: &dyn Fn(&Path) -> Option<Vec<u8>>) -> Option<UiFont> {
    // Its name as a fontconfig pattern: `-`, `:` and `,` mean something there.
    let name: String = family.chars().flat_map(|c| if matches!(c, '\\' | '-' | ':' | ',') { vec!['\\', c] } else { vec![c] }).collect();
    // Only that family's own faces, the first in their file (a collection's others aren't drawn).
    let ours = |m: &Matched| m.family.eq_ignore_ascii_case(family);
    let face = |style: &str| matched(&format!("{name}{style}")).filter(|m| ours(m) && m.index == 0);
    let regular = face("")?;
    // A variable font: answered as one, or as its named faces in its one file (the Bold one
    // numbered in the index's high bits, as Ubuntu 24.04's Ubuntu is, #397).
    let named_bold = matched(&format!("{name}:bold")).is_some_and(|m| ours(&m) && m.file == regular.file && m.index >> 16 != 0);
    if regular.variable || named_bold {
        let bytes = read(&regular.file)?;
        return Some(UiFont { regular: Some(bytes.clone()), bold: Some(bytes), weights: Some(WEIGHTS), ..UiFont::default() });
    }
    let bold = face(":bold").filter(|m| m.file != regular.file);
    // No Semibold of its own: its Bold is the emphasis, as DejaVu Sans's is.
    let semibold = face(":semibold").filter(|m| m.file != regular.file).or_else(|| bold.clone());
    // Neither: not taken, or nothing in the interface would be bold (the window's font has one).
    let (semibold, bold) = (semibold.and_then(|m| read(&m.file)), bold.and_then(|m| read(&m.file)));
    if semibold.is_none() && bold.is_none() {
        return None;
    }
    Some(UiFont { regular: Some(read(&regular.file)?), semibold, bold, ..UiFont::default() })
}

/// fontconfig's best face for `pattern` (`fc-match`, as the desktop's own toolkits match fonts);
/// `None` without fontconfig or an answer.
#[cfg(all(unix, not(target_os = "macos")))]
fn fc_match(pattern: &str) -> Option<Matched> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{family[0]}\n%{file}\n%{index}\n%{variable}\n", pattern]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_match(&String::from_utf8_lossy(&out.stdout))
}

/// `fc-match`'s answer in the format [`fc_match`] asks for.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn parse_match(text: &str) -> Option<Matched> {
    let mut lines = text.lines();
    let family = lines.next()?.trim().to_string();
    let file = lines.next()?.trim();
    let index = lines.next()?.trim().parse().ok()?;
    let variable = lines.next().is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    // A file's whole path, as fontconfig gives it (Unix's: these tests run on Windows too).
    (!family.is_empty() && file.starts_with('/')).then(|| Matched { family, file: PathBuf::from(file), index, variable })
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

    /// fontconfig, asked for a pattern, as a computer with these faces answers it: the face of the
    /// family asked for at the style asked for, else of that family's Regular, else DejaVu Sans.
    fn fontconfig(faces: &'static [(&'static str, &'static str, &'static str, bool)]) -> impl Fn(&str) -> Option<Matched> {
        move |pattern: &str| {
            let at = pattern.rfind(':').filter(|i| !pattern[..*i].ends_with('\\')).unwrap_or(pattern.len());
            let (family, style) = pattern.split_at(at);
            let family = family.replace('\\', "");
            let pick = |style: &str| faces.iter().find(|(f, s, _, _)| f.eq_ignore_ascii_case(&family) && *s == style);
            let (f, _, file, variable) = pick(style).or_else(|| pick("")).or_else(|| faces.iter().find(|(f, ..)| *f == "DejaVu Sans"))?;
            Some(Matched { family: f.to_string(), file: PathBuf::from(file), index: 0, variable: *variable })
        }
    }

    /// The desktop's chosen family (issue #306): its own Regular, Semibold and Bold; a variable
    /// one at each weight; its Bold as the emphasis when it has no Semibold; none when it isn't
    /// installed (fontconfig's stand-in isn't taken), and nothing asked of a name's odd letters.
    #[test]
    fn the_desktops_family_is_found_with_fontconfig() {
        let faces: &[(&str, &str, &str, bool)] = &[
            ("Inter", "", "/f/Inter-Regular.ttf", false),
            ("Inter", ":semibold", "/f/Inter-SemiBold.ttf", false),
            ("Inter", ":bold", "/f/Inter-Bold.ttf", false),
            ("Cantarell", "", "/f/Cantarell-VF.otf", true),
            ("Ubuntu", "", "/f/Ubuntu-R.ttf", false),
            ("Ubuntu", ":bold", "/f/Ubuntu-B.ttf", false),
            ("DejaVu Sans", "", "/f/DejaVuSans.ttf", false),
        ];
        let read = computer(&["Inter-Regular.ttf", "Inter-SemiBold.ttf", "Inter-Bold.ttf", "Cantarell-VF.otf", "Ubuntu-R.ttf", "Ubuntu-B.ttf"]);
        let found = |family: &str| family_faces(family, &fontconfig(faces), &read);
        let inter = found("Inter").unwrap();
        assert_eq!(
            (named(&inter.regular), named(&inter.semibold), named(&inter.bold)),
            (Some("Inter-Regular.ttf"), Some("Inter-SemiBold.ttf"), Some("Inter-Bold.ttf"))
        );
        let cantarell = found("cantarell").unwrap();
        assert_eq!((named(&cantarell.regular), cantarell.weights), (Some("Cantarell-VF.otf"), Some(WEIGHTS)));
        let ubuntu = found("Ubuntu").unwrap();
        assert_eq!((named(&ubuntu.semibold), named(&ubuntu.bold)), (Some("Ubuntu-B.ttf"), Some("Ubuntu-B.ttf")));
        assert_eq!(found("Not Installed"), None);
        let asked = std::cell::RefCell::new(Vec::new());
        let _ = family_faces(
            "Noto Sans-Odd:Name",
            &|p: &str| {
                asked.borrow_mut().push(p.to_string());
                None
            },
            &read,
        );
        assert_eq!(asked.borrow().first().map(String::as_str), Some("Noto Sans\\-Odd\\:Name"));
    }

    /// Issue #397: Ubuntu 24.04's (and Linux Mint 22's) Ubuntu is one variable file, and
    /// fontconfig answers with its named faces in it: the Regular face 0 and not variable, the
    /// Bold face 327680 of the same file. Those were left out, so the family came with no Bold or
    /// Semibold and nothing in the interface was bold. It's drawn as a variable font at each
    /// weight now. A family with no Bold of its own at all isn't taken (the window keeps the font
    /// it has, which has one).
    #[test]
    fn a_variable_family_named_by_its_faces_is_drawn_at_each_weight() {
        let file = "/usr/share/fonts/truetype/ubuntu/Ubuntu[wdth,wght].ttf";
        let ubuntu = |pattern: &str| {
            let index = if pattern.contains(':') { 327_680 } else { 0 };
            Some(Matched { family: "Ubuntu".into(), file: PathBuf::from(file), index, variable: false })
        };
        let read = computer(&["Ubuntu[wdth,wght].ttf", "Lonely-Regular.ttf"]);
        let found = family_faces("Ubuntu", &ubuntu, &read).unwrap();
        let face = Some("Ubuntu[wdth,wght].ttf");
        assert_eq!((named(&found.regular), named(&found.bold), found.weights), (face, face, Some(WEIGHTS)));
        // One file, one face: fontconfig answers every style with it.
        let lonely = |_: &str| Some(Matched { family: "Lonely".into(), file: PathBuf::from("/f/Lonely-Regular.ttf"), index: 0, variable: false });
        assert_eq!(family_faces("Lonely", &lonely, &read), None, "no Bold of its own");
    }

    /// This computer's fontconfig, run by hand (`MAILCRAFT_FONTCONFIG=1`, DejaVu Sans installed,
    /// as Debian's and Ubuntu's have it): the family found, its Semibold its Bold; a family not
    /// installed isn't taken for fontconfig's stand-in.
    #[test]
    #[ignore = "needs fontconfig with DejaVu Sans: MAILCRAFT_FONTCONFIG=1"]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn finds_a_family_with_this_computers_fontconfig() {
        if std::env::var_os("MAILCRAFT_FONTCONFIG").is_none() {
            eprintln!("MAILCRAFT_FONTCONFIG isn't set: skipped");
            return;
        }
        let dejavu = desktop_family("DejaVu Sans").expect("DejaVu Sans found");
        assert!(dejavu.regular.is_some() && dejavu.semibold.is_some() && dejavu.bold.is_some());
        assert_eq!(desktop_family("No Such Family Here"), None);
    }

    /// `fc-match`'s answer: its four lines; a path that isn't whole or a missing line is none.
    #[test]
    fn fontconfigs_answer_is_read() {
        let m = parse_match("Inter\n/usr/share/fonts/Inter.ttf\n0\nFalse\n").unwrap();
        assert_eq!((m.family.as_str(), m.index, m.variable), ("Inter", 0, false));
        assert!(parse_match("Cantarell\n/usr/share/fonts/Cantarell-VF.otf\n0\nTrue\n").unwrap().variable);
        assert_eq!(parse_match("Inter\nrelative.ttf\n0\nFalse\n"), None);
        assert_eq!(parse_match("Inter\n/f.ttf\n"), None);
        assert_eq!(parse_match(""), None);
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
