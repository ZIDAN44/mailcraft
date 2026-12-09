//! How the cache puts files on disk: a file is replaced in one step, so a reader sees the old
//! contents or the new ones and never half of either, and what MailCraft writes stays its owner's.
//! The writing itself is craft-libs' `craft-atomic`, which the other Craft apps' saves use: the
//! new contents go to a file made new beside the target (never through one already at its name),
//! flushed to the disk (on a Mac fully, or plainly where a network share can't), and renamed over
//! it, tried again while another program holds the file a moment on Windows.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use craft_atomic::{AtomicFs, NewFilePermissions, RealFs, RenameRetry, WriteOptions};

use crate::{Result, io_err};

thread_local! {
    /// This thread may wait seconds for a file another program holds ([`patient`]).
    static PATIENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Let this thread wait out a file held for seconds before a write to it counts as failed: the
/// thread for marks ([`crate::Store::mark_later`]), which nothing waits on but a reader that
/// waits up to ten seconds anyway. An antivirus scanning a list it wrote, on a busy computer,
/// held it past a rename's own retries (under a second), and the mark failed: the window took
/// it back, a message marked complete flagged again. The window's thread keeps the short
/// retries, so a file held for good never stops its frame for long. Not in the browser, where
/// the marks have no thread of their own.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn patient() {
    PATIENT.set(true);
}

/// The retries of a rename on this thread: craft-atomic's own (Windows: 7, about 0.7 s in all),
/// or on a [`patient`] thread 30 (about 5 s: each 200 ms at most).
fn retry() -> RenameRetry {
    let own = RenameRetry::platform();
    if PATIENT.get() && own.attempts > 0 { RenameRetry { attempts: 30, ..own } } else { own }
}

/// The renames under way here, each holding it shared ([`renaming`]); a read that has to know
/// none is holds it alone ([`with_none_renaming`]).
#[cfg(windows)]
static RENAMES: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// One rename made, known to [`with_none_renaming`] while it lasts.
fn renaming<T>(rename: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    let _under_way = RENAMES.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    rename()
}

/// `look` made while no rename is under way in this process. On Windows a file being replaced is
/// nowhere for a moment: its old name goes before the new file gets it (microseconds, but up to
/// seconds measured while the disk is busy). A file not found may be just that.
#[cfg(windows)]
pub(crate) fn with_none_renaming<T>(look: impl FnOnce() -> T) -> T {
    let _none = RENAMES.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    look()
}

/// The real disk, its renames made through [`renaming`].
struct Disk;

impl AtomicFs for Disk {
    fn create_new(&self, path: &Path, permissions: NewFilePermissions) -> io::Result<File> {
        RealFs.create_new(path, permissions)
    }
    fn sync(&self, file: &File) -> io::Result<()> {
        RealFs.sync(file)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        renaming(|| RealFs.rename(from, to))
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.hard_link(from, to)
    }
    fn remove(&self, path: &Path) -> io::Result<()> {
        RealFs.remove(path)
    }
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        RealFs.sync_dir(dir)
    }
    fn set_permissions(&self, file: &File, perms: fs::Permissions) -> io::Result<()> {
        RealFs.set_permissions(file, perms)
    }
    #[cfg(unix)]
    fn set_group(&self, file: &File, gid: u32) -> io::Result<()> {
        RealFs.set_group(file, gid)
    }
}

/// Replaces `path` with `bytes`: they go to a scratch file beside it, are flushed to the disk, and
/// the scratch file is then renamed over `path`. Missing folders are made first. On any failure
/// the scratch file is removed and `path` keeps what it had. A new file, on Unix, is its owner's
/// only (the cache holds mail, and the computer may be shared).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
        fs::create_dir_all(folder).map_err(io_err(folder))?;
    }
    WriteOptions::default()
        .with_new_file_permissions(NewFilePermissions::Private)
        .atomic_write_custom(&Disk, retry(), path, bytes)
        .map_err(io_err(path))
}

/// Make a rename to `path` last too: its folder flushed to the disk, so a power cut can't bring
/// back the old name. Unix only (Windows can't open a folder to flush it); best effort. (Data
/// files compact natively only.)
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sync_folder_of(path: &Path) {
    #[cfg(unix)]
    if let Some(folder) = path.parent()
        && let Ok(handle) = fs::File::open(folder)
    {
        let _ = handle.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Renames `from` to `to`. On Windows a file another program has open for a moment (OneDrive
/// syncing Documents, an antivirus scan, the search indexer) refuses the rename with a sharing
/// or lock violation, or access denied: it's tried again for up to about a second before that
/// counts as a failure (craft-atomic's `retry_rename`).
pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    craft_atomic::retry_rename(retry(), || {
        let renamed = renaming(|| fs::rename(from, to));
        #[cfg(test)]
        if renamed.is_err() {
            RENAME_REFUSED.with_borrow_mut(|heard| heard.as_mut().map(|h| h()));
        }
        renamed
    })
}

#[cfg(test)]
thread_local! {
    /// Tests: told of each rename on this thread that was refused, before it's tried again (a
    /// test holding the file lets go of it once its rename has been seen refused).
    pub(crate) static RENAME_REFUSED: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) };
}

/// Makes the cache's folder if it isn't there. On Unix a folder that others can get into is
/// closed to everyone but its owner (0700); one already closed is left as it is.
pub(crate) fn private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).map_err(io_err(dir))?;
    #[cfg(unix)]
    close_to_others(dir);
    Ok(())
}

/// Takes away group and world access to `dir`, when it has any. Best effort.
#[cfg(unix)]
fn close_to_others(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    const OTHERS: u32 = 0o077;
    let open_to_others = fs::metadata(dir).map(|m| m.permissions().mode() & OTHERS != 0).unwrap_or(false);
    if open_to_others {
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::scratch;

    /// Written whole or not at all, readable by its owner only on Unix.
    #[test]
    fn written_whole_and_private() {
        let root = scratch("replace");
        let target = root.join("nested").join("state.json");
        for contents in [&b"first"[..], b"second, longer", b"third"] {
            write_atomic(&target, contents).unwrap();
            assert_eq!(fs::read(&target).unwrap(), contents);
        }
        let names: Vec<_> = fs::read_dir(root.join("nested")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("state.json")], "scratch files are gone");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let bits = |at: &Path| 0o777 & fs::metadata(at).map(|m| m.permissions().mode()).unwrap();
            assert_eq!(bits(&target), 0o600);
            fs::set_permissions(&root, fs::Permissions::from_mode(0o750)).unwrap();
            private_dir(&root).unwrap();
            assert_eq!(bits(&root), 0o700, "a folder others could enter is closed");
        }
    }

    /// A link at the target's name is kept, and the file it names written (as the other Craft
    /// apps' saves do); nothing is written through a file waiting at a scratch name.
    #[cfg(unix)]
    #[test]
    fn a_link_is_kept_and_its_file_written() {
        let root = scratch("replace-link");
        fs::create_dir_all(&root).unwrap();
        let real = root.join("real.json");
        fs::write(&real, b"old").unwrap();
        let link = root.join("link.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");
    }

    /// On Windows a file being replaced is nowhere for a moment, inside the rename. A read then
    /// (a store's own files, and those beside its data files) waits for the rename and gets the
    /// file: it was taken for one that isn't there, the changes waiting or the accounts read as
    /// none. The rename is held half-way here; a file that really isn't there is still not found.
    #[cfg(windows)]
    #[test]
    fn a_file_being_replaced_is_never_read_as_missing() {
        for (name, packed) in [("gap-disk", false), ("gap-packed", true)] {
            let root = scratch(name);
            let store = if packed { crate::Store::open_packed(&root, &root) } else { crate::Store::open(&root) }.unwrap();
            store.save_doc("rules.json", &vec![1, 2, 3]).unwrap();
            let (file, aside) = (root.join("rules.json"), root.join("rules.aside"));
            let (half_way, at_half) = std::sync::mpsc::channel();
            let replacing = std::thread::spawn(move || {
                renaming(|| {
                    fs::rename(&file, &aside).unwrap();
                    half_way.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    fs::rename(&aside, &file).unwrap();
                });
            });
            at_half.recv().unwrap();
            assert_eq!(store.load_doc::<Vec<i32>>("rules.json").unwrap(), [1, 2, 3], "{name}");
            replacing.join().unwrap();
            assert!(store.load_doc::<Vec<i32>>("none.json").unwrap().is_empty());
        }
    }

    /// On Windows itself: a file held open by another program (no delete sharing, as OneDrive or
    /// an antivirus holds one) refuses a plain rename; held for 150 ms, it's written once let go.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_still_written() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("held");
        fs::create_dir_all(&d).unwrap();
        let target = d.join("accounts.json");
        fs::write(&target, b"old").unwrap();
        const SHARE_READ: u32 = 1;
        let held = fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&target).unwrap();
        let scratch = d.join("scratch.part");
        fs::write(&scratch, b"new").unwrap();
        assert!(fs::rename(&scratch, &target).is_err(), "Windows refuses a plain rename over it");
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(held);
        });
        write_atomic(&target, b"new").unwrap();
        letting_go.join().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }
}
