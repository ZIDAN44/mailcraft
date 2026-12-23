//! The certificate a directory is signed in to with, chosen in the directory's own window: from a
//! file, on a smart card, or in the system's store.

use super::*;

/// Where one is being chosen from.
#[derive(Clone, Debug, Default)]
pub(super) enum Choosing {
    #[default]
    Nowhere,
    /// The file picked, and its password.
    File { path: String, password: String },
    /// A card's module and PIN; `looked`: asked for what's on it.
    Card { module: String, pin: String, looked: bool },
    /// The system's own.
    System,
}

impl LdapForm {
    /// The file picked.
    pub(crate) fn picked(&mut self, path: String) {
        self.choosing = Choosing::File { path, password: String::new() };
    }

    /// The certificate `ldap.certificate` took.
    pub(crate) fn chosen(&mut self, certificate: Option<LdapCertificate>) {
        (self.certificate, self.choosing, self.error) = (certificate, Choosing::Nowhere, None);
    }
}

pub(super) fn draw(ui: &mut Ui, f: &mut LdapForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>, wanting: Option<&str>) {
    let w = ui.available_width();
    if let Some(c) = &f.certificate {
        ui.add(egui::Label::new(RichText::new(&c.name).color(t.text)).wrap()).on_hover_text(&c.fingerprint);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("From a file…")).clicked() {
            acts.push(Action::PickDirectoryCertificate);
        }
        if ui.button(tl!("Use a smart card…")).clicked() {
            let module = s.card_search().modules.first().cloned().unwrap_or_default();
            f.choosing = Choosing::Card { module, pin: String::new(), looked: false };
        }
        let system = if cfg!(target_os = "macos") {
            Some(tl!("Look in the Keychain"))
        } else if cfg!(windows) {
            Some(tl!("Look in Windows"))
        } else {
            None
        };
        if let Some(label) = system
            && ui.add_enabled(!s.card_search().searching, egui::Button::new(label)).clicked()
        {
            f.choosing = Choosing::System;
            acts.push(Action::Run("security.findKeys", json!({"keychain": true, "signIn": true})));
        }
    });
    let mut held = false;
    match &mut f.choosing {
        Choosing::Nowhere => needed(ui, t, wanting),
        Choosing::File { path, password } => {
            ui.add_space(crate::sizes::GAP_S);
            let file = std::path::Path::new(path.as_str()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(tf!("Enter the password for {file}.", file = file)).color(t.dim)).wrap());
            let label = named(ui, "File password");
            let r = widgets::password_field(ui, password, "").labelled_by(label);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(crate::sizes::GAP_S);
            if ui.button(tl!("Use this certificate")).clicked() || enter {
                acts.push(Action::Submit("ldap.certificate", json!({"path": path, "password": password})));
            }
        }
        Choosing::Card { module, pin, looked } => {
            ui.add_space(crate::sizes::GAP_S);
            let label = named(ui, "Card module");
            ui.add_sized([w, crate::sizes::CONTROL_H], crate::widgets::line_edit(module).hint_text("opensc-pkcs11")).labelled_by(label);
            about(ui, t, tl!("The one your card came with. OpenSC's works with most cards."));
            ui.add_space(crate::sizes::GAP_S);
            let label = named(ui, "Card PIN");
            let r = widgets::password_field(ui, pin, "").labelled_by(label);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(crate::sizes::GAP_S);
            let ready = !module.trim().is_empty() && !s.card_search().searching;
            if ui.add_enabled(ready, egui::Button::new(tl!("Find certificates"))).clicked() || enter && ready {
                *looked = true;
                acts.push(Action::Run("security.findKeys", json!({"module": module.trim(), "pin": pin, "signIn": true})));
            }
            held = *looked;
        }
        Choosing::System => held = true,
    }
    if held && let Some(i) = crate::dialogs::other::held_keys(ui, s, t, matches!(f.choosing, Choosing::System), true) {
        acts.push(Action::Submit("ldap.certificate", json!({"held": i})));
    }
}
