//! A sound file a toast can play. Windows plays a toast's sound in a sandboxed process of its
//! own, which reads only files open to app packages: measured on Windows 11 26H2, a toast
//! naming a file in Windows' Media folder played it, one naming a file of the person's own
//! (in their Temp folder, on their Desktop) played Windows' default sound instead, and the same
//! file played once app packages could read it. So a chosen file outside Windows' Media folder
//! is copied into a folder of MailCraft's own that app packages may read (and that holds
//! nothing but those copies, never mail), and the toast names the copy.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Written into the copies' folder once app packages may read it.
const READABLE: &str = "readable";

/// The biggest sound copied: a notification's sound is seconds long, a WAV of a few MB.
const MAX: u64 = 16 << 20;

/// `file`, or the copy of it a toast can play: itself when it's in `media` (Windows' Media
/// folder, which app packages may read), else a copy in `dir` named after `event` and what's
/// in it, so a copy a toast is playing is never written over; the event's copies of earlier
/// choices are removed, another event's kept (new mail and a reminder can sound at once).
/// `None` when there's no copy to be had (no folder for it, the file unreadable or bigger than
/// [`MAX`], the folder not made readable): the toast then sounds Windows' own sound.
pub(super) fn playable(file: &Path, event: &str, dir: Option<&Path>, media: &Path) -> Option<PathBuf> {
    if inside(file, media) {
        return Some(file.to_path_buf());
    }
    let dir = dir?;
    let bytes = read_capped(file)?;
    let ext = file.extension().and_then(|e| e.to_str()).filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()));
    let name = format!("{event}-{:016x}.{}", fnv(&bytes), ext.unwrap_or("wav"));
    if !readable_dir(dir) {
        return None;
    }
    let copy = dir.join(&name);
    let made = |p: &Path| std::fs::read(p).ok().as_deref() == Some(bytes.as_slice());
    if !made(&copy) {
        // Written beside it and renamed: a toast never finds half a file. Both inherit the
        // folder's access, as files made in it do. Two notifications at once may both write
        // it: the one whose rename fails takes the other's when it's there.
        let part = dir.join(format!("{name}.{}.part", std::process::id()));
        std::fs::write(&part, &bytes).ok()?;
        if std::fs::rename(&part, &copy).is_err() {
            let _ = std::fs::remove_file(&part);
            if !made(&copy) {
                return None;
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        let earlier = format!("{event}-");
        for e in entries.flatten() {
            let n = e.file_name();
            let n = n.to_string_lossy();
            if n.starts_with(&earlier) && n != name.as_str() && !n.ends_with(".part") {
                // One a toast is still playing stays until the next time.
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Some(copy)
}

/// Whether `file` is in `folder`, letters in any case (as Windows names them).
fn inside(file: &Path, folder: &Path) -> bool {
    let low = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    let folder = low(folder);
    let folder = folder.trim_end_matches('\\');
    !folder.is_empty() && low(file).starts_with(&format!("{folder}\\"))
}

/// `file`'s bytes, at most [`MAX`] of them: `None` for a bigger file or one that can't be read.
fn read_capped(file: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(file).ok()?.take(MAX + 1).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX).then_some(bytes)
}

/// FNV-1a, 64 bits: a name for a copy's bytes.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Whether `dir` is there and app packages may read what's in it: made, then granted once (the
/// files made in it after inherit it), [`READABLE`] saying so.
fn readable_dir(dir: &Path) -> bool {
    if dir.join(READABLE).is_file() {
        return true;
    }
    if std::fs::create_dir_all(dir).is_err() || !grant_app_packages(dir) {
        return false;
    }
    std::fs::write(dir.join(READABLE), b"").is_ok()
}

/// Let every app package (`S-1-15-2-1`, ALL APPLICATION PACKAGES) read `dir` and what's made
/// in it, with Windows' own `icacls`, as Windows' Media folder lets them.
fn grant_app_packages(dir: &Path) -> bool {
    let Some(windows) = std::env::var_os("SystemRoot") else { return false };
    let icacls = Path::new(&windows).join("System32").join("icacls.exe");
    let mut cmd = Command::new(icacls);
    cmd.arg(dir).args(["/grant", "*S-1-15-2-1:(OI)(CI)(RX)", "/Q"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    cmd.status().is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mailcraft-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Windows' own sounds are named where they are: app packages can read them there.
    #[test]
    fn a_sound_in_windows_media_folder_is_itself() {
        let media = Path::new(r"C:\Windows\Media");
        let file = Path::new(r"c:\windows\media\Ring01.wav");
        assert_eq!(playable(file, "Notification.Mail", None, media), Some(file.to_path_buf()));
        assert!(!inside(Path::new(r"C:\Windows\MediaPlayer\x.wav"), media), "a folder beginning the same is another");
    }

    /// Issue #308: a file of one's own is copied where app packages may read it, once; a new
    /// choice replaces the event's copy and leaves another event's; too big, unreadable or no
    /// folder for copies is no copy.
    #[test]
    fn a_chosen_file_is_copied_where_toasts_can_read_it() {
        let dir = scratch("copy");
        let (copies, media, mail) = (dir.join("copies"), Path::new(r"C:\Windows\Media"), "Notification.Mail");
        let mine = dir.join("Glöckchen Ton.wav");
        std::fs::write(&mine, b"RIFF one").unwrap();
        let copy = playable(&mine, mail, Some(&copies), media).expect("a copy");
        assert_eq!(copy.parent(), Some(copies.as_path()));
        assert_eq!(std::fs::read(&copy).unwrap(), b"RIFF one");
        assert_eq!(playable(&mine, mail, Some(&copies), media), Some(copy.clone()), "the same file, the same copy");
        // Windows reads it: app packages are let into the folder. Search by SID because
        // `icacls` translates well-known names to the system language.
        let acl = Command::new("icacls").arg(&copy).arg("/findsid").arg("*S-1-15-2-1").output().unwrap();
        assert!(acl.status.success(), "{}", String::from_utf8_lossy(&acl.stdout));

        let gong = dir.join("gong.wav");
        std::fs::write(&gong, b"RIFF gong").unwrap();
        let reminder = playable(&gong, "Notification.Reminder", Some(&copies), media).expect("a copy");
        std::fs::write(&mine, b"RIFF two").unwrap();
        let second = playable(&mine, mail, Some(&copies), media).expect("a copy");
        assert_ne!(second, copy);
        assert!(!copy.exists(), "the earlier choice's copy is gone");
        assert!(reminder.exists(), "a reminder's copy stays");
        let names: Vec<_> = std::fs::read_dir(&copies).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names.len(), 3, "the two copies and the marker: {names:?}");

        assert_eq!(playable(&mine, mail, None, media), None, "no folder for copies");
        assert_eq!(playable(&dir.join("gone.wav"), mail, Some(&copies), media), None);
        let big = dir.join("big.wav");
        std::fs::write(&big, vec![0u8; (MAX + 1) as usize]).unwrap();
        assert_eq!(playable(&big, mail, Some(&copies), media), None, "too big");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
