//! Commands: the user's LDAP directories (issue #536), in File › Options › Mail. People in them are
//! looked up with the organisation's directory's (`contact.searchDirectory`).

use super::*;

const PLACE: &str = "File › Options › Mail › Directories";

fn in_a_browser(s: &Session) -> Option<&'static str> {
    s.jmap_only.then_some("a browser can't connect to an LDAP directory: the desktop app can")
}

pub(in crate::cmd) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("ldap.list", "Directories", PLACE, |s, _| Ok(json!(s.ldap_directories()))).asks(),
        CommandSpec::new("ldap.add", "Add a directory", PLACE, |s, v| {
            let mut new = v.clone();
            if let Some(o) = new.as_object_mut() {
                o.remove("directory");
            }
            let d = s.ldap_from(&new)?;
            s.keep_ldap(d, p::str(v, "password"))
        })
        .when(in_a_browser)
        .params(
            r#"{"host": string, "port"?: number (else the usual one: 636, or 389 with "starttls" and "none"), "security"?: "tls"|"starttls"|"none", "base"?: string (where people are searched for, "ou=people,dc=example,dc=org"; else where the server says), "user"?: string (the name it's signed in to with; none: no sign-in), "password"?: string, "name"?: string}"#,
        )
        .asks(),
        CommandSpec::new("ldap.update", "Change a directory", PLACE, |s, v| {
            p::req_str(v, "directory")?;
            let d = s.ldap_from(v)?;
            s.keep_ldap(d, p::str(v, "password"))
        })
        .when(in_a_browser)
        .params(
            r#"{"directory": string (id or name), …ldap.add's params: those left out stay ("password": needed again once the server, the user name or whether it's encrypted changes)}"#,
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
        CommandSpec::new("ldap.remove", "Remove a directory", PLACE, |s, v| s.remove_ldap(p::req_str(v, "directory")?))
            .when(in_a_browser)
            .params(r#"{"directory": string (id or name)}"#)
            .asks(),
    ]
}
