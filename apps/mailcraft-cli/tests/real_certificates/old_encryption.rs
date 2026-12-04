//! A POP server that offers only older encryption than MailCraft uses, as some hosts' still do
//! while Outlook connects: refused, and said what it takes, by the cipher's name, for its
//! administrator. On real servers, never a real account. Run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_OLD_ENCRYPTION="127.0.0.1:36995 127.0.0.1:37995" \
//!   cargo test -p mailcraft-cli --test real_certificates old_encryption -- --ignored --nocapture
//! ```
//!
//! Two Dovecot 2.4 servers (any user, password `pw`), POP3S with TLS 1.2 at most (OpenSSL's
//! `MaxProtocol = TLSv1.2` in the image's `/usr/lib/ssl/openssl.cnf`, as Dovecot has no setting
//! for it), each a certificate made by hand at `/etc/dovecot/ssl`: the first with
//! `ssl_cipher_list = AES256-SHA` (RSA key exchange alone), the second with
//! `ssl_cipher_list = DHE-RSA-AES256-GCM-SHA384:@SECLEVEL=0` and a 1024-bit `ssl_server_dh_file`.

use mailcraft_engine::model::{Event, SyncStatus};
use serde_json::json;

use crate::servers::App;

/// The error a POP account on `at` (`host:port`) stops at.
fn refusal(tag: &str, at: &str) -> String {
    let (host, port) = at.rsplit_once(':').unwrap();
    let mut app = App::open(&format!("old-encryption-{tag}"), "pw");
    let id = app.add(json!({
        "email": format!("riley.{tag}@old.test"), "password": "pw", "pop": true,
        "popHost": host, "popPort": port.parse::<u16>().unwrap(), "popSecurity": "tls",
        "smtpHost": host, "smtpPort": 1, "smtpSecurity": "tls",
    }));
    let mut seen = String::new();
    app.pump(60, "refused", |_, e| match e {
        Event::Status { account, status: SyncStatus::Error { error, .. } } if *account == id => {
            seen = error.clone();
            true
        }
        Event::Status { account, status: SyncStatus::Online { .. } } if *account == id => panic!("{tag}: connected"),
        _ => false,
    });
    seen
}

#[test]
#[ignore = "needs servers in MAILCRAFT_REAL_OLD_ENCRYPTION"]
fn real_a_server_with_only_older_encryption_says_which() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_OLD_ENCRYPTION") else {
        eprintln!("MAILCRAFT_REAL_OLD_ENCRYPTION isn't set: skipped");
        return;
    };
    let mut servers = v.split_whitespace();
    let (rsa, dhe) = (servers.next().unwrap(), servers.next().unwrap());

    let e = refusal("rsa", rsa);
    eprintln!("RSA: {e}");
    assert!(e.contains("offers only older encryption"), "{e}");
    assert!(e.contains("TLS 1.2 with RSA key exchange, which keeps no forward secrecy (TLS_RSA_WITH_AES_256_CBC_SHA)"), "{e}");

    let e = refusal("dhe", dhe);
    eprintln!("DHE: {e}");
    assert!(e.contains("TLS 1.2 with DHE key exchange and a 1024-bit key (TLS_DHE_RSA_WITH_AES_256_GCM_SHA384)"), "{e}");
}
