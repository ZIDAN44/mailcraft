//! Attachment names from a message, before anything is written to disk or handed to another app:
//! [`sanitize_filename`] turns whatever the sender wrote into a plain name we can save under,
//! [`attachment_name`] gives it the extension its type has when it has none, [`runs_code`] says
//! whether opening that file would start a program, and [`TYPES`] goes between a file's extension
//! and its MIME type.

/// Longest name we keep, in characters (file systems allow 255 bytes; this leaves room for UTF-8
/// and for a ` (2)` added on a clash).
const LONGEST_NAME: usize = 180;

/// What is saved when nothing usable is left of the sender's name.
const FALLBACK_NAME: &str = "attachment";

/// Makes the sender's file name safe to save under. Only the part after the last `/` or `\` is
/// kept, so the name can never point into another folder. Control characters and the ones Windows
/// refuses in names become `_`. Characters that disguise a name are dropped: a right-to-left
/// override turns `invoice\u{202E}fdp.exe` into what looks like `invoiceexe.pdf`. A name Windows
/// reserves for a device (`CON`, `nul.txt`, `COM1`) gets a leading `_`, since no such file can be
/// created there. One too long is cut before its extension, which says what opens it. An empty
/// result becomes `attachment`.
pub fn sanitize_filename(raw: &str) -> String {
    let last_part = raw.split(['/', '\\']).next_back().unwrap_or_default();
    let mapped: String = last_part.chars().filter_map(plain_char).collect();
    // Leading and trailing spaces and dots go; Windows drops them silently anyway.
    let dropped = |c: char| c.is_whitespace() || c == '.';
    let mapped = mapped.trim_matches(dropped);
    // Again where it's cut, so that a name made safe stays as it is when it's made safe again.
    let cut = |most: usize| {
        let ending = mapped.rfind('.').filter(|_| has_extension(mapped) && mapped.chars().count() > most);
        let (name, ending) = mapped.split_at(ending.unwrap_or(mapped.len()));
        let kept: String = name.chars().take(most.saturating_sub(ending.chars().count())).collect();
        kept.trim_end_matches(dropped).to_string() + ending
    };
    let mut name = cut(LONGEST_NAME);
    if reserved_by_windows(&name) {
        name = format!("_{}", cut(LONGEST_NAME - 1));
    }
    if name.is_empty() {
        name.push_str(FALLBACK_NAME);
    }
    name
}

/// `name`, made safe already, with `ending` after it: within the longest a name can be, or saving
/// it would cut the ending off again.
pub(crate) fn with_ending(name: &str, ending: &str) -> String {
    // With room for the `_` a name Windows reserves gets.
    let kept: String = name.chars().take(LONGEST_NAME.saturating_sub(ending.len() + 1)).collect();
    sanitize_filename(&(kept + ending))
}

/// [`title_filename`] with `ending` after it, however long the title is.
pub fn title_filename_as(title: &str, ending: &str) -> String {
    with_ending(&title_filename(title), ending)
}

/// A file name made from a title (a message's subject, an event's or a contact's name): as
/// [`sanitize_filename`], but a title isn't a path, so its slashes and backslashes become `_`, as
/// the other characters Windows refuses do, instead of keeping only what follows the last
/// (issue #468: "Budget 2026/27" was saved as `27.pdf`).
pub fn title_filename(title: &str) -> String {
    sanitize_filename(&title.replace(['/', '\\'], "_"))
}

/// How one character of a name is kept: dropped (`None`) when it only changes how the name is
/// shown, `_` when a file system would refuse it, otherwise as it is.
fn plain_char(c: char) -> Option<char> {
    const REFUSED: &str = "<>:\"|?*";
    if disguises(c) {
        None
    } else if c.is_control() || REFUSED.contains(c) {
        Some('_')
    } else {
        Some(c)
    }
}

/// Characters with no glyph of their own that alter how the text around them reads.
pub fn disguises(c: char) -> bool {
    match c {
        // Zero-width space, non-joiner and joiner; left-to-right and right-to-left marks.
        '\u{200B}'..='\u{200F}' => true,
        // Bidirectional embeddings and overrides (LRE, RLE, PDF, LRO, RLO).
        '\u{202A}'..='\u{202E}' => true,
        // Bidirectional isolates (LRI, RLI, FSI, PDI).
        '\u{2066}'..='\u{2069}' => true,
        // Word joiner and the invisible operators.
        '\u{2060}'..='\u{2064}' => true,
        // Line and paragraph separators.
        '\u{2028}' | '\u{2029}' => true,
        // The byte-order mark, which inside a name is a zero-width no-break space.
        '\u{FEFF}' => true,
        // Arabic letter mark; Mongolian vowel separator.
        '\u{61C}' | '\u{180E}' => true,
        _ => false,
    }
}

/// Whether Windows keeps this name for a device. Only the part before the first dot counts, so
/// `prn.txt` and `COM1.log` are taken too, while `Console.txt` and `COM10.txt` are not.
fn reserved_by_windows(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    if ["AUX", "CON", "CONIN$", "CONOUT$", "NUL", "PRN"].contains(&base.as_str()) {
        return true;
    }
    // A serial or printer port: COM or LPT and one digit, 0 to 9, or a superscript ¹ ² ³, which
    // Windows reserves too (craft-libs' file names found these).
    let port = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT"));
    let mut digit = port.unwrap_or_default().chars();
    port.is_some() && matches!((digit.next(), digit.next()), (Some('0'..='9' | '¹' | '²' | '³'), None))
}

/// Extensions whose files start code when opened, grouped by where they do it.
const EXECUTABLE_EXTENSIONS: &[&[&str]] = &[
    // Windows: programs and the things that load into them.
    &["exe", "com", "pif", "scr", "dll", "ocx", "cpl", "msc", "sys", "drv", "gadget", "xll"],
    // Windows: installers, app packages and click-to-run deployments.
    &["msi", "msp", "mst", "msu", "cab", "msix", "msixbundle", "appx", "appxbundle", "appinstaller"],
    &["application", "appref-ms", "xbap", "vsix"],
    // Windows: batch files, PowerShell and the Windows Script Host.
    &["bat", "cmd", "ps1", "psm1", "psd1", "ps1xml", "psc1"],
    &["vb", "vbs", "vbe", "js", "jse", "wsf", "wsc", "wsh", "ws", "hta", "sct"],
    // Office: add-ins, and the queries and sheets that have Excel fetch or run something. (A
    // document that may hold macros isn't here: Office asks before it runs them.)
    &["xla", "xlam", "ppa", "ppam", "wll", "iqy", "oqy", "dqy", "rqy", "odc", "slk"],
    // Windows: registry and setup files, help files, Access databases with code in them.
    &["reg", "inf", "ins", "isp", "chm", "hlp"],
    &["mde", "mda", "mdz", "ade", "adp", "accde", "accda"],
    // Windows: shortcuts, links and shell files that launch something.
    &["lnk", "url", "website", "scf", "library-ms", "searchconnector-ms", "settingcontent-ms", "search-ms"],
    // Windows: a connection to a remote desktop, a sandbox's settings, troubleshooters, themes.
    &["rdp", "wsb", "diagcab", "diagpkg", "theme", "themepack", "shb", "shs"],
    // Windows: disk images that mount and run.
    &["iso", "img", "vhd", "vhdx"],
    // macOS: app bundles, disk images, installers, AppleScript and Automator.
    &["app", "dmg", "sparseimage", "sparsebundle", "pkg", "mpkg", "xip"],
    &["applescript", "scpt", "scptd", "workflow", "action", "command", "tool", "terminal", "shortcut"],
    // macOS: what adds to the system or its settings, and files that only lead somewhere else.
    &["kext", "prefpane", "saver", "osax", "qlgenerator", "mdimporter", "mobileconfig", "configprofile"],
    &["fileloc", "webloc", "inetloc", "ftploc", "afploc", "atloc", "mailloc", "newsloc", "vncloc"],
    // Linux and other Unix systems: packages, self-running images, launchers and shells.
    &["deb", "rpm", "flatpakref", "flatpakrepo", "snap", "appimage", "run", "bin", "desktop", "sh", "bash", "zsh", "csh", "ksh"],
    // Anywhere: interpreters and runtimes that an operating system may set up to open.
    &["jar", "jnlp", "apk", "py", "pyw", "pyz", "pyzw", "pl", "rb", "php", "lua"],
];

/// The extension of the picture or PDF that `data` is, from its first bytes: for one sent as just
/// bytes (`application/octet-stream`) with nothing else to go by.
fn sniffed_ext(data: &[u8]) -> &'static str {
    match data {
        [0x89, b'P', b'N', b'G', ..] => ".png",
        [0xFF, 0xD8, 0xFF, ..] => ".jpg",
        [b'G', b'I', b'F', b'8', ..] => ".gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ".webp",
        [b'%', b'P', b'D', b'F', ..] => ".pdf",
        _ => "",
    }
}

/// Whether a (plain) name ends in an extension: a dot and up to 8 letters or digits.
fn has_extension(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (1..=8).contains(&ext.len()) && ext.chars().all(|c| c.is_alphanumeric()))
}

/// A received attachment's name: the sender's, made plain, with the extension its type has when
/// it has none (`photo` sent as `image/webp` is `photo.webp`: without one the system couldn't open
/// it, nor the file it was saved as, issue #11); with no name, `attachment-N` with that
/// extension. A type that says nothing (`application/octet-stream`) goes by the first bytes.
pub(crate) fn attachment_name(given: Option<&str>, mime: &str, data: &[u8], index: usize) -> String {
    let ext = match ext_for_mime(mime) {
        "" => sniffed_ext(data),
        e => e,
    };
    match given {
        Some(g) => {
            let name = sanitize_filename(g);
            if ext.is_empty() || has_extension(&name) { name } else { with_ending(&name, ext) }
        }
        None => format!("attachment-{}{ext}", index.saturating_add(1)),
    }
}

/// The ending a video attachment is given to a decoder with: its name's when that's a video's,
/// otherwise `mp4`. Whatever a sender calls a video, it never goes to one as another kind of file.
pub fn video_extension(name: &str) -> &'static str {
    const VIDEOS: [&str; 19] =
        ["mp4", "m4v", "mov", "qt", "webm", "mkv", "avi", "wmv", "asf", "flv", "mpg", "mpeg", "m2v", "ts", "mts", "m2ts", "3gp", "3g2", "ogv"];
    let ending = name.rsplit_once('.').map(|(_, e)| e.trim().to_ascii_lowercase()).unwrap_or_default();
    VIDEOS.into_iter().find(|v| *v == ending).unwrap_or("mp4")
}

/// Whether opening this attachment would run code: a program, script, installer, shortcut, disk
/// image and so on. MailCraft never asks another app to open such a file; the user may still save
/// it. As with the operating system, only the last extension decides, so `report.pdf.exe` counts.
pub fn runs_code(name: &str) -> bool {
    let cleaned = sanitize_filename(name).to_ascii_lowercase();
    let Some((_, extension)) = cleaned.rsplit_once('.') else { return false };
    let extension = extension.trim();
    EXECUTABLE_EXTENSIONS.iter().any(|group| group.contains(&extension))
}

/// Whether a file of this name and content is safe to open without Windows' mark that it came from
/// the internet: a picture that is the picture its name says (opened in a viewer, it shows pixels
/// and nothing else) or plain text. Windows picks the program by the last extension, so that's
/// the one that counts. The bytes must be a picture's, but may be another kind's than the name
/// says: an iPhone's photo texted to an address comes as `image000000.heic` with a JPEG in it, and
/// Photos asked about each (issue #614). Everything else keeps the mark: documents (macros,
/// Protected View), PDFs, web pages and SVG (scripts), archives, programs.
pub fn harmless_to_open(name: &str, data: &[u8]) -> bool {
    let cleaned = sanitize_filename(name).to_ascii_lowercase();
    let Some((_, extension)) = cleaned.rsplit_once('.') else { return false };
    match extension.trim() {
        "png" | "jpg" | "jpeg" | "jfif" | "gif" | "webp" | "tif" | "tiff" | "heic" | "heif" | "avif" => is_picture(data),
        // Two letters say little, so only of a file called one.
        "bmp" => data.starts_with(b"BM") || is_picture(data),
        "txt" => true,
        _ => false,
    }
}

/// Whether `data` starts as a picture of a kind every viewer knows does.
fn is_picture(data: &[u8]) -> bool {
    const STARTS: [&[u8]; 6] = [b"\x89PNG\r\n\x1a\n", b"\xFF\xD8\xFF", b"GIF87a", b"GIF89a", b"II*\0", b"MM\0*"];
    STARTS.iter().any(|s| data.starts_with(s))
        || matches!(data, [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] | [_, _, _, _, b'f', b't', b'y', b'p', ..])
}

/// File types: an extension (with its dot) and its MIME type. A type's first extension is the one an attachment
/// sent without a name (or with a name without one) is saved with; the types after a type's own
/// are other names senders use for it.
const TYPES: &[(&str, &str)] = &[
    (".png", "image/png"),
    (".jpg", "image/jpeg"),
    (".jpeg", "image/jpeg"),
    (".gif", "image/gif"),
    (".webp", "image/webp"),
    (".bmp", "image/bmp"),
    (".tif", "image/tiff"),
    (".tiff", "image/tiff"),
    (".heic", "image/heic"),
    (".avif", "image/avif"),
    (".svg", "image/svg+xml"),
    (".pdf", "application/pdf"),
    (".txt", "text/plain"),
    (".md", "text/plain"),
    (".html", "text/html"),
    (".htm", "text/html"),
    (".csv", "text/csv"),
    (".ics", "text/calendar"),
    (".vcf", "text/vcard"),
    (".zip", "application/zip"),
    (".mp4", "video/mp4"),
    (".mov", "video/quicktime"),
    (".mp3", "audio/mpeg"),
    (".wav", "audio/wav"),
    (".docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    (".xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    (".pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    (".doc", "application/msword"),
    (".xls", "application/vnd.ms-excel"),
    (".ppt", "application/vnd.ms-powerpoint"),
    (".odt", "application/vnd.oasis.opendocument.text"),
    (".ods", "application/vnd.oasis.opendocument.spreadsheet"),
    (".odp", "application/vnd.oasis.opendocument.presentation"),
    (".rtf", "application/rtf"),
    (".eml", "message/rfc822"),
    // Other names for the types above.
    (".jpg", "image/jpg"),
    (".jpg", "image/pjpeg"),
    (".png", "image/x-png"),
    (".bmp", "image/x-ms-bmp"),
    (".bmp", "image/x-bmp"),
    (".wav", "audio/x-wav"),
    (".vcf", "text/x-vcard"),
    (".zip", "application/x-zip-compressed"),
    (".heic", "image/heif"),
    (".ico", "image/x-icon"),
    (".ico", "image/vnd.microsoft.icon"),
];

/// The MIME type for an attachment, from its file name.
pub fn mime_from_name(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    TYPES.iter().find(|(e, _)| e.get(1..) == Some(ext.as_str())).map_or("application/octet-stream", |(_, m)| m)
}

/// The extension, with its dot, a file of this MIME type is saved with (empty for a type not
/// known here).
pub(crate) fn ext_for_mime(mime: &str) -> &'static str {
    let mime = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    TYPES.iter().find(|(_, m)| *m == mime).map_or("", |(e, _)| e)
}

/// The name a picture the HTML shows goes out under: its own, made safe to save under, with the
/// extension of its type when it has none (a picture pasted in is named `local3`); none when it
/// has no name.
pub(crate) fn picture_name(name: &str, mime: &str) -> Option<String> {
    if name.trim().is_empty() {
        return None;
    }
    let name = sanitize_filename(name);
    Some(if has_extension(&name) { name } else { with_ending(&name, ext_for_mime(mime)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_pictures_and_text_go_unmarked() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
        assert!(harmless_to_open("Let's seee.png", &png));
        assert!(harmless_to_open("PHOTO.JPG", &[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(harmless_to_open("scan.tiff", b"II*\0rest"));
        assert!(harmless_to_open("notes.txt", b"anything"));
        // A photo of another kind than its name says (issue #614: an iPhone's, texted).
        let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic";
        for name in ["image000000.heic", "image000000.HEIF", "photo.png", "photo.jpg", "photo.bmp"] {
            assert!(harmless_to_open(name, &[0xFF, 0xD8, 0xFF, 0xE1]), "{name}");
            assert!(harmless_to_open(name, heic), "{name}");
            assert!(!harmless_to_open(name, b"MZ\x90\0"), "{name}");
            assert!(!harmless_to_open(name, b"<html>"), "{name}");
            assert!(!harmless_to_open(name, b""), "{name}");
        }
        assert!(!harmless_to_open("photo.heic", b"BMfoo"), "two letters are no picture under another name");
        // The bytes must be a picture's, and the last extension decides.
        assert!(!harmless_to_open("photo.png", b"MZ\x90\0"));
        assert!(!harmless_to_open("photo.png.exe", &png));
        assert!(!harmless_to_open("photo.png.html", &png));
        assert!(!harmless_to_open("photo", &png));
        // What can carry code keeps the mark, whatever it looks like.
        for name in ["drawing.svg", "report.pdf", "letter.docx", "page.html", "data.csv", "files.zip"] {
            assert!(!harmless_to_open(name, &png), "{name}");
        }
    }

    /// Issue #11: an attachment with no name, or a name without an extension, gets the one its
    /// type has (else the one its first bytes say), so the system can open it and the file saved;
    /// a name with one keeps it, and nothing that runs code is ever added.
    #[test]
    fn attachments_get_the_extension_their_type_has() {
        let webp = b"RIFF\x10\0\0\0WEBPVP8 ";
        assert_eq!(attachment_name(None, "image/webp", webp, 0), "attachment-1.webp");
        assert_eq!(attachment_name(Some("photo"), "image/webp", webp, 0), "photo.webp");
        assert_eq!(attachment_name(Some("photo.webp"), "image/webp", webp, 0), "photo.webp");
        assert_eq!(attachment_name(Some("photo.jpg"), "image/webp", webp, 0), "photo.jpg", "the sender's extension stays");
        assert_eq!(attachment_name(None, "application/octet-stream", webp, 2), "attachment-3.webp");
        assert_eq!(attachment_name(Some("scan"), "application/octet-stream", b"%PDF-1.7", 0), "scan.pdf");
        assert_eq!(attachment_name(Some("Q3 v1.2 final"), "image/png", b"\x89PNG", 0), "Q3 v1.2 final.png");
        assert_eq!(attachment_name(Some("setup"), "application/x-msdownload", b"MZ\x90\0", 0), "setup", "nothing that runs");
        assert_eq!(attachment_name(None, "application/octet-stream", b"", usize::MAX), format!("attachment-{}", usize::MAX));
        assert_eq!(attachment_name(Some("../../x"), "image/gif", b"GIF89a", 0), "x.gif");
        assert!(!runs_code(&attachment_name(Some("tool"), "application/octet-stream", b"MZ", 0)));
    }

    /// Paths, refused characters, disguising characters and device names all come out plain;
    /// ordinary names, accents and dashes included, are left alone.
    #[test]
    fn sender_names_become_plain_file_names() {
        let cases = [
            ("../tmp\\x/../q|r*s.doc", "q_r_s.doc"),
            ("C:\\Users\\pat\\bed<3>.csv", "bed_3_.csv"),
            (". .", "attachment"),
            ("", "attachment"),
            ("photo\u{202E}gpj.scr", "photogpj.scr"),
            ("\u{200D}plan\u{2060}s\u{FEFF}.odt", "plans.odt"),
            ("\u{2067}\u{2068}\u{180E}", "attachment"),
            ("aux", "_aux"),
            ("Prn.html", "_Prn.html"),
            ("LPT9.dat", "_LPT9.dat"),
            ("conout$", "_conout$"),
            ("Auxiliary.txt", "Auxiliary.txt"),
            ("LPT0.txt", "_LPT0.txt"),
            ("com¹.txt", "_com¹.txt"),
            ("LPT³", "_LPT³"),
            ("COM⁴.txt", "COM⁴.txt"),
            ("COM12", "COM12"),
            ("Ångström – notes 3.md", "Ångström – notes 3.md"),
        ];
        for (raw, want) in cases {
            assert_eq!(sanitize_filename(raw), want, "{raw:?}");
        }
        let long = "y".repeat(400) + ".txt";
        assert_eq!(sanitize_filename(&long).chars().count(), LONGEST_NAME);
        // Made safe again, it stays as it is, wherever it was cut.
        let odd = ["a. .".to_string(), "a . .b".into(), format!("CON.{long}"), format!("{} {long}", "y".repeat(LONGEST_NAME - 1))];
        for raw in cases.iter().map(|(raw, _)| raw.to_string()).chain(odd) {
            let once = sanitize_filename(&raw);
            assert_eq!(sanitize_filename(&once), once, "{raw:?}");
            assert!(once.chars().count() <= LONGEST_NAME, "{raw:?}");
        }
    }

    /// The ending of what a file is stays on a name as long as can be, or longer.
    #[test]
    fn an_ending_stays_on_the_longest_name() {
        for long in ["é".repeat(400), "y".repeat(LONGEST_NAME), "y. ".repeat(100), format!("CON{}x", " ".repeat(176))] {
            let named = attachment_name(Some(&long), "image/webp", b"", 0);
            assert!(named.ends_with(".webp") && named.chars().count() <= LONGEST_NAME, "{named}");
            assert_eq!(sanitize_filename(&named), named);
            assert_eq!(picture_name(&long, "image/webp").as_ref(), Some(&named));
        }
        // A file's own, however it's cut.
        for (long, ending) in [
            ("y".repeat(200) + ".docx", ".docx"),
            (format!("CON.{}.txt", "y".repeat(172)), ".txt"),
            (format!("CON{}x.jpg", " ".repeat(200)), ".jpg"),
            ("y. ".repeat(100) + ".é", ".é"),
        ] {
            let name = sanitize_filename(&long);
            assert!(name.ends_with(ending) && name.chars().count() <= LONGEST_NAME, "{name}");
            assert_eq!(sanitize_filename(&name), name);
        }
        assert!(title_filename_as(&"a/b".repeat(100), ".pdf").ends_with(".pdf"));
        assert_eq!(title_filename_as("Budget 2026/27", ".pdf"), "Budget 2026_27.pdf");
    }

    /// A title's slashes are part of its name, not a path to cut (issue #468).
    #[test]
    fn a_title_keeps_what_its_slashes_part() {
        let cases = [
            ("TEST MC4 – Office-Dateien (docx/xlsx/pptx).pdf", "TEST MC4 – Office-Dateien (docx_xlsx_pptx).pdf"),
            ("Budget 2026/27", "Budget 2026_27"),
            ("C:\\temp\\..\\notes: draft?", "C__temp_.._notes_ draft_"),
            ("/", "_"),
            ("  ", "attachment"),
            ("con/x", "con_x"),
            ("nul", "_nul"),
        ];
        for (raw, want) in cases {
            assert_eq!(title_filename(raw), want, "{raw:?}");
        }
    }

    /// Whatever a name pretends to be first, its last extension says whether it runs.
    #[test]
    fn programs_and_scripts_are_told_from_documents() {
        let run = [
            "Installer.EXE",
            "minutes.docx.exe",
            "Minutes.DOCX.Exe  ",
            "photo\u{202E}gpj.scr",
            "go.cmd",
            "tidy.bat",
            "fix.ps1",
            "help.hta",
            "Report.lnk",
            "link.url",
            "image.iso",
            "Tool.app",
            "game.jar",
            "macro.vbs",
            "loader.js",
            "update.msi",
            "plugin.xll",
            // What macOS runs, installs or follows somewhere else.
            "colours.terminal",
            "place.fileloc",
            "Site.WEBLOC",
            "server.inetloc",
            "steps.shortcut",
            "wifi.mobileconfig",
            "script.scptd",
            "panel.prefpane",
            "driver.kext",
            "clock.saver",
            "tools.sparseimage",
            "start.jnlp",
            // Office's add-ins, and the files that have Excel fetch or run something.
            "tools.xlam",
            "tools.xla",
            "slides.ppam",
            "words.wll",
            "rates.iqy",
            "sums.slk",
            "server.rdp",
            "store.flatpakref",
        ];
        for name in run {
            assert!(runs_code(name), "{name} should count as code");
        }
        let safe = [
            "minutes.docx",
            "macros.docm",
            "macros.xlsm",
            "sunset.png",
            "readme.txt",
            "sums.ods",
            "talk.odp",
            "bundle.tar.gz",
            "msi",
            "the.exe.plan.md",
            "meeting.ics",
            "pat.vcf",
            "saved.eml",
            "",
        ];
        for name in safe {
            assert!(!runs_code(name), "{name} should not count as code");
        }
    }

    /// A video goes to a decoder as a video, whatever its name says it is.
    #[test]
    fn a_video_is_handed_on_as_a_video() {
        for (name, ending) in [
            ("clip.MOV", "mov"),
            ("a.b.webm", "webm"),
            ("clip.lnk", "mp4"),
            ("x.library-ms", "mp4"),
            ("clip.mp4.exe", "mp4"),
            ("clip", "mp4"),
            ("", "mp4"),
        ] {
            assert_eq!(video_extension(name), ending, "{name}");
        }
    }

    /// Types from names and names from types, the other names senders use for a type included;
    /// a name keeps an extension it has, and gets its type's when it has none.
    #[test]
    fn extensions_and_types_go_both_ways() {
        assert_eq!(mime_from_name("Beach.WEBP"), "image/webp");
        assert_eq!(mime_from_name("scan.bmp"), "image/bmp");
        assert_eq!(mime_from_name("notes.md"), "text/plain");
        assert_eq!(mime_from_name("no-extension"), "application/octet-stream");
        assert_eq!(ext_for_mime("image/webp"), ".webp");
        assert_eq!(ext_for_mime("Image/WebP; name=x"), ".webp");
        assert_eq!(ext_for_mime("image/jpeg"), ".jpg");
        assert_eq!(ext_for_mime("image/jpg"), ".jpg");
        assert_eq!(ext_for_mime("text/plain"), ".txt");
        assert_eq!(ext_for_mime("application/x-unknown"), "");
        assert_eq!(attachment_name(Some("holiday"), "image/heic", b"", 0), "holiday.heic");
        assert_eq!(attachment_name(Some("report.final.pdf"), "image/webp", b"", 0), "report.final.pdf");
        assert_eq!(attachment_name(Some("data"), "application/octet-stream", b"", 0), "data");
        // Every type's own extension names it, and is named by it.
        for (ext, mime) in TYPES.iter().filter(|(e, m)| TYPES.iter().find(|(_, m2)| m2 == m).is_some_and(|(e2, _)| e2 == e)) {
            assert_eq!(ext_for_mime(mime), *ext);
        }
    }
}
