//! Reading OpenPGP mail: a step of [`Session::unwrap`] for PGP/MIME and inline PGP, signatures
//! checked as S/MIME's are, encrypted mail decrypted by the network layer with the account's keys.

use super::*;

/// What a step of taking a message's protection off came to.
pub(crate) enum Step {
    /// It isn't OpenPGP.
    Not,
    /// What it shows with this layer taken off.
    Next(Vec<u8>),
    /// It's OpenPGP, and nothing more can be taken off (yet).
    Stop,
}

/// What a signature's check says, as the network layer passes it.
fn as_signature(c: openpgp::Check) -> PgpSignature {
    match c {
        openpgp::Check::Good { key, at, weak } => PgpSignature::Good { key, at, weak },
        openpgp::Check::Bad => PgpSignature::Bad,
        openpgp::Check::Unknown(key_id) => PgpSignature::Unknown { key_id },
    }
}

fn broken(why: String) -> SignedBy {
    SignedBy { seal: Seal::Broken(why), cert: None, key: None, at: None, weak: false, revocation: None }
}

impl Session {
    /// What a signature says, as the reading pane shows it: it holds by a key for the sender
    /// that's valid now, or with what's wrong with the key; or it doesn't hold, or can't be
    /// checked. `keys` are those it was checked with, `account`'s.
    pub(super) fn pgp_signed_by(&self, account: &str, sig: &PgpSignature, keys: &[Vec<u8>], from: &str) -> SignedBy {
        match sig {
            PgpSignature::Good { key, at, weak } => {
                let checked = keys.get(*key).map(Vec::as_slice);
                // The key as it's kept now, which may have been withdrawn or run out since.
                let kept = checked.and_then(|k| self.key_as_kept(account, from, k));
                let info = kept.map(|(k, _)| k).or(checked).and_then(|k| openpgp::info(k).ok());
                // The part of it that signed withdrawn since: as a check made now would say.
                if let (Some((now, _)), Some(was), Some(i)) = (kept, checked, &info)
                    && now != was
                    && !openpgp::signs_as(now, was)
                {
                    return SignedBy { seal: Seal::UnknownKey(i.key_id.clone()), cert: None, key: None, at: None, weak: false, revocation: None };
                }
                let mut problems = Vec::new();
                if let Some(i) = &info {
                    for p in i.problems(self.clock.now) {
                        problems.push(match p {
                            openpgp::Problem::Revoked(t) => smime::Problem::Revoked(t),
                            openpgp::Problem::Expired(t) => smime::Problem::Expired(t),
                            openpgp::Problem::NotYetValid(t) => smime::Problem::NotYetValid(t),
                            openpgp::Problem::NoEncryption => continue,
                        });
                    }
                    if !from.trim().is_empty() && !i.is_for(from) {
                        problems.push(smime::Problem::OtherAddress(i.emails.clone()));
                    }
                }
                // A key that came with mail (attached, or in an Autocrypt header), as anyone can
                // send one for any address: the very message it's checked for, or another before
                // it, could have brought it (GHSA-h8qq-2hj9-h9vg). Trusted once the user confirms
                // it, or imported from a file.
                if !kept.is_some_and(|(_, trusted)| trusted) {
                    problems.push(smime::Problem::UnknownIssuer);
                }
                SignedBy {
                    seal: if problems.is_empty() { Seal::Trusted } else { Seal::Untrusted(problems) },
                    cert: None,
                    key: info,
                    at: *at,
                    weak: *weak,
                    revocation: None,
                }
            }
            PgpSignature::Bad => broken("the message was changed after it was signed, or the signature isn't the sender's".into()),
            PgpSignature::Unknown { key_id } => {
                SignedBy { seal: Seal::UnknownKey(key_id.clone()), cert: None, key: None, at: None, weak: false, revocation: None }
            }
        }
    }

    /// A check made here (a detached or cleartext signature, a signed message) as shown.
    fn checked(&self, account: &str, done: Result<openpgp::Check, openpgp::Error>, keys: &[Vec<u8>], from: &str) -> SignedBy {
        match done {
            Ok(c) => self.pgp_signed_by(account, &as_signature(c), keys, from),
            Err(e) => broken(e.to_string()),
        }
    }

    /// One layer of OpenPGP taken off `cur` (message `key`), what it was said in `sec`.
    pub(crate) fn unwrap_pgp(&mut self, key: &MessageKey, cur: &[u8], sec: &mut Security) -> Step {
        let from = sender(cur);
        match mime::pgp::protection(cur) {
            mime::pgp::Protection::None => Step::Not,
            mime::pgp::Protection::Signed { content, signature } => {
                sec.pgp = true;
                // By the From that's shown: the one inside, when the signed part has its own.
                let (next, headers) = mime::smime::with_entity_protected(cur, &content);
                if sec.signed.is_none() {
                    let from = sender(&next);
                    let keys = self.keys_for(&key.account, &from);
                    let refs: Vec<&[u8]> = keys.iter().map(Vec::as_slice).collect();
                    sec.signed = Some(self.checked(&key.account, openpgp::verify(&content, &signature, &refs), &keys, &from));
                    sec.checked_for = Some((from, mime::smime::names_sender(&content)));
                }
                sec.headers |= headers;
                Step::Next(next)
            }
            mime::pgp::Protection::Encrypted(data) => {
                sec.pgp = true;
                self.open_encrypted(key, cur, data, false, "", &from, sec)
            }
            mime::pgp::Protection::Inline { body, charset } => {
                let keys = self.keys_for(&key.account, &from);
                let refs: Vec<&[u8]> = keys.iter().map(Vec::as_slice).collect();
                match openpgp::inline(&body) {
                    None => Step::Not,
                    Some(openpgp::Inline::Signed(block)) => {
                        sec.pgp = true;
                        match openpgp::verify_cleartext(block, &refs) {
                            Ok((text, check)) => {
                                if sec.signed.is_none() {
                                    sec.signed = Some(self.checked(&key.account, Ok(check), &keys, &from));
                                    sec.checked_for = Some((from.clone(), false));
                                }
                                Step::Next(mime::smime::with_entity(cur, &mime::pgp::text_entity(text.as_bytes(), &charset)))
                            }
                            Err(e) => {
                                sec.signed.get_or_insert_with(|| broken(e.to_string()));
                                Step::Stop
                            }
                        }
                    }
                    Some(openpgp::Inline::Message(block)) if openpgp::is_encrypted(block) => {
                        sec.pgp = true;
                        self.open_encrypted(key, cur, block.to_vec(), true, &charset, &from, sec)
                    }
                    Some(openpgp::Inline::Message(block)) => {
                        sec.pgp = true;
                        match openpgp::open(block, &refs) {
                            Ok(d) => {
                                if sec.signed.is_none()
                                    && let Some(c) = d.check
                                {
                                    sec.signed = Some(self.checked(&key.account, Ok(c), &keys, &from));
                                    sec.checked_for = Some((from.clone(), false));
                                }
                                Step::Next(mime::smime::with_entity(cur, &mime::pgp::text_entity(&d.data, &charset)))
                            }
                            Err(e) => {
                                sec.signed.get_or_insert_with(|| broken(e.to_string()));
                                Step::Stop
                            }
                        }
                    }
                }
            }
        }
    }

    /// An encrypted message: what it held when it's been decrypted, else asked for.
    fn open_encrypted(&mut self, key: &MessageKey, cur: &[u8], data: Vec<u8>, inline: bool, charset: &str, from: &str, sec: &mut Security) -> Step {
        // One encryption is decrypted; another inside it stays as it is.
        if sec.lock.is_some() {
            return Step::Stop;
        }
        if let Some((entity, _)) = self.opened.get(key) {
            sec.lock = Some(Lock::Open { authenticated: true });
            let (next, headers) = mime::smime::with_entity_protected(cur, entity);
            // Its signature was checked for the sender it was asked for, on the outside: it stands
            // for them, not for one named inside (GHSA-h8qq-2hj9-h9vg).
            if sec.signed.is_none()
                && let Some((sig, keys, from)) = self.pgp.signed.get(key)
            {
                sec.signed = Some(self.pgp_signed_by(&key.account, sig, keys, from));
                sec.checked_for = Some((from.clone(), mime::smime::names_sender(entity)));
            }
            sec.headers |= headers;
            return Step::Next(next);
        }
        sec.lock = Some(match self.decrypt_errors.get(key) {
            Some(e) => Lock::Failed(e.clone()),
            None => self.ask_pgp_decrypt(key, data, inline, charset, from),
        });
        Step::Stop
    }

    fn ask_pgp_decrypt(&mut self, key: &MessageKey, data: Vec<u8>, inline: bool, charset: &str, from: &str) -> Lock {
        let Some(config) = self.account(&key.account).map(|a| a.config.clone()) else { return Lock::Failed("its account is gone".into()) };
        if self.pgp.settings.get(&key.account).is_none_or(|s| s.keys.is_empty()) {
            return Lock::Failed("this account has no OpenPGP key to decrypt it with (File › Info › Security)".into());
        }
        if self.opening.insert(key.clone()) {
            let verify_with = self.keys_for(&key.account, from);
            self.pgp.asked.insert(key.clone(), (verify_with.clone(), from.to_string()));
            let work = PgpWork::Decrypt { key: key.clone(), data, inline, charset: charset.to_string(), verify_with };
            self.jobs.push(Job::Pgp { account: config, work });
        }
        Lock::Opening
    }

    /// A layer of OpenPGP taken off `cur` as [`Session::readable_raw`] reads, nothing checked
    /// again; `kind` is what [`mime::pgp::protection`] says of `cur`, read once by the caller.
    /// With what it shows, whether that layer was an encryption (decrypted already: one that
    /// isn't stays, and gives none).
    pub(crate) fn readable_pgp(&self, key: &MessageKey, cur: &[u8], kind: mime::pgp::Protection) -> Option<(Vec<u8>, bool)> {
        let opened = || self.opened.get(key).map(|(entity, _)| (mime::smime::with_entity(cur, entity), true));
        match kind {
            mime::pgp::Protection::None => None,
            mime::pgp::Protection::Signed { content, .. } => Some((mime::smime::with_entity(cur, &content), false)),
            mime::pgp::Protection::Encrypted(_) => opened(),
            mime::pgp::Protection::Inline { body, charset } => match openpgp::inline(&body)? {
                openpgp::Inline::Signed(block) => {
                    let (text, _) = openpgp::verify_cleartext(block, &[]).ok()?;
                    Some((mime::smime::with_entity(cur, &mime::pgp::text_entity(text.as_bytes(), &charset)), false))
                }
                openpgp::Inline::Message(block) if openpgp::is_encrypted(block) => opened(),
                openpgp::Inline::Message(block) => {
                    let d = openpgp::open(block, &[]).ok()?;
                    Some((mime::smime::with_entity(cur, &mime::pgp::text_entity(&d.data, &charset)), false))
                }
            },
        }
    }
}
