//! What the system's keychain keeps of an account's certificates: the one that signs and
//! encrypts (`smime`), and the older ones kept to read mail encrypted to them (issue #6: a
//! certificate renewed, mail sent to the last one still has to open). Each older one is an entry
//! of its own (`smime.older.<SHA-256>`), listed in `smime.older`, so none grows past what an entry
//! holds.

use super::*;
use crate::hex;
use crate::worker::credentials::unhex;

/// The keychain entry, next to the account's password.
pub(super) const SECRET: &str = "smime";
/// The list of older certificates' SHA-256s (JSON), each kept under [`older_entry`].
const OLDER: &str = "smime.older";
/// The most older certificates kept: a renewal a year for a long time.
pub(super) const OLDER_MAX: usize = 16;

/// Held while the entries change: each S/MIME job runs on a thread of its own, and two imports
/// at once would each read what the other was about to replace.
static CHANGING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn changing() -> std::sync::MutexGuard<'static, ()> {
    CHANGING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn older_entry(fingerprint: &str) -> String {
    format!("{OLDER}.{}", fingerprint.replace(':', "").to_lowercase())
}

/// A certificate's SHA-256, as [`smime::CertInfo::fingerprint`] has it (`AB:CD:…`).
pub(super) fn fingerprint(cert: &[u8]) -> String {
    smime::cert::info(cert).map(|i| i.fingerprint).unwrap_or_default()
}

/// What the keychain keeps: the key (PKCS #8) and the chain, as hex; or, for a key held
/// elsewhere, where it is and the card's PIN.
#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    key: String,
    chain: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held: Option<KeyRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<Secret>,
}

fn write(creds: &dyn Credentials, account: &AccountConfig, entry: &str, me: &Me) -> std::result::Result<(), String> {
    let chain = me.chain.iter().map(|c| hex(c)).collect();
    let kept = match &me.key {
        MyKey::Software(key) => Kept { key: hex(key), chain, held: None, pin: None },
        MyKey::Held { at, pin } => Kept { key: String::new(), chain, held: Some(at.clone()), pin: pin.clone() },
    };
    let json = serde_json::to_string(&kept).map_err(|e| e.to_string())?;
    creds.set_secret(account, entry, &json)
}

fn read(creds: &dyn Credentials, account: &AccountConfig, entry: &str) -> std::result::Result<Me, String> {
    let gone = || "the certificate's key isn't in the keychain: import the certificate again (File › Info › Security)".to_string();
    let json = creds.get_secret(account, entry).ok_or_else(gone)?;
    let k: Kept = serde_json::from_str(&json).map_err(|_| gone())?;
    let chain = k.chain.iter().map(|c| unhex(c)).collect::<Option<Vec<_>>>().ok_or_else(gone)?;
    let key = match k.held {
        Some(at) => MyKey::Held { at, pin: k.pin },
        None => MyKey::Software(unhex(&k.key).ok_or_else(gone)?),
    };
    Ok(Me { chain, key })
}

/// Keep `me` as the account's certificate that signs and encrypts.
pub(super) fn keep(creds: &dyn Credentials, account: &AccountConfig, me: &Me) -> std::result::Result<(), String> {
    write(creds, account, SECRET, me)
}

/// The account's certificate that signs and encrypts, with its key.
pub(super) fn kept(creds: &dyn Credentials, account: &AccountConfig) -> std::result::Result<Me, String> {
    read(creds, account, SECRET)
}

/// The certificate a message is signed with, and its key: `signer` (DER; issue #81: the one
/// that names the address the message is from), which may be one kept beside the one in use
/// (its SHA-256 is given back then, as [`forget_wrong_pin`] takes it); the one in use for none.
pub(super) fn signing(creds: &dyn Credentials, account: &AccountConfig, signer: Option<&[u8]>) -> (std::result::Result<Me, String>, Option<String>) {
    let current = kept(creds, account);
    let named = signer.map(fingerprint).filter(|fp| !fp.is_empty());
    let in_use = current.as_ref().is_ok_and(|me| named.as_deref().is_none_or(|fp| fingerprint(me.certificate()).eq_ignore_ascii_case(fp)));
    match named {
        Some(fp) if !in_use => (kept_older(creds, account, &fp), Some(fp)),
        _ => (current, None),
    }
}

/// The older certificates' SHA-256s, newest kept first.
pub(super) fn older_list(creds: &dyn Credentials, account: &AccountConfig) -> Vec<String> {
    let mut list: Vec<String> = creds.get_secret(account, OLDER).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    list.truncate(OLDER_MAX);
    list
}

fn set_older_list(creds: &dyn Credentials, account: &AccountConfig, list: &[String]) -> std::result::Result<(), String> {
    if list.is_empty() {
        creds.delete_secret(account, OLDER);
        return Ok(());
    }
    creds.set_secret(account, OLDER, &serde_json::to_string(list).map_err(|e| e.to_string())?)
}

/// An older certificate, with its key.
pub(super) fn kept_older(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) -> std::result::Result<Me, String> {
    read(creds, account, &older_entry(fingerprint))
}

/// Keep `me` for reading only. At most [`OLDER_MAX`]: there's no room for more, not counting
/// `leaving`, an older one about to go (the one a swap makes the one in use).
fn keep_older(creds: &dyn Credentials, account: &AccountConfig, me: &Me, leaving: Option<&str>) -> std::result::Result<(), String> {
    let fp = fingerprint(me.certificate());
    if fp.is_empty() {
        return Err("the certificate can't be read".into());
    }
    let mut list = older_list(creds, account);
    // The one leaving goes from the list here (its entry right after), so the list never holds
    // more than it may for a moment.
    list.retain(|f| *f != fp && Some(f.as_str()) != leaving);
    if list.len() >= OLDER_MAX {
        return Err(format!("MailCraft keeps at most {OLDER_MAX} older certificates: remove one first (File › Info › Security)"));
    }
    write(creds, account, &older_entry(&fp), me)?;
    list.insert(0, fp);
    set_older_list(creds, account, &list)
}

/// Forget an older certificate and its key.
pub(super) fn forget_older(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) {
    let _changing = changing();
    forget_older_entry(creds, account, fingerprint);
}

fn forget_older_entry(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) {
    creds.delete_secret(account, &older_entry(fingerprint));
    let mut list = older_list(creds, account);
    list.retain(|f| f != fingerprint);
    let _ = set_older_list(creds, account, &list);
}

/// Forget the certificate in use and its key (older ones stay), in turn with the other changes.
pub(super) fn forget_current(creds: &dyn Credentials, account: &AccountConfig) {
    let _changing = changing();
    creds.delete_secret(account, SECRET);
}

/// Every certificate of the account's and its key, as the account goes.
pub(crate) fn forget_all(creds: &dyn Credentials, account: &AccountConfig) {
    let _changing = changing();
    for fp in older_list(creds, account) {
        creds.delete_secret(account, &older_entry(&fp));
    }
    creds.delete_secret(account, OLDER);
    creds.delete_secret(account, SECRET);
}

/// The older certificates (each one's own, DER), as the engine shows them.
pub(super) fn older_certs(creds: &dyn Credentials, account: &AccountConfig) -> Vec<Vec<u8>> {
    older_list(creds, account).iter().filter_map(|fp| kept_older(creds, account, fp).ok()).map(|m| m.certificate().to_vec()).collect()
}

/// What an account has once a certificate is kept: the chain in use, the older certificates, and
/// whether the one just kept went with them, for reading only.
#[derive(Debug)]
pub(super) struct Has {
    pub chain: Vec<Vec<u8>>,
    pub older: Vec<Vec<u8>>,
    pub for_reading: bool,
}

/// Keep a certificate just imported (or found on a card or in the system's store): the newer of
/// it and the one in use signs and encrypts, the other is kept for reading. `None`, and nothing
/// kept, when the account was removed meanwhile.
pub(super) fn take(creds: &dyn Credentials, account: &AccountConfig, me: &Me, now: i64, still: &Still) -> Option<std::result::Result<Has, String>> {
    let _changing = changing();
    still.here().then(|| take_held(creds, account, me, now))
}

/// [`take`], the entries held still.
fn take_held(creds: &dyn Credentials, account: &AccountConfig, me: &Me, now: i64) -> std::result::Result<Has, String> {
    let fp = fingerprint(me.certificate());
    let mut for_reading = false;
    match kept(creds, account) {
        // The same one again (a new PIN, a key that moved): kept as it is now.
        Ok(cur) if fingerprint(cur.certificate()) == fp => keep(creds, account, me)?,
        Ok(cur) if !smime::cert::newer(me.certificate(), cur.certificate(), now) => {
            keep_older(creds, account, me, None)?;
            for_reading = true;
        }
        Ok(cur) => {
            keep_older(creds, account, &cur, Some(&fp))?;
            keep(creds, account, me)?;
            // One kept for reading that now signs and encrypts isn't kept twice.
            forget_older_entry(creds, account, &fp);
        }
        Err(_) => {
            keep(creds, account, me)?;
            forget_older_entry(creds, account, &fp);
        }
    }
    Ok(Has { chain: kept(creds, account).map(|m| m.chain).unwrap_or_default(), older: older_certs(creds, account), for_reading })
}

/// An older certificate made the one that signs and encrypts again; the one in use until now is
/// kept for reading.
pub(super) fn use_older(creds: &dyn Credentials, account: &AccountConfig, fingerprint: &str) -> std::result::Result<Has, String> {
    let _changing = changing();
    let older = kept_older(creds, account, fingerprint)?;
    if let Ok(cur) = kept(creds, account) {
        keep_older(creds, account, &cur, Some(fingerprint))?;
    }
    keep(creds, account, &older)?;
    forget_older_entry(creds, account, fingerprint);
    Ok(Has { chain: older.chain, older: older_certs(creds, account), for_reading: false })
}

/// After `done`, a kept PIN the card refused is forgotten (the reference to the key stays), in
/// the entry it came from: the one in use, or an older one (`older`, its SHA-256).
pub(super) fn forget_wrong_pin<T>(creds: &dyn Credentials, account: &AccountConfig, older: Option<&str>, done: &std::result::Result<T, KeyError>) {
    if !matches!(done, Err(KeyError::WrongKeptPin)) {
        return;
    }
    let _changing = changing();
    let entry = older.map(older_entry).unwrap_or_else(|| SECRET.to_string());
    let Some(json) = creds.get_secret(account, &entry) else { return };
    let Ok(mut k) = serde_json::from_str::<Kept>(&json) else { return };
    k.pin = None;
    if let Ok(json) = serde_json::to_string(&k) {
        let _ = creds.set_secret(account, &entry, &json);
    }
}

/// `cms` decrypted with the key it was encrypted to: the one in use, or an older one. Mail for a
/// certificate MailCraft doesn't have isn't tried with any (a card would ask for its PIN for
/// nothing).
pub(super) fn decrypt(creds: &dyn Credentials, account: &AccountConfig, cms: &[u8]) -> std::result::Result<(Vec<u8>, bool), KeyError> {
    let cur = kept(creds, account);
    if let Ok(me) = &cur
        && smime::addressed_to(cms, me.certificate())
    {
        let done = me.with_key(|k| smime::decrypt_with(cms, me.certificate(), k));
        forget_wrong_pin(creds, account, None, &done);
        return done;
    }
    for fp in older_list(creds, account) {
        let Ok(me) = kept_older(creds, account, &fp) else { continue };
        if smime::addressed_to(cms, me.certificate()) {
            let done = me.with_key(|k| smime::decrypt_with(cms, me.certificate(), k));
            forget_wrong_pin(creds, account, Some(&fp), &done);
            return done;
        }
    }
    match cur {
        Ok(_) => Err(other(
            "it was encrypted to a certificate MailCraft doesn't have: import that one too (File › Info › Security), and MailCraft keeps it to read such mail",
        )),
        Err(e) if older_list(creds, account).is_empty() => Err(KeyError::Other(e)),
        Err(_) => Err(other("it was encrypted to a certificate MailCraft doesn't have: import that one (File › Info › Security)")),
    }
}

#[cfg(test)]
mod tests;
