//! An account as the pool has it, from its first job until it's removed or starts over: what its
//! threads still say or keep once that's over is for no one. Removed, the session knows no such
//! account; but one moved to Microsoft Graph keeps its id (found in GHSA-h8qq-2hj9-h9vg's
//! thirty-first review: the folders, the status and the calendar its IMAP connection was still
//! reading became the Graph account's, and a token renewed meanwhile took the place of its new
//! sign-in).

use super::*;

/// Whether an account given to the pool is still the one it was.
#[derive(Clone, Default)]
pub(super) struct Life {
    over: Arc<AtomicBool>,
    /// Held while something of it is written in the keychain: taken out after that.
    writing: Arc<Mutex<()>>,
    /// The account as it was still being taken out of the keychain: it's used after that.
    emptying: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
    /// Its browser sign-ins, and those for its directory's permission.
    pub(super) sign_ins: Arc<Mutex<Asked>>,
    pub(super) directory: Arc<Mutex<Asked>>,
}

/// The times the browser was asked for one thing of an account, counted: how many began, and the
/// last of those begun when one came through.
#[derive(Default)]
pub(super) struct Asked {
    begun: u64,
    through: u64,
}

/// One of them. A page left open (its tab closed, the sign-in begun again) ends minutes later,
/// and its end is no one's: found reviewing #510, it said an account signed in since on another
/// page needed signing in again. Whichever page is finished counts, the older one's too.
pub(super) struct Attempt {
    all: Arc<Mutex<Asked>>,
    number: u64,
}

impl Attempt {
    pub(super) fn begin(all: &Arc<Mutex<Asked>>) -> Attempt {
        let mut asked = lock(all);
        asked.begun = asked.begun.saturating_add(1);
        Attempt { all: all.clone(), number: asked.begun }
    }

    /// This one came through: the others begun by now have nothing more to say.
    pub(super) fn through(&self) {
        let mut asked = lock(&self.all);
        asked.through = asked.begun;
    }

    /// `say` something of this one (its page, or how it failed), unless another was begun after
    /// it or came through since. Said before another that comes through says so.
    pub(super) fn say<T>(&self, say: impl FnOnce() -> T) -> Option<T> {
        let asked = lock(&self.all);
        (asked.begun == self.number && asked.through < self.number).then(say)
    }
}

impl Sink {
    /// Wait until what the keychain had of the account as it was is out.
    pub(super) fn emptied(&self) {
        if let Some(life) = &self.life
            && let Some(thread) = lock(&life.emptying).take()
        {
            let _ = thread.join();
        }
    }

    /// The browser asked for something of the account: of what `of` counts.
    pub(super) fn attempt(&self, of: impl Fn(&Life) -> &Arc<Mutex<Asked>>) -> Attempt {
        Attempt::begin(self.life.as_ref().map_or(&Arc::default(), of))
    }

    /// `write` something of the account in the keychain, unless it's over: it was all taken out
    /// as that ended.
    pub(super) fn while_on<T>(&self, write: impl FnOnce() -> T) -> Option<T> {
        let Some(life) = &self.life else { return Some(write()) };
        self.emptied();
        let _ends_after = lock(&life.writing);
        (!life.over.load(Ordering::Relaxed)).then(write)
    }
}

/// An event as it's taken from the threads, if it's still for someone. How a message sent went is
/// said whatever the account is now: gone, it isn't to be sent again; not gone, the session has
/// the only copy of it, and opens it again (found in the thirty-second review: closed while it was
/// being sent, it was shown nowhere). One said to wait in the Outbox didn't go when that Outbox
/// went with the account.
pub(super) fn still_for(store: &Store, (event, life): (Event, Option<Life>)) -> Option<Event> {
    if !life.is_some_and(|l| l.over.load(Ordering::Relaxed)) {
        return Some(event);
    }
    match event {
        Event::Queued { account, id, error, .. } if store.outbox_raw(&account, id).is_none() => Some(Event::SendFailed { account, id, error }),
        e @ (Event::Sent { .. } | Event::SentCopyNotKept { .. } | Event::SendFailed { .. } | Event::Queued { .. }) => Some(e),
        _ => None,
    }
}

impl Pool {
    /// Where what's done for `account` says how it went, until the account is over.
    pub(super) fn sink_of(&mut self, account: &str) -> Sink {
        let life = self.lives.entry(account.to_string()).or_default().clone();
        Sink { life: Some(life), ..self.sink.clone() }
    }

    /// `account` removed, or starting over: from now on it writes nothing in the keychain.
    pub(super) fn over(&mut self, account: &str) -> Option<Life> {
        let life = self.lives.remove(account)?;
        life.over.store(true, Ordering::Relaxed);
        Some(life)
    }

    /// `forget` what the keychain has of `account`, whose life `was` is over: once what's being
    /// written there is. The keychain may be asking the user first (macOS), so that's waited for
    /// on a thread of its own, not the window's (found in the thirty-second review), and the
    /// account as it is after waits for it ([`Sink::emptied`]).
    pub(super) fn forget_after(&mut self, account: &str, was: Option<Life>, forget: impl Fn() + Clone + Send + 'static) {
        let Some(writing) = was.map(|w| w.writing).filter(|w| matches!(w.try_lock(), Err(std::sync::TryLockError::WouldBlock))) else {
            return forget();
        };
        let waits = {
            let (writing, forget) = (writing.clone(), forget.clone());
            move || {
                drop(lock(&writing));
                forget();
            }
        };
        match std::thread::Builder::new().name("mail-forget".into()).spawn(waits) {
            Ok(thread) => {
                self.lives.insert(account.to_string(), Life { emptying: Arc::new(Mutex::new(Some(thread))), ..Life::default() });
            }
            Err(e) => {
                log::warn!("{account}: {e}");
                drop(lock(&writing));
                forget();
            }
        }
    }
}
