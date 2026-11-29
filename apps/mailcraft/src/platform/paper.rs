//! The paper PDFs are laid out on (issue #329: always A4, so on Letter in the US the printer
//! scaled every page down): the system's default paper where it can be read without code of
//! MailCraft's own outside Rust's safety, else its region's.
//!
//! - Linux and the BSDs: the default printer's paper in CUPS (`lpoptions`), else `PAPERSIZE` or
//!   `/etc/papersize` (Debian's libpaper), else the locale's region (`LC_PAPER`, `LANG`…).
//! - macOS: the default printer's paper in CUPS, else the Print & Scan default paper
//!   (`org.cups.PrintingPrefs DefaultPaperID`), else the system's region (`AppleLocale`).
//! - Windows: the region's paper size as Windows keeps it (`iPaperSize` in the user's regional
//!   settings, as Office reads it), else the region (`LocaleName`). A printer's own paper is in
//!   its DEVMODE, which winsafe's `GetPrinter2` doesn't read whole (it gives no room for it).

use mailcraft_engine::Paper;

/// The paper PDFs are laid out on.
pub(crate) fn paper() -> Paper {
    system().unwrap_or_else(|| Paper::of_region(&region().unwrap_or_default()))
}

/// The system's own default paper, when it says one.
fn system() -> Option<Paper> {
    #[cfg(unix)]
    {
        if let Some(p) = output("lpoptions", &[]).and_then(|o| cups_media(&o)) {
            return Some(p);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let named = std::env::var("PAPERSIZE").ok().or_else(|| std::fs::read_to_string("/etc/papersize").ok().as_deref().and_then(papersize_file));
        named.as_deref().and_then(Paper::named)
    }
    #[cfg(target_os = "macos")]
    {
        output("defaults", &["read", "org.cups.PrintingPrefs", "DefaultPaperID"]).as_deref().and_then(Paper::named)
    }
    #[cfg(windows)]
    {
        windows_setting("iPaperSize").as_deref().and_then(windows_paper)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// The region the system is set to (`US`), when it says.
fn region() -> Option<String> {
    #[cfg(unix)]
    {
        let from_env = ["LC_ALL", "LC_PAPER", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.trim().is_empty());
        if let Some(r) = from_env.as_deref().and_then(Paper::region_of_locale) {
            return Some(r);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(r) = output("defaults", &["read", "-g", "AppleLocale"]).as_deref().and_then(Paper::region_of_locale) {
            return Some(r);
        }
    }
    #[cfg(windows)]
    {
        if let Some(r) = windows_setting("LocaleName").as_deref().and_then(Paper::region_of_locale) {
            return Some(r);
        }
    }
    None
}

/// The paper the CUPS options name (`lpoptions`' `media=na_letter_8.5x11in …`).
#[cfg(any(unix, test))]
fn cups_media(options: &str) -> Option<Paper> {
    options.split_whitespace().find_map(|o| o.strip_prefix("media=")).and_then(|m| m.split(',').find_map(Paper::named))
}

/// The paper `/etc/papersize` names: its first line that isn't a comment.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn papersize_file(text: &str) -> Option<String> {
    text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string)
}

/// The paper of Windows' `iPaperSize` (`LOCALE_IPAPERSIZE`: 1 Letter, 5 Legal, 9 A4).
#[cfg(any(windows, test))]
fn windows_paper(code: &str) -> Option<Paper> {
    match code.trim() {
        "1" => Some(Paper::LETTER),
        "5" => Some(Paper::LEGAL),
        "9" => Some(Paper::A4),
        _ => None,
    }
}

/// A value of the user's regional settings (`HKEY_CURRENT_USER\Control Panel\International`).
#[cfg(windows)]
fn windows_setting(name: &str) -> Option<String> {
    match winsafe::HKEY::CURRENT_USER.RegGetValue(Some(r"Control Panel\International"), Some(name), winsafe::co::RRF::RT_ANY) {
        Ok(winsafe::RegistryValue::Sz(s)) => Some(s),
        _ => None,
    }
}

/// What a program prints, when it runs and ends well within a couple of seconds.
#[cfg(unix)]
fn output(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    let mut child = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if start.elapsed() < std::time::Duration::from_secs(2) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            _ => return None,
        }
    }
    let mut out = String::new();
    child.stdout.take()?.take(64 * 1024).read_to_string(&mut out).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_papers_systems_name() {
        let options = "copies=1 device-uri=ipp://printer.local/ipp/print media=na_letter_8.5x11in printer-is-shared=false";
        assert_eq!(cups_media(options), Some(Paper::LETTER));
        assert_eq!(cups_media("media=iso_a4_210x297mm,tray-2"), Some(Paper::A4));
        assert_eq!(cups_media("copies=1"), None);
        assert_eq!(papersize_file("# the default paper\n\nletter\n").as_deref(), Some("letter"));
        assert_eq!(papersize_file("# only a comment\n"), None);
        assert_eq!((windows_paper("1"), windows_paper("9"), windows_paper("8")), (Some(Paper::LETTER), Some(Paper::A4), None));
    }

    /// The paper this computer gives: one there is (A4, Letter or Legal).
    #[test]
    fn this_computers_paper() {
        let p = paper();
        assert!([Paper::A4, Paper::LETTER, Paper::LEGAL].contains(&p), "{p:?}");
    }
}
