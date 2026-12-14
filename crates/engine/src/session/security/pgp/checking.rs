//! Keys the user imports or confirms, checked in full: read in the window within a read's
//! checks, as a message's keys are, and when that leaves a withdrawal unchecked (more false ones
//! before it than a read checks), read again away from the window with every one checked
//! ([`PgpWork::CheckKeys`]), then kept (found in the thirteenth review: within a read's checks
//! alone, a withdrawal past them was missed in a key the user imported, as the tenth review's
//! had been). Only the user's own choice: agents can't import or confirm a key
//! (`agents::USERS_ONLY`).

use super::*;

impl Session {
    /// Check `keys` (each a key of at most [`KEY_KEPT_MAX`]) in full away from the window, then
    /// keep them as `keys_for` says; `emails`: the addresses they name as far as a read in the
    /// window found (the Activity panel's).
    pub(super) fn check_in_full(&mut self, account: AccountConfig, keys: Vec<Vec<u8>>, emails: Vec<String>, keys_for: KeysFor) {
        self.pgp.checking.push((account.id.clone(), emails));
        self.jobs.push(Job::Pgp { account, work: PgpWork::CheckKeys { keys, keys_for } });
    }

    /// Keep `keys` (each with only what its owner made, its withdrawals checked), each for the
    /// addresses its user IDs name, or `only` the one, as attached to its mail: the addresses
    /// they're kept for (the caller saves).
    pub(super) fn keep_public_keys(&mut self, account: &str, keys: &[Vec<u8>], only: Option<&str>) -> Vec<String> {
        let from = if only.is_some() { KeySource::Attached } else { KeySource::Imported };
        let mut added = Vec::new();
        for k in keys {
            let Ok(info) = openpgp::info(k) else { continue };
            for email in info.emails {
                if only.is_some_and(|o| !email.trim().eq_ignore_ascii_case(o)) {
                    continue;
                }
                self.remember_key(account, &email, k, from, self.clock.now, false);
                added.push(email);
            }
            added.extend(self.merge_same_key(account, k, only));
        }
        added
    }

    /// `key` (with only what its owner made) merged into the key kept or offered for each
    /// address it no longer names (`only`: that one alone) that is the same key, by its
    /// fingerprint: what it adds is taken, nothing else changes, and the address withdrawn from
    /// it is no longer its, so a signature by it isn't trusted as theirs (found in the sixteenth
    /// review: a copy whose owner withdrew that address from it was left out, and the key kept
    /// for it stayed trusted). The addresses whose key changed (the caller saves).
    pub(super) fn merge_same_key(&mut self, account: &str, key: &[u8], only: Option<&str>) -> Vec<String> {
        let Ok(info) = openpgp::info(key) else { return Vec::new() };
        let Some(s) = self.pgp.settings.get_mut(account) else { return Vec::new() };
        let mut merged_for = Vec::new();
        for (email, k) in &mut s.known {
            if info.is_for(email) || only.is_some_and(|o| !email.eq_ignore_ascii_case(o.trim())) {
                continue;
            }
            let same = |i: &openpgp::KeyInfo| i.fingerprint.eq_ignore_ascii_case(&info.fingerprint);
            let into = if same(&k.info) {
                Some((&mut k.key, &mut k.info))
            } else {
                k.offered.as_mut().filter(|o| same(&o.info)).map(|o| (&mut o.key, &mut o.info))
            };
            let Some((kept, kept_info)) = into else { continue };
            let merged = openpgp::merge(kept, key).and_then(|m| openpgp::fit(&m, KEY_KEPT_MAX)).and_then(|m| Ok((openpgp::info(&m)?, m)));
            if let Ok((i, m)) = merged
                && m != *kept
            {
                (*kept, *kept_info) = (m, i);
                merged_for.push(email.clone());
            }
        }
        merged_for
    }

    /// The keys [`Session::check_in_full`] asked for, each with only what its owner made, every
    /// withdrawal checked: kept as those a read in the window could check are, or, for a key just
    /// confirmed, merged into it.
    pub(super) fn checked_keys(&mut self, account: &str, keys: &[Vec<u8>], keys_for: KeysFor, error: Option<String>) {
        // An account removed meanwhile keeps nothing, nor does one added since under its id: it
        // asked for none.
        let Some(at) = self.pgp.checking.iter().position(|(a, _)| a == account) else { return };
        self.pgp.checking.remove(at);
        if self.config_of(account).is_err() {
            return;
        }
        // A confirmation still waited for (not one the key was forgotten since): confirmed only
        // once every withdrawal is checked, and only for the key that has the fingerprint the
        // user compared, as it's kept now (found in the fifteenth review: confirmed before the
        // check, a failed one left it so; a key kept since in its place could be confirmed).
        let confirming = match &keys_for {
            KeysFor::Confirmed { email, fingerprint } => {
                let pending = (account.to_string(), email.clone(), fingerprint.clone());
                let Some(at) = self.pgp.confirming.iter().position(|p| *p == pending) else { return };
                self.pgp.confirming.remove(at);
                Some((email.clone(), fingerprint.clone()))
            }
            _ => None,
        };
        if let Some(e) = error {
            self.notice(format!("The OpenPGP key couldn't be checked: {e}"), true);
            return;
        }
        if let Some((email, fingerprint)) = confirming {
            // As kept now, read within a read's checks: what the check found merged in.
            let kept =
                self.pgp.settings.get(account).and_then(|s| s.known.get(&email)).map(|k| (k.key.clone(), k.offered.as_ref().map(|o| o.key.clone())));
            let own = |key: &[u8]| openpgp::own_only_within(key, &openpgp::Checks::new(openpgp::MESSAGE_CHECKS_MAX)).ok();
            let same = |key: &[u8]| {
                openpgp::info(key)
                    .is_ok_and(|i| i.fingerprint.chars().filter(char::is_ascii_hexdigit).collect::<String>().eq_ignore_ascii_case(&fingerprint))
            };
            let own = kept.and_then(|(key, offered)| if same(&key) { own(&key) } else { offered.filter(|o| same(o)).and_then(|o| own(&o)) });
            self.confirm_kept(account, &email, &fingerprint, own, keys);
            return;
        }
        let only = match keys_for {
            KeysFor::Imported => None,
            KeysFor::Attached { sender } => Some(sender),
            KeysFor::Confirmed { .. } => return,
        };
        let added = self.keep_public_keys(account, keys, only.as_deref());
        if added.is_empty() {
            self.notice(no_key_for(only.as_deref()), true);
            return;
        }
        self.save_pgp(account);
        self.notice(format!("OpenPGP keys kept for {}", added.join(", ")), false);
    }

    /// What OpenPGP work the user started is under way away from the window (the Activity
    /// panel's): keys they imported or confirmed being checked, with the addresses they name as
    /// far as a read in the window found (`None`: none), and whether one of an account's own keys
    /// is being imported.
    pub fn pgp_work_now(&self) -> (Option<Vec<&str>>, bool) {
        let checking = (!self.pgp.checking.is_empty()).then(|| self.pgp.checking.iter().flat_map(|(_, e)| e.iter().map(String::as_str)).collect());
        (checking, self.pgp.importing.values().any(|n| *n > 0))
    }
}

/// Why nothing of a key file was kept: no key in it for an address, or for `only`, who sent it.
pub(super) fn no_key_for(only: Option<&str>) -> String {
    match only {
        Some(o) => format!("there's no key in it for {o}, who sent it"),
        None => "there's no key in it for an address".into(),
    }
}
