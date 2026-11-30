//! The sound a toast plays: the file Windows' Sounds settings chose for its event (issue #308).
//!
//! For a toast's `ms-winsoundevent:` sound, Windows plays its own file for that event whatever
//! its Sounds settings chose: measured on Windows 11 26H2 (build 26300) by recording what the
//! speakers played, a toast asking for `Notification.Mail` played `Windows Notify Email.wav`
//! with New Mail Notification set to another file, under MailCraft's app id and PowerShell's
//! alike. A toast naming a file by its `file:///` address plays that file, when Windows can
//! read it there (`copy.rs`; a bare path isn't played: Windows plays its default sound then). So
//! the file the settings chose is read here and named, or a copy of it. Windows still plays it,
//! so Do not disturb still silences it, as it does the toast.

mod copy;

use std::path::{Path, PathBuf};

use crate::platform::Chime;

/// What a toast's `<audio>` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sound {
    /// No sound: none asked for, or "(None)" chosen for the event in the Sounds settings.
    Silent,
    /// Windows' sound for the event, by its name (`Notification.Mail`).
    Event(&'static str),
    /// The file chosen for the event.
    File(PathBuf),
}

/// The sound a toast for `chime` plays, as this computer's Sounds settings have it: a file
/// chosen there as Windows can play it ([`copy::playable`], a copy kept in a folder of
/// MailCraft's own in the user's temporary folder, apart from the mail it hands other apps),
/// else Windows' own sound for the event.
pub fn for_toast(chime: Chime) -> Sound {
    let var = |n: &str| std::env::var(n).ok();
    let Some(event) = event(chime) else { return Sound::Silent };
    match chosen_with(chime, current, var, |p| p.is_file()) {
        Sound::File(file) => {
            let media = PathBuf::from(expand(r"%SystemRoot%\Media", &var));
            let copies = mailcraft_engine::store::scratch_dir("notification-sounds");
            copy::playable(&file, event, copies.as_deref(), &media).map_or(Sound::Event(event), Sound::File)
        }
        other => other,
    }
}

/// The event Windows' Sounds settings list `chime`'s sound under: New Mail Notification and
/// Calendar Reminder.
fn event(chime: Chime) -> Option<&'static str> {
    match chime {
        Chime::NewMail => Some("Notification.Mail"),
        Chime::Reminder => Some("Notification.Reminder"),
        Chime::Silent => None,
    }
}

/// [`chosen`], reading the settings' choice for an event with `current` (`None`: nothing
/// readable there), the environment with `var` and whether a file is there with `exists`.
fn chosen_with(
    chime: Chime,
    current: impl Fn(&str) -> Option<String>,
    var: impl Fn(&str) -> Option<String>,
    exists: impl Fn(&Path) -> bool,
) -> Sound {
    let Some(event) = event(chime) else { return Sound::Silent };
    let Some(choice) = current(event) else { return Sound::Event(event) };
    let choice = choice.trim();
    if choice.is_empty() {
        // "(None)" in the Sounds settings: the person wants no sound for it.
        return Sound::Silent;
    }
    let path = PathBuf::from(expand(choice, &var));
    // A bare name is one of Windows' own sounds, in its Media folder, as PlaySound finds it.
    let path = if path.is_absolute() { path } else { PathBuf::from(expand(r"%SystemRoot%\Media", &var)).join(path) };
    // A file gone since it was chosen: Windows' sound, rather than none.
    if exists(&path) { Sound::File(path) } else { Sound::Event(event) }
}

/// The file the Sounds settings chose for `event`, as the registry keeps it (the current
/// scheme's, `HKCU\AppEvents\Schemes\Apps\.Default\<event>\.Current`): empty for "(None)".
fn current(event: &str) -> Option<String> {
    let key = windows_registry::CURRENT_USER.open(format!(r"AppEvents\Schemes\Apps\.Default\{event}\.Current")).ok()?;
    key.get_string("").ok()
}

/// `s` with each `%NAME%` that `var` knows replaced by its value, as Windows expands a
/// `REG_EXPAND_SZ` (the settings keep `%SystemRoot%\media\…`); one it doesn't know stays.
fn expand(s: &str, var: &impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match var(&after[..end]) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push('%');
                    rest = after;
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `path`'s `file:` address, as a toast's `<audio src>` takes one: `\` as `/`, and every byte
/// but letters, digits and `-._~/:` percent-encoded (a space, `#`, `%`, `&`, `é`).
pub fn file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    // A share's file (`\\server\share\…`) is `file://server/share/…`, a drive's `file:///C:/…`.
    let (prefix, rest) = match s.strip_prefix("//") {
        Some(share) => ("file://", share),
        None => ("file:///", s.as_str()),
    };
    let mut out = String::from(prefix);
    for b in rest.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name {
            "SystemRoot" => Some(r"C:\Windows".into()),
            "USERPROFILE" => Some(r"C:\Users\Ana".into()),
            _ => None,
        }
    }

    /// Issue #308: the file chosen for New Mail Notification is the toast's, `%…%` expanded.
    #[test]
    fn the_file_chosen_in_the_sounds_settings_is_played() {
        let current = |e: &str| (e == "Notification.Mail").then(|| r"%USERPROFILE%\Music\Glöckchen Ton.wav".to_string());
        let sound = chosen_with(Chime::NewMail, current, env, |_| true);
        assert_eq!(sound, Sound::File(PathBuf::from(r"C:\Users\Ana\Music\Glöckchen Ton.wav")));
        let reminder = |e: &str| (e == "Notification.Reminder").then(|| r"D:\Sounds\gong.wav".to_string());
        assert_eq!(chosen_with(Chime::Reminder, reminder, env, |_| true), Sound::File(PathBuf::from(r"D:\Sounds\gong.wav")));
    }

    /// "(None)" chosen is no sound; nothing readable, or a file gone, is Windows' own sound; a
    /// bare name is in Windows' Media folder; a silent notification reads nothing.
    #[test]
    fn none_chosen_is_silent_and_a_missing_choice_is_windows_sound() {
        assert_eq!(chosen_with(Chime::NewMail, |_| Some(String::new()), env, |_| true), Sound::Silent);
        assert_eq!(chosen_with(Chime::NewMail, |_| None, env, |_| true), Sound::Event("Notification.Mail"));
        assert_eq!(chosen_with(Chime::NewMail, |_| Some(r"C:\gone.wav".into()), env, |_| false), Sound::Event("Notification.Mail"));
        let bare = chosen_with(Chime::Reminder, |_| Some("chimes.wav".into()), env, |_| true);
        assert_eq!(bare, Sound::File(PathBuf::from(r"C:\Windows\Media\chimes.wav")));
        assert_eq!(chosen_with(Chime::Silent, |_| panic!("read"), env, |_| true), Sound::Silent);
    }

    #[test]
    fn expanding_keeps_what_it_doesnt_know() {
        assert_eq!(expand(r"%SystemRoot%\media\a.wav", &env), r"C:\Windows\media\a.wav");
        assert_eq!(expand("100% %NOPE% %SystemRoot%", &env), r"100% %NOPE% C:\Windows");
        assert_eq!(expand("%%", &env), "%%");
        assert_eq!(expand("%SystemRoot", &env), "%SystemRoot");
        assert_eq!(expand("é%SystemRoot%é", &env), r"éC:\Windowsé");
    }

    #[test]
    fn a_files_address_is_encoded() {
        assert_eq!(file_uri(Path::new(r"C:\Windows\Media\Windows Notify Email.wav")), "file:///C:/Windows/Media/Windows%20Notify%20Email.wav");
        assert_eq!(file_uri(Path::new(r"C:\Musik\Glöckchen #1 & 50%.wav")), "file:///C:/Musik/Gl%C3%B6ckchen%20%231%20%26%2050%25.wav");
        assert_eq!(file_uri(Path::new(r"\\nas\sounds\ding.wav")), "file://nas/sounds/ding.wav");
    }
}
