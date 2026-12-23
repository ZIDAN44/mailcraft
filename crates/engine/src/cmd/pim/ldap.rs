//! Commands: the user's LDAP directories (issue #536), in File › Options › Mail. People in them are
//! looked up with the organisation's directory's (`contact.searchDirectory`).

use super::*;

const PLACE: &str = "File › Options › Mail › Directories";

fn in_a_browser(s: &Session) -> Option<&'static str> {
    s.jmap_only.then_some("a browser can't connect to an LDAP directory: the desktop app can")
}

pub(in crate::cmd) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("ldap.list", "Directories", PLACE, |s, _| {
            let organisations = s.ldap_given_listed().into_iter().map(|d| {
                let mut v = json!(d);
                v["organisation"] = json!(true);
                // As it is, whatever of it is left out here.
                v["signedIn"] = json!(s.ldap_given().iter().any(|g| g.id == d.id && !s.ldap_needs_password(g)));
                v
            });
            Ok(json!(s.ldap_directories().iter().map(|d| json!(d)).chain(organisations).collect::<Vec<_>>()))
        })
        .asks(),
        CommandSpec::new("ldap.add", "Add a directory", PLACE, |s, v| {
            let mut new = v.clone();
            if let Some(o) = new.as_object_mut() {
                o.remove("directory");
            }
            let d = s.ldap_from(&new)?;
            s.keep_ldap(d, p::str(v, "password"), p::bool(v, "remember"))
        })
        .when(in_a_browser)
        .params(
            r#"{"host": string, "port"?: number (else the usual one: 636, or 389 with "starttls" and "none"), "security"?: "tls"|"starttls"|"none", "base"?: string (where people are searched for, "ou=people,dc=example,dc=org"; else where the server says), "user"?: string (the name it's signed in to with; none: no sign-in), "password"?: string, "signIn"?: "password"|"domain" (a Windows account, by Kerberos or NTLM: the password isn't sent)|"certificate", "certificate"?: string (the fingerprint of the one chosen with ldap.certificate), "filter"?: string (who of its people are found, as RFC 4515 writes it: department=Sales), "others"?: [{"host", "port", "security": "tls"|"starttls"|"none"}] (the other servers it may send MailCraft on to: asked and signed in to as it is), "remember"?: bool (a portable copy's: whether the password is kept on this computer), "name"?: string}"#,
        )
        .asks(),
        CommandSpec::new("ldap.update", "Change a directory", PLACE, |s, v| {
            p::req_str(v, "directory")?;
            let d = s.ldap_from(v)?;
            s.keep_ldap(d, p::str(v, "password"), p::bool(v, "remember"))
        })
        .when(in_a_browser)
        .params(
            r#"{"directory": string (id or name), …ldap.add's params: those left out stay ("password": needed again once the server, the user name or whether it's encrypted changes); of the organisation's, only the sign-in}"#,
        )
        .asks(),
        CommandSpec::new("ldap.check", "Check a directory", PLACE, |s, v| {
            let d = s.ldap_from(v)?;
            s.check_ldap(d, p::str(v, "password"))
        })
        .when(in_a_browser)
        .params(
            r#"{"directory"?: string (one there already, by id or name), …ldap.add's params}: connected to, signed in to and searched once, nothing kept; returns {"check": number}, and the session's directory check says how it went"#,
        )
        .asks(),
        CommandSpec::new("ldap.certificate", "Choose a certificate to sign in with", PLACE, |s, v| match p::u64(v, "held") {
            Some(_) if v.get("path").is_some() => Err(CmdError::Params("give `path` or `held`, not both".into())),
            Some(index) => s.choose_ldap_held(usize::try_from(index).unwrap_or(usize::MAX)),
            None => s.choose_ldap_file(p::req_str(v, "path")?, p::str(v, "password").unwrap_or_default()),
        })
        .when(in_a_browser)
        .params(
            r#"{"path": string (a .p12 or .pfx file), "password"?: string (what opens it)} or {"held": number (of what security.findKeys found with "signIn")}: for the next ldap.add, ldap.update or ldap.check; returns {"certificate": its fingerprint, "name", "issuer", "until"}"#,
        )
        .asks(),
        CommandSpec::new("ldap.remove", "Remove a directory", PLACE, |s, v| s.remove_ldap(p::req_str(v, "directory")?))
            .when(in_a_browser)
            .params(r#"{"directory": string (id or name; the organisation's is signed out of, not removed)}"#)
            .asks(),
    ]
}
