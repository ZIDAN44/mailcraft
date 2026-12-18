//! Drafts an earlier version kept on this computer to be filed as they were, looked at once as
//! this version first opens (GHSA-8cfv-w723-3rmf): 0.45 queued a message to be encrypted as it
//! was when its encryption failed as MailCraft closed, and its worker filed it so in Drafts.

use super::*;
use crate::session::security::is_sealed;

/// Written once the drafts kept by an earlier version were looked at, and those not to be filed
/// held: after that, only those held are.
const LOOKED_AT: &str = "drafts-kept-looked-at.json";

/// The account's worker's list of the drafts kept on this computer (`mailcraft-net`'s
/// `KEPT_DRAFTS`): each `{id, folder, replaces?, …}`, its source the store's
/// ([`Store::kept_draft_raw`]). Read here as JSON, so what this doesn't know of it stays.
const KEPT_DRAFTS: &str = "drafts-kept.json";

/// The list as a version before 0.39 kept it, each draft's source in it (`mailcraft-net`'s
/// `PENDING_DRAFTS`, `{folder, replaces?, raw}`), which the worker moves into [`KEPT_DRAFTS`]
/// as it first reads it, an entry marked `held` kept unfiled there.
const PENDING_DRAFTS: &str = "drafts-pending.json";

/// Written by the worker when it moved [`PENDING_DRAFTS`] but couldn't remove it: its drafts are
/// in [`KEPT_DRAFTS`] already.
const PENDING_MOVED: &str = "drafts-pending-moved.json";

/// The largest [`KEPT_DRAFTS`] read, as the worker reads it (`KEPT_MAX`): one larger isn't read
/// whole into memory (found in review), and is looked at again at the next start.
const KEPT_MAX: u64 = 16 << 20;

/// The largest [`PENDING_DRAFTS`] read, as the worker reads it (`PENDING_MAX`): each draft's
/// source is in it, so it's let be larger; one larger still isn't read whole into memory (found
/// in review).
const PENDING_MAX: u64 = 256 << 20;

/// What the drafts kept by an earlier version came to, this start.
struct Look {
    /// The first time: every one not encrypted, of an account that encrypts, is held. After it,
    /// those held are looked at alone: one kept so since is filed as any.
    first: bool,
    /// Opened here.
    opened: Vec<Compose>,
    /// Held still: there was no room for them, or they can't be read.
    held: usize,
    /// Every list was read, and written with what's held in it.
    done: bool,
}

/// What becomes of one draft in a list.
enum Kept {
    /// Not looked at: filed as any.
    Filed,
    /// Held, and can't be opened (its source can't be read).
    Unread,
    /// To be opened here when there's room.
    Opens(Box<Compose>),
    /// Held before, and encrypted after all: filed.
    Sealed,
}

/// Whether `entry` is held: never filed as it is.
fn is_held(entry: &Value) -> bool {
    entry.get("held").and_then(Value::as_bool).unwrap_or(false)
}

/// `entry` held, or not.
fn hold(entry: &mut Value, held: bool) {
    if let Some(o) = entry.as_object_mut() {
        if held {
            o.insert("held".into(), Value::Bool(true));
        } else {
            o.remove("held");
        }
    }
}

impl Session {
    /// The drafts kept on this computer, not encrypted, of an account that encrypts (a
    /// certificate, an OpenPGP key, or encryption on): not filed but opened again here, kept in
    /// `unsent.json` until each is saved encrypted, sent or thrown away, saying why (found in
    /// review: filed in Drafts as they were). A draft held so wrongly costs a Save; one filed so
    /// wrongly is what encryption was for.
    ///
    /// Every one is held the first time. As many as `unsent.json` has room for open then, and the
    /// rest as later starts find room for them, said how many wait (found in review: with more than
    /// it takes none ever opened, and only the log said so).
    pub(crate) fn hold_plain_kept_drafts(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let first = match store.load_doc::<bool>(LOOKED_AT) {
            Ok(looked) => !looked,
            Err(e) => {
                log::warn!("{LOOKED_AT}: {e}");
                return;
            }
        };
        let mut look = Look { first, opened: Vec::new(), held: 0, done: true };
        let accounts: Vec<String> = self.accounts.iter().map(|a| a.config.id.clone()).filter(|id| !first || self.encrypts(id)).collect();
        for account in accounts {
            // The list before 0.39 first (found in review: moved by the worker later, its drafts
            // were filed as they were).
            self.look_at_old_list(&store, &account, &mut look);
            self.look_at_list(&store, &account, &mut look);
        }
        if !look.opened.is_empty() {
            self.composes.extend(look.opened);
            self.move_to_sending_account();
            self.notice(mailcraft_model::DRAFT_NOT_ENCRYPTED.to_string(), true);
        }
        if look.held > 0 {
            self.notice(mailcraft_model::DRAFTS_HELD.replace("{n}", &look.held.to_string()), true);
        }
        if first
            && look.done
            && let Err(e) = store.save_doc(LOOKED_AT, &true)
        {
            log::warn!("{LOOKED_AT}: {e}");
        }
    }

    /// The drafts in [`KEPT_DRAFTS`].
    fn look_at_list(&mut self, store: &mailcraft_store::Store, account: &str, look: &mut Look) {
        let mut list: Vec<Value> = match store.load_account_doc_at_most(account, KEPT_DRAFTS, KEPT_MAX) {
            Ok(l) => l,
            Err(e) => {
                log::warn!("{account}: {KEPT_DRAFTS}: {e}");
                look.done = false;
                return;
            }
        };
        let id = |entry: &Value| entry.get("id").and_then(Value::as_u64);
        let source = |entry: &Value| match id(entry).map(|id| store.kept_draft_raw(account, id)) {
            Some(Ok(raw)) => raw.map(Ok),
            Some(Err(e)) => {
                log::warn!("{account}: a kept draft couldn't be read: {e}");
                Some(Err(()))
            }
            None => None,
        };
        let Some(opened) = self.open_held(account, &mut list, source, look) else { return };
        let gone: Vec<u64> = opened.iter().filter_map(|(at, _)| list.get(*at).and_then(id)).collect();
        list.retain(|e| !id(e).is_some_and(|id| gone.contains(&id)));
        let written = store.save_account_doc(account, KEPT_DRAFTS, &list).map_err(|e| log::warn!("{account}: {KEPT_DRAFTS}: {e}"));
        if self.taken_out(opened, written.is_ok(), look) {
            for id in gone {
                if let Err(e) = store.kept_draft_remove(account, id) {
                    log::warn!("{account}: a kept draft's source wasn't removed: {e}");
                }
            }
        }
    }

    /// The drafts in the list a version before 0.39 kept ([`PENDING_DRAFTS`]): one held there is
    /// moved unfiled by the worker.
    fn look_at_old_list(&mut self, store: &mailcraft_store::Store, account: &str, look: &mut Look) {
        match store.load_account_doc_at_most::<Option<Value>>(account, PENDING_MOVED, KEPT_MAX) {
            Ok(None) => {}
            // Moved already: its drafts are in the list looked at next.
            Ok(Some(_)) => return,
            Err(e) => {
                log::warn!("{account}: {PENDING_MOVED}: {e}");
                look.done = false;
                return;
            }
        }
        let mut list: Vec<Value> = match store.load_account_doc_at_most(account, PENDING_DRAFTS, PENDING_MAX) {
            Ok(l) => l,
            Err(e) => {
                log::warn!("{account}: {PENDING_DRAFTS}: {e}");
                look.done = false;
                return;
            }
        };
        let source = |entry: &Value| entry.get("raw").map(|r| serde_json::from_value::<Vec<u8>>(r.clone()).map_err(|_| ()));
        let Some(opened) = self.open_held(account, &mut list, source, look) else { return };
        let mut at = 0;
        list.retain(|_| {
            at += 1;
            !opened.iter().any(|(o, _)| *o == at - 1)
        });
        let written =
            if list.is_empty() { store.remove_account_doc(account, PENDING_DRAFTS) } else { store.save_account_doc(account, PENDING_DRAFTS, &list) };
        let written = written.map_err(|e| log::warn!("{account}: {PENDING_DRAFTS}: {e}"));
        self.taken_out(opened, written.is_ok(), look);
    }

    /// The drafts of `list` (each one's source given by `source`) to be held marked so, and as
    /// many as fit kept in `unsent.json`: those, with their places in the list, to be taken out of
    /// it. `None`: there's nothing in it to change.
    fn open_held(
        &mut self,
        account: &str,
        list: &mut [Value],
        source: impl Fn(&Value) -> Option<Result<Vec<u8>, ()>>,
        look: &mut Look,
    ) -> Option<Vec<(usize, Compose)>> {
        let mut changed = false;
        let mut opens: Vec<(usize, Compose)> = Vec::new();
        for (at, entry) in list.iter_mut().enumerate() {
            let held = is_held(entry);
            let becomes = if held || look.first { self.look_at_one(account, entry, source(entry)) } else { Kept::Filed };
            let holds = match becomes {
                Kept::Filed => continue,
                Kept::Sealed => false,
                Kept::Unread => {
                    look.held += 1;
                    true
                }
                Kept::Opens(c) => {
                    opens.push((at, *c));
                    true
                }
            };
            if held != holds {
                hold(entry, holds);
                changed = true;
            }
        }
        let cs: Vec<Compose> = opens.iter().map(|(_, c)| c.clone()).collect();
        let fit = self.keep_those_that_fit(&cs).unwrap_or_else(|e| {
            log::warn!("{UNSENT_DOC}: {e}");
            Vec::new()
        });
        let opened: Vec<(usize, Compose)> =
            opens.into_iter().zip(fit.into_iter().chain(std::iter::repeat(false))).filter_map(|(o, fits)| fits.then_some(o)).collect();
        look.held += cs.len() - opened.len();
        (changed || !opened.is_empty()).then_some(opened)
    }

    /// What becomes of one draft, its source `raw` (`None`: gone, for the worker to see to).
    fn look_at_one(&mut self, account: &str, entry: &Value, raw: Option<Result<Vec<u8>, ()>>) -> Kept {
        let raw = match raw {
            None => return Kept::Filed,
            Some(Err(())) => return Kept::Unread,
            Some(Ok(raw)) => raw,
        };
        if is_sealed(&raw) {
            return Kept::Sealed;
        }
        let replaces = entry.get("replaces").and_then(|r| serde_json::from_value::<MessageKey>(r.clone()).ok());
        let folder = entry.get("folder").and_then(Value::as_str).unwrap_or_default().to_string();
        let key = replaces.clone().unwrap_or(MessageKey { account: account.to_string(), folder, validity: 0, uid: 0 });
        let Ok(mut c) = self.compose_from_saved(account, &key, &raw) else { return Kept::Unread };
        c.draft = replaces;
        (c.encrypt, c.window, c.unsealed_here) = (true, true, true);
        Kept::Opens(Box::new(c))
    }

    /// Those kept in `unsent.json` open once they're out of the worker's list (`out`). Not, they're
    /// taken out of `unsent.json` again, or they'd be filed by the worker too, as they were: looked
    /// at at the next start. Whether they open.
    fn taken_out(&mut self, opened: Vec<(usize, Compose)>, out: bool, look: &mut Look) -> bool {
        if out {
            look.opened.extend(opened.into_iter().map(|(_, c)| c));
        } else {
            look.done = false;
            look.held += opened.len();
            for (_, c) in &opened {
                self.drop_from_unsent(c);
            }
        }
        out
    }

    /// Whether `account`'s messages are encrypted, or can be: it has a certificate or an OpenPGP
    /// key, or encryption is on for it. Never a POP account's or one on this computer: their
    /// drafts aren't filed elsewhere.
    fn encrypts(&self, account: &str) -> bool {
        let filed = self.account(account).is_some_and(|a| !a.is_local() && a.config.pop.is_none());
        let on = self.smime.get(account).is_some_and(|s| s.encrypt || s.auto_encrypt);
        filed && (on || self.can_protect(account))
    }
}
