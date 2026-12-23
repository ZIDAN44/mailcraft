//! The user's LDAP directories (issue #536): each asked on a thread of its own, over a connection
//! kept between searches, as names are typed one letter after another. Every search is answered,
//! and one directory that's slow or down holds up neither the others nor any mail.

use mailcraft_model::{CertificateKey, Checked, CheckedAt, LdapDirectory, LdapSignIn, ServerConfig};

use super::checking::checked;
use super::routing::threads::spawn;
use super::*;
use crate::ldap::{Answered, Directory, Proof, Watch};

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
    queries: Option<Sender<Looked>>,
    /// Working offline since: what still waits isn't asked. Or the directory was changed or
    /// removed: what's still being asked of it as it was isn't said (the engine no longer waits
    /// for it).
    watch: Watch,
}

/// What's looked up, and whether all the people it finds are wanted rather than the first.
type Looked = (String, bool);

pub(super) type KeychainWork = Box<dyn FnOnce(&dyn Credentials) + Send>;

/// The directories' passwords in the keychain, and the news feeds'. The keychain may ask the user
/// first (macOS), so they're kept and forgotten on a thread of its own, in the order asked, never
/// on the window's.
pub(super) struct Keychain {
    creds: Arc<dyn Credentials>,
    sink: Sink,
    queue: Mutex<Option<Sender<KeychainWork>>>,
    /// The certificates whose card refused the PIN they came with, as given (memory only): that
    /// PIN isn't tried again, nor kept. A few wrong ones block a card.
    wrong_pins: Mutex<HashSet<String>>,
}

/// `key` as the keychain keeps it, without its PIN.
fn without_pin(key: &CertificateKey) -> String {
    serde_json::to_string(&CertificateKey { pin: None, ..key.clone() }).unwrap_or_default()
}

impl Keychain {
    fn wrong_pins(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.wrong_pins.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `secret`, without its PIN when a card refused that.
    fn without_a_wrong_pin(&self, secret: String) -> String {
        if !self.wrong_pins().contains(&secret) {
            return secret;
        }
        serde_json::from_str(&secret).map_or(secret, |key| without_pin(&key))
    }

    pub(super) fn work(&self, work: KeychainWork) {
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
        let (keeper, what, sink) = (keeper(d), d.secret_name(), self.sink.clone());
        self.work(Box::new(move |creds| {
            let found = creds.get_secret(&keeper, &what);
            // Found where a portable copy keeps it when asked: said, so the box to keep it is
            // ticked when it's changed.
            if found.is_some() && creds.remembered(&keeper) == Some(true) {
                sink.emit(Event::Remembered { account: keeper.id });
            }
            let _ = tx.send(found);
        }));
        rx.recv().ok().flatten()
    }
}

/// What signs in to `d`: the password or certificate `given`, or the one kept for it.
fn proof(d: &LdapDirectory, given: Option<String>, keychain: &Arc<Keychain>) -> Result<Proof> {
    if d.anonymous() {
        return Ok(Proof::None);
    }
    let Some(secret) = given.or_else(|| keychain.kept(d)) else {
        return Err(NetError::Refused(match d.sign_in {
            LdapSignIn::Certificate => "its certificate's key isn't kept on this computer: choose it again in File › Options › Mail".into(),
            _ => "its password isn't kept on this computer: type it again in File › Options › Mail".into(),
        }));
    };
    if d.sign_in != LdapSignIn::Certificate {
        return Ok(Proof::Password(secret));
    }
    let secret = keychain.without_a_wrong_pin(secret);
    let key: CertificateKey =
        serde_json::from_str(&secret).map_err(|_| NetError::Auth("the certificate's key can't be read: choose the certificate again".into()))?;
    let (keychain, d, without) = (Arc::downgrade(keychain), d.clone(), without_pin(&key));
    let forget_pin = move || {
        let Some(k) = keychain.upgrade() else { return };
        k.wrong_pins().insert(secret.clone());
        let (d, wrong, without) = (d.clone(), secret.clone(), without.clone());
        k.work(Box::new(move |creds| {
            // Only what was tried: another may have been given since, or the directory removed; and
            // one being tried isn't kept yet.
            if creds.get_secret(&keeper(&d), &d.secret_name()).is_some_and(|now| now == wrong) {
                let _ = creds.set_secret(&keeper(&d), &d.secret_name(), &without);
            }
        }));
    };
    super::keys::smime::signs_in(&key, forget_pin).map(Proof::Certificate).map_err(NetError::Auth)
}

/// The account a directory's password is kept under: only its id counts.
fn keeper(d: &LdapDirectory) -> AccountConfig {
    AccountConfig { id: d.id.clone(), ..AccountConfig::default() }
}

impl Drop for Lines {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Lines {
    /// MailCraft closing: a password just given is kept, or one forgotten gone, first, in a
    /// moment. Once: a keychain that stays silent isn't waited for again.
    pub(super) fn finish(&mut self) {
        if let Some(k) = self.keychain.take() {
            let (tx, rx) = mpsc::channel();
            k.work(Box::new(move |_| {
                let _ = tx.send(());
            }));
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }

    /// Work offline: each connection is closed once what's being asked on it is answered.
    pub(super) fn close(&mut self) {
        for line in self.open.values_mut() {
            line.watch.offline.store(true, Ordering::Relaxed);
            line.queries = None;
        }
    }

    fn end(&mut self, id: &str) {
        if let Some(line) = self.open.remove(id) {
            line.watch.over.store(true, Ordering::Relaxed);
        }
    }
}

impl Pool {
    pub(super) fn ldap_keychain(&mut self) -> Arc<Keychain> {
        let (creds, sink) = (&self.creds, &self.sink);
        self.ldap
            .keychain
            .get_or_insert_with(|| {
                Arc::new(Keychain { creds: creds.clone(), sink: sink.clone(), queue: Mutex::default(), wrong_pins: Mutex::default() })
            })
            .clone()
    }

    /// Look `query` up in a directory; answered with [`Event::LdapFound`] and [`Event::Directory`].
    pub(super) fn search_ldap(&mut self, directory: LdapDirectory, query: String, all: bool) {
        if self.offline {
            return answer(&self.sink, &directory.id, query, Err(OFFLINE.into()));
        }
        // By any name it's the same directory.
        let same = |l: &Line| LdapDirectory { name: directory.name.clone(), ..l.directory.clone() } == directory;
        if self.ldap.open.get(&directory.id).is_some_and(|l| !same(l)) {
            self.ldap.end(&directory.id);
        }
        // A thread that ended by itself gives the search back, for another.
        let before = self.ldap.open.get(&directory.id);
        let query = match before.and_then(|l| l.queries.as_ref()) {
            Some(queries) => match queries.send((query, all)) {
                Ok(()) => return,
                Err(mpsc::SendError((q, _))) => q,
            },
            None => query,
        };
        // One left as MailCraft went offline may be answering still: it ends with this one.
        let mut watch = before.map(|l| l.watch.clone()).unwrap_or_default();
        watch.offline = Arc::default();
        let (queries, asked) = mpsc::channel();
        let line = Asking { directory: directory.clone(), keychain: self.ldap_keychain(), sink: self.sink.clone(), watch: watch.clone() };
        if let Err(e) = spawn("mail-ldap", move || line.run(&asked)) {
            return answer(&self.sink, &directory.id, query, Err(format!("it couldn't be asked: {e}")));
        }
        let _ = queries.send((query, all));
        self.ldap.open.insert(directory.id.clone(), Line { directory, queries: Some(queries), watch });
    }

    /// Connect to a directory, sign in and look for anyone; answered with [`Event::LdapChecked`].
    pub(super) fn check_ldap(&mut self, check: u64, directory: LdapDirectory, password: Option<Secret>) {
        let failed = |error: String| Checked::Failed { error, at: CheckedAt::Other, certificate: None };
        if self.offline {
            let why = "MailCraft is working offline: turn Work offline off to check the directory";
            return self.sink.emit(Event::LdapChecked { check, result: failed(why.into()), found: false, others: Vec::new() });
        }
        let (sink, keychain) = (self.sink.clone(), self.ldap_keychain());
        // The password it's searched with, tried as it is: what that shows holds for its searches.
        let same = |l: &&Line| password.is_none() && l.directory == LdapDirectory { name: l.directory.name.clone(), ..directory.clone() };
        let line = self.ldap.open.get(&directory.id).filter(same).map(|l| l.watch.clone());
        let spawned = spawn("ldap-check", move || {
            let tried = Watch::default();
            let (result, found, others) = checked_directory(&directory, password.map(|p| p.0), &keychain, &tried);
            if let Some(line) = line.filter(|_| result.passed()) {
                line.tried_again(&tried);
            }
            sink.emit(Event::LdapChecked { check, result, found, others });
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::LdapChecked { check, result: failed(format!("the check couldn't start: {e}")), found: false, others: Vec::new() });
        }
    }

    /// The user typed `pin` for a card again: it's theirs to try, though the card refused it
    /// before (it may have been locked, or its PIN set back since).
    pub(super) fn pin_typed(&mut self, pin: &Secret) {
        let Some(k) = &self.ldap.keychain else { return };
        let with = |key: &str| serde_json::from_str::<CertificateKey>(key).is_ok_and(|k| k.pin.as_ref() == Some(pin));
        k.wrong_pins().retain(|key| !with(key));
    }

    /// Keep a directory's password, or (an empty one) forget it; its next search signs in anew.
    /// `remember`, on a portable copy: whether it's kept past this run.
    pub(super) fn keep_ldap_password(&mut self, directory: &LdapDirectory, password: Option<Secret>, remember: Option<bool>) {
        self.ldap.end(&directory.id);
        let (d, sink, keychain) = (directory.clone(), self.sink.clone(), self.ldap_keychain());
        let wrong = Arc::downgrade(&keychain);
        keychain.work(Box::new(move |creds| {
            let (keeper, what) = (keeper(&d), d.secret_name());
            // The one kept is read before it's chosen where it goes: it may be forgotten there.
            let password = password.or_else(|| creds.get_secret(&keeper, &what).map(Secret));
            // Chosen for the next one typed too, where none is kept.
            if let Some(on) = remember {
                creds.remember(&keeper, on);
            }
            let Some(password) = password.map(|p| {
                Secret(match wrong.upgrade() {
                    Some(k) => k.without_a_wrong_pin(p.0),
                    None => p.0,
                })
            }) else {
                return;
            };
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
fn checked_directory(d: &LdapDirectory, password: Option<String>, keychain: &Arc<Keychain>, tried: &Watch) -> (Checked, bool, Vec<ServerConfig>) {
    let opened = proof(d, password, keychain).map_err(|e| match e {
        // There's nothing to try: that's the password's to mend, not the server's.
        NetError::Refused(why) => NetError::Auth(why),
        e => e,
    });
    let mut directory = match opened.and_then(|proof| Directory::open(d, proof, tried)) {
        Ok(c) => c,
        Err(e) => return (checked(Err(e)), false, Vec::new()),
    };
    // Connected and signed in: what's left to refuse is where it's searched.
    let refused = |e: NetError| Checked::Failed { error: e.to_string(), at: CheckedAt::SearchBase, certificate: None };
    match directory.search(None, false) {
        Ok(Answered { refused: Some(e), others, .. }) => (refused(e), false, others),
        Ok(a) => (Checked::Ok, !a.people.is_empty(), a.others),
        Err(e @ NetError::Refused(_)) => (refused(e), false, Vec::new()),
        Err(e) => (checked(Err(e)), false, Vec::new()),
    }
}

fn answer(sink: &Sink, id: &str, query: String, r: std::result::Result<Answered, String>) {
    let r = r.and_then(|a| {
        let Answered { people, more, others, unreached, refused } = a;
        for u in &unreached {
            log::info!("{id}: {}", u.split(" (").next().unwrap_or_default());
        }
        sink.emit(Event::LdapFound { directory: id.to_string(), query: query.clone(), more, others, unreached });
        refused.map_or(Ok(people), |e| Err(e.to_string()))
    });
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
    watch: Watch,
}

impl Asking {
    /// Answer the searches `asked` until no more can come.
    fn run(&self, asked: &Receiver<Looked>) {
        let mut client: Option<Directory> = None;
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
                let Some((query, all)) = waiting.pop() else { break };
                if self.watch.over.load(Ordering::Relaxed) {
                    return;
                }
                let offline = self.watch.offline.load(Ordering::Relaxed);
                let r = if offline { Err(NetError::Refused(OFFLINE.into())) } else { self.ask(&mut client, &query, all) };
                if self.watch.over.load(Ordering::Relaxed) {
                    return;
                }
                // Down or refusing, for the others waiting as well: each would wait it out anew.
                // One it couldn't do, or not in its time, says nothing of theirs.
                if let Err(e) = &r
                    && !matches!(e, NetError::No(_) | NetError::Protocol(_))
                {
                    client = None;
                    for (q, _) in waiting.drain(..) {
                        answer(&self.sink, &self.directory.id, q, Err(e.to_string()));
                    }
                }
                answer(&self.sink, &self.directory.id, query, r.map_err(|e| e.to_string()));
            }
        }
    }

    /// Search on the connection kept, or a new one: also when the server closed the kept one as
    /// it was asked.
    fn ask(&self, client: &mut Option<Directory>, query: &str, all: bool) -> Result<Answered> {
        if let Some(c) = client.as_mut()
            && c.usable()
        {
            match c.search(Some(query), all) {
                Err(NetError::Closed(_)) => {}
                Err(NetError::Io(e)) if e.kind() != std::io::ErrorKind::TimedOut => {}
                r => return r,
            }
        }
        *client = None;
        let d = &self.directory;
        client.insert(Directory::open(d, proof(d, None, &self.keychain)?, &self.watch)?).search(Some(query), all)
    }
}

#[cfg(test)]
mod tests;
