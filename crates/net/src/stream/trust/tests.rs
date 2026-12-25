use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, ClientConnection, ServerConfig, ServerConnection};

use super::test_certs::{internal_ca, issuing_ca, server, server_identity, unreadable, via_issuing, via_issuing_identity};
use super::{Distrusted, Distrusting, check_chain, client_config, root_store, usable_roots, verifier};

type Identity = (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>);

#[derive(Debug)]
struct TestCertResolver(Arc<rustls::sign::CertifiedKey>);

impl rustls::server::ResolvesServerCert for TestCertResolver {
    fn resolve(&self, _: rustls::server::ClientHello<'_>) -> Option<Arc<rustls::sign::CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }
}

/// A TLS handshake, in memory, between `client` and `mail.corp.test` presenting `identity`.
/// The client's verdict on the server's certificates, as the error it gives.
fn handshake(client: Arc<ClientConfig>, identity: Identity) -> Result<(), String> {
    handshake_with_versions(client, identity, None)
}

fn handshake_with_versions(
    client: Arc<ClientConfig>,
    identity: Identity,
    versions: Option<&[&'static rustls::SupportedProtocolVersion]>,
) -> Result<(), String> {
    let provider = super::ring_provider();
    let (chain, key) = identity;
    let builder = ServerConfig::builder_with_provider(Arc::clone(&provider));
    let builder = match versions {
        Some(versions) => builder.with_protocol_versions(versions),
        None => builder.with_safe_default_protocol_versions(),
    }
    .map_err(|e| e.to_string())?;
    let signing_key = provider.key_provider.load_private_key(key).map_err(|e| e.to_string())?;
    let certified_key = Arc::new(rustls::sign::CertifiedKey::new(chain, signing_key));
    let config = builder.with_no_client_auth().with_cert_resolver(Arc::new(TestCertResolver(certified_key)));
    let mut c = ClientConnection::new(client, ServerName::try_from("mail.corp.test").unwrap()).unwrap();
    let mut s = ServerConnection::new(Arc::new(config)).unwrap();
    for _ in 0..8 {
        let mut wire = Vec::new();
        while c.wants_write() {
            c.write_tls(&mut wire).unwrap();
        }
        let mut read = &wire[..];
        while !read.is_empty() {
            s.read_tls(&mut read).unwrap();
        }
        s.process_new_packets().map_err(|e| format!("server: {e}"))?;
        let mut wire = Vec::new();
        while s.wants_write() {
            s.write_tls(&mut wire).unwrap();
        }
        let mut read = &wire[..];
        while !read.is_empty() {
            c.read_tls(&mut read).unwrap();
        }
        c.process_new_packets().map_err(|e| e.to_string())?;
        if !c.is_handshaking() && !s.is_handshaking() {
            return Ok(());
        }
    }
    Err("the handshake didn't finish".into())
}

fn certificate_version_identity(version: u8) -> Identity {
    let (mut chain, key) = super::test_certs::server_identity();
    let cert = chain.get_mut(0).expect("server identity has a certificate");
    let offset = cert.windows(5).position(|bytes| bytes == [0xa0, 0x03, 0x02, 0x01, 0x02]).expect("server certificate has a v3 version field");
    let mut der = cert.to_vec();
    der[offset + 4] = version;
    *cert = CertificateDer::from(der);
    (chain, key)
}

fn unsupported_version_identity() -> Identity {
    certificate_version_identity(0)
}

fn unreadable_version_identity() -> Identity {
    certificate_version_identity(3)
}

/// The check connections make, given this system store and distrust list.
pub(crate) fn check(store: Vec<CertificateDer<'static>>, distrusted: &[CertificateDer<'static>]) -> Arc<Distrusting> {
    let distrusted: Distrusted = distrusted.iter().map(|c| c.to_vec()).collect();
    let roots = root_store(&usable_roots(store, &distrusted), &distrusted);
    verifier(roots, Arc::new(distrusted)).unwrap()
}

/// The configuration IMAP, POP, Sieve and HTTPS use, given this system store and distrust list.
fn config(store: Vec<CertificateDer<'static>>, distrusted: &[CertificateDer<'static>]) -> Arc<ClientConfig> {
    client_config(check(store, distrusted), None).unwrap()
}

/// No protocol is offered by ALPN, so a server or proxy that speaks HTTP/2 when offered it (Envoy)
/// speaks HTTP/1.1 to MailCraft: NTLM and Kerberos sign in a connection, which HTTP/2 shares
/// among requests (IIS refuses them over it). An offer added here would break every Exchange
/// account behind such a proxy (issue #372).
#[test]
fn no_protocol_is_offered_so_https_stays_http_1_1() {
    assert!(config(vec![], &[]).alpn_protocols.is_empty());
}

/// An on-premises server whose certificate comes from the company's own CA: refused with only
/// the bundled roots (the error users saw), trusted once the system trusts that CA, even with a
/// damaged entry in the store, and through an intermediate CA too.
#[test]
fn a_server_signed_by_a_ca_the_system_trusts_is_trusted() {
    let without = handshake(config(vec![], &[]), server_identity()).unwrap_err();
    assert!(without.contains("UnknownIssuer"), "{without}");
    assert_eq!(handshake(config(vec![internal_ca()], &[]), server_identity()), Ok(()));
    assert_eq!(handshake(config(vec![unreadable(), internal_ca(), unreadable()], &[]), server_identity()), Ok(()));
    assert_eq!(handshake(config(vec![internal_ca()], &[]), via_issuing_identity()), Ok(()));
}

/// What the system distrusts stays refused though it's among its roots: the CA itself, the
/// server's own certificate, or the intermediate CA it sends.
#[test]
fn a_certificate_the_system_distrusts_is_refused() {
    let ca_distrusted = handshake(config(vec![internal_ca()], &[internal_ca()]), server_identity()).unwrap_err();
    assert!(ca_distrusted.contains("UnknownIssuer"), "{ca_distrusted}");
    let server_distrusted = handshake(config(vec![internal_ca()], &[server()]), server_identity()).unwrap_err();
    assert!(server_distrusted.contains("Revoked"), "{server_distrusted}");
    let leaf_distrusted = handshake(config(vec![internal_ca()], &[via_issuing()]), via_issuing_identity()).unwrap_err();
    assert!(leaf_distrusted.contains("Revoked"), "{leaf_distrusted}");
    let intermediate_distrusted = handshake(config(vec![internal_ca()], &[issuing_ca()]), via_issuing_identity()).unwrap_err();
    assert!(intermediate_distrusted.contains("Revoked"), "{intermediate_distrusted}");
}

/// A chain checked on its own gets the same verdicts as a handshake.
#[test]
fn a_chain_from_elsewhere_is_checked_the_same_way() {
    let chain = vec![via_issuing().to_vec(), issuing_ca().to_vec()];
    assert_eq!(check_chain(&*check(vec![internal_ca()], &[]), &chain, "mail.corp.test"), Ok(()));
    assert_eq!(check_chain(&*check(vec![internal_ca()], &[]), &chain, "127.0.0.1"), Ok(()));
    let distrusted = check_chain(&*check(vec![internal_ca()], &[issuing_ca()]), &chain, "mail.corp.test").unwrap_err();
    assert!(distrusted.to_string().contains("Revoked"), "{distrusted}");
    let unknown = check_chain(&*check(vec![], &[]), &chain, "mail.corp.test").unwrap_err();
    assert!(unknown.to_string().contains("UnknownIssuer"), "{unknown}");
    let wrong_name = check_chain(&*check(vec![internal_ca()], &[]), &chain, "other.corp.test").unwrap_err();
    assert!(wrong_name.to_string().contains("not valid for name"), "{wrong_name}");
    assert!(check_chain(&*check(vec![internal_ca()], &[]), &[], "mail.corp.test").is_err());
    assert!(check_chain(&*check(vec![internal_ca()], &[]), &[vec![1, 2, 3]], "mail.corp.test").is_err());
}

/// The configuration connections use is built, and the system doesn't trust the test CA.
#[test]
fn connections_use_the_trusting_configuration() {
    let used = super::super::tls_config().unwrap();
    let refused = handshake(used, server_identity()).unwrap_err();
    assert!(refused.contains("UnknownIssuer"), "{refused}");
}

#[test]
fn a_pinned_dav_certificate_with_an_unsupported_version_completes_the_handshake() {
    let identity = unsupported_version_identity();
    let cert = identity.0.first().expect("server identity has a certificate");
    let pin = super::fingerprint(cert);
    let usual = check(vec![], &[]);
    let config = |pins: &[String]| {
        let verifier = super::Own::new(Arc::clone(&usual), super::Trusted::pinned(pins), "mail.corp.test", false, true);
        super::client_config(verifier, None).unwrap()
    };

    assert!(handshake(config(&[]), unsupported_version_identity()).unwrap_err().contains("UnsupportedCertVersion"));
    assert_eq!(handshake(config(std::slice::from_ref(&pin)), unsupported_version_identity()), Ok(()));
    assert_eq!(handshake_with_versions(config(std::slice::from_ref(&pin)), unsupported_version_identity(), Some(&[&rustls::version::TLS12])), Ok(()));
    let unreadable = unreadable_version_identity();
    let unreadable_pin = super::fingerprint(unreadable.0.first().expect("server identity has a certificate"));
    assert!(handshake(config(&[]), unreadable_version_identity()).unwrap_err().contains("UnsupportedCertVersion"));
    assert_eq!(handshake(config(std::slice::from_ref(&unreadable_pin)), unreadable_version_identity()), Ok(()));
    assert_eq!(
        handshake_with_versions(config(std::slice::from_ref(&unreadable_pin)), unreadable_version_identity(), Some(&[&rustls::version::TLS12])),
        Ok(())
    );
    let (chain, _) = unsupported_version_identity();
    let (_, unrelated_key) = super::test_certs::via_issuing_identity();
    let wrong_key = (chain, unrelated_key);
    let wrong_key_pin = super::fingerprint(wrong_key.0.first().expect("server identity has a certificate"));
    let failure = handshake(config(std::slice::from_ref(&wrong_key_pin)), wrong_key).unwrap_err();
    assert!(failure.contains("BadSignature"), "{failure}");
}

/// A certificate rustls can't read, or one the system distrusts, is left out of the system's
/// roots; the rest are kept.
#[test]
fn unreadable_and_distrusted_roots_are_left_out() {
    let none = Distrusted::new();
    assert_eq!(usable_roots(vec![unreadable(), internal_ca(), unreadable()], &none), vec![internal_ca()]);
    assert!(usable_roots(vec![], &none).is_empty());
    let ca: Distrusted = [internal_ca().to_vec()].into_iter().collect();
    assert!(usable_roots(vec![internal_ca()], &ca).is_empty());
}

/// A TLS server on 127.0.0.1 showing `identity`, greeting as an IMAP server does, for one
/// connection.
fn imap_over_tls(identity: (Vec<CertificateDer<'static>>, rustls::pki_types::PrivateKeyDer<'static>)) -> u16 {
    use std::io::Write as _;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let provider = super::ring_provider();
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(identity.0, identity.1)
        .unwrap();
    std::thread::spawn(move || {
        let Ok((tcp, _)) = listener.accept() else { return };
        let Ok(conn) = rustls::ServerConnection::new(Arc::new(config)) else { return };
        let mut tls = rustls::StreamOwned::new(conn, tcp);
        let _ = tls.write_all(b"* OK ready\r\n");
        let _ = tls.flush();
        // Held open until the client is done with it.
        let _ = std::io::Read::read(&mut tls, &mut [0u8; 16]);
    });
    port
}

/// Issue #77: a mail server on this computer with a certificate of its own (a bridge to a mail
/// service). Refused, saying which certificate it showed, so the user can be asked; accepted
/// once the account trusts that certificate, and only that one.
#[test]
fn a_local_server_s_own_certificate_is_asked_about_then_trusted() {
    use crate::imap::Client;
    use mailcraft_model::{Security, ServerConfig};
    let shown = super::fingerprint(&server_identity().0[0]);
    let at = |port: u16| ServerConfig { host: "127.0.0.1".into(), port, security: Security::Tls };
    let refused = |trusted: &[String]| Client::connect_trusting(&at(imap_over_tls(server_identity())), crate::stream::Trusted::pinned(trusted)).err();
    // Not trusted yet, or another certificate trusted: which one it showed.
    let other = super::fingerprint(&via_issuing_identity().0[0]);
    for trusted in [Vec::new(), vec![other]] {
        let why = refused(&trusted);
        let named = match &why {
            Some(crate::NetError::Untrusted(shown)) => Some((shown.host.as_str(), shown.fingerprint.as_str())),
            _ => None,
        };
        assert_eq!(named, Some(("127.0.0.1", shown.as_str())), "{why:?}");
    }
    // Trusted: the greeting is read over it.
    assert!(refused(std::slice::from_ref(&shown)).is_none());
    // Plain `connect` trusts none.
    assert!(Client::connect(&at(imap_over_tls(server_identity()))).is_err());
    // A web address on this computer is checked as ever: nothing to ask about.
    let sock = std::net::TcpStream::connect(("127.0.0.1", imap_over_tls(server_identity()))).unwrap();
    let why = crate::stream::tls(sock, "127.0.0.1").err();
    assert!(matches!(why, Some(crate::NetError::Tls(_))), "{why:?}");
    assert_eq!(why.map(|e| e.failure()), Some(mailcraft_model::FailureKind::Other));
}

/// A refusal of a local server's own certificate says so in its words, as it always has, and
/// is of its own kind, naming the server and the certificate: what the window asks about.
#[test]
fn a_refusal_names_the_server_and_the_certificate() {
    use mailcraft_model::{FailureKind, SyncStatus, UntrustedCertificate};
    let print = "ab".repeat(32);
    let shown = UntrustedCertificate { host: "127.0.0.1".into(), fingerprint: print.clone(), ..UntrustedCertificate::default() };
    let refused = crate::NetError::Untrusted(Box::new(shown.clone()));
    let said = format!("secure connection: {} (127.0.0.1 {print})", mailcraft_model::LOCAL_CERTIFICATE);
    let kind = FailureKind::UntrustedCertificate(Box::new(shown));
    assert_eq!(refused.to_string(), said);
    assert_eq!(refused.status(), SyncStatus::Error { error: said, kind });
    assert!(refused.is_fatal() && refused.is_retryable());
    assert!(mailcraft_model::is_certificate_fingerprint(&print) && !mailcraft_model::is_certificate_fingerprint("zz"));
}

/// A connection with an end is over by it, though the server sends what it says a byte at a
/// time, inside one TLS record: a feed's server held the thread reading it for as long as it liked.
#[test]
fn a_secure_connection_is_over_by_its_end() {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (chain, key) = server_identity();
        let config = ServerConfig::builder_with_provider(super::ring_provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .unwrap();
        let (mut sock, _) = listener.accept().unwrap();
        let mut s = ServerConnection::new(Arc::new(config)).unwrap();
        while s.is_handshaking() {
            s.complete_io(&mut sock).unwrap();
        }
        s.writer().write_all(&[b'x'; 8000]).unwrap();
        let mut wire = Vec::new();
        while s.wants_write() {
            s.write_tls(&mut wire).unwrap();
        }
        for b in wire {
            if sock.write_all(&[b]).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let start = Instant::now();
    let sock = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let sock = crate::stream::Until { s: sock, end: start + Duration::from_secs(2), stop: None };
    let mut s = crate::stream::secure_until(sock, "mail.corp.test", config(vec![internal_ca()], &[])).unwrap();
    let e = s.read(&mut [0; 100]).unwrap_err();
    assert!(e.to_string().contains("too long"), "{e}");
    assert!(start.elapsed() < Duration::from_secs(20));
}
