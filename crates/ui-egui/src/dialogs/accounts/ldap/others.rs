//! The other servers a directory is kept on, as it names them: each asked only once the user
//! ticks it, since it's signed in to as the directory is.

use super::*;

/// A server as it's listed.
pub(super) fn said(o: &ServerConfig) -> String {
    let security = match o.security {
        Security::Tls => "SSL/TLS",
        Security::StartTls => "STARTTLS",
        Security::None => tl!("not encrypted"),
    };
    format!("{}:{} · {security}", o.host, o.port)
}

/// Take in the servers named by now, in searches and in this check; whether the check named one not
/// listed yet.
pub(super) fn heard(f: &mut LdapForm, s: &Session, answer: Option<&LdapCheck>) -> bool {
    let known = f.directory.as_ref();
    // Another server put in its place: those were the last one's.
    let same = known.is_some_and(|d| d.server.host.eq_ignore_ascii_case(f.host.trim()));
    let mut add = |o: &ServerConfig| {
        let new = !f.others.iter().any(|(k, _)| k == o);
        if new {
            f.others.push((o.clone(), false));
        }
        new
    };
    if let Some(d) = known.filter(|_| same) {
        s.ldap_named(&d.id).iter().for_each(|o| {
            add(o);
        });
    }
    let mut new = false;
    for o in answer.map(|c| c.others.as_slice()).unwrap_or_default() {
        new |= add(o);
    }
    new
}

pub(super) fn draw(ui: &mut Ui, f: &mut LdapForm, t: &Tokens) {
    // The last server's go with it.
    let host = f.host.trim().to_ascii_lowercase();
    if f.others_of != host {
        if !f.others_of.is_empty() {
            f.others.clear();
        }
        f.others_of = host;
    }
    let shown: Vec<bool> = f.others.iter().map(|(o, _)| f.reaches(o)).collect();
    if !shown.contains(&true) {
        return;
    }
    let ticked = f.filled().others.len();
    ui.add_space(crate::sizes::GAP_M);
    named(ui, "Other servers");
    about(ui, t, tl!("The directory is kept on these too. MailCraft asks only those you tick, and signs in to them as it does here."));
    for ((o, on), _) in f.others.iter_mut().zip(shown).filter(|(_, shown)| *shown) {
        // As many as are ever asked.
        ui.add_enabled_ui(*on || ticked < mailcraft_engine::LDAP_OTHERS_MAX, |ui| widgets::checkbox_wrapped(ui, on, &said(o)));
    }
}
