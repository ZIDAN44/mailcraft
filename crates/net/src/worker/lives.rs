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
