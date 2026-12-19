//! Where the store's files live: on disk, in data files, or in memory; and which of them each
//! path goes to (an online-only account's are held in memory).

use super::*;

pub(super) mod atomic;
pub(super) mod leases;
mod memory;

/// Where the files live.
#[derive(Clone, Debug)]
pub(super) enum Files {
    Disk,
    /// Each account in one data file (`packed.rs`), the rest on disk.
    #[cfg(not(target_arch = "wasm32"))]
    Packed(Arc<packed::Packs>),
    /// The files, and the paths changed since they were last taken (when that's tracked).
    Memory(Arc<Mutex<BTreeMap<PathBuf, Vec<u8>>>>, Arc<Mutex<Option<std::collections::BTreeSet<PathBuf>>>>),
    /// Memory whose reads or writes of some files fail, as a disk or a data file can
    /// ([`Store::failing`]): what a store error loses is tested with it.
    Failing(Arc<Faults>),
}

/// The files of [`Files::Failing`], and the file-name endings whose reads and writes fail now.
#[derive(Debug)]
pub(super) struct Faults {
    pub(super) files: Files,
    pub(super) reads: Mutex<Option<String>>,
    pub(super) writes: Mutex<Option<String>>,
    /// Told each path as it's read or written, before it is ([`Store::watch_files`]).
    pub(super) watch: Mutex<Option<Watch>>,
}

/// What a test has told of each file read or written.
#[derive(Clone)]
pub(super) struct Watch(Arc<dyn Fn(&Path) + Send + Sync>);

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watch")
    }
}

impl Faults {
    /// Tell the test watching, if one is, that `p` is about to be read or written.
    fn tell(&self, p: &Path) {
        let watch = self.watch.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some(Watch(told)) = watch {
            told(p);
        }
    }

    /// An error when `rule` names how `p` ends: never "not found", which the store reads as an
    /// empty file. A rule starting with `!` is a damaged file (invalid data), and one starting
    /// with `#` a full drive, not a failing disk. Several endings are separated by `|`.
    fn check(rule: &Mutex<Option<String>>, p: &Path) -> io::Result<()> {
        let rule = rule.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(rule) = rule.as_deref() else { return Ok(()) };
        let path = p.to_string_lossy().replace('\\', "/");
        let named = |ends: &str| ends.split('|').any(|end| path.ends_with(end));
        if let Some(end) = rule.strip_prefix('#') {
            return if named(end) { Err(io::Error::new(io::ErrorKind::StorageFull, "full on purpose")) } else { Ok(()) };
        }
        let (damaged, end) = match rule.strip_prefix('!') {
            Some(end) => (true, end),
            None => (false, rule),
        };
        if !named(end) {
            return Ok(());
        }
        Err(if damaged { io::Error::new(io::ErrorKind::InvalidData, "damaged on purpose") } else { io::Error::other("failed on purpose") })
    }
}

fn not_found() -> io::Error {
    io::Error::from(io::ErrorKind::NotFound)
}

/// How long a read refused as its file is replaced or removed is tried again, at most.
#[cfg(windows)]
const REFUSED_FOR: std::time::Duration = std::time::Duration::from_millis(500);

/// A file read from the disk. On Windows a read that comes as another thread replaces the file
/// (a new one renamed over it, as every write here does) or removes it is refused for a moment,
/// "access denied" (os error 5; for up to a tenth of a second, measured): callers took that for
/// a disk that fails (the changes waiting read by the worker as none, and not put back on a
/// folder it had just synced). It's read again, a few milliseconds apart, for half a second at
/// most: a file that stays refused (its permissions) is still an error. One not found is looked
/// for again with no rename under way here ([`atomic::with_none_renaming`]): as it's replaced it
/// is nowhere for a moment, and a file that isn't there reads as an empty one.
#[cfg(windows)]
pub(super) fn read_settled(p: &Path) -> io::Result<Vec<u8>> {
    let began = std::time::Instant::now();
    let read = || match fs::read(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => atomic::with_none_renaming(|| fs::read(p)),
        read => read,
    };
    read_again(read, || began.elapsed() < REFUSED_FOR, || std::thread::sleep(std::time::Duration::from_millis(5)))
}

/// `read`, again after each `wait` while it's refused ("access denied") and `still` says to go on.
#[cfg(any(windows, test))]
fn read_again(mut read: impl FnMut() -> io::Result<Vec<u8>>, mut still: impl FnMut() -> bool, mut wait: impl FnMut()) -> io::Result<Vec<u8>> {
    loop {
        match read() {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && still() => wait(),
            read => return read,
        }
    }
}

/// A file read from the disk, anywhere else: read once. A rename over a file or its removal
/// doesn't refuse a read there, so "access denied" is the file's permissions, an error at once
/// (and in the browser there's no clock to wait by).
#[cfg(not(windows))]
pub(super) fn read_settled(p: &Path) -> io::Result<Vec<u8>> {
    fs::read(p)
}

/// The files at or under `dir` in memory, from where they start in the map (paths sort by
/// component, so everything under a folder is together): an online-only account's listing,
/// move, removal or size doesn't pass over every other file.
fn entries_under<'a>(m: &'a BTreeMap<PathBuf, Vec<u8>>, dir: &'a Path) -> impl Iterator<Item = (&'a PathBuf, &'a Vec<u8>)> + 'a {
    use std::ops::Bound;
    m.range::<Path, _>((Bound::Included(dir), Bound::Unbounded)).take_while(move |(k, _)| k.starts_with(dir))
}

/// The paths at or under `dir` in memory ([`entries_under`]).
fn under<'a>(m: &'a BTreeMap<PathBuf, Vec<u8>>, dir: &'a Path) -> impl Iterator<Item = &'a PathBuf> + 'a {
    entries_under(m, dir).map(|(k, _)| k)
}

/// Each file under `p` on the disk, folders followed eight deep at most.
fn disk_files(p: &Path, depth: usize, each: &mut dyn FnMut(&fs::DirEntry)) {
    let Ok(rd) = fs::read_dir(p) else { return };
    for e in rd.filter_map(|e| e.ok()) {
        match e.file_type() {
            Ok(t) if t.is_dir() && depth < 8 => disk_files(&e.path(), depth + 1, each),
            Ok(t) if t.is_file() => each(&e),
            _ => {}
        }
    }
}

impl Files {
    pub(super) fn with<T>(m: &Arc<Mutex<BTreeMap<PathBuf, Vec<u8>>>>, f: impl FnOnce(&mut BTreeMap<PathBuf, Vec<u8>>) -> T) -> T {
        let mut g = m.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut g)
    }

    /// Note changed paths, when changes are tracked.
    fn mark<'a>(&self, paths: impl IntoIterator<Item = &'a Path>) {
        if let Files::Memory(_, changed) = self {
            let mut g = changed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(set) = g.as_mut() {
                set.extend(paths.into_iter().map(Path::to_path_buf));
            }
        }
    }

    /// How long the file at `p` is, without reading it (in a data file, without holding it whole).
    pub(super) fn len(&self, p: &Path) -> io::Result<u64> {
        match self {
            Files::Disk => std::fs::metadata(p).map(|m| m.len()),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.len(p),
            Files::Memory(m, _) => Files::with(m, |m| m.get(p).map(|b| b.len() as u64).ok_or_else(not_found)),
            Files::Failing(f) => {
                Faults::check(&f.reads, p)?;
                f.files.len(p)
            }
        }
    }

    pub(super) fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        match self {
            Files::Disk => read_settled(p),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.read(p),
            Files::Memory(m, _) => Files::with(m, |m| m.get(p).cloned().ok_or_else(not_found)),
            Files::Failing(f) => {
                f.tell(p);
                Faults::check(&f.reads, p)?;
                f.files.read(p)
            }
        }
    }

    pub(super) fn write(&self, p: &Path, bytes: &[u8]) -> Result<()> {
        match self {
            Files::Disk => write_atomic(p, bytes),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.write(p, bytes),
            Files::Memory(m, _) => {
                Files::with(m, |m| m.insert(p.to_path_buf(), bytes.to_vec()));
                self.mark([p]);
                Ok(())
            }
            Files::Failing(f) => {
                f.tell(p);
                Faults::check(&f.writes, p).map_err(io_err(p))?;
                f.files.write(p, bytes)
            }
        }
    }

    /// Many files at once (importing a data file: desktop only), moved into memory rather than
    /// copied.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn write_many(&self, items: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
        match self {
            Files::Packed(x) => x.write_many(&items),
            Files::Memory(m, _) => {
                let paths: Vec<PathBuf> = items.iter().map(|(p, _)| p.clone()).collect();
                Files::with(m, |m| m.extend(items));
                self.mark(paths.iter().map(PathBuf::as_path));
                Ok(())
            }
            _ => {
                for (p, bytes) in &items {
                    self.write(p, bytes)?;
                }
                Ok(())
            }
        }
    }

    /// Files read one at a time by `read` (`None`: gone, so skipped) and written as they come
    /// (an account moved between memory and the store's own files, [`Store::set_online_only`]):
    /// no more than one of them is held twice at once. A failure leaves none written in a data
    /// file (one transaction) or in memory (what was moved in goes again); elsewhere what was
    /// written before it stays.
    pub(super) fn write_each(&self, paths: &[PathBuf], read: &mut dyn FnMut(&Path) -> Result<Option<Vec<u8>>>) -> Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.write_each(paths, read),
            Files::Memory(m, _) => {
                // What each path held before, put back on a failure.
                let mut undo: Vec<(&Path, Option<Vec<u8>>)> = Vec::new();
                for p in paths {
                    match read(p) {
                        Ok(Some(bytes)) => undo.push((p.as_path(), Files::with(m, |m| m.insert(p.clone(), bytes)))),
                        Ok(None) => {}
                        Err(e) => {
                            Files::with(m, |m| {
                                for (p, before) in undo.into_iter().rev() {
                                    match before {
                                        Some(bytes) => m.insert(p.to_path_buf(), bytes),
                                        None => m.remove(p),
                                    };
                                }
                            });
                            return Err(e);
                        }
                    }
                }
                self.mark(undo.into_iter().map(|(p, _)| p));
                Ok(())
            }
            _ => {
                for p in paths {
                    if let Some(bytes) = read(p)? {
                        self.write(p, &bytes)?;
                    }
                }
                Ok(())
            }
        }
    }

    /// Sources made ready for the store ([`Store::prepare`]), moved in: one transaction per data
    /// file, durable or not; elsewhere each is written as it is.
    pub(super) fn write_prepared(&self, items: Vec<(PathBuf, Prepared)>, durable: bool) -> Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.write_prepared(items, durable),
            // Written as they come: as durable as anything else here.
            _ => {
                let _ = durable;
                for (p, prepared) in items {
                    let raw = prepared.into_raw().map_err(io_err(&p))?;
                    self.write(&p, &raw)?;
                }
                Ok(())
            }
        }
    }

    /// Sources and the documents describing them ([`Store::write_batch`]): in a data file one
    /// sealed transaction; elsewhere the sources first, then the documents.
    pub(super) fn write_batch(&self, items: Vec<(PathBuf, Prepared)>, docs: Vec<(PathBuf, Vec<u8>)>, reopened: u64) -> Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.write_batch(items, docs, reopened),
            _ => {
                let _ = reopened;
                self.write_prepared(items, true)?;
                for (p, bytes) in &docs {
                    self.write(p, bytes)?;
                }
                Ok(())
            }
        }
    }

    /// Files written and removed together (a search index's meta and what it no longer uses): in a
    /// data file one transaction, sealed when `seal` (otherwise a batch not waited for);
    /// elsewhere `put` written first, then `gone` removed (one not there is no matter).
    pub(super) fn replace(&self, put: Option<(&Path, &[u8])>, gone: &[PathBuf], seal: bool) -> Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.replace(put, gone, seal),
            _ => {
                let _ = seal;
                if let Some((p, bytes)) = put {
                    self.write(p, bytes)?;
                }
                for p in gone {
                    if let Err(e) = self.remove_file(p)
                        && e.kind() != io::ErrorKind::NotFound
                    {
                        log::warn!("{}: not removed: {e}", p.display());
                    }
                }
                Ok(())
            }
        }
    }

    /// Whether what goes under `dir` is kept in a data file.
    pub(super) fn packs(&self, dir: &Path) -> bool {
        let _ = dir;
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(_) => true,
            _ => false,
        }
    }

    /// Seal the data file of the account at `dir` ([`Store::seal`]).
    pub(super) fn seal(&self, dir: &Path) -> Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.seal(dir),
            _ => {
                let _ = dir;
                Ok(())
            }
        }
    }

    /// Seal every data file, and each commit from here on ([`Store::seal_all`]).
    pub(super) fn seal_all(&self) -> Result<()> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.seal_all(),
            _ => Ok(()),
        }
    }

    pub(super) fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        match self {
            Files::Disk => atomic::rename(from, to),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.rename(from, to),
            Files::Memory(m, _) => {
                let moved = Files::with(m, |m| {
                    let moving: Vec<PathBuf> = under(m, from).cloned().collect();
                    let mut moved = Vec::new();
                    for k in moving {
                        if let (Some(v), Ok(rest)) = (m.remove(&k), k.strip_prefix(from)) {
                            let new = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
                            m.insert(new.clone(), v);
                            moved.extend([k, new]);
                        }
                    }
                    moved
                });
                if moved.is_empty() {
                    return Err(not_found());
                }
                self.mark(moved.iter().map(PathBuf::as_path));
                Ok(())
            }
            Files::Failing(f) => {
                Faults::check(&f.writes, from)?;
                Faults::check(&f.writes, to)?;
                f.files.rename(from, to)
            }
        }
    }

    pub(super) fn remove_file(&self, p: &Path) -> io::Result<()> {
        match self {
            Files::Disk => fs::remove_file(p),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.remove_file(p),
            Files::Memory(m, _) => {
                Files::with(m, |m| m.remove(p).map(|_| ()).ok_or_else(not_found))?;
                self.mark([p]);
                Ok(())
            }
            Files::Failing(f) => {
                Faults::check(&f.writes, p)?;
                f.files.remove_file(p)
            }
        }
    }

    pub(super) fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        match self {
            Files::Disk => fs::remove_dir_all(p),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.remove_dir_all(p),
            Files::Memory(m, _) => {
                let gone: Vec<PathBuf> = Files::with(m, |m| {
                    let gone: Vec<PathBuf> = under(m, p).cloned().collect();
                    for k in &gone {
                        m.remove(k);
                    }
                    gone
                });
                if gone.is_empty() {
                    return Err(not_found());
                }
                self.mark(gone.iter().map(PathBuf::as_path));
                Ok(())
            }
            Files::Failing(f) => {
                Faults::check(&f.writes, p)?;
                f.files.remove_dir_all(p)
            }
        }
    }

    pub(super) fn is_file(&self, p: &Path) -> bool {
        match self {
            Files::Disk => p.is_file(),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.is_file(p),
            Files::Memory(m, _) => Files::with(m, |m| m.contains_key(p)),
            Files::Failing(f) => f.files.is_file(p),
        }
    }

    pub(super) fn exists(&self, p: &Path) -> bool {
        match self {
            Files::Disk => p.exists(),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.exists(p),
            Files::Memory(m, _) => Files::with(m, |m| under(m, p).next().is_some()),
            Files::Failing(f) => f.files.exists(p),
        }
    }

    /// The files directly in a folder, by name.
    pub(super) fn list(&self, dir: &Path) -> Vec<(String, PathBuf)> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.list(dir),
            Files::Disk => {
                let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path())))
                    .collect()
            }
            Files::Memory(m, _) => Files::with(m, |m| {
                under(m, dir).filter(|k| k.parent() == Some(dir)).filter_map(|k| Some((k.file_name()?.to_str()?.to_string(), k.clone()))).collect()
            }),
            Files::Failing(f) => f.files.list(dir),
        }
    }

    /// Every file under a folder, at any depth.
    pub(super) fn walk(&self, dir: &Path) -> Vec<PathBuf> {
        match self {
            Files::Disk => {
                let mut out = Vec::new();
                disk_files(dir, 0, &mut |e| out.push(e.path()));
                out
            }
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.walk(dir),
            Files::Memory(m, _) => Files::with(m, |m| under(m, dir).cloned().collect()),
            Files::Failing(f) => f.files.walk(dir),
        }
    }

    /// Bytes under a folder.
    pub(super) fn size(&self, dir: &Path) -> u64 {
        let disk = || {
            let mut bytes = 0u64;
            disk_files(dir, 0, &mut |e| bytes = bytes.saturating_add(e.metadata().map(|m| m.len()).unwrap_or(0)));
            bytes
        };
        match self {
            Files::Disk => disk(),
            #[cfg(not(target_arch = "wasm32"))]
            Files::Packed(x) => x.size(dir).unwrap_or_else(disk),
            Files::Memory(m, _) => Files::with(m, |m| entries_under(m, dir).map(|(_, v)| v.len() as u64).fold(0u64, u64::saturating_add)),
            Files::Failing(f) => f.files.size(dir),
        }
    }
}

/// Where each path goes: an account kept online only ([`Store::set_online_only`]) in memory,
/// everything else in the store's own files.
#[derive(Clone, Debug)]
pub(super) struct Routed {
    pub(super) root: PathBuf,
    pub(super) main: Files,
    /// The online-only accounts' files: never written anywhere.
    pub(super) held: Files,
    /// Those accounts (their folder names, `safe_segment`).
    pub(super) online: Arc<Mutex<std::collections::BTreeSet<String>>>,
}

impl Routed {
    pub(super) fn new(root: &Path, main: Files) -> Routed {
        Routed { root: root.to_path_buf(), main, held: Files::Memory(Arc::default(), Arc::default()), online: Arc::default() }
    }

    pub(super) fn online(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeSet<String>> {
        self.online.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The files a path is in: an online-only account's are held in memory.
    fn at(&self, p: &Path) -> &Files {
        let account = p.strip_prefix(&self.root).ok().and_then(|r| r.iter().next()).and_then(|a| a.to_str());
        match account {
            Some(a) if self.online().contains(a) => &self.held,
            _ => &self.main,
        }
    }

    pub(super) fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        self.at(p).read(p)
    }

    pub(super) fn len(&self, p: &Path) -> io::Result<u64> {
        self.at(p).len(p)
    }

    pub(super) fn write(&self, p: &Path, bytes: &[u8]) -> Result<()> {
        self.at(p).write(p, bytes)
    }

    /// Files split between memory and the store's own by moving them (they were copied: every
    /// source of an import once more).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn write_many(&self, items: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
        let (held, main): (Vec<_>, Vec<_>) = items.into_iter().partition(|(p, _)| self.is_held(p));
        if !held.is_empty() {
            self.held.write_many(held)?;
        }
        if main.is_empty() { Ok(()) } else { self.main.write_many(main) }
    }

    pub(super) fn write_prepared(&self, items: Vec<(PathBuf, Prepared)>, durable: bool) -> Result<()> {
        let (held, main): (Vec<_>, Vec<_>) = items.into_iter().partition(|(p, _)| self.is_held(p));
        if !held.is_empty() {
            self.held.write_prepared(held, durable)?;
        }
        if main.is_empty() { Ok(()) } else { self.main.write_prepared(main, durable) }
    }

    /// [`Files::write_batch`] for an account's files, all under its folder `dir`.
    pub(super) fn write_batch(&self, dir: &Path, items: Vec<(PathBuf, Prepared)>, docs: Vec<(PathBuf, Vec<u8>)>, reopened: u64) -> Result<()> {
        self.at(dir).write_batch(items, docs, reopened)
    }

    /// [`Files::replace`] for files all under `dir`.
    pub(super) fn replace(&self, dir: &Path, put: Option<(&Path, &[u8])>, gone: &[PathBuf], seal: bool) -> Result<()> {
        self.at(dir).replace(put, gone, seal)
    }

    fn is_held(&self, p: &Path) -> bool {
        std::ptr::eq(self.at(p), &self.held)
    }

    pub(super) fn packs(&self, dir: &Path) -> bool {
        self.at(dir).packs(dir)
    }

    pub(super) fn seal(&self, dir: &Path) -> Result<()> {
        self.at(dir).seal(dir)
    }

    /// The held files are memory: only the store's own have data files to seal.
    pub(super) fn seal_all(&self) -> Result<()> {
        self.main.seal_all()
    }

    pub(super) fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.at(from).rename(from, to)
    }

    pub(super) fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.at(p).remove_file(p)
    }

    pub(super) fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        self.at(p).remove_dir_all(p)
    }

    pub(super) fn is_file(&self, p: &Path) -> bool {
        self.at(p).is_file(p)
    }

    pub(super) fn exists(&self, p: &Path) -> bool {
        self.at(p).exists(p)
    }

    pub(super) fn list(&self, dir: &Path) -> Vec<(String, PathBuf)> {
        self.at(dir).list(dir)
    }

    pub(super) fn size(&self, dir: &Path) -> u64 {
        self.at(dir).size(dir)
    }
}

#[cfg(test)]
impl Store {
    /// From now on, a [`Store::failing`] cache tells `told` each path it reads or writes, just
    /// before it does (`None`: no more).
    pub(crate) fn watch_files(&self, told: Option<Arc<dyn Fn(&Path) + Send + Sync>>) {
        if let Files::Failing(f) = &self.files.main {
            *f.watch.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = told.map(Watch);
        }
    }
}

#[cfg(test)]
mod tests;
