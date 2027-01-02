//! An account's server settings, changed: its name and user name, then its kind's own rows,
//! laid out as when it was added: each server, then how it's signed in to. Changed servers or
//! sign-in are checked before they're saved, each failure said under its field.

use super::*;
use mailcraft_engine::ProviderServers;
use mailcraft_engine::model::ServerConfig;

pub(super) fn edit_account(ui: &mut Ui, f: &mut EditForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    title(ui, t, "Account settings");
    // Save's check answered: saved as it was checked, once it passed; else scrolled to what
    // it said.
    if let Some((c, checked)) = f.check.fresh(s) {
        if c.passed() {
            acts.push(Action::Submit("account.update", checked));
        } else {
            checking::scroll_to_said(ui);
        }
    }
    let said = f.check.said(s, f.smtp_sign_in.own);
    let w = ui.available_width();
    if f.address_editable() {
        // Outlook's Email Address: mistyped, every message was turned away by the server.
        ui.add_space(4.0);
        field_label(ui, "Email address");
        ui.add_sized([w, crate::sizes::CONTROL_H], crate::widgets::line_edit(&mut f.email).hint_text("you@example.com"));
        ui.add_space(6.0);
    } else {
        ui.label(RichText::new(&f.email).color(t.dim));
        ui.add_space(8.0);
    }
    field_label(ui, "Your name");
    ui.add_sized([w, crate::sizes::CONTROL_H], crate::widgets::line_edit(&mut f.name).hint_text(tl!("Shown on mail you send")));
    ui.add_space(6.0);
    field_label(ui, "User name");
    ui.add_sized([w, crate::sizes::CONTROL_H], crate::widgets::line_edit(&mut f.username).hint_text(tl!("Usually the email address")));
    // The password kept for it refused: with the user name, all there is here to change.
    checking::under(ui, t, &said, Field::Password);
    ui.add_space(10.0);
    if let Some(url) = f.ews.as_mut() {
        // An Exchange server's address is all EWS needs.
        field_label(ui, "Exchange server");
        ui.add_sized([w, crate::sizes::CONTROL_H], crate::widgets::line_edit(url).hint_text("mail.example.com"));
        user_agent_field(ui, t, w, &mut f.user_agent);
        checking::under(ui, t, &said, Field::Incoming);
    } else {
        if let Some((host, port, security)) = f.pop.as_mut() {
            server_row(ui, w, Server::Pop, "edit-", host, port, security, !s.org.require_encryption);
            checking::under(ui, t, &said, Field::Incoming);
            if !f.oauth {
                f.sign_in.incoming_ui(ui);
            }
        } else {
            let mut kind = if f.jmap { AccountKind::Jmap } else { AccountKind::Imap };
            super::adding::kind_choice(ui, "edit-account-kind", &mut kind, &[AccountKind::Imap, AccountKind::Jmap]);
            f.jmap = kind == AccountKind::Jmap;
            ui.add_space(8.0);
            if f.jmap {
                field_label(ui, "JMAP session address");
                ui.add_sized(
                    [w, crate::sizes::CONTROL_H],
                    crate::widgets::line_edit(&mut f.jmap_url).hint_text("https://api.example.com/jmap/session"),
                );
                checking::under(ui, t, &said, Field::Incoming);
            } else {
                server_row(ui, w, Server::Imap, "edit-", &mut f.imap_host, &mut f.imap_port, &mut f.imap_security, !s.org.require_encryption);
                checking::under(ui, t, &said, Field::Incoming);
                if !f.oauth {
                    f.sign_in.incoming_ui(ui);
                }
                root_folder_field(ui, t, w, &mut f.root_folder);
            }
        }
        // POP and IMAP send over SMTP.
        if f.pop.is_some() || !f.jmap {
            ui.add_space(10.0);
            server_row(ui, w, Server::Smtp, "edit-", &mut f.smtp_host, &mut f.smtp_port, &mut f.smtp_security, !s.org.require_encryption);
            checking::under(ui, t, &said, Field::Outgoing);
            // Signed in through the browser: no password to sign in with, nor a user name of its
            // own for the outgoing server.
            if !f.oauth {
                f.sign_in.outgoing_ui(ui);
                if f.sign_in.outgoing != mailcraft_engine::model::SignInMethod::None {
                    f.smtp_sign_in.ui(ui, w);
                    checking::under(ui, t, &said, Field::SmtpPassword);
                }
            }
            let incoming = f.pop.as_ref().map_or(f.imap_security, |(_, _, security)| *security);
            clear_text_warning(ui, t, incoming, f.smtp_security);
        }
        // As when it was added: in a part of its own, closed, saying what it's set to.
        if f.pop.is_some() {
            ui.add_space(6.0);
            f.pop_keep.ui(ui, t);
        }
    }
    if f.pop.is_none() {
        online_only(ui, t, &mut f.online_only);
    }
    // Certificates trusted besides the usual authorities: for its own mail servers alone.
    if f.ews.is_none()
        && (f.pop.is_some()
            || !f.jmap
            || s.account(&f.account).is_some_and(|a| a.config.dav.is_some() || !a.config.trusted_dav_certificates.is_empty()))
    {
        super::super::trust::trusted_rows(ui, s, t, &f.account, acts);
    }
    if let Some(e) = &f.error {
        ui.add_space(6.0);
        crate::dialogs::field_error(ui, t, e);
    }
    // A server's own certificate, asked about here: trusted, the settings are checked again. One
    // made out to other names: the mail service's own servers it's for put in, and checked.
    if let Some(shown) = &said.certificate {
        let found = checking::found_for(s, shown);
        let to = |k: fn(&ProviderServers) -> Option<&ServerConfig>| found.and_then(k);
        let pop = f.pop.as_ref().map_or("", |(h, _, _)| h.as_str());
        let named = [(f.imap_host.as_str(), to(|p| p.imap.as_ref())), (pop, to(|p| p.pop.as_ref())), (f.smtp_host.as_str(), to(|p| p.smtp.as_ref()))];
        let servers = if f.jmap || f.ews.is_some() { Vec::new() } else { checking::instead(&named, &shown.host) };
        match checking::certificate(ui, s, t, shown, &servers) {
            checking::Chosen::Trust => {
                f.check.trusted.push(shown.fingerprint.clone());
                if let Some(p) = f.check.checked_params() {
                    f.check.ask(s, p, acts);
                }
            }
            checking::Chosen::UseServers => {
                let mut servers = vec![
                    ((&mut f.imap_host, &mut f.imap_port, &mut f.imap_security), to(|p| p.imap.as_ref())),
                    ((&mut f.smtp_host, &mut f.smtp_port, &mut f.smtp_security), to(|p| p.smtp.as_ref())),
                ];
                if let Some((h, port, security)) = f.pop.as_mut() {
                    servers.push(((h, port, security), to(|p| p.pop.as_ref())));
                }
                checking::use_servers(servers, &shown.host);
                f.check.ask(s, f.params(), acts);
            }
            checking::Chosen::Nothing => {}
        }
    }
    let running = f.check.running(s);
    let anyway = (said.anyway && !running).then_some("Save anyway");
    let (ok, save_anyway, cancel) = buttons_also(ui, t, "Save", !running, anyway, running.then_some(checking::RUNNING));
    if ok {
        f.error = None;
        // What signs in unchanged (its name, a folder, how long POP keeps mail), or signing in
        // through the browser: saved as it is. Otherwise checked first, and saved once it passes.
        if f.oauth || sign_in_part(&f.server_params()) == sign_in_part(&f.original) {
            acts.push(Action::Submit("account.update", f.params()));
        } else {
            f.check.ask(s, f.params(), acts);
        }
    }
    if save_anyway && let Some(p) = f.check.checked_params() {
        f.error = None;
        acts.push(Action::Submit("account.update", p));
    }
    !cancel
}

/// What of an account's server settings decides how it signs in: its params less what doesn't
/// (its name, its root folder, how long POP keeps mail).
fn sign_in_part(params: &serde_json::Value) -> serde_json::Value {
    let mut p = params.clone();
    if let Some(o) = p.as_object_mut() {
        for key in ["name", "rootFolder", "popDelete", "popKeepDays", "popDeleteWithTrash"] {
            o.remove(key);
        }
    }
    p
}
