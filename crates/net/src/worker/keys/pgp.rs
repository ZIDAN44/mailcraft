//! The pool: OpenPGP's work with an account's own keys (issue #36), each job on a thread of its
//! own. A key's secret part, its passphrase taken off as it's imported, lives in the system's
//! keychain only (`Credentials::set_secret`, one entry `pgp.<fingerprint>` per key, listed in
//! `pgp`, the one in use first); the engine sees the public parts, never a secret one. As with
//! S/MIME certificates, older keys stay to read mail encrypted to them.

use mailcraft_model::{PgpSignature, PgpWork, Private};
use mailcraft_pgp as pgp;

use super::*;
use crate::hex;
use crate::worker::credentials::unhex;

/// The list of the account's keys' fingerprints (JSON), the one in use first.
const LIST: &str = "pgp";
/// The most keys kept for an account.
pub(crate) const KEYS_MAX: usize = 16;

/// Held while the entries change, then while what they came to is listed and sent (each job runs
/// on a thread of its own): an answer listing them as they were can't come after one listing them
/// since (found in the fifteenth review: an import's answer, listed after a key was forgotten and
/// sent after the forgetting's, brought it back).
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What holds the account's own keys still.
type Held = std::sync::MutexGuard<'static, ()>;

fn changing() -> Held {
    CHANGING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn entry(fingerprint: &str) -> String {
    format!("{LIST}.{}", fingerprint.trim().to_lowercase())
}

/// The fingerprints of the account's keys, the one in use first.
pub(crate) fn list(creds: &dyn Credentials, account: &AccountConfig) -> Vec<String> {
    let mut l: Vec<String> = creds.get_secret(account, LIST).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    l.truncate(KEYS_MAX);
    l
}

fn set_list(creds: &dyn Credentials, account: &AccountConfig, list: &[String]) -> std::result::Result<(), String> {
    if list.is_empty() {
        creds.delete_secret(account, LIST);
        return Ok(());
    }
    creds.set_secret(account, LIST, &serde_json::to_string(list).map_err(|e| e.to_string())?)
}

/// Key `fingerprint`'s secret part (binary, unlocked).
fn secret(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) -> std::result::Result<Vec<u8>, String> {
    let gone = || "the key's secret part isn't in the keychain: import the key again (File › Info › Security)".to_string();
    creds.get_secret(account, &entry(fingerprint)).and_then(|h| unhex(&h)).ok_or_else(gone)
}

/// The secret part of the key a message is signed with: `signer` (its fingerprint; issue #81:
/// the one that names the address the message is from) when it's one of the account's, else
/// the one in use.
fn signing_key(creds: &dyn Credentials, account: &AccountConfig, signer: Option<&str>) -> std::result::Result<Vec<u8>, String> {
    let keys = list(creds, account);
    let fp = match signer {
        // The one named and no other: signed with the key in use instead, mail from one
        // address went out signed as another (as with a certificate, it's said instead).
        Some(named) => keys
            .iter()
            .find(|k| k.eq_ignore_ascii_case(named))
            .ok_or_else(|| "the key for the address it's from isn't in the keychain: import the key again (File › Info › Security)".to_string())?,
        None => keys.first().ok_or_else(|| "there's no OpenPGP key for this account: import one in File › Info › Security".to_string())?,
    };
    secret(creds, account, fp)
}

/// Every key's secret part, the one in use first.
fn secrets(creds: &dyn Credentials, account: &AccountConfig) -> Vec<Vec<u8>> {
    list(creds, account).iter().filter_map(|fp| secret(creds, account, fp).ok()).collect()
}

/// The keys' public parts, the one in use first.
fn publics(creds: &dyn Credentials, account: &AccountConfig) -> Vec<Vec<u8>> {
    secrets(creds, account).iter().filter_map(|s| pgp::read_secret_key(s, "").ok()).map(|k| k.public).collect()
}

/// Keep `key`, which signs and decrypts from now on (the caller holds [`changing`]).
fn take(creds: &dyn Credentials, account: &AccountConfig, key: &pgp::Unlocked) -> std::result::Result<(), String> {
    let fp = key.info.fingerprint.clone();
    let mut l = list(creds, account);
    l.retain(|f| !f.eq_ignore_ascii_case(&fp));
    if l.len() >= KEYS_MAX {
        return Err(format!("MailCraft keeps at most {KEYS_MAX} OpenPGP keys for an account: remove one first (File › Info › Security)"));
    }
    creds.set_secret(account, &entry(&fp), &hex(&key.secret))?;
    l.insert(0, fp);
    set_list(creds, account, &l)
}

/// Key `fingerprint` signs and decrypts again (the caller holds [`changing`]).
fn use_key(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) -> std::result::Result<(), String> {
    let mut l = list(creds, account);
    let Some(at) = l.iter().position(|f| f.eq_ignore_ascii_case(fingerprint.trim())) else { return Err("that key isn't kept".into()) };
    let fp = l.remove(at);
    l.insert(0, fp);
    set_list(creds, account, &l)
}

/// Key `fingerprint` gone (the caller holds [`changing`]).
fn forget(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) {
    creds.delete_secret(account, &entry(fingerprint));
    let mut l = list(creds, account);
    l.retain(|f| !f.eq_ignore_ascii_case(fingerprint.trim()));
    let _ = set_list(creds, account, &l);
}

/// Every key of the account's, as the account goes.
pub(crate) fn forget_all(creds: &dyn Credentials, account: &AccountConfig) {
    let _changing = changing();
    for fp in list(creds, account) {
        creds.delete_secret(account, &entry(&fp));
    }
    creds.delete_secret(account, LIST);
}

/// `raw` signed with `secret` (a binary secret key) and/or encrypted to `encrypt_to`, as PGP/MIME.
pub(crate) fn protect(raw: &[u8], secret: &[u8], sign: bool, encrypt_to: &[Vec<u8>], hide_subject: bool) -> std::result::Result<Vec<u8>, String> {
    use rand_core::Rng as _;
    let boundary = format!("=_mcp{:016x}", rand_core::UnwrapErr(getrandom::SysRng).next_u64());
    let at = now();
    let keys: Vec<&[u8]> = encrypt_to.iter().map(Vec::as_slice).collect();
    let mut sign_with = |entity: &[u8]| {
        pgp::sign(entity, secret, at, &mut rand_core::UnwrapErr(getrandom::SysRng)).map(String::into_bytes).map_err(|e| e.to_string())
    };
    let mut encrypt_with = |entity: &[u8]| {
        pgp::encrypt(entity, &keys, None, at, &mut rand_core::UnwrapErr(getrandom::SysRng)).map(String::into_bytes).map_err(|e| e.to_string())
    };
    let signer: Option<mailcraft_mime::smime::Crypto<'_>> = if sign { Some(&mut sign_with) } else { None };
    let encrypter: Option<mailcraft_mime::smime::Crypto<'_>> = if keys.is_empty() { None } else { Some(&mut encrypt_with) };
    mailcraft_mime::pgp::protect(raw, signer, encrypter, hide_subject, &boundary)
}

/// `data` decrypted with the account's keys: the MIME entity inside (a text made one, for inline
/// PGP), and what a signature in it says.
pub(crate) fn decrypt(
    creds: &dyn Credentials,
    account: &AccountConfig,
    data: &[u8],
    inline: bool,
    charset: &str,
    verify_with: &[Vec<u8>],
) -> std::result::Result<(Vec<u8>, Option<PgpSignature>), String> {
    let mine = secrets(creds, account);
    if mine.is_empty() {
        return Err("this account has no OpenPGP key to decrypt it with (File › Info › Security)".into());
    }
    let secrets: Vec<&[u8]> = mine.iter().map(Vec::as_slice).collect();
    let keys: Vec<&[u8]> = verify_with.iter().map(Vec::as_slice).collect();
    let d = pgp::decrypt(data, &secrets, &keys).map_err(|e| match e {
        pgp::Error::Decrypt => {
            let to = pgp::recipients(data);
            if to.is_empty() {
                e.to_string()
            } else {
                format!("it was encrypted to a key MailCraft doesn't have ({}): import that key too (File › Info › Security)", to.join(", "))
            }
        }
        other => other.to_string(),
    })?;
    let signature = d.check.map(|c| match c {
        pgp::Check::Good { key, at, weak } => PgpSignature::Good { key, at, weak },
        pgp::Check::Bad => PgpSignature::Bad,
        pgp::Check::Unknown(key_id) => PgpSignature::Unknown { key_id },
    });
    let entity = if inline { mailcraft_mime::pgp::text_entity(&d.data, charset) } else { d.data };
    Ok((entity, signature))
}

/// What the account has now, or why it couldn't be done.
fn keys_now(creds: &dyn Credentials, account: &AccountConfig, imported: Option<String>, done: std::result::Result<(), String>) -> Event {
    let keys = publics(creds, account);
    match done {
        Ok(()) => Event::PgpKeys { account: account.id.clone(), keys, imported, error: None },
        Err(e) => Event::PgpKeys { account: account.id.clone(), keys, imported: None, error: Some(e) },
    }
}

/// What `work` comes to, on its thread: the event that answers it (`None` for a draft, sealed
/// before any thread, and for the keys of an account removed meanwhile), and, for the account's
/// own keys, what holds them still until it's sent.
fn work_on(creds: &dyn Credentials, account: &AccountConfig, work: PgpWork, still: &Still) -> Option<(Event, Option<Held>)> {
    Some(match work {
        // Every withdrawal of its public part checked, however many false ones come first: the
        // user's own import, on this thread, the keys held still only once that's done.
        PgpWork::Import { file, passphrase } => {
            let read = pgp::import_secret_key(&file.0, &passphrase.0);
            let held = changing();
            if !still.here() {
                return None;
            }
            let event = match read {
                Ok(key) => {
                    let fp = key.info.fingerprint.clone();
                    keys_now(creds, account, Some(fp), take(creds, account, &key))
                }
                Err(e) => keys_now(creds, account, None, Err(e.to_string())),
            };
            (event, Some(held))
        }
        PgpWork::Use { fingerprint } => {
            let held = changing();
            if !still.here() {
                return None;
            }
            (keys_now(creds, account, None, use_key(creds, account, &fingerprint)), Some(held))
        }
        PgpWork::Forget { fingerprint } => {
            let held = changing();
            forget(creds, account, &fingerprint);
            (keys_now(creds, account, None, Ok(())), Some(held))
        }
        PgpWork::Decrypt { key, data, inline, charset, verify_with } => match decrypt(creds, account, &data, inline, &charset, &verify_with) {
            Ok((entity, signature)) => (Event::PgpDecrypted { key, content: Some(Private(entity)), signature, error: None }, None),
            Err(e) => (Event::PgpDecrypted { key, content: None, signature: None, error: Some(e) }, None),
        },
        PgpWork::Protect { id, raw, sign, encrypt_to, hide_subject, signer } => {
            let done = signing_key(creds, account, signer.as_deref()).and_then(|s| protect(&raw.0, &s, sign, &encrypt_to, hide_subject));
            let event = match done {
                Ok(r) => Event::Protected { account: account.id.clone(), id, raw: Some(Private(r)), error: None },
                Err(e) => Event::Protected { account: account.id.clone(), id, raw: None, error: Some(e) },
            };
            (event, None)
        }
        PgpWork::CheckKeys { keys, keys_for } => {
            let keys = keys.iter().filter_map(|k| pgp::own_only_in_full(k).ok()).collect();
            (Event::PgpChecked { account: account.id.clone(), keys, keys_for, error: None }, None)
        }
        PgpWork::SealDraft { .. } => return None,
    })
}

impl Pool {
    pub(crate) fn pgp(&mut self, account: AccountConfig, work: PgpWork) {
        // A draft is sealed at once (it may be the last thing before MailCraft closes), then saved.
        if let PgpWork::SealDraft { raw, folder, replaces, keep } = work {
            return self.seal_pgp_draft(&account, raw, folder, replaces, keep);
        }
        let (creds, sink) = (self.creds.clone(), self.sink.clone());
        let unstarted = Unstarted::of(&account.id, &work);
        let still = self.still(&account.id);
        let spawned = crate::worker::routing::spawn("mail-pgp", move || {
            // Sent before the keys are let change again.
            if let Some((event, _held)) = work_on(creds.as_ref(), &account, work, &still) {
                sink.emit(event);
            }
        });
        if let Err(e) = spawned {
            log::warn!("OpenPGP: {e}");
            if let Some(event) = unstarted.answer(format!("OpenPGP: {e}")) {
                self.sink.emit(event);
            }
        }
    }

    /// A draft encrypted to the account's own key, then saved (or kept, `keep`). Without the key
    /// it isn't, and its save says why ([`unsealed`]): never filed as it is.
    fn seal_pgp_draft(&mut self, account: &AccountConfig, raw: Private, folder: String, replaces: Option<mailcraft_model::MessageKey>, keep: bool) {
        let sealed = list(self.creds.as_ref(), account)
            .first()
            .ok_or_else(|| "there's no OpenPGP key".to_string())
            .and_then(|fp| secret(self.creds.as_ref(), account, fp))
            .and_then(|s| {
                let me = pgp::read_secret_key(&s, "").map_err(|e| e.to_string())?;
                protect(&raw.0, &s, false, &[me.public], false)
            });
        let raw = match sealed {
            Ok(s) => s,
            Err(e) => return self.sink.emit(unsealed(&account.id, &raw.0, &e, keep)),
        };
        let account = account.id.clone();
        self.submit(if keep { Job::KeepDraft { account, raw, folder, replaces } } else { Job::SaveDraft { account, raw, folder, replaces } });
    }
}

/// What a job is answered with, noted before its work goes to its thread: given as its failure
/// when the thread can't start, so nothing waits for an answer that never comes (a message to
/// be sent waits for [`Event::Protected`]).
enum Unstarted {
    Keys(String),
    Decrypted(mailcraft_model::MessageKey),
    Protected(String, u64),
    Checked(String, mailcraft_model::KeysFor),
    /// A draft is sealed before any thread.
    Nothing,
}

impl Unstarted {
    fn of(account: &str, work: &PgpWork) -> Unstarted {
        match work {
            PgpWork::Import { .. } | PgpWork::Use { .. } | PgpWork::Forget { .. } => Unstarted::Keys(account.to_string()),
            PgpWork::Decrypt { key, .. } => Unstarted::Decrypted(key.clone()),
            PgpWork::Protect { id, .. } => Unstarted::Protected(account.to_string(), *id),
            PgpWork::CheckKeys { keys_for, .. } => Unstarted::Checked(account.to_string(), keys_for.clone()),
            PgpWork::SealDraft { .. } => Unstarted::Nothing,
        }
    }

    fn answer(self, error: String) -> Option<Event> {
        Some(match self {
            // No keys said: the account's stay as they are.
            Unstarted::Keys(account) => Event::PgpKeys { account, keys: Vec::new(), imported: None, error: Some(error) },
            Unstarted::Decrypted(key) => Event::PgpDecrypted { key, content: None, signature: None, error: Some(error) },
            Unstarted::Protected(account, id) => Event::Protected { account, id, raw: None, error: Some(error) },
            Unstarted::Checked(account, keys_for) => Event::PgpChecked { account, keys: Vec::new(), keys_for, error: Some(error) },
            Unstarted::Nothing => return None,
        })
    }
}

#[cfg(test)]
mod tests;
