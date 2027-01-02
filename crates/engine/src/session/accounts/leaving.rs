//! What a removed account leaves in memory goes with it: an account added later takes the first
//! name free (`a2`), which can be the one's that went, and what was kept under it would be its:
//! the certificates and OpenPGP keys of the people written to, confirmed ones among them
//! (GHSA-h8qq-2hj9-h9vg, found in review), and its messages' by their keys.

use mailcraft_model::MessageKey;

use super::*;
use crate::session::Undo;
use crate::session::security::{PgpSettings, SmimeSettings};

/// An account's certificates, OpenPGP keys and the people's it knows, as it starts again.
pub(super) struct Seals {
    smime: Option<SmimeSettings>,
    pgp: Option<PgpSettings>,
}

impl Session {
    /// What's kept in memory for account `id`, or for its messages, let go ([`Session::drop_account`]).
    /// Not what's found again by its Message-ID (snoozes, replies waited for, what a reply owes
    /// its original), which no other account's message has.
    pub(super) fn forget_kept_of(&mut self, id: &str) {
        let of = |k: &MessageKey| k.account == id;
        // Whom it knows, its own certificates and keys, and what was decrypted.
        self.smime.remove(id);
        self.smime_own.remove(id);
        self.pgp.forget_account(id);
        self.opened.retain(|k| !of(k));
        self.sender_confirmed.retain(|k| !of(k));
        self.opening.retain(|k| !of(k));
        self.decrypt_errors.retain(|k, _| !of(k));
        self.stale_decrypts.retain(|k, _| !of(k));
        self.forget_protecting(id);
        // What it was asked, and is about to be.
        self.ask_password.retain(|a| a != id);
        self.asked_password.remove(id);
        self.ask_certificate.retain(|(a, _)| a != id);
        self.asked_certificate.retain(|(a, _, _, _)| a != id);
        self.ask_graph.retain(|a| a != id);
        self.asked_graph.remove(id);
        self.provider_servers.retain(|(a, _), _| a != id);
        // Its mail, as last seen.
        self.windows.retain(|w| !of(&w.key));
        self.pictures_for.retain(|k| !of(k));
        self.quiet_saves.remove(id);
        self.sent_indexes.remove(id);
        self.cache_order.retain(|(a, _)| a != id);
        self.reported_counts.retain(|(a, _), _| a != id);
        self.counts_stale.retain(|(a, _)| a != id);
        self.marks_deferred.retain(|(a, _), _| a != id);
        self.seen_uid.retain(|(a, _), _| a != id);
        self.moved_in.forget_account(id);
        self.sent_here.forget_account(id);
        self.subject_sent.retain(|k| !of(k));
        self.arrived_invites.retain(|k| !of(k));
        self.forget_arrived(id);
        self.new_mail.retain(|m| !of(&m.key));
        self.undo.retain_mut(|u| keeps(u, id));
        // Its directory's answers (the calendars, rooms and people it named).
        self.directory.answers.retain(|(a, _), _| a != id);
        self.directory.consent.remove(id);
        self.directory.rooms.remove(id);
    }

    /// Account `id`'s certificates and keys, its own and the people's, taken out as it starts
    /// again as another ([`Session::use_graph`]).
    pub(super) fn take_seals(&mut self, id: &str) -> Seals {
        Seals { smime: self.smime.remove(id), pgp: self.pgp.take_settings(id) }
    }

    /// [`Session::take_seals`]'s kept for account `id`.
    pub(super) fn put_seals(&mut self, id: &str, seals: Seals) {
        if let Some(s) = seals.smime {
            self.smime.insert(id.to_string(), s);
            self.save_smime(id);
        }
        if let Some(s) = seals.pgp {
            self.keep_pgp_settings(id, s);
        }
    }
}

/// Whether anything of Undo `u` is left to undo without account `id`, its part taken out.
fn keeps(u: &mut Undo, id: &str) -> bool {
    match u {
        Undo::Move { moves } => {
            moves.retain(|(a, _, _)| a != id);
            !moves.is_empty()
        }
        Undo::Ops { ops } | Undo::FollowUp { ops, .. } => {
            ops.retain(|(a, _)| a != id);
            !ops.is_empty()
        }
        Undo::Folder { account, .. } => account != id,
        Undo::Subject { key, .. } => key.account != id,
        Undo::Favorite(crate::session::Favorite::Folder { folder, .. }) => folder.account != id,
        Undo::Favorite(_) => true,
    }
}
