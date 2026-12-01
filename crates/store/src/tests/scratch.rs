//! Issue #336: the folders files are handed to other apps in are cleared of what's old enough,
//! and of the folders that leaves empty; what was handed a moment ago, or is held, stays.

use std::time::{Duration, SystemTime};

use super::*;

/// A file at `path` (its folder made) last written `ago` before `now`.
fn written(path: &Path, ago: Duration, now: SystemTime) {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(path, b"%PDF").unwrap();
    let at = now.checked_sub(ago).unwrap();
    fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
}

/// The files under `dir`, by their paths under `root` with `/`, in order.
fn left(dir: &Path, root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().map(std::result::Result::unwrap) {
        if e.file_type().unwrap().is_dir() {
            out.extend(left(&e.path(), root));
        } else {
            out.push(e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
    out.sort();
    out
}

/// As MailCraft closes: what was handed out before goes, numbered folders left empty with it; a
/// file handed a moment ago stays (its app may not have opened it yet), and so does its folder.
/// A file dated well after now (a clock put back since) goes as an old one.
#[test]
fn closing_clears_all_but_what_was_just_handed() {
    let dir = scratch("handed");
    let now = SystemTime::now();
    let minutes = |n: u64| Duration::from_secs(n * 60);
    written(&dir.join("old.pdf"), minutes(3), now);
    written(&dir.join("2").join("held before.docx"), minutes(30), now);
    written(&dir.join("3").join("just printed.pdf"), Duration::from_secs(5), now);
    written(&dir.join("just opened.pdf"), Duration::ZERO, now);
    let later = dir.join("from a clock ahead.pdf");
    written(&later, Duration::ZERO, now);
    fs::File::options().write(true).open(&later).unwrap().set_modified(now + Duration::from_secs(48 * 3600)).unwrap();

    clear_older(&dir, JUST_HANDED, now);
    assert_eq!(left(&dir, &dir), ["3/just printed.pdf", "just opened.pdf"]);
    assert!(!dir.join("2").exists(), "a numbered folder left empty goes");

    // Nothing to leave behind (a portable copy): all of it, and the folder.
    clear_older(&dir, Duration::ZERO, now);
    assert!(!dir.exists());
}

/// As MailCraft starts: only what's a day old or more goes. Another MailCraft window (another
/// data folder) shares these folders, and what it handed out this morning stays.
#[test]
fn starting_clears_only_what_was_left_from_before() {
    let dir = scratch("left-over");
    let now = SystemTime::now();
    let hours = |n: u64| Duration::from_secs(n * 3600);
    written(&dir.join("this morning.pdf"), hours(3), now);
    written(&dir.join("2").join("last week.pdf"), hours(24 * 7), now);
    clear_older(&dir, LEFT_OVER, now);
    assert!(dir.join("this morning.pdf").exists());
    assert!(!dir.join("2").exists());
}

/// On Windows, a file an app holds open (as Word holds the one it shows) can't be removed: it
/// stays, nothing else is held up, and it goes at a later clear once let go.
#[cfg(windows)]
#[test]
fn a_file_an_app_holds_stays_for_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = scratch("held-open");
    let now = SystemTime::now();
    let held = dir.join("report.docx");
    written(&held, Duration::from_secs(600), now);
    written(&dir.join("other.pdf"), Duration::from_secs(600), now);
    let app = fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
    clear_older(&dir, JUST_HANDED, now);
    assert!(held.exists() && !dir.join("other.pdf").exists());
    drop(app);
    clear_older(&dir, JUST_HANDED, now);
    assert!(!dir.exists());
}
