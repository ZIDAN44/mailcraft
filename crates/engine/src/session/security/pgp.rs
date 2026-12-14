//! The session: OpenPGP (issue #36), beside S/MIME and shown the same way. An account's own keys
//! (imported from a key file; their secret parts kept by the network layer in the system's
//! keychain, only the public parts here; the one in use first, older ones kept to decrypt), and
//! its correspondents' keys, learned from the mail they send (Autocrypt headers, attached keys
//! for their own address) or imported from a file. Reading ([`reading`]): PGP/MIME and inline
//! PGP, signatures checked as the message is shown, encrypted mail decrypted for showing and
//! kept in memory only. Writing ([`writing`]): PGP/MIME signed and encrypted (to the sender too,
//! so Sent Items reads), the account's key sent along in an `Autocrypt:` header, and whether the
//! message being written can go encrypted to everyone in it (issue #6).

use mailcraft_model::{KeysFor, PgpSignature, PgpWork, Private};
use mailcraft_pgp as openpgp;

use super::*;

mod checking;
mod reading;
mod writing;
pub(crate) use reading::Step;

/// An account's OpenPGP settings (the account document `pgp.json`).
pub const PGP_DOC: &str = "pgp.json";

/// The most correspondents' keys kept for an account; the one seen longest ago goes first.
const KNOWN_MAX: usize = 5000;

/// The most a key kept for someone takes, in bytes: one bigger isn't taken, and one a copy makes
/// bigger is made to fit ([`openpgp::fit`]).
const KEY_KEPT_MAX: usize = 1 << 20;

/// An account's OpenPGP: its own keys and its correspondents'.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PgpSettings {
    /// The account's own keys' public parts (binary), the one that signs and decrypts first,
    /// then older ones kept to decrypt; their secret parts are in the keychain.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<Vec<u8>>,
    /// Correspondents' keys, by lower-case address.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub known: BTreeMap<String, KnownKey>,
    /// The account's key isn't sent with its mail (an `Autocrypt:` header).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_autocrypt: bool,
}

/// The OpenPGP settings of an account with none kept: [`PgpSettings::default`].
static NO_PGP: PgpSettings = PgpSettings { keys: Vec::new(), known: BTreeMap::new(), no_autocrypt: false };

/// Someone's key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KnownKey {
    /// The key (binary, as received).
    pub key: Vec<u8>,
    pub info: openpgp::KeyInfo,
    pub from: KeySource,
    /// When the message that brought it was written, or when it was imported (Unix seconds).
    pub seen: i64,
    /// They'd rather have mail encrypted (Autocrypt's `prefer-encrypt=mutual`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mutual: bool,
    /// The user compared its fingerprint with theirs and confirmed it (`pgp.confirmKnown`): a
    /// signature by it is trusted. One from mail is not until then, as any message can bring a
    /// key made for any address (GHSA-h8qq-2hj9-h9vg); one kept by an earlier version is not
    /// either. One imported from a file needs none.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
    /// Another key their mail brought since this one was confirmed: never in its place by
    /// itself (found in review: a newer forged one replaced a real one), shown, and used once
    /// the user confirms it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offered: Option<Box<KnownKey>>,
}

impl KnownKey {
    /// Whether a signature by it is trusted: imported from a file, or confirmed.
    pub fn trusted(&self) -> bool {
        self.from == KeySource::Imported || self.confirmed
    }
}

/// Where a correspondent's key came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeySource {
    /// Their mail's `Autocrypt:` header (a newer message's replaces it).
    #[default]
    Autocrypt,
    /// A key attached to their mail, for their own address.
    Attached,
    /// Imported by the user from a file (never replaced by one from mail).
    Imported,
}

/// How a message is signed and encrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scheme {
    Smime,
    Pgp,
}

/// Whether the message being written can go encrypted to everyone in it (issue #6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The account has neither a certificate nor an OpenPGP key.
    NotSetUp,
    /// It has no recipients yet.
    NoOne,
    /// Every recipient can receive it, with this.
    Everyone(Scheme),
    /// These recipients can't (with what reaches the most of them).
    Missing { scheme: Scheme, who: Vec<String> },
}

/// The session's OpenPGP state.
#[derive(Debug, Default)]
pub(crate) struct PgpState {
    settings: HashMap<String, PgpSettings>,
    /// Messages being decrypted: the keys their signature is checked with, and their sender.
    asked: HashMap<MessageKey, (Vec<Vec<u8>>, String)>,
    /// The signatures inside decrypted messages (in memory, as what they held is): what each
    /// check found, the keys it was checked with, and the sender it was checked for. What it
    /// says is worked out each time the message is shown, from the keys kept then (found in the
    /// sixth review: worked out once, a key forgotten, replaced or withdrawn since still gave
    /// the seal it gave then).
    signed: HashMap<MessageKey, (PgpSignature, Vec<Vec<u8>>, String)>,
    /// The last [`Reach`] worked out, and a digest of what it was worked out from.
    reach: Option<(u64, Reach)>,
    /// What each account's own keys are (read once, as the window asks every frame), each with
    /// where its key is in [`PgpSettings::keys`]: one that can't be read is left out, and the
    /// rest still name their own keys.
    own: HashMap<String, Vec<(usize, openpgp::KeyInfo)>>,
    /// Keys the user imported being checked away from the window ([`PgpWork::CheckKeys`]): each
    /// job's account, and the addresses its keys name as far as a read in the window found.
    checking: Vec<(String, Vec<String>)>,
    /// How many of each account's own keys are being imported ([`PgpWork::Import`]).
    importing: HashMap<String, usize>,
    /// Keys the user confirmed, waiting for every withdrawal to be checked: each one's account,
    /// address and fingerprint (found in the fifteenth review: confirmed at once, a withdrawal
    /// a read didn't reach was missing until the check answered, for good if it failed).
    confirming: Vec<(String, String, String)>,
}

impl PgpState {
    /// What's known of the messages in `folder` goes: its keys name other messages now.
    pub(crate) fn forget_folder(&mut self, folder: &str) {
        self.asked.retain(|k, _| k.folder != folder);
        self.signed.retain(|k, _| k.folder != folder);
    }

    /// What's kept for `account` goes with it: an account added later can have its id.
    pub(crate) fn forget_account(&mut self, account: &str) {
        self.settings.remove(account);
        self.own.remove(account);
        self.importing.remove(account);
        self.checking.retain(|(a, _)| a != account);
        self.confirming.retain(|(a, _, _)| a != account);
        self.asked.retain(|k, _| k.account != account);
        self.signed.retain(|k, _| k.account != account);
        self.reach = None;
    }

    /// `account`'s keys and the people's, taken out.
    pub(crate) fn take_settings(&mut self, account: &str) -> Option<PgpSettings> {
        self.settings.remove(account)
    }

    /// What a decrypted message's signature said goes with what was decrypted of it.
    pub(super) fn forget_message(&mut self, key: &MessageKey) {
        self.signed.remove(key);
    }
}

impl Session {
    pub(crate) fn load_pgp(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let ids: Vec<String> = self.accounts.iter().map(|a| a.config.id.clone()).collect();
        for id in ids {
            let s: PgpSettings = store.load_account_doc(&id, PGP_DOC).unwrap_or_default();
            self.pgp.settings.insert(id.clone(), s);
            self.read_own(&id);
        }
    }

    /// `settings` are `account`'s OpenPGP settings from now on.
    pub(crate) fn keep_pgp_settings(&mut self, account: &str, settings: PgpSettings) {
        self.pgp.settings.insert(account.to_string(), settings);
        self.save_pgp(account);
    }

    fn read_own(&mut self, account: &str) {
        let own = self
            .pgp
            .settings
            .get(account)
            .map(|s| s.keys.iter().enumerate().filter_map(|(at, k)| openpgp::info(k).ok().map(|i| (at, i))).collect())
            .unwrap_or_default();
        self.pgp.own.insert(account.to_string(), own);
    }

    /// What reaches the recipients is worked out again (the certificates or keys it was worked
    /// out from changed).
    pub(super) fn forget_reach(&mut self) {
        self.pgp.reach = None;
    }

    fn save_pgp(&mut self, account: &str) {
        self.forget_reach();
        self.read_own(account);
        let (Some(store), Some(s)) = (&self.store, self.pgp.settings.get(account)) else { return };
        if let Err(e) = store.save_account_doc(account, PGP_DOC, s) {
            self.notice(format!("the OpenPGP settings could not be saved: {e}"), true);
        }
    }

    /// An account's OpenPGP settings, as kept (the defaults for one with none), borrowed: they
    /// hold up to [`KNOWN_MAX`] people's keys, and most ask only one thing of them.
    pub fn pgp_settings(&self, account: &str) -> &PgpSettings {
        self.pgp.settings.get(account).unwrap_or(&NO_PGP)
    }

    /// The account's key in use, when it has one.
    pub fn pgp_key(&self, account: &str) -> Option<openpgp::KeyInfo> {
        self.pgp.own.get(account).and_then(|o| o.first()).map(|(_, i)| i.clone())
    }

    /// The account's OpenPGP key mail from `from` is signed with, as [`Session::own_cert_for`]:
    /// the first that names the address and has nothing wrong with it now.
    pub(crate) fn own_pgp_for(&self, account: &str, from: &str) -> Option<(Vec<u8>, openpgp::KeyInfo)> {
        let address = self.address_from(account, from);
        let s = self.pgp.settings.get(account)?;
        let own = self.pgp.own.get(account)?;
        // Each key paired with its own info (zipped with the infos of those that read, one that
        // didn't paired every later key with the next one's info), and only that key copied.
        let named = own.iter().find(|(_, i)| i.is_for(&address) && i.problems(self.clock.now).is_empty());
        let (at, info) = match named {
            Some(found) => found,
            None if self.is_own_address(account, &address) => own.first()?,
            None => return None,
        };
        Some((s.keys.get(*at)?.clone(), info.clone()))
    }

    /// [`Session::pgp_key`] for mail from `from`: the key that signs it.
    pub fn pgp_key_from(&self, account: &str, from: &str) -> Option<openpgp::KeyInfo> {
        self.own_pgp_for(account, from).map(|(_, i)| i)
    }

    /// The account's addresses whose mail the OpenPGP key `fingerprint` signs, its own first.
    pub fn signed_by_key(&self, account: &str, fingerprint: &str) -> Vec<String> {
        self.addresses_signed(account, |s, address| {
            s.own_pgp_for(account, address).is_some_and(|(_, i)| i.fingerprint.eq_ignore_ascii_case(fingerprint))
        })
    }

    /// The account's older keys, kept to decrypt mail sent to them.
    pub fn pgp_older_keys(&self, account: &str) -> Vec<openpgp::KeyInfo> {
        self.pgp.own.get(account).map(|o| o.iter().skip(1).map(|(_, i)| i.clone()).collect()).unwrap_or_default()
    }

    /// Keep the secret key in the file at `path` (opened with `passphrase`) for `account`.
    pub fn import_pgp_key(&mut self, account: &str, path: &str, passphrase: &str) -> CmdResult {
        let data = crate::cmd::read_capped(path, 1 << 20)?;
        self.import_pgp_key_data(account, data, passphrase)
    }

    /// [`Session::import_pgp_key`] from the file's bytes.
    pub fn import_pgp_key_data(&mut self, account: &str, data: Vec<u8>, passphrase: &str) -> CmdResult {
        let config = self.config_of(account)?;
        if data.len() > 1 << 20 {
            return Err(CmdError::Params("that file is too big for an OpenPGP key".into()));
        }
        let work = PgpWork::Import { file: Private(data), passphrase: mailcraft_model::Secret(passphrase.to_string()) };
        self.jobs.push(Job::Pgp { account: config, work });
        self.keys_coming.insert(account.to_string());
        *self.pgp.importing.entry(account.to_string()).or_default() += 1;
        Ok(serde_json::json!({ "importing": account }))
    }

    /// Find one of the account's own keys by fingerprint (spaces and case don't matter).
    fn own_fingerprint(&self, account: &str, fingerprint: &str) -> Result<String, CmdError> {
        let wanted: String = fingerprint.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase();
        let s = self.pgp.settings.get(account);
        s.into_iter()
            .flat_map(|s| s.keys.iter())
            .filter_map(|k| openpgp::info(k).ok())
            .find(|i| !wanted.is_empty() && (i.fingerprint == wanted || i.key_id == wanted))
            .map(|i| i.fingerprint)
            .ok_or_else(|| CmdError::Params(format!("no OpenPGP key `{fingerprint}` for this account")))
    }

    /// Forget one of the account's keys (its secret part goes from the keychain too).
    pub fn forget_pgp_key(&mut self, account: &str, fingerprint: &str) -> CmdResult {
        let config = self.config_of(account)?;
        let fp = self.own_fingerprint(account, fingerprint)?;
        let s = self.pgp.settings.entry(account.to_string()).or_default();
        s.keys.retain(|k| openpgp::info(k).map(|i| i.fingerprint != fp).unwrap_or(true));
        let none_left = s.keys.is_empty() && self.identity(account).is_none();
        if none_left {
            let m = self.smime.entry(account.to_string()).or_default();
            m.sign = false;
            m.encrypt = false;
            m.auto_encrypt = false;
            self.save_smime(account);
        }
        self.jobs.push(Job::Pgp { account: config, work: PgpWork::Forget { fingerprint: fp.clone() } });
        self.save_pgp(account);
        Ok(serde_json::json!({ "forgotten": fp }))
    }

    /// Sign and decrypt with one of the account's older keys again.
    pub fn use_pgp_key(&mut self, account: &str, fingerprint: &str) -> CmdResult {
        let config = self.config_of(account)?;
        let fp = self.own_fingerprint(account, fingerprint)?;
        self.jobs.push(Job::Pgp { account: config, work: PgpWork::Use { fingerprint: fp.clone() } });
        Ok(serde_json::json!({ "using": fp }))
    }

    /// Whether `account`'s mail may send its key along (`autocrypt`).
    pub fn set_pgp_options(&mut self, account: &str, autocrypt: Option<bool>) -> CmdResult {
        self.config_of(account)?;
        let s = self.pgp.settings.entry(account.to_string()).or_default();
        if let Some(on) = autocrypt {
            s.no_autocrypt = !on;
        }
        let out = serde_json::json!({ "autocrypt": !s.no_autocrypt });
        self.save_pgp(account);
        Ok(out)
    }

    /// Keep the correspondents' keys in the file at `path`.
    pub fn import_public_keys(&mut self, account: &str, path: &str) -> CmdResult {
        let data = crate::cmd::read_capped(path, 8 << 20)?;
        self.import_public_keys_data(account, &data)
    }

    /// Keep the correspondents' keys in `data` (a key file or an attached key, armored or
    /// binary), each for the addresses its user IDs name. Importing is choosing: a key imported
    /// isn't replaced by one that comes in mail.
    pub fn import_public_keys_data(&mut self, account: &str, data: &[u8]) -> CmdResult {
        self.import_keys_for(account, data, None)
    }

    /// Keep the keys attached to the message open for its sender's address alone (`sender`,
    /// as the reading pane shows it): a message can bring a key made for any address (found in
    /// review: a key for someone else came in too). Kept as one that came with mail, not
    /// confirmed: the message may not be theirs (found in the fifth review: kept as imported, a
    /// forged message's key, one click away, made its mail trusted). Beside one the user
    /// confirmed, it's offered ([`KnownKey::offered`]).
    pub fn import_attached_keys(&mut self, account: &str, data: &[u8], sender: &str) -> CmdResult {
        let sender = sender.trim().to_lowercase();
        if sender.is_empty() {
            return Err(CmdError::Disabled("the message has no sender to import a key for".into()));
        }
        self.import_keys_for(account, data, Some(&sender))
    }

    /// The keys in `data`, each kept for the addresses its user IDs name: all of them, imported, or
    /// `only` the one, as attached to its mail. Each is read as a message's are, within a read's
    /// checks; one whose withdrawals that leaves unchecked (more false ones before them than a
    /// read checks) is read again with every one checked, away from the window
    /// ([`PgpWork::CheckKeys`]), and kept once that's done: the user's own choice to import it,
    /// as an agent can't (`agents::USERS_ONLY`), so a withdrawal of it is never missed for its
    /// place in it (found in the thirteenth review: within a read's checks alone, the tenth's was
    /// missed again).
    fn import_keys_for(&mut self, account: &str, data: &[u8], only: Option<&str>) -> CmdResult {
        let config = self.config_of(account)?;
        let keys = openpgp::public_keys(data).map_err(|e| CmdError::Params(e.to_string()))?;
        let (mut ready, mut later, mut checking) = (Vec::new(), Vec::new(), Vec::new());
        // One bigger than a key kept isn't kept, nor read in full.
        for k in keys.into_iter().filter(|k| k.len() <= KEY_KEPT_MAX) {
            let checks = openpgp::Checks::new(openpgp::MESSAGE_CHECKS_MAX);
            let Ok(own) = openpgp::own_only_within(&k, &checks) else { continue };
            if checks.every_withdrawal_checked() {
                ready.push(own);
                continue;
            }
            let emails = openpgp::info(&own).map(|i| i.emails).unwrap_or_default();
            checking.extend(emails.into_iter().filter(|e| only.is_none_or(|o| e.trim().eq_ignore_ascii_case(o))));
            later.push(k);
        }
        let added = self.keep_public_keys(account, &ready, only);
        if !later.is_empty() {
            let keys_for = only.map_or(KeysFor::Imported, |o| KeysFor::Attached { sender: o.to_string() });
            self.check_in_full(config, later, checking.clone(), keys_for);
        } else if added.is_empty() {
            return Err(CmdError::Params(checking::no_key_for(only)));
        }
        if !added.is_empty() {
            self.save_pgp(account);
            self.notice(format!("OpenPGP keys kept for {}", added.join(", ")), false);
        }
        Ok(serde_json::json!({ "added": added, "checking": checking }))
    }

    /// Forget the key MailCraft has for `email`.
    pub fn forget_public_key(&mut self, account: &str, email: &str) -> CmdResult {
        self.config_of(account)?;
        let email = email.trim().to_lowercase();
        let gone = self.pgp.settings.get_mut(account).and_then(|s| s.known.remove(&email)).is_some();
        if !gone {
            return Err(CmdError::Params(format!("there's no OpenPGP key for `{email}`")));
        }
        // A confirmation of it still being checked confirms nothing now.
        self.pgp.confirming.retain(|(a, e, _)| !(a == account && *e == email));
        self.save_pgp(account);
        Ok(serde_json::json!({ "forgotten": email }))
    }

    /// Remember `key` for `email`; true when something changed (the caller saves). One from mail
    /// replaces another from mail only when its message is no older (Autocrypt Level 1 §2.3),
    /// never one the user imported, and never one the user confirmed: that one is kept, the new
    /// one offered beside it ([`KnownKey::offered`]).
    fn remember_key(&mut self, account: &str, email: &str, key: &[u8], from: KeySource, seen: i64, mutual: bool) -> bool {
        let email = email.trim().to_lowercase();
        if email.is_empty() || key.len() > KEY_KEPT_MAX {
            return false;
        }
        // Kept with only what its owner made, checked, however it's kept: first, offered beside
        // another, or merged (found in the ninth review: a first copy kept as it came, its parts
        // full of what others made, left no room for the owner's withdrawal).
        let Ok((key, info)) = openpgp::own_only(key).and_then(|k| Ok((openpgp::info(&k)?, k))).map(|(i, k)| (k, i)) else {
            return false;
        };
        let (key, info) = (key.as_slice(), &info);
        // One kept from before with a day still to come counts as today's.
        let seen_cap = self.clock.now;
        let s = self.pgp.settings.entry(account.to_string()).or_default();
        if let Some(k) = s.known.get_mut(&email) {
            let by_hand = from == KeySource::Imported;
            if k.info.fingerprint == info.fingerprint {
                // The same key, however it came: what the copy adds (a withdrawal, a later
                // expiry) is taken, and nothing taken from it (found in the sixth review: a copy
                // without its withdrawal took a confirmed key's place; in the seventh, an
                // unconfirmed one's, and one imported never learnt its withdrawal). One that
                // can't be merged leaves it as it is.
                // Made to fit, never refused for its size (found in the eleventh review: a
                // withdrawal that took a key past the cap was refused, and it stayed in use).
                let Ok((merged, merged_info)) =
                    openpgp::merge(&k.key, key).and_then(|m| openpgp::fit(&m, KEY_KEPT_MAX)).and_then(|m| Ok((m.clone(), openpgp::info(&m)?)))
                else {
                    return false;
                };
                let grew = k.key != merged;
                // Imported, or from an older message: the key alone changes, not where it's
                // from, when it was seen, or what its owner prefers.
                if (k.from == KeySource::Imported || seen < k.seen.min(seen_cap)) && !by_hand {
                    (k.key, k.info) = (merged, merged_info);
                    return grew;
                }
                // One attached to their mail before, now in their Autocrypt header, is theirs as
                // that header's is (found in review: it stayed one that only came attached).
                let upgraded = k.from == KeySource::Attached && from == KeySource::Autocrypt;
                let changed = grew || k.mutual != mutual || k.from != from;
                k.key = merged;
                k.info = merged_info;
                k.seen = seen.max(k.seen);
                k.mutual = mutual;
                if by_hand || upgraded {
                    k.from = from;
                }
                return changed;
            }
            // A copy of the key offered beside it: merged into that, as into the key kept, never
            // taking from it (found in the eighth review: it took the offered one's place, its
            // withdrawal gone before the user confirmed it).
            if k.trusted()
                && !by_hand
                && let Some(o) = k.offered.as_mut().filter(|o| o.info.fingerprint == info.fingerprint)
            {
                let Ok((merged, merged_info)) =
                    openpgp::merge(&o.key, key).and_then(|m| openpgp::fit(&m, KEY_KEPT_MAX)).and_then(|m| Ok((m.clone(), openpgp::info(&m)?)))
                else {
                    return false;
                };
                let newer = seen > o.seen;
                let changed = o.key != merged || newer;
                (o.key, o.info) = (merged, merged_info);
                if newer {
                    (o.seen, o.mutual, o.from) = (seen, mutual, from);
                }
                return changed;
            }
            if seen < k.seen.min(seen_cap) && !by_hand {
                return false;
            }
            // Another key for an address whose key the user confirmed, or imported: kept beside
            // it, said, and used only once confirmed.
            if k.trusted() && !by_hand {
                let newer = k.offered.as_ref().is_none_or(|o| o.seen <= seen || o.info.fingerprint == info.fingerprint);
                if newer {
                    k.offered = Some(Box::new(KnownKey { key: key.to_vec(), info: info.clone(), from, seen, mutual, ..Default::default() }));
                }
                return newer;
            }
        } else if s.known.len() >= KNOWN_MAX
            && let Some(oldest) = s.known.iter().min_by_key(|(_, k)| k.seen).map(|(e, _)| e.clone())
        {
            s.known.remove(&oldest);
        }
        s.known.insert(email, KnownKey { key: key.to_vec(), info: info.clone(), from, seen, mutual, ..Default::default() });
        true
    }

    /// Confirm the key kept for `email`, or the one their mail brought since
    /// ([`KnownKey::offered`]), by its `fingerprint` as the user compared it with theirs: a
    /// signature by it is trusted from now on, and the other one goes. Only the user's own
    /// (agents can't).
    pub fn confirm_known_key(&mut self, account: &str, email: &str, fingerprint: &str) -> CmdResult {
        let config = self.config_of(account)?;
        let email = email.trim().to_lowercase();
        let wanted: String = fingerprint.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_ascii_uppercase();
        let same = |info: &openpgp::KeyInfo| {
            let fp: String = info.fingerprint.chars().filter(char::is_ascii_hexdigit).collect();
            !wanted.is_empty() && fp.eq_ignore_ascii_case(&wanted)
        };
        let Some(k) = self.pgp.settings.get_mut(account).and_then(|s| s.known.get_mut(&email)) else {
            return Err(CmdError::Params(format!("there's no OpenPGP key for `{email}`")));
        };
        // Only one made out to their address (found in the seventh review: the window offered
        // no other, but the command took any).
        let chosen = if same(&k.info) { Some(&k.info) } else { k.offered.as_ref().map(|o| &o.info).filter(|i| same(i)) };
        if chosen.is_some_and(|i| !i.is_for(&email)) {
            return Err(CmdError::Params(format!("the key {fingerprint} isn't made out to `{email}`: it can't be confirmed as theirs")));
        }
        let Some(raw) = (if same(&k.info) { Some(&k.key) } else { k.offered.as_ref().filter(|o| same(&o.info)).map(|o| &o.key) }) else {
            return Err(CmdError::Params(format!("the key for `{email}` isn't {fingerprint} any more: compare it again")));
        };
        // Read as one imported is: within a read's checks; if that leaves a withdrawal unchecked
        // (a key kept as it came, by a MailCraft before this one), nothing changes until every
        // one is checked away from the window, and it's confirmed then ([`KeysFor::Confirmed`]).
        let checks = openpgp::Checks::new(openpgp::MESSAGE_CHECKS_MAX);
        let own = openpgp::own_only_within(raw, &checks).ok();
        if own.is_some() && !checks.every_withdrawal_checked() {
            let raw = raw.clone();
            let pending = (account.to_string(), email.clone(), wanted.clone());
            if !self.pgp.confirming.contains(&pending) {
                self.pgp.confirming.push(pending);
                self.check_in_full(config, vec![raw], vec![email.clone()], KeysFor::Confirmed { email: email.clone(), fingerprint: wanted });
            }
            return Ok(serde_json::json!({ "checking": email }));
        }
        self.confirm_kept(account, &email, &wanted, own, &[]);
        Ok(serde_json::json!({ "confirmed": email }))
    }

    /// Confirm the key kept or offered for `email` that has `fingerprint` (an offered one taking
    /// the place of the one kept), kept as `own` (with only what its owner made; `None`: as it
    /// is) with what `copies` add merged in; saved. Nothing when neither has it any more.
    pub(super) fn confirm_kept(&mut self, account: &str, email: &str, fingerprint: &str, own: Option<Vec<u8>>, copies: &[Vec<u8>]) {
        let same = |info: &openpgp::KeyInfo| {
            let fp: String = info.fingerprint.chars().filter(char::is_ascii_hexdigit).collect();
            !fingerprint.is_empty() && fp.eq_ignore_ascii_case(fingerprint)
        };
        let Some(k) = self.pgp.settings.get_mut(account).and_then(|s| s.known.get_mut(email)) else { return };
        if !same(&k.info) {
            match k.offered.take() {
                Some(o) if same(&o.info) => *k = *o,
                other => {
                    k.offered = other;
                    return;
                }
            }
        }
        if let Some(own) = own {
            k.key = own;
        }
        // What a copy adds, never taking from the key (another key's copy can't be merged, and
        // changes nothing).
        for copy in copies {
            let merged = openpgp::merge(&k.key, copy).and_then(|m| openpgp::fit(&m, KEY_KEPT_MAX)).and_then(|m| Ok((openpgp::info(&m)?, m)));
            if let Ok((info, key)) = merged {
                (k.key, k.info) = (key, info);
            }
        }
        k.confirmed = true;
        k.offered = None;
        self.save_pgp(account);
    }

    /// Whether the key the user confirmed for `email` is still being checked (the seal says so in
    /// place of its Confirm button).
    pub fn pgp_confirming(&self, account: &str, email: &str) -> bool {
        let email = email.trim().to_lowercase();
        self.pgp.confirming.iter().any(|(a, e, _)| a == account && *e == email)
    }

    /// The keys a message brings for its sender: its `Autocrypt:` header (for the address it
    /// comes from), and attached keys with a user ID for that address. Mail from the account's
    /// own addresses brings nothing.
    pub(crate) fn learn_keys(&mut self, account: &str, raw: &[u8], checks: &openpgp::Checks) {
        let headers = mime::pgp::autocrypt(raw);
        let parts = mime::pgp::key_parts(raw);
        if headers.is_empty() && parts.is_empty() {
            return;
        }
        let Some(p) = mime::parse(raw) else { return };
        let from = p.from.email.trim().to_lowercase();
        if from.is_empty() || self.accounts.iter().any(|a| a.config.has_address(&from)) {
            return;
        }
        // No later than now (Autocrypt's "effective date"): a message dated years ahead kept
        // its key in place of every one the person's real mail brought after, for good.
        let now = self.clock.now;
        let seen = if p.date > 0 { p.date.min(now) } else { now };
        let mut changed = false;
        // What a message's keys cost to read, as it opens: [`KEY_KEPT_MAX`] of them at most, each
        // read once, as what its owner made, and those after one past that left unread (found in
        // the eleventh review: eight keys of a megabyte, each read three times, held the message
        // up for seconds).
        let mut left = KEY_KEPT_MAX;
        // The keys kept or offered for the address: a copy of one of them is merged in even when
        // it no longer names the address, its owner having withdrawn it (found in the sixteenth
        // review: left out, the key kept stayed trusted for it).
        let known = self.pgp.settings.get(account).and_then(|s| s.known.get(&from));
        let same: Vec<String> =
            known.into_iter().flat_map(|k| [Some(&k.info), k.offered.as_ref().map(|o| &o.info)]).flatten().map(|i| i.fingerprint.clone()).collect();
        // `Err` once past it; whether it names the address with it.
        let mut read = |data: &[u8]| -> Result<Option<(Vec<u8>, bool)>, ()> {
            left = left.checked_sub(data.len()).ok_or(())?;
            // Their signatures checked within what's left of the message's checks.
            let Ok(own) = openpgp::own_only_within(data, checks) else { return Ok(None) };
            // Only a key that names the address, as an attached one must (found in the sixth
            // review: one for any address was kept for theirs), or one kept for it.
            let Ok(info) = openpgp::info_within(&own, checks) else { return Ok(None) };
            let names = info.is_for(&from);
            Ok((names || same.iter().any(|f| f.eq_ignore_ascii_case(&info.fingerprint))).then_some((own, names)))
        };
        let mut found = Vec::new();
        'all: {
            for h in headers {
                let Some(a) = openpgp::autocrypt::parse(&h) else { continue };
                if a.addr != from {
                    continue;
                }
                let Ok(own) = read(&a.keydata) else { break 'all };
                found.extend(own.map(|(own, names)| (own, names, KeySource::Autocrypt, a.mutual)));
            }
            for part in parts {
                for k in openpgp::public_keys(&part).unwrap_or_default().into_iter().take(4) {
                    let Ok(own) = read(&k) else { break 'all };
                    found.extend(own.map(|(own, names)| (own, names, KeySource::Attached, false)));
                }
            }
        }
        for (own, names, source, mutual) in found {
            changed |= if names {
                self.remember_key(account, &from, &own, source, seen, mutual)
            } else {
                !self.merge_same_key(account, &own, Some(&from)).is_empty()
            };
        }
        if changed {
            self.save_pgp(account);
        }
    }

    /// The key `key` (one a signature from `from` was checked with) as it's kept now, and
    /// whether it's trusted as `from`'s: it's the account's own, for its own address, or the one
    /// kept for `from`, imported or confirmed by the user (GHSA-h8qq-2hj9-h9vg). `None` for a
    /// key kept no more. It's the same key by its fingerprint: what its owner signed since (a
    /// later end, their withdrawal) is taken as kept now (found in review: compared byte for
    /// byte, a confirmed key their mail brought a newer copy of turned its older messages' seals
    /// amber, and confirming it again changed nothing).
    fn key_as_kept(&self, account: &str, from: &str, key: &[u8]) -> Option<(&[u8], bool)> {
        let from = from.trim().to_lowercase();
        let s = self.pgp.settings.get(account)?;
        let wanted = openpgp::fingerprint(key)?;
        let same = |k: &[u8]| openpgp::fingerprint(k).is_some_and(|f| f == wanted);
        if self.accounts.iter().any(|a| a.config.has_address(&from))
            && let Some(own) = s.keys.iter().find(|k| same(k))
        {
            return Some((own, true));
        }
        s.known.get(&from).filter(|k| same(&k.key)).map(|k| (k.key.as_slice(), k.trusted()))
    }

    /// The keys a signature from `from` may be checked with: theirs, and the account's own for
    /// its own mail.
    fn keys_for(&self, account: &str, from: &str) -> Vec<Vec<u8>> {
        let from = from.trim().to_lowercase();
        let Some(s) = self.pgp.settings.get(account) else { return Vec::new() };
        let mut out: Vec<Vec<u8>> = s.known.get(&from).map(|k| k.key.clone()).into_iter().collect();
        if self.accounts.iter().any(|a| a.config.has_address(&from)) {
            out.extend(s.keys.iter().cloned());
        }
        out
    }

    pub(super) fn apply_pgp(&mut self, e: Event) {
        match e {
            Event::PgpChecked { account, keys, keys_for, error } => self.checked_keys(&account, &keys, keys_for, error),
            Event::PgpKeys { account, keys, imported, error } => {
                self.keys_coming.remove(&account);
                // The account's own key imported, or why it couldn't be (as `pgp.use` or
                // `pgp.forget` can be answered too, an error counts as one).
                if (imported.is_some() || error.is_some())
                    && let Some(n) = self.pgp.importing.get_mut(&account)
                {
                    *n = n.saturating_sub(1);
                }
                if error.is_none() || !keys.is_empty() {
                    let had = self.can_protect(&account);
                    self.pgp.settings.entry(account.clone()).or_default().keys = keys;
                    self.save_pgp(&account);
                    // A first key is imported to be used: new messages are signed from now on.
                    if !had && imported.is_some() {
                        self.smime.entry(account.clone()).or_default().sign = true;
                        self.save_smime(&account);
                    }
                }
                if let Some(e) = error {
                    self.notice(format!("The OpenPGP key couldn't be kept: {e}"), true);
                    return;
                }
                if imported.is_some() {
                    let who = self.pgp_key(&account).map(|i| i.emails.first().cloned().unwrap_or(i.name)).unwrap_or_default();
                    let then = if self.smime_settings(&account).sign { "new messages are signed" } else { "it signs and decrypts from now on" };
                    self.notice(format!("Your OpenPGP key for {who} is ready: {then}"), false);
                }
                self.retry_failed_decrypts();
            }
            Event::PgpDecrypted { key, content, signature, error } => {
                // One no longer asked for (the Outbox's rows moved meanwhile) is another's now.
                if !self.decrypt_awaited(&key) {
                    self.pgp.asked.remove(&key);
                    return;
                }
                let (keys, from) = self.pgp.asked.remove(&key).unwrap_or_default();
                match (content, error) {
                    (Some(Private(entity)), None) => {
                        self.keep_opened(&key, entity, true);
                        if let Some(sig) = signature {
                            self.pgp.signed.insert(key.clone(), (sig, keys, from));
                        }
                    }
                    (_, e) => {
                        self.decrypt_errors.insert(key.clone(), e.unwrap_or_else(|| "it can't be decrypted".into()));
                    }
                }
                self.show_again(&key);
            }
            _ => {}
        }
    }
}
