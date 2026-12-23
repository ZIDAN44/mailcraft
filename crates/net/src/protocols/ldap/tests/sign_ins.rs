//! The sign-ins that send no password. Kerberos has no stand-in here: it's tried against a real
//! Active Directory (`apps/mailcraft-cli/tests/real_ldap`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mailcraft_model::LdapSignIn;
use mailcraft_smime::PrivateKey as _;

use super::*;
use crate::exchange::ntlm;

/// A directory that shows people only once signed in to, and how it's asked.
fn windows(tls: bool, security: Security) -> (FakeLdap, LdapDirectory) {
    let server = FakeLdap::start(people(), tls);
    server.state().open = false;
    let mut d = server.directory();
    (d.server.security, d.sign_in, d.user) = (security, LdapSignIn::Domain, "CORP\\riley".into());
    (server, d)
}

/// NTLM: over TLS as it is, without it sealed from the sign-in on; the password on neither.
#[test]
fn a_windows_account_signs_in() {
    for (tls, security, how) in [(true, Security::Tls, "encrypted"), (false, Security::StartTls, "encrypted"), (false, Security::None, "sealed")] {
        let (server, d) = windows(tls, security);
        let mut c = open(&d, Some("pw")).unwrap();
        assert_eq!(found(&mut c, "zoe"), ["zoe@studio.example"], "{security:?}");
        assert_eq!(c.search(Some("morg"), true).unwrap().people.len(), 2);
        assert!(c.usable());
        assert_eq!(server.count(&format!("bind CORP\\riley {how}")), 1, "{:?}", server.state().log);
        let e = open(&d, Some("wrong")).err().unwrap();
        assert!(matches!(&e, NetError::Auth(w) if w.contains("refused the user name or password")), "{e}");
        let before = server.count("sign in");
        assert!(matches!(open(&d, Some("")), Err(NetError::Auth(_))));
        assert_eq!(server.count("sign in"), before, "no password, nothing sent");
    }
}

/// Without TLS, a server that won't seal what follows isn't signed in to, and one whose answers
/// aren't sealed with the sign-in's keys isn't believed.
#[test]
fn without_tls_what_follows_is_sealed_or_nothing() {
    let (server, d) = windows(false, Security::None);
    server.state().wrong = Wrong::Unsealed;
    let e = open(&d, Some("pw")).err().unwrap();
    assert!(matches!(&e, NetError::Tls(w) if w.contains("doesn't encrypt what follows")), "{e}");
    assert_eq!(server.count("bind"), 0);
    server.state().wrong = Wrong::Forged;
    let e = open(&d, Some("pw")).unwrap().search(Some("zoe"), false).unwrap_err();
    assert!(!matches!(e, NetError::Refused(_)), "{e}");
    server.state().wrong = Wrong::Unproved;
    let e = open(&d, Some("pw")).err().unwrap();
    assert!(matches!(&e, NetError::Tls(w) if w.contains("didn't prove")), "{e}");
}

/// Without TLS, whoever passes the sign-in on with the sealing taken out of it, to be the user on
/// a connection of their own, is refused by the server.
#[test]
fn without_tls_a_sign_in_passed_on_is_worth_nothing() {
    let (server, d) = windows(false, Security::None);
    server.state().wrong = Wrong::Relayed;
    assert!(matches!(open(&d, Some("pw")), Err(NetError::Auth(_))));
    server.state().wrong = Wrong::Nothing;
    assert!(open(&d, Some("pw")).is_ok());
}

/// Where the server's numbers can start anywhere (Kerberos), nothing is asked until one answer has
/// come, so that none before it can have gone missing.
#[test]
fn sealed_from_any_number_starts_with_an_answer() {
    let hello = ntlm::negotiate_sealed();
    let asked = ntlm::make_sealing_challenge([7; 8]);
    let who = ber::group(op::EXTENDED_ANSWER, &[ber::number(ber::ENUMERATED, 0), ber::element(ber::OCTETS, b""), ber::element(ber::OCTETS, b"")]);
    let who = ber::group(ber::SEQUENCE, &[ber::number(ber::INTEGER, 1), who]);
    for came in [true, false] {
        let (m, mine) = ntlm::answer_sealed(&hello, &asked, "CORP\\riley", "pw", "ldap/dc1").unwrap();
        let mut server = ntlm::sealed_by(&hello, &asked, &m, "riley", "CORP", "pw").unwrap();
        let sealed = server.seal(&who).unwrap();
        let piece = [u32::try_from(sealed.len()).unwrap().to_be_bytes().as_slice(), &sealed].concat();
        let mut s = Session::over(Layered::over(Said(Cursor::new(if came { piece } else { Vec::new() }))));
        assert_eq!(s.seal_from_any_number(Seal::Ntlm(Box::new(mine))).is_ok(), came);
    }
}

/// What a server takes at most in a sealed message is what's put in one, the rest in the next.
#[test]
fn no_more_is_sealed_at_once_than_the_server_takes() {
    let hello = ntlm::negotiate_sealed();
    let asked = ntlm::make_sealing_challenge([7; 8]);
    let (m, mine) = ntlm::answer_sealed(&hello, &asked, "CORP\\riley", "pw", "ldap/dc1").unwrap();
    let mut server = ntlm::sealed_by(&hello, &asked, &m, "riley", "CORP", "pw").unwrap();
    let mut to = Layered::over(Vec::new());
    to.seal_pieces(Seal::Ntlm(Box::new(mine)), 100);
    let text: Vec<u8> = (0..250u8).collect();
    std::io::Write::write_all(&mut to, &text).unwrap();
    let (mut left, mut pieces) = (to.inner.as_slice(), Vec::new());
    while let Some((n, rest)) = left.split_first_chunk::<4>() {
        let (sealed, rest) = rest.split_at(usize::try_from(u32::from_be_bytes(*n)).unwrap());
        pieces.push(server.open(sealed).unwrap());
        left = rest;
    }
    assert_eq!(pieces.iter().map(Vec::len).collect::<Vec<_>>(), [100, 100, 50]);
    assert_eq!(pieces.concat(), text);
}

/// Riley's (RSA) or Zoe's (P-256) certificate, with how often its key signed.
fn identity(p12: &str) -> (Identity, Arc<AtomicUsize>) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata").join(p12);
    let id = mailcraft_smime::read_p12(&std::fs::read(path).unwrap(), "secret").unwrap();
    let signed = Arc::new(AtomicUsize::new(0));
    let (key, count) = (id.key, signed.clone());
    let sign = move |how, digest: &[u8]| {
        count.fetch_add(1, Ordering::Relaxed);
        let mut key = mailcraft_smime::key::Software { key: &key, rng: &mut rand_core::UnwrapErr(getrandom::SysRng) };
        key.sign(how, digest).map_err(|e| e.to_string())
    };
    (Identity { chain: id.chain, sign: Arc::new(sign) }, signed)
}

fn shown(d: &LdapDirectory, me: &Identity) -> Result<Directory> {
    Directory::open_with(d, Proof::Certificate(me.clone()), &Watch::default(), Limits::default(), vouched)
}

#[test]
fn a_certificate_signs_in() {
    for (p12, tls, security) in [
        ("riley-aes.p12", true, Security::Tls),
        ("riley-aes.p12", false, Security::StartTls),
        ("zoe-aes.p12", true, Security::Tls),
        ("zoe-aes.p12", false, Security::StartTls),
    ] {
        let (server, mut d) = windows(tls, security);
        (d.sign_in, d.user) = (LdapSignIn::Certificate, String::new());
        server.state().asks_certificate = true;
        let (me, signed) = identity(p12);
        assert_eq!(found(&mut shown(&d, &me).unwrap(), "zoe"), ["zoe@studio.example"], "{p12} {security:?}");
        assert_eq!((signed.load(Ordering::Relaxed), server.count("sign in EXTERNAL")), (1, 1));
        // As Active Directory: the connection's certificate has signed in already.
        server.state().certificate_signs_in = true;
        if tls {
            assert_eq!(found(&mut shown(&d, &me).unwrap(), "zoe"), ["zoe@studio.example"]);
            assert_eq!(server.count("sign in EXTERNAL"), 1, "not asked for it again, which it refuses");
        }
    }
}

#[test]
fn a_certificate_that_does_not_sign_in_says_why() {
    let (server, mut d) = windows(true, Security::Tls);
    d.sign_in = LdapSignIn::Certificate;
    let (me, _) = identity("riley-aes.p12");
    let e = shown(&d, &me).err().unwrap();
    assert!(matches!(&e, NetError::Auth(w) if w.contains("didn't ask for a certificate")), "{e}");
    server.state().asks_certificate = true;
    // One whose key makes no signature the server takes isn't shown to it at all.
    server.state().rsa_alone = true;
    let e = shown(&d, &identity("zoe-aes.p12").0).err().unwrap();
    assert!(matches!(&e, NetError::Auth(w) if w.contains("takes no signature")), "{e}");
    server.state().rsa_alone = false;
    // Its key's own words (a card's, most likely).
    let mute = Identity { sign: Arc::new(|_, _| Err("the card was taken out".into())), ..me.clone() };
    let e = shown(&d, &mute).err().unwrap();
    assert!(matches!(&e, NetError::Auth(w) if w == "the card was taken out"), "{e}");
    // Never in clear, where nothing would show it.
    let (server, mut d) = windows(false, Security::None);
    d.sign_in = LdapSignIn::Certificate;
    let e = shown(&d, &me).err().unwrap();
    assert!(matches!(&e, NetError::Tls(w) if w.contains("only over an encrypted connection")), "{e}");
    assert_eq!(server.count("sign in"), 0);
}

proptest::proptest! {
    /// Any bytes at all end a sign-in, and are never taken for one that sealed the connection.
    #[test]
    fn any_answer_to_a_sign_in_ends(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..300)) {
        let first = ber::group(ber::SEQUENCE, &[ber::number(ber::INTEGER, 1), ber::element(op::BIND_ANSWER, &bytes)]);
        for said in [first, bytes] {
            let mut s = Session::over(Layered::over(Said(Cursor::new(said))));
            let who = Member { user: "CORP\\riley", password: "pw", host: "127.0.0.1", base: "dc=corp,dc=example", channel: None };
            proptest::prop_assert!(s.sign_in_domain(&who).is_err());
        }
    }
}
