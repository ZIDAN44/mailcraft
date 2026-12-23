//! Microsoft's own directory server, without a domain: Active Directory Lightweight Directory
//! Services (issue #536). It answers with Windows' own NTLM, sealing and channel binding.

use super::sign_ins::{Between, all_of, between};
use super::*;

const BASE: &str = "DC=studio,DC=example";

/// The LDAP and LDAPS ports, a Windows account and its password, and one of its own people's.
fn there() -> Option<(u16, u16, [String; 4])> {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_AD_LDS") else {
        eprintln!("MAILCRAFT_REAL_AD_LDS isn't set: skipped");
        return None;
    };
    let words: Vec<String> = v.split_whitespace().map(String::from).collect();
    let [ldap, ldaps, who @ ..] = words.as_slice() else { panic!("{v}") };
    Some((ldap.parse().unwrap(), ldaps.parse().unwrap(), who.to_vec().try_into().expect("four words after the ports")))
}

/// A Windows account signs in with TLS, tied to its channel, and without, signed and sealed; its
/// people are found, page after page, up to the thousand MailCraft reads.
#[test]
#[ignore = "needs the server in MAILCRAFT_REAL_AD_LDS"]
fn a_real_microsoft_directory_signs_in_a_windows_account() {
    let Some((ldap, ldaps, [user, password, ..])) = there() else { return };
    for (security, port) in [("none", ldap), ("starttls", ldap), ("tls", ldaps)] {
        let mut app = App::open(&format!("ad-lds-windows-{security}"), "pw");
        let new =
            json!({"host": "localhost", "port": port, "security": security, "base": BASE, "signIn": "domain", "user": user, "password": password});
        assert_eq!(check(&mut app, &new), (Checked::Ok, true), "{security}");
        app.s.run("ldap.add", &new).unwrap();
        assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"], "{security}");
        assert_eq!(app.s.directory_details("dana@studio.example"), Some(("Colourist", "Post-production")));
        assert_eq!(all_of(&mut app, "crowd").0, 1000, "{security}");
        let mut wrong = new.clone();
        wrong["password"] = json!("wrong");
        assert_eq!(failed(&check(&mut app, &wrong).0).0, CheckedAt::Password, "{security}");
    }
}

/// One of its own people signs in with a password, only encrypted; no one looks anyone up
/// without; and with no search base given, people are looked for where it says.
#[test]
#[ignore = "needs the server in MAILCRAFT_REAL_AD_LDS"]
fn a_real_microsoft_directory_signs_in_its_own_people() {
    let Some((ldap, ldaps, [_, _, user, password])) = there() else { return };
    let mut app = App::open("ad-lds-own", "pw");
    let with = |port: u16, security: &str| json!({"host": "localhost", "port": port, "security": security, "base": BASE, "user": user, "password": password});
    assert_eq!(check(&mut app, &with(ldaps, "tls")), (Checked::Ok, true));
    assert_eq!(check(&mut app, &with(ldap, "starttls")), (Checked::Ok, true));
    assert_eq!(failed(&check(&mut app, &with(ldap, "none")).0).0, CheckedAt::Security, "a password in clear is refused");
    let mut wrong = with(ldaps, "tls");
    wrong["password"] = json!("wrong");
    assert_eq!(failed(&check(&mut app, &wrong).0).0, CheckedAt::Password);
    assert!(!check(&mut app, &json!({"host": "localhost", "port": ldaps, "base": BASE})).0.passed(), "not signed in");
    let mut anywhere = with(ldaps, "tls");
    anywhere["base"] = json!("");
    assert_eq!(check(&mut app, &anywhere), (Checked::Ok, true), "where the server says");
}

/// Without TLS, an NTLM sign-in changed on its way is refused by the server itself.
#[test]
#[ignore = "needs the server in MAILCRAFT_REAL_AD_LDS"]
fn a_real_microsoft_directorys_sign_in_cant_be_tampered_with() {
    let Some((ldap, _, [user, password, ..])) = there() else { return };
    let mut app = App::open("ad-lds-between", "pw");
    let (port, codes) = between(ldap, Between::Unseal);
    let new = json!({"host": "localhost", "port": port, "security": "none", "base": BASE, "signIn": "domain", "user": user, "password": password});
    failed(&check(&mut app, &new).0);
    assert_eq!(*codes.lock().unwrap(), [49], "refused for the changed messages (invalidCredentials)");
}
