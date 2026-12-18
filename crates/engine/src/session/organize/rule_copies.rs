//! Rules that copy mail into a folder, its own account's or another's (issue #494): filed there
//! as mail copied by hand is ([`Session::transfer`]), with what the rules marked on it.
//!
//! What's still to be copied is kept ([`RuleCopy`], on disk too), as mail is looked at by rules
//! only as it arrives. A message a rule copies and moves as well is moved once every copy of it
//! is there, and stays where it is when one couldn't be made: a rule that copies to another
//! mailbox and deletes would else lose the mail it couldn't copy. A copy that failed as its
//! account wasn't connected is made once it is.

use std::collections::{BTreeSet, HashMap};

use super::*;

/// What [`RuleCopy`]s are kept in.
pub(in crate::session) const RULE_COPIES: &str = "rule-copies.json";

/// The most kept from a file read at the start.
const KEPT_MAX: usize = 20_000;

/// A folder: its account and its path.
pub(crate) type Place = (String, String);

/// A message rules copy: where its copies are still to go, and where it's moved to after them.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct RuleCopy {
    key: MessageKey,
    to: Vec<Place>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    then: Option<Place>,
}

/// What a file held, as much of it as can be gone through.
pub(in crate::session) fn sound_copies(mut kept: Vec<RuleCopy>) -> Vec<RuleCopy> {
    kept.truncate(KEPT_MAX);
    kept
}

impl Session {
    /// Copy each message into each of its folders, then move those that are to go elsewhere.
    pub(super) fn rules_copy(&mut self, copies: Vec<(MessageKey, Vec<Place>)>, moves: Vec<(MessageKey, Place)>) {
        let mut then: HashMap<MessageKey, Place> = moves.into_iter().collect();
        let mut waiting: HashMap<MessageKey, usize> = self.rule_copies.iter().enumerate().map(|(i, c)| (c.key.clone(), i)).collect();
        let mut new: HashSet<MessageKey> = HashSet::new();
        for (key, places) in copies {
            let after = then.remove(&key);
            new.insert(key.clone());
            // The rules run again on one whose copies are on their way: not twice.
            match waiting.get(&key).and_then(|i| self.rule_copies.get_mut(*i)) {
                Some(c) => {
                    for p in places {
                        if !c.to.contains(&p) {
                            c.to.push(p);
                        }
                    }
                    c.then = after.or(c.then.take());
                }
                None => {
                    waiting.insert(key.clone(), self.rule_copies.len());
                    self.rule_copies.push(RuleCopy { key, to: places, then: after });
                }
            }
        }
        self.send_rule_copies(&|c| new.contains(&c.key), &|_, _| true);
        self.save_rule_copies();
    }

    /// `account` is connected: the copies that waited for it (it wasn't, or MailCraft was closed
    /// before they were made) are made now.
    pub(in crate::session) fn rule_copies_resume(&mut self, account: &str) {
        if self.rule_copies.is_empty() {
            return;
        }
        let touches = |c: &RuleCopy| c.key.account == account || c.to.is_empty() || c.to.iter().any(|(a, _)| a == account);
        let on = |s: &Session, a: &str| {
            s.takes_mail(a) || s.account(a).is_some_and(|a| matches!(a.status, SyncStatus::Online { .. }) && !a.folders.is_empty())
        };
        self.send_rule_copies(&touches, &on);
        self.save_rule_copies();
    }

    /// Make the copies of `which` messages still to be made, into the accounts that are `ready`.
    fn send_rule_copies(&mut self, which: &dyn Fn(&RuleCopy) -> bool, ready: &dyn Fn(&Session, &str) -> bool) {
        // As they're marked now, the rules' own marks on them.
        let mut lists: HashMap<Place, HashMap<MessageKey, SharedSummary>> = HashMap::new();
        let mut by_folder: Vec<(Place, Vec<SharedSummary>)> = Vec::new();
        let mut gone: HashSet<MessageKey> = HashSet::new();
        let mut unnamed: Vec<(Place, MessageKey)> = Vec::new();
        let asked: Vec<RuleCopy> = self.rule_copies.iter().filter(|c| which(c)).cloned().collect();
        for c in &asked {
            let list = lists
                .entry((c.key.account.clone(), c.key.folder.clone()))
                .or_insert_with(|| self.folder_state(&c.key.account, &c.key.folder).messages.iter().map(|m| (m.key.clone(), m.clone())).collect());
            // Moved or deleted by hand since: it stays where it was put.
            let Some(m) = list.get(&c.key) else {
                gone.insert(c.key.clone());
                continue;
            };
            for place in c.to.iter().filter(|p| ready(self, &p.0)) {
                // Into an Inbox (or Sent), it's told from mail that arrives by its Message-ID.
                // Without one it would be taken for new mail, and two rules copying into each
                // other's Inbox would copy it for ever.
                let role = self.folder(&place.0, &place.1).map(|f| f.role);
                if m.message_id.is_empty() && matches!(role, Some(FolderRole::Inbox | FolderRole::Sent)) {
                    unnamed.push((place.clone(), c.key.clone()));
                    continue;
                }
                match by_folder.iter_mut().find(|(at, _)| at == place) {
                    Some((_, list)) => list.push(m.clone()),
                    None => by_folder.push((place.clone(), vec![m.clone()])),
                }
            }
        }
        self.rule_copies.retain(|c| !gone.contains(&c.key));
        if !unnamed.is_empty() {
            self.notice("A rule didn't copy a message into an Inbox: it has no Message-ID to tell its copy by.", true);
        }
        for (place, key) in unnamed {
            self.rule_copies_failed(&place.0, &place.1, &[key]);
        }
        for ((account, folder), mail) in by_folder {
            let (there, mail) = self.copied_already(&account, &folder, mail);
            self.rule_copies_made(&account, &folder, &there);
            if mail.is_empty() {
                continue;
            }
            let keys: Vec<MessageKey> = mail.iter().map(|m| m.key.clone()).collect();
            if let Err(e) = self.transfer(mail, &account, &folder, Asked::CopyByRule) {
                self.notice(format!("A rule couldn't copy mail into {}: {e}", mailcraft_model::utf7::decode(&folder)), true);
                self.rule_copies_failed(&account, &folder, &keys);
            }
        }
        // Those with nothing left to copy (read so from the disk).
        self.rules_move_copied();
    }

    /// Of `mail`, what's in the folder already (by its Message-ID), and the rest. MailCraft on
    /// another computer runs the same rules: each took the other's copy for mail that arrived,
    /// and two rules copying into each other's Inbox went round without end. So an Inbox's is
    /// looked for too where the rules put that account's mail.
    fn copied_already(&mut self, account: &str, folder: &str, mail: Vec<SharedSummary>) -> (Vec<MessageKey>, Vec<SharedSummary>) {
        let mut looked: BTreeSet<String> = BTreeSet::from([folder.to_string()]);
        let inbox = self.folder(account, folder).is_some_and(|f| f.role == FolderRole::Inbox);
        if inbox && mail.iter().all(|m| m.key.account != account) {
            let moved_to = self.rules.iter().flat_map(|r| &r.actions).filter_map(|act| match act {
                RuleAction::MoveTo(f) => self.folder(account, f),
                RuleAction::MoveToRole(r) => self.account(account).and_then(|a| a.folder(*r)),
                RuleAction::Delete => self.account(account).and_then(|a| a.folder(FolderRole::Trash)),
                _ => None,
            });
            looked.extend(moved_to.map(|f| f.path.clone()));
        }
        let wanted: HashSet<&str> = mail.iter().map(|m| m.message_id.as_str()).filter(|id| !id.is_empty()).collect();
        let mut there: HashSet<String> = HashSet::new();
        for path in &looked {
            let state = self.folder_state(account, path);
            there.extend(state.messages.iter().filter(|m| !m.flags.deleted && wanted.contains(m.message_id.as_str())).map(|m| m.message_id.clone()));
        }
        drop(wanted);
        let (here, rest): (Vec<_>, Vec<_>) = mail.into_iter().partition(|m| there.contains(&m.message_id));
        (here.into_iter().map(|m| m.key.clone()).collect(), rest)
    }

    /// The copies of `keys` are in the folder.
    pub(in crate::session) fn rule_copies_made(&mut self, account: &str, folder: &str, keys: &[MessageKey]) {
        if self.rule_copies.is_empty() || keys.is_empty() {
            return;
        }
        let made: HashSet<&MessageKey> = keys.iter().collect();
        for c in self.rule_copies.iter_mut().filter(|c| made.contains(&c.key)) {
            c.to.retain(|(a, f)| a != account || f != folder);
        }
        self.rules_move_copied();
        self.save_rule_copies();
    }

    /// The copies of `keys` couldn't be made in the folder: the messages stay where they are. One
    /// whose account isn't connected waits for it.
    pub(in crate::session) fn rule_copies_failed(&mut self, account: &str, folder: &str, keys: &[MessageKey]) {
        if self.rule_copies.is_empty() || keys.is_empty() {
            return;
        }
        let away = |a: &str| !self.takes_mail(a) && !self.account(a).is_some_and(|a| matches!(a.status, SyncStatus::Online { .. }));
        let failed: HashSet<&MessageKey> = keys.iter().filter(|k| !away(account) && !away(&k.account)).collect();
        for c in self.rule_copies.iter_mut().filter(|c| failed.contains(&c.key)) {
            c.to.retain(|(a, f)| a != account || f != folder);
            c.then = None;
        }
        self.rule_copies.retain(|c| !c.to.is_empty() || c.then.is_some());
        self.save_rule_copies();
    }

    /// Whether a rule's copy of `key` into the folder is still to be made.
    pub(in crate::session) fn rule_copy_waits(&self, account: &str, folder: &str, key: &MessageKey) -> bool {
        self.rule_copies.iter().any(|c| c.key == *key && c.to.iter().any(|(a, f)| a == account && f == folder))
    }

    /// Move the messages whose copies are all there, those a rule moves too.
    fn rules_move_copied(&mut self) {
        let (later, now): (Vec<_>, Vec<_>) = std::mem::take(&mut self.rule_copies).into_iter().partition(|c| !c.to.is_empty());
        self.rule_copies = later;
        let mut changes = Batch::default();
        let mut across: Vec<(Place, Vec<SharedSummary>)> = Vec::new();
        for (key, (account, folder)) in now.into_iter().filter_map(|c| Some((c.key, c.then?))) {
            // Moved or deleted by hand since: it stays where it was put.
            let Some(m) = self.folder_state(&key.account, &key.folder).messages.iter().find(|m| m.key == key).cloned() else { continue };
            if self.folder(&account, &folder).is_none() {
                continue;
            }
            if account == key.account {
                changes.add(&account, Op::Move { keys: vec![key], to: folder });
                continue;
            }
            match across.iter_mut().find(|(at, _)| *at == (account.clone(), folder.clone())) {
                Some((_, list)) => list.push(m),
                None => across.push(((account, folder), vec![m])),
            }
        }
        self.apply_changes(changes);
        for ((account, folder), mail) in across {
            self.rule_moves_across(mail, &account, &folder);
        }
    }

    /// Move mail into another account's folder for a rule: a copy filed there with the flags the
    /// rules set, then deleted here once it's there (a message not downloaded yet goes when it is).
    pub(super) fn rule_moves_across(&mut self, mail: Vec<SharedSummary>, account: &str, folder: &str) {
        if let Err(e) = self.transfer(mail, account, folder, Asked::Move) {
            self.notice(format!("A rule couldn't move mail into {}: {e}", mailcraft_model::utf7::decode(folder)), true);
        }
    }

    /// A removed account's go with it, and those that were to go to it.
    pub(in crate::session) fn forget_rule_copies(&mut self, account: &str) {
        let gone = |p: &Place| p.0 == account;
        self.rule_copies.retain(|c| c.key.account != account && !c.to.iter().any(gone) && !c.then.as_ref().is_some_and(gone));
        self.save_rule_copies();
    }

    /// Keep what's still to be copied, when that changed.
    fn save_rule_copies(&mut self) {
        // What couldn't be read isn't written over.
        if self.rule_copies == self.rule_copies_saved || self.docs_unread.contains(RULE_COPIES) {
            return;
        }
        let Some(store) = &self.store else { return };
        match store.save_doc(RULE_COPIES, &self.rule_copies) {
            Ok(()) => self.rule_copies_saved = self.rule_copies.clone(),
            Err(e) => log::warn!("{RULE_COPIES}: {e}"),
        }
    }
}
