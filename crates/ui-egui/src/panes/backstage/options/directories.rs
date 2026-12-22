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
        setting(ui, t, s.ldap_directories().is_empty(), tl!("Add a directory"), Some(about), |ui| {
            if ui.button(tl!("Add directory…")).clicked() {
                acts.push(Action::Dialog(Dialog::Directory(Box::new(crate::dialogs::LdapForm::of(None)))));
            }
        });
    });
}
