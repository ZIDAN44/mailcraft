//! The user's LDAP directories (issue #536): each asked on a thread of its own, over a connection
//! kept between searches, as names are typed one letter after another. Every search is answered,
//! and one directory that's slow or down holds up neither the others nor any mail.

use mailcraft_model::{Checked, CheckedAt, DirectoryPerson, LdapDirectory};

use super::checking::checked;
use super::routing::threads::spawn;
use super::*;
use crate::ldap::Client;

/// How long a connection is kept with nothing asked on it.
const KEPT_FOR: Duration = Duration::from_secs(60);
const OFFLINE: &str = "MailCraft is working offline";

/// The directories being asked, by id, and their passwords' keychain.
#[derive(Default)]
pub(super) struct Lines {
    open: HashMap<String, Line>,
    keychain: Option<Arc<Keychain>>,
}

/// A directory's thread, as the pool holds it: it ends once `queries` is dropped.
struct Line {
    directory: LdapDirectory,
    /// `None` once MailCraft works offline.
    queries: Option<Sender<String>>,
    /// Working offline since: what still waits isn't asked.
    offline: Arc<AtomicBool>,
    /// The directory was changed or removed: what's still being asked of it as it was isn't
    /// said (the engine no longer waits for it).
    over: Arc<AtomicBool>,
}

type KeychainWork = Box<dyn FnOnce(&dyn Credentials) + Send>;

/// The directories' passwords in the keychain. The keychain may ask the user first (macOS), so
/// they're kept and forgotten on a thread of its own, in the order asked, never on the window's.
struct Keychain {
    creds: Arc<dyn Credentials>,
    queue: Mutex<Option<Sender<KeychainWork>>>,
}

impl Keychain {
    fn work(&self, work: KeychainWork) {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.is_none() {
            let (tx, rx) = mpsc::channel::<KeychainWork>();
            let creds = self.creds.clone();
            *queue = spawn("ldap-keys", move || rx.iter().for_each(|work| work(&*creds))).ok().map(|_| tx);
        }
        match &*queue {
            // Its thread ended, or couldn't start: done here.
            Some(q) => q.send(work).unwrap_or_else(|mpsc::SendError(work)| work(&*self.creds)),
            None => work(&*self.creds),
        }
    }

    /// The password kept for `d`, once those given or forgotten before are; not on the window's
    /// thread.
    fn kept(&self, d: &LdapDirectory) -> Option<String> {
        if d.anonymous() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        let (keeper, what) = (keeper(d), d.secret_name());
        self.work(Box::new(move |creds| {
            let _ = tx.send(creds.get_secret(&keeper, &what));
        }));
        rx.recv().ok().flatten()
    }
}

/// The account a directory's password is kept under: only its id counts.
fn keeper(d: &LdapDirectory) -> AccountConfig {
    AccountConfig { id: d.id.clone(), ..AccountConfig::default() }
}

/// MailCraft closing: a password just given is kept first, in a moment.
impl Drop for Lines {
    fn drop(&mut self) {
        if let Some(k) = &self.keychain {
            let (tx, rx) = mpsc::channel();
            k.work(Box::new(move |_| {
                let _ = tx.send(());
            }));
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

impl Lines {
    /// Work offline: each connection is closed once what's being asked on it is answered.
    pub(super) fn close(&mut self) {
        for line in self.open.values_mut() {
            line.offline.store(true, Ordering::Relaxed);
            line.queries = None;
        }
    }

    fn end(&mut self, id: &str) {
        if let Some(line) = self.open.remove(id) {
            line.over.store(true, Ordering::Relaxed);
        }
    }
}

impl Pool {
    fn ldap_keychain(&mut self) -> Arc<Keychain> {
        let creds = &self.creds;
        self.ldap.keychain.get_or_insert_with(|| Arc::new(Keychain { creds: creds.clone(), queue: Mutex::default() })).clone()
    }

    /// Look `query` up in a directory; answered with [`Event::Directory`].
    pub(super) fn search_ldap(&mut self, directory: LdapDirectory, query: String) {
        if self.offline {
            return answer(&self.sink, &directory.id, query, Err(OFFLINE.into()));
        }
        let same = |l: &Line| (&l.directory.server, &l.directory.base, &l.directory.user) == (&directory.server, &directory.base, &directory.user);
        if self.ldap.open.get(&directory.id).is_some_and(|l| !same(l)) {
            self.ldap.end(&directory.id);
        }
        // A thread that ended by itself gives the search back, for another.
        let before = self.ldap.open.get(&directory.id);
        let query = match before.and_then(|l| l.queries.as_ref()) {
            Some(queries) => match queries.send(query) {
                Ok(()) => return,
                Err(mpsc::SendError(q)) => q,
            },
            None => query,
        };
        // One left as MailCraft went offline may be answering still: it ends with this one.
        let over = before.map_or_else(|| Arc::new(AtomicBool::new(false)), |l| l.over.clone());
        let offline = Arc::new(AtomicBool::new(false));
        let (queries, asked) = mpsc::channel();
        let line = Asking {
            directory: directory.clone(),
            keychain: self.ldap_keychain(),
            sink: self.sink.clone(),
            offline: offline.clone(),
            over: over.clone(),
        };
        if let Err(e) = spawn("mail-ldap", move || line.run(&asked)) {
            return answer(&self.sink, &directory.id, query, Err(format!("it couldn't be asked: {e}")));
        }
        let _ = queries.send(query);
        self.ldap.open.insert(directory.id.clone(), Line { directory, queries: Some(queries), offline, over });
    }

    /// Connect to a directory, sign in and look for anyone; answered with [`Event::LdapChecked`].
    pub(super) fn check_ldap(&mut self, check: u64, directory: LdapDirectory, password: Option<Secret>) {
        let failed = |error: String| Checked::Failed { error, at: CheckedAt::Other, certificate: None };
        if self.offline {
            let why = "MailCraft is working offline: turn Work offline off to check the directory";
            return self.sink.emit(Event::LdapChecked { check, result: failed(why.into()), found: false });
        }
        let (sink, keychain) = (self.sink.clone(), self.ldap_keychain());
        let spawned = spawn("ldap-check", move || {
            let (result, found) = checked_directory(&directory, password.map(|p| p.0), &keychain);
            sink.emit(Event::LdapChecked { check, result, found });
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::LdapChecked { check, result: failed(format!("the check couldn't start: {e}")), found: false });
        }
    }

    /// Keep a directory's password, or (an empty one) forget it; its next search signs in anew.
    pub(super) fn keep_ldap_password(&mut self, directory: &LdapDirectory, password: &Secret) {
        self.ldap.end(&directory.id);
        let (d, password, sink) = (directory.clone(), password.clone(), self.sink.clone());
        self.ldap_keychain().work(Box::new(move |creds| {
            let (keeper, what) = (keeper(&d), d.secret_name());
            if password.0.is_empty() {
                creds.delete_secret(&keeper, &what);
            } else if let Err(e) = creds.set_secret(&keeper, &what, &password.0) {
                let message = format!("the password could not be saved in the keychain: {e}");
                // The log has its id, the user its name.
                log::warn!("{}: {message}", d.id);
                sink.emit(Event::Notice { account: d.name, message });
            }
        }));
    }
}

/// How `d` checks, signed in to with `password` (`None`: the one kept), and whether anyone was
/// found there.
fn checked_directory(d: &LdapDirectory, password: Option<String>, keychain: &Keychain) -> (Checked, bool) {
    let password = password.or_else(|| keychain.kept(d));
    let mut client = match Client::open(d, password.as_deref()) {
        Ok(c) => c,
        Err(e) => return (checked(Err(e)), false),
    };
    match client.search(None) {
        Ok(people) => (Checked::Ok, !people.is_empty()),
        // Connected and signed in: what's left to refuse is where it's searched.
        Err(e @ NetError::Refused(_)) => (Checked::Failed { error: e.to_string(), at: CheckedAt::SearchBase, certificate: None }, false),
        Err(e) => (checked(Err(e)), false),
    }
}

fn answer(sink: &Sink, id: &str, query: String, r: std::result::Result<Vec<DirectoryPerson>, String>) {
    let (people, error) = match r {
        Ok(people) => (people, None),
        Err(e) => {
            // Without the server's own words, in brackets, which can name who signed in.
            log::info!("{id}: {}", e.split(" (").next().unwrap_or_default());
            (Vec::new(), Some(e))
        }
    };
    sink.emit(Event::Directory { account: id.to_string(), query, people, error, consent: false });
}

/// What a directory's thread works with.
struct Asking {
    directory: LdapDirectory,
    keychain: Arc<Keychain>,
    sink: Sink,
    offline: Arc<AtomicBool>,
    over: Arc<AtomicBool>,
}

impl Asking {
    /// Answer the searches `asked` until no more can come.
    fn run(&self, asked: &Receiver<String>) {
        let mut client: Option<Client> = None;
        loop {
            let first = match &client {
                Some(_) => asked.recv_timeout(KEPT_FOR),
                None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let mut waiting = match first {
                Ok(q) => vec![q],
                Err(RecvTimeoutError::Timeout) => {
                    client = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            loop {
                waiting.extend(asked.try_iter());
                // The last typed first: that's what's looked at.
                let Some(query) = waiting.pop() else { break };
                if self.over.load(Ordering::Relaxed) {
                    return;
                }
                let offline = self.offline.load(Ordering::Relaxed);
                let r = if offline { Err(NetError::Refused(OFFLINE.into())) } else { self.ask(&mut client, &query) };
                if self.over.load(Ordering::Relaxed) {
                    return;
                }
                // Down or refusing, for the others waiting as well: each would wait it out anew.
                // One it couldn't do, or not in its time, says nothing of theirs.
                if let Err(e) = &r
                    && !matches!(e, NetError::No(_) | NetError::Protocol(_))
                {
                    client = None;
                    for q in waiting.drain(..) {
                        answer(&self.sink, &self.directory.id, q, Err(e.to_string()));
                    }
                }
                answer(&self.sink, &self.directory.id, query, r.map_err(|e| e.to_string()));
            }
        }
    }

    /// Search on the connection kept, or a new one: also when the server closed the kept one as
    /// it was asked.
    fn ask(&self, client: &mut Option<Client>, query: &str) -> Result<Vec<DirectoryPerson>> {
        if let Some(c) = client.as_mut()
            && c.usable()
        {
            match c.search(Some(query)) {
                Err(NetError::Closed(_)) => {}
                Err(NetError::Io(e)) if e.kind() != std::io::ErrorKind::TimedOut => {}
                r => return r,
            }
        }
        *client = None;
        let d = &self.directory;
        let password = self.keychain.kept(d);
        if password.is_none() && !d.anonymous() {
            return Err(NetError::Refused("its password isn't kept on this computer: type it again in File › Options › Mail".into()));
        }
        client.insert(Client::open(d, password.as_deref())?).search(Some(query))
    }
}

#[cfg(test)]
mod tests;
