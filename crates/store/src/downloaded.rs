//! Files saved from the internet where the user wants them.

use std::path::Path;

/// The system's mark that a file came from the internet, as browsers and mail programs add. Best
/// effort; nothing on Linux, which has none.
///
/// - Windows' `Zone.Identifier` stream, zone 3: SmartScreen checks a program before it runs, and
///   Office opens the file in Protected View. Not on one that's `harmless` (a picture that is
///   one, plain text): there it guards nothing, and Windows' Photos asks "Is this file from a
///   trusted source?" before every picture that has it (when MailCraft hands it over). Writing a
///   file keeps the streams it had, so on such a file a mark an earlier copy at its name left (an
///   older MailCraft marked pictures too) is removed.
/// - macOS' quarantine attribute, on every file: Gatekeeper checks a program before it first
///   runs, and what macOS itself unpacks from an archive that has it has it too. A picture has it
///   as well, since opening one asks nothing there.
pub fn mark_from_internet(path: &Path, harmless: bool) {
    #[cfg(target_os = "macos")]
    {
        let _ = harmless;
        quarantine(path);
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !cfg!(windows) {
            return;
        }
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        if harmless {
            let _ = std::fs::remove_file(stream);
        } else {
            let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
        }
    }
}

/// macOS' attribute: its flags (0x01 downloaded, 0x80 as browsers set it), when (seconds, in
/// hexadecimal) and by which program. The last field, an entry in the system's own list of
/// downloads, may be empty.
#[cfg(target_os = "macos")]
fn quarantine(path: &Path) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mark = format!("0081;{now:08x};MailCraft;");
    if let Err(e) = rustix::fs::setxattr(path, QUARANTINE, mark.as_bytes(), rustix::fs::XattrFlags::empty()) {
        // A drive that keeps no attributes (a network share, say); never the file's name.
        log::warn!("a file from a message couldn't be marked as downloaded: {e}");
    }
}

#[cfg(target_os = "macos")]
const QUARANTINE: &str = "com.apple.quarantine";

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Every file is marked, a picture too, and one marked before is marked again.
    #[test]
    fn a_file_is_quarantined() {
        let dir = std::env::temp_dir().join(format!("mailcraft-quarantine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mark = |p: &Path| {
            let out = std::process::Command::new("/usr/bin/xattr").args(["-p", QUARANTINE]).arg(p).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        for (name, harmless) in [("notes.pdf", false), ("beach.png", true)] {
            let path = dir.join(name);
            std::fs::write(&path, b"x").unwrap();
            assert_eq!(mark(&path), "");
            mark_from_internet(&path, harmless);
            let first = mark(&path);
            assert!(first.starts_with("0081;") && first.ends_with(";MailCraft;"), "{first}");
            // A file there before, its mark saying the user let it run.
            let old = std::process::Command::new("/usr/bin/xattr").args(["-w", QUARANTINE, "00c1;00000000;Other;"]).arg(&path).status().unwrap();
            assert!(old.success());
            mark_from_internet(&path, harmless);
            let again = mark(&path);
            assert!(again.starts_with("0081;") && again.ends_with(";MailCraft;"), "{again}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
