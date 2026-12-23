//! File › Options › Mail › Directories (issue #536): the LDAP directories people are looked up in,
//! each changed or removed, and another added.

use super::*;
use mailcraft_engine::model::Security;

pub(super) fn directories(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    // A browser can't connect to one.
    if s.jmap_only {
        return;
    }
    let about = tl!("LDAP directories, such as your organisation's, where people are looked up as you address mail");
    card(ui, t, tl!("Directories"), None, |ui| {
        for (i, d) in s.ldap_directories().iter().enumerate() {
            let security = match d.server.security {
                Security::Tls => "SSL/TLS",
                Security::StartTls => "STARTTLS",
                Security::None => tl!("not encrypted"),
            };
            let mut at = format!("{}:{} · {security}", d.server.host, d.server.port);
            if s.org_refuses_ldap(d).is_some() {
                at = format!("{at} · {}", tl!("not searched: your organisation requires encryption"));
            } else if !s.ldap_named(&d.id).is_empty() {
                at = format!("{at} · {}", tl!("part of it is on other servers, not searched"));
            }
            setting(ui, t, i == 0, &d.name, Some(&at), |ui| {
                // Each says whose it is, to who can't see the row.
                let remove = ui.button(RichText::new(tl!("Remove directory…")).color(t.danger));
                if remove.accessible_name(format!("{} {}", tl!("Remove directory…"), d.name)).clicked() {
                    acts.push(Action::Dialog(Dialog::RemoveDirectory { id: d.id.clone(), name: d.name.clone() }));
                }
                if ui.button(tl!("Change…")).accessible_name(format!("{} {}", tl!("Change…"), d.name)).clicked() {
                    acts.push(Action::Dialog(Dialog::Directory(Box::new(crate::dialogs::LdapForm::of(Some(d))))));
                }
            });
        }
        for (i, d) in s.ldap_given().iter().enumerate() {
            given(s, t, ui, acts, d, i == 0 && s.ldap_directories().is_empty());
        }
        let first = s.ldap_directories().is_empty() && s.ldap_given().is_empty();
        setting(ui, t, first, tl!("Add a directory"), Some(about), |ui| {
            if ui.button(tl!("Add directory…")).clicked() {
                acts.push(Action::Dialog(Dialog::Directory(Box::new(crate::dialogs::LdapForm::of(None)))));
            }
        });
    });
}

/// One the organisation gave: signed in to by the user where it asks for that, and no more.
fn given(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>, d: &mailcraft_engine::model::LdapDirectory, first: bool) {
    let waits = s.ldap_needs_password(d);
    let state = if s.org_refuses_ldap(d).is_some() {
        tl!("not searched: your organisation requires encryption")
    } else if waits {
        tl!("not searched until you sign in")
    } else {
        tl!("searched")
    };
    let mut about = format!("{} · {state}", tl!("Set by your organisation"));
    if !waits && !s.ldap_named(&d.id).is_empty() {
        about = format!("{about} · {}", tl!("part of it is on other servers, not searched"));
    }
    setting(ui, t, first, &d.name, Some(&about), |ui| {
        let form = || Action::Dialog(Dialog::Directory(Box::new(crate::dialogs::LdapForm::of(Some(d)))));
        if s.ldap_signed_in(&d.id) {
            if ui.button(tl!("Sign out")).accessible_name(format!("{} {}", tl!("Sign out"), d.name)).clicked() {
                acts.push(Action::Run("ldap.remove", json!({"directory": d.id})));
            }
            if ui.button(tl!("Change…")).accessible_name(format!("{} {}", tl!("Change…"), d.name)).clicked() {
                acts.push(form());
            }
        } else if waits && ui.button(tl!("Sign in…")).accessible_name(format!("{} {}", tl!("Sign in…"), d.name)).clicked() {
            acts.push(form());
        }
    });
}
