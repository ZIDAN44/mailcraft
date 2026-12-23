//! The pool: S/MIME's work with an account's private key (issue #6), each job on a thread of
//! its own so it never waits behind a sync. The key and its chain live in the system's keychain
//! only (`Credentials::set_secret`, under `smime`); the engine sees the certificate, never the key.
//! A key on a smart card or in the macOS Keychain stays there: what's kept is where it is (and
//! the card's PIN), and signing and decrypting happen there ([`mailcraft_keys`]).

use mailcraft_keys::KeyRef;
use mailcraft_model::{CertificateKey, Private, Revocation};
use mailcraft_smime as smime;
use smime::revocation::{self as rev, Status};

use super::*;

mod kept;
// The Windows store's test only.
#[cfg(all(test, windows))]
use kept::SECRET;
pub(crate) use kept::forget_all;
#[cfg(all(test, windows))]
use kept::keep;
use kept::{forget_wrong_pin, kept};

/// An account's own certificate and its private key.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Me {
    /// The certificate first, then the ones that issued it (DER).
    pub(crate) chain: Vec<Vec<u8>>,
    key: MyKey,
}

#[derive(Clone, PartialEq, Eq)]
enum MyKey {
    /// PKCS #8, from a `.p12` file.
    Software(Vec<u8>),
    /// On a smart card, or in the system's keychain.
    Held { at: KeyRef, pin: Option<Secret> },
}

/// Why work with the private key failed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum KeyError {
    /// The card refused the PIN kept for it: it's forgotten ([`kept::forget_wrong_pin`]), so it's
    /// never tried again (a card locks after a few wrong ones).
    WrongKeptPin,
    /// Anything else, as the user is told.
    Other(String),
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyError::WrongKeptPin => f.write_str(PIN_WRONG),
            KeyError::Other(e) => f.write_str(e),
        }
    }
}

fn other(e: impl std::fmt::Display) -> KeyError {
    KeyError::Other(e.to_string())
}

impl std::fmt::Debug for Me {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Me").field("chain", &self.chain.len()).finish_non_exhaustive()
    }
}

impl From<smime::Identity> for Me {
    fn from(id: smime::Identity) -> Me {
        Me { chain: id.chain, key: MyKey::Software(id.key) }
    }
}

impl Me {
    pub(crate) fn certificate(&self) -> &[u8] {
        self.chain.first().map(Vec::as_slice).unwrap_or_default()
    }

    /// `f` done with the private key, wherever it is.
    fn with_key<T>(&self, f: impl FnOnce(&mut dyn smime::PrivateKey) -> std::result::Result<T, smime::Error>) -> std::result::Result<T, KeyError> {
        match &self.key {
            MyKey::Software(key) => f(&mut smime::key::Software { key, rng: &mut rand_core::UnwrapErr(getrandom::SysRng) }).map_err(other),
            MyKey::Held { at, pin } => with_held(at, pin.as_ref().map(|p| p.0.as_str()), mailcraft_keys::pkcs11::PinFrom::Kept, f),
        }
    }
}

/// The identity `kept` for signing in to a server (issue #536: an LDAP directory), its key asked
/// wherever it is. A kept PIN its card refuses is tried once, and `refused` told, to forget it.
pub(crate) fn signs_in(kept: &CertificateKey, refused: impl Fn() + Send + Sync + 'static) -> std::result::Result<crate::ldap::Identity, String> {
    let me = kept::opened(kept).ok_or("the certificate's key can't be read: choose the certificate again")?;
    let chain = me.chain.clone();
    let wrong = std::sync::atomic::AtomicBool::new(false);
    let sign = move |how, digest: &[u8]| {
        if wrong.load(Ordering::Relaxed) {
            return Err(SIGN_IN_PIN_WRONG.to_string());
        }
        me.with_key(|k| k.sign(how, digest)).map_err(|e| match e {
            KeyError::WrongKeptPin => {
                wrong.store(true, Ordering::Relaxed);
                refused();
                SIGN_IN_PIN_WRONG.to_string()
            }
            KeyError::Other(e) => e,
        })
    };
    Ok(crate::ldap::Identity { chain, sign: Arc::new(sign) })
}

fn with_held<T>(
    at: &KeyRef,
    pin: Option<&str>,
    from: mailcraft_keys::pkcs11::PinFrom,
    f: impl FnOnce(&mut dyn smime::PrivateKey) -> std::result::Result<T, smime::Error>,
) -> std::result::Result<T, KeyError> {
    match at {
        KeyRef::Card { .. } => {
            let mut k = open_card(at, pin, from).map_err(|e| match e {
                // The kept PIN is wrong: the pool forgets it (`forget_wrong_pin`).
                mailcraft_keys::Error::Pin if pin.is_some() && from == mailcraft_keys::pkcs11::PinFrom::Kept => KeyError::WrongKeptPin,
                e => other(e),
            })?;
            f(&mut k).map_err(other)
        }
        #[cfg(target_os = "macos")]
        KeyRef::Keychain { .. } => {
            let mut k = mailcraft_keys::macos::open(at).map_err(other)?;
            f(&mut k).map_err(other)
        }
        #[cfg(not(target_os = "macos"))]
        KeyRef::Keychain { .. } => Err(other("the certificate is in another computer's keychain")),
        #[cfg(windows)]
        KeyRef::WindowsStore { .. } => {
            let mut k = mailcraft_keys::windows::open(at).map_err(other)?;
            f(&mut k).map_err(other)
        }
        #[cfg(not(windows))]
        KeyRef::WindowsStore { .. } => Err(other("the certificate is in another computer's certificate store")),
    }
}

/// The module of the tests' stand-in card, which refuses every PIN as a real card does a wrong
/// one (no real card is ever tried in a test).
#[cfg(test)]
const REFUSES_PIN: &str = "test: a card that refuses every PIN";

/// A card's key, logged in to with `pin`.
fn open_card(
    at: &KeyRef,
    pin: Option<&str>,
    from: mailcraft_keys::pkcs11::PinFrom,
) -> std::result::Result<mailcraft_keys::pkcs11::CardKey, mailcraft_keys::Error> {
    #[cfg(test)]
    if matches!(at, KeyRef::Card { module, .. } if module == REFUSES_PIN) {
        return Err(if pin.is_some() { mailcraft_keys::Error::Pin } else { mailcraft_keys::Error::NeedPin });
    }
    mailcraft_keys::pkcs11::open(at, pin, from)
}

/// What a kept card PIN that the card refused says ([`KeyError::WrongKeptPin`]). It's forgotten
/// at once, so it's never tried again: a card locks after a few wrong ones.
const PIN_WRONG: &str = "the card refused its PIN, so MailCraft forgot it: the card would lock if it were tried again (give it again in File › Info › Security › Use a smart card…)";

/// The same, of a certificate that signs in to a directory.
const SIGN_IN_PIN_WRONG: &str =
    "the card refused its PIN, so MailCraft forgot it: the card would lock if it were tried again. Choose the certificate again, with its PIN";

/// The certificates whose keys are held elsewhere: on the cards `module` sees, or in the
/// system's own store (the macOS Keychain, the Windows certificate store).
fn find_held(module: Option<&str>, pin: Option<&str>, used: mailcraft_keys::Use) -> std::result::Result<Vec<mailcraft_model::HeldKey>, String> {
    let found = match module {
        Some(m) => mailcraft_keys::pkcs11::certificates(m, pin).map_err(|e| e.to_string())?,
        #[cfg(target_os = "macos")]
        None => mailcraft_keys::macos::certificates(used).map_err(|e| e.to_string())?,
        #[cfg(windows)]
        None => mailcraft_keys::windows::certificates(used).map_err(|e| e.to_string())?,
        #[cfg(not(any(target_os = "macos", windows)))]
        None => {
            // Only a system's own store is looked through for a use.
            let _ = used;
            return Err("this system's keychain can't sign for MailCraft: use a smart card's module, or import a .p12 file".into());
        }
    };
    Ok(found
        .into_iter()
        .filter_map(|f| Some(mailcraft_model::HeldKey { label: f.label, cert: f.cert, at: serde_json::to_string(&f.key).ok()? }))
        .collect())
}

/// `raw` signed and/or encrypted with `id`, as it will be sent.
pub(crate) fn protect(
    raw: &[u8],
    id: &Me,
    sign: bool,
    encrypt_to: &[Vec<u8>],
    gcm: bool,
    hide_subject: bool,
) -> std::result::Result<Vec<u8>, KeyError> {
    use rand_core::Rng as _;
    let boundary = format!("=_mcs{:016x}", rand_core::UnwrapErr(getrandom::SysRng).next_u64());
    // The MIME layer's errors are text: a kept PIN refused is noted here, past it.
    let mut pin_refused = false;
    let mut sign_with = |entity: &[u8]| {
        id.with_key(|k| smime::sign_with(entity, &id.chain, k, now())).map_err(|e| {
            pin_refused |= e == KeyError::WrongKeptPin;
            e.to_string()
        })
    };
    let cipher = if gcm { smime::Cipher::Aes256Gcm } else { smime::Cipher::Aes256Cbc };
    let mut encrypt_with =
        |entity: &[u8]| smime::encrypt(entity, encrypt_to, cipher, &mut rand_core::UnwrapErr(getrandom::SysRng)).map_err(|e| e.to_string());
    let signer: Option<mailcraft_mime::smime::Crypto<'_>> = if sign { Some(&mut sign_with) } else { None };
    let encrypter: Option<mailcraft_mime::smime::Crypto<'_>> = if encrypt_to.is_empty() { None } else { Some(&mut encrypt_with) };
    let done = mailcraft_mime::smime::protect(raw, signer, encrypter, gcm, hide_subject, &boundary);
    done.map_err(|e| if pin_refused { KeyError::WrongKeptPin } else { KeyError::Other(e) })
}

/// What the account has now, or why a certificate couldn't be kept.
fn identity(account: String, done: std::result::Result<kept::Has, String>) -> Event {
    match done {
        Ok(k) => Event::Identity { account, chain: k.chain, older: k.older, for_reading: k.for_reading, error: None },
        Err(e) => Event::Identity { account, chain: Vec::new(), older: Vec::new(), for_reading: false, error: Some(e) },
    }
}

impl Pool {
    /// A draft encrypted to the account's own certificate, at once (it may be the last thing
    /// before MailCraft closes). Without the key it's `None`: not saved, and said so as the
    /// draft's save, or its keep (`keep`; [`unsealed`]), never filed as it is (it went to the
    /// server in plain text).
    pub(crate) fn seal(&self, account: &AccountConfig, raw: Vec<u8>, keep: bool) -> Option<Vec<u8>> {
        let sealed = kept(self.creds.as_ref(), account).map_err(KeyError::Other).and_then(|me| {
            let own = me.chain.first().cloned().ok_or_else(|| other("the certificate is missing"))?;
            protect(&raw, &me, false, &[own], true, false)
        });
        forget_wrong_pin(self.creds.as_ref(), account, None, &sealed);
        match sealed {
            Ok(s) => Some(s),
            Err(e) => {
                self.sink.emit(unsealed(&account.id, &raw, &e.to_string(), keep));
                None
            }
        }
    }

    pub(crate) fn smime(&mut self, job: Job) {
        let (creds, sink) = (self.creds.clone(), self.sink.clone());
        let unstarted = Unstarted::of(&job);
        let still = self.still(job.account());
        let spawned = crate::worker::routing::spawn("mail-smime", move || match job {
            Job::ImportIdentity { account, data, password } => {
                let done = match smime::read_p12(&data, &password.0) {
                    Ok(id) => kept::take(creds.as_ref(), &account, &Me::from(id), now(), &still),
                    Err(e) => Some(Err(e.to_string())),
                };
                if let Some(done) = done {
                    sink.emit(identity(account.id, done));
                }
            }
            Job::ForgetIdentity { account } => kept::forget_current(creds.as_ref(), &account),
            Job::ForgetOlderIdentity { account, fingerprint } => kept::forget_older(creds.as_ref(), &account, &fingerprint),
            Job::UseOlderIdentity { account, fingerprint } => {
                sink.emit(identity(account.id.clone(), kept::use_older(creds.as_ref(), &account, &fingerprint)))
            }
            Job::Protect { account, id, raw, sign, encrypt_to, gcm, hide_subject, signer } => {
                let (me, older) = kept::signing(creds.as_ref(), &account, signer.as_deref());
                let done = me.map_err(KeyError::Other).and_then(|me| protect(&raw.0, &me, sign, &encrypt_to, gcm, hide_subject));
                forget_wrong_pin(creds.as_ref(), &account, older.as_deref(), &done);
                let (raw, error) = match done {
                    Ok(r) => (Some(Private(r)), None),
                    Err(e) => (None, Some(e.to_string())),
                };
                sink.emit(Event::Protected { account: account.id, id, raw, error });
            }
            Job::Decrypt { account, key, cms } => {
                let done = kept::decrypt(creds.as_ref(), &account, &cms);
                let event = match done {
                    Ok((content, authenticated)) => Event::Decrypted { key, content: Some(Private(content)), authenticated, error: None },
                    Err(e) => Event::Decrypted { key, content: None, authenticated: false, error: Some(e.to_string()) },
                };
                sink.emit(event);
            }
            Job::FindHeldKeys { module, pin, sign_in } => {
                let used = if sign_in { mailcraft_keys::Use::SignIn } else { mailcraft_keys::Use::Mail };
                let (keys, error) = match find_held(module.as_deref(), pin.as_ref().map(|p| p.0.as_str()), used) {
                    Ok(k) => (k, None),
                    Err(e) => (Vec::new(), Some(e)),
                };
                sink.emit(Event::HeldKeys { keys, error });
            }
            Job::UseHeldKey { account, at, cert, pin } => {
                let found = serde_json::from_str::<KeyRef>(&at).map_err(|_| "the key can't be found again".to_string()).and_then(|at| {
                    // The issuers Windows knows go with it, as a .p12's do, so readers can check it.
                    #[cfg(windows)]
                    let chain = [vec![cert], mailcraft_keys::windows::issuers(&at)].concat();
                    #[cfg(not(windows))]
                    let chain = vec![cert];
                    // It's used once here, so a wrong PIN or a card taken out says so now (the PIN
                    // was just typed: the user's to try).
                    let typed = pin.as_ref().map(|p| p.0.as_str());
                    with_held(&at, typed, mailcraft_keys::pkcs11::PinFrom::Typed, |k| smime::sign_with(b"MailCraft", &chain, k, now()))
                        .map_err(|e| e.to_string())?;
                    Ok(Me { chain, key: MyKey::Held { at, pin } })
                });
                let done = match found {
                    Ok(me) => kept::take(creds.as_ref(), &account, &me, now(), &still),
                    Err(e) => Some(Err(e)),
                };
                if let Some(done) = done {
                    sink.emit(identity(account.id, done));
                }
            }
            Job::CheckRevocation { chain } => {
                let status = revocation(&chain, now(), &|r| crate::http::send_public(r).ok().filter(|a| a.ok()).map(|a| a.body));
                sink.emit(Event::Revocation { cert: chain.first().cloned().unwrap_or_default(), status });
            }
            _ => {}
        });
        if let Err(e) = spawned {
            log::warn!("S/MIME: {e}");
            if let Some(event) = unstarted.answer(format!("S/MIME: {e}")) {
                self.sink.emit(event);
            }
        }
    }
}

/// What a job is answered with, noted before it goes to its thread: given as its failure when
/// the thread can't start, so nothing waits for an answer that never comes (a message to be
/// sent waits for [`Event::Protected`]).
enum Unstarted {
    Identity(String),
    Protected(String, u64),
    Decrypted(MessageKey),
    HeldKeys,
    Revocation(Vec<u8>),
    /// Forgetting a certificate is answered by nothing.
    Nothing,
}

impl Unstarted {
    fn of(job: &Job) -> Unstarted {
        match job {
            Job::ImportIdentity { account, .. } | Job::UseOlderIdentity { account, .. } | Job::UseHeldKey { account, .. } => {
                Unstarted::Identity(account.id.clone())
            }
            Job::Protect { account, id, .. } => Unstarted::Protected(account.id.clone(), *id),
            Job::Decrypt { key, .. } => Unstarted::Decrypted(key.clone()),
            Job::FindHeldKeys { .. } => Unstarted::HeldKeys,
            Job::CheckRevocation { chain } => Unstarted::Revocation(chain.first().cloned().unwrap_or_default()),
            _ => Unstarted::Nothing,
        }
    }

    fn answer(self, error: String) -> Option<Event> {
        Some(match self {
            Unstarted::Identity(account) => identity(account, Err(error)),
            Unstarted::Protected(account, id) => Event::Protected { account, id, raw: None, error: Some(error) },
            Unstarted::Decrypted(key) => Event::Decrypted { key, content: None, authenticated: false, error: Some(error) },
            Unstarted::HeldKeys => Event::HeldKeys { keys: Vec::new(), error: Some(error) },
            Unstarted::Revocation(cert) => Event::Revocation { cert, status: Revocation::Unknown { why: error } },
            Unstarted::Nothing => return None,
        })
    }
}

/// The largest list of withdrawn certificates fetched (a big authority's runs to megabytes).
const CRL_MAX: usize = 16 << 20;
const OCSP_MAX: usize = 64 << 10;
/// Certificates of a chain asked about (the signer's and its issuers', not the root's).
const ASKED_MAX: usize = 4;

/// Whether a chain's certificates were withdrawn: each one's authority asked by OCSP, else by its
/// CRL. The signer's answer is the chain's, unless one of its issuers was withdrawn. `fetch` makes
/// the request (on the internet only) and gives back a successful answer's body.
fn revocation(chain: &[Vec<u8>], now: i64, fetch: &dyn Fn(&crate::http::Request) -> Option<Vec<u8>>) -> Revocation {
    let mut signer = None;
    for pair in chain.windows(2).take(ASKED_MAX) {
        let [cert, issuer] = pair else { continue };
        match status_of(cert, issuer, now, fetch) {
            Status::Revoked { at } => return Revocation::Revoked { at },
            s if signer.is_none() => signer = Some(s),
            _ => {}
        }
    }
    match signer {
        Some(Status::Good { until }) => Revocation::Good { until },
        Some(Status::Unknown(why)) => Revocation::Unknown { why },
        _ => Revocation::Unknown { why: "the certificate's authority isn't known".into() },
    }
}

fn status_of(cert: &[u8], issuer: &[u8], now: i64, fetch: &dyn Fn(&crate::http::Request) -> Option<Vec<u8>>) -> Status {
    let (crls, responders) = rev::points(cert);
    let mut last = Status::Unknown("its certificate doesn't say where to ask".into());
    if let Ok(req) = rev::ocsp_request(cert, issuer) {
        for url in responders.iter().take(2) {
            let r = crate::http::Request::post(url, "application/ocsp-request", req.clone(), OCSP_MAX).header("Accept", "application/ocsp-response");
            last = match fetch(&r) {
                Some(answer) => rev::ocsp_status(&answer, cert, issuer, now),
                None => Status::Unknown("its authority's responder didn't answer".into()),
            };
            if !matches!(last, Status::Unknown(_)) {
                return last;
            }
        }
    }
    for url in crls.iter().take(2) {
        last = match fetch(&crate::http::Request::get(url, CRL_MAX)) {
            Some(list) => rev::crl_status(&list, cert, issuer, now),
            None => Status::Unknown("its authority's list of withdrawn certificates couldn't be had".into()),
        };
        if !matches!(last, Status::Unknown(_)) {
            return last;
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pem(name: &str) -> Vec<u8> {
        der::pem::decode_vec(&testdata(name)).unwrap().1
    }

    /// The authority's answers as OpenSSL made them, served by a stand-in for the web.
    #[test]
    fn revocation_asks_the_responder_then_the_list() {
        const NOW: i64 = 1_792_900_000;
        let (ca, kim, lee) = (pem("ca.pem"), pem("rev-kim.pem"), pem("rev-lee.pem"));
        let answers = |ocsp: bool, crl: bool| {
            move |r: &crate::http::Request| -> Option<Vec<u8>> {
                if r.url.starts_with("http://ocsp.") && ocsp {
                    let lee_req = rev::ocsp_request(&pem("rev-lee.pem"), &pem("ca.pem")).unwrap();
                    return Some(testdata(if r.body == lee_req { "rev-lee-ocsp.der" } else { "rev-kim-ocsp.der" }));
                }
                (r.url.starts_with("http://crl.") && crl).then(|| testdata("rev-ca-crl.der"))
            }
        };
        for (ocsp, crl) in [(true, false), (false, true), (true, true)] {
            let f = answers(ocsp, crl);
            assert_eq!(revocation(&[lee.clone(), ca.clone()], NOW, &f), Revocation::Revoked { at: 1_792_850_401 }, "{ocsp} {crl}");
            assert!(matches!(revocation(&[kim.clone(), ca.clone()], NOW, &f), Revocation::Good { .. }), "{ocsp} {crl}");
        }
        // Nothing answers: unknown, never withdrawn; a chain of one asks no one.
        let none = answers(false, false);
        assert!(matches!(revocation(&[lee.clone(), ca.clone()], NOW, &none), Revocation::Unknown { .. }));
        assert!(matches!(revocation(std::slice::from_ref(&lee), NOW, &none), Revocation::Unknown { .. }));
        // Kim's answer for anyone who asks: Lee's request gets "good" for Kim, which doesn't count.
        let replay = |r: &crate::http::Request| r.url.starts_with("http://ocsp.").then(|| testdata("rev-kim-ocsp.der"));
        assert!(matches!(revocation(&[lee, ca], NOW, &replay), Revocation::Unknown { .. }));
    }

    fn testdata(name: &str) -> Vec<u8> {
        std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata").join(name)).unwrap()
    }

    /// A message signed and encrypted here reads back whole: decrypted with the recipient's key,
    /// its signature holding over exactly what was written.
    #[test]
    fn protected_mail_reads_back() {
        let riley = smime::read_p12(&testdata("riley-aes.p12"), "secret").unwrap();
        let raw = b"From: Riley <riley@studio.example>\r\nTo: riley@studio.example\r\nSubject: Plan\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe plan =E2=9C=93\r\n";
        for gcm in [false, true] {
            let sent = protect(raw, &Me::from(riley.clone()), true, &[riley.chain[0].clone()], gcm, true).unwrap();
            let text = String::from_utf8_lossy(&sent);
            assert!(
                text.contains("Subject: [...]") && !text.contains("Subject: Plan") && !text.contains("The plan"),
                "neither the subject nor the text shows"
            );
            let mailcraft_mime::smime::Protection::Encrypted(cms) = mailcraft_mime::smime::protection(&sent) else { panic!("{text}") };
            let (entity, authenticated) = smime::decrypt(&cms, &riley, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
            assert_eq!(authenticated, gcm);
            let inner = mailcraft_mime::smime::with_entity(&sent, &entity);
            let mailcraft_mime::smime::Protection::Signed { content, signature } = mailcraft_mime::smime::protection(&inner) else { panic!() };
            let (signed, _) = smime::verify(&signature, Some(&content)).unwrap();
            // The subject is inside the signed part, protected (RFC 9788's cryptographic payload).
            assert!(mailcraft_mime::smime::with_entity_protected(&inner, &content).1);
            assert_eq!(signed.signer, riley.chain[0]);
            let read = mailcraft_mime::parse(&mailcraft_mime::smime::with_entity(&inner, &content)).unwrap();
            assert!(read.text.contains("The plan \u{2713}"), "{}", read.text);
            assert_eq!(read.subject, "Plan", "the real subject, from inside");
        }
        // Signed only: readable by anyone, the signature over its text.
        let signed = protect(raw, &Me::from(riley.clone()), true, &[], false, true).unwrap();
        assert!(matches!(mailcraft_mime::smime::protection(&signed), mailcraft_mime::smime::Protection::Signed { .. }));
    }

    /// Found against docker-mailserver: its Postfix strips `X-Mailer` and `User-Agent` for
    /// privacy, from every MIME part's header too. A clear-signed message still verifies after
    /// that, since what sent it isn't copied into the signed part (the outer one keeps it).
    #[test]
    fn a_relay_that_strips_what_sent_it_leaves_the_signature_whole() {
        let riley = smime::read_p12(&testdata("riley-aes.p12"), "secret").unwrap();
        let raw = b"From: Riley <riley@studio.example>\r\nTo: zoe@posteo.example\r\nSubject: Signed\r\nDate: Sun, 25 Oct 2026 09:00:00 +0000\r\n\
X-Mailer: MailCraft 0.26.0\r\nUser-Agent: MailCraft\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nSigned through a relay.\r\n";
        let sent = protect(raw, &Me::from(riley.clone()), true, &[], false, true).unwrap();
        let text = String::from_utf8_lossy(&sent).to_string();
        assert_eq!(text.matches("X-Mailer").count(), 1, "outside only: {text}");
        // Postfix's header_checks with mime_header_checks = header_checks: gone wherever it is.
        let relayed: String =
            text.split("\r\n").filter(|l| !l.starts_with("X-Mailer:") && !l.starts_with("User-Agent:")).collect::<Vec<_>>().join("\r\n");
        let mailcraft_mime::smime::Protection::Signed { content, signature } = mailcraft_mime::smime::protection(relayed.as_bytes()) else {
            panic!("{relayed}")
        };
        let (signed, _) = smime::verify(&signature, Some(&content)).expect("the signature holds after the relay");
        assert_eq!(signed.signer, riley.chain[0]);
        // And encrypted too: nothing of what sent it inside, nor in the HP-Outer list.
        let sealed = protect(raw, &Me::from(riley.clone()), true, std::slice::from_ref(&riley.chain[0]), true, true).unwrap();
        let mailcraft_mime::smime::Protection::Encrypted(cms) = mailcraft_mime::smime::protection(&sealed) else { panic!() };
        let (entity, _) = smime::decrypt(&cms, &riley, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
        assert!(!String::from_utf8_lossy(&entity).contains("X-Mailer"));
    }

    /// The app's whole path with a certificate in the Windows store (the test identities imported
    /// by hand, as `mailcraft-keys`' store test says): found, kept as a reference only, then a
    /// message signed and encrypted to it and decrypted, all in the store.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs the test identities imported into Current User › Personal"]
    fn a_windows_store_certificate_signs_encrypts_and_decrypts() {
        let found = find_held(None, None, mailcraft_keys::Use::Mail).unwrap();
        let account = AccountConfig { id: "store".into(), ..Default::default() };
        for who in ["riley@studio.example", "zoe@posteo.example"] {
            let held = found.iter().find(|h| h.label.contains(who)).unwrap_or_else(|| panic!("{who}: {found:?}"));
            let at: KeyRef = serde_json::from_str(&held.at).unwrap();
            let creds = MemoryCredentials::default();
            keep(&creds, &account, &Me { chain: vec![held.cert.clone()], key: MyKey::Held { at, pin: None } }).unwrap();
            let me = kept(&creds, &account).unwrap();
            assert!(!creds.get_secret(&account, SECRET).unwrap().contains("PRIVATE"), "only where the key is");
            let raw = format!(
                "From: <{who}>
To: <{who}>
Subject: Store
Date: Sat, 24 Oct 2026 09:00:00 +0000
MIME-Version: 1.0
Content-Type: text/plain; charset=utf-8

Signed and sealed by Windows.
"
            );
            for gcm in [false, true] {
                let sent = protect(raw.as_bytes(), &me, true, std::slice::from_ref(&held.cert), gcm, true).unwrap_or_else(|e| panic!("{who}: {e}"));
                let mailcraft_mime::smime::Protection::Encrypted(cms) = mailcraft_mime::smime::protection(&sent) else { panic!("{who}") };
                let (entity, _) = me.with_key(|k| smime::decrypt_with(&cms, me.certificate(), k)).unwrap_or_else(|e| panic!("{who}: {e}"));
                let inner = mailcraft_mime::smime::with_entity(&sent, &entity);
                let mailcraft_mime::smime::Protection::Signed { content, signature } = mailcraft_mime::smime::protection(&inner) else { panic!() };
                assert_eq!(smime::verify(&signature, Some(&content)).unwrap().0.signer, held.cert, "{who}");
            }
        }
    }
}
