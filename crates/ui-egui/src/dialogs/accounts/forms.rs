//! The account forms: what the add-account and server-settings dialogs hold, and the command
//! params each gives.

use super::*;

#[derive(Clone, Debug, Default)]
pub struct AccountForm {
    pub email: String,
    pub name: String,
    pub password: String,
    pub advanced: bool,
    /// Server fields follow the address until the user edits them.
    pub servers_edited: bool,
    pub username: String,
    pub imap_host: String,
    pub imap_port: String,
    pub imap_security: Security,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_security: Security,
    /// The outgoing server's own user name and password.
    pub smtp_sign_in: SmtpSignIn,
    /// How each server is signed in to (issue #123).
    pub sign_in: SignInMethods,
    /// The kind of mail server: each kind uses its own fields below.
    pub kind: AccountKind,
    /// JMAP: its session address.
    pub jmap_url: String,
    /// EWS: the Exchange server's address or name (empty: Autodiscover finds it).
    pub ews_url: String,
    /// The User-Agent EWS requests name (issue #9); empty for MailCraft's.
    pub user_agent: String,
    /// POP: its POP3 server (mail is sent over SMTP).
    pub pop_host: String,
    pub pop_port: String,
    pub pop_security: Security,
    /// POP: when the server's copy of downloaded mail goes.
    pub pop_keep: PopKeep,
    /// POP: an existing data file (Outlook's `.pst` or MailCraft's own `.mailcraft`) whose mail comes in first.
    pub pst: String,
    /// Its part of the form opened.
    pub pst_open: bool,
    /// Keep none of its mail on this computer (issue #4; not for POP). Until it's chosen, as
    /// MailCraft runs: on when portable.
    pub online_only: Option<bool>,
    pub error: Option<String>,
    /// The address whose looked-up settings are filled in, and where they came from.
    pub found_for: Option<String>,
    pub found_source: Option<String>,
    /// Calendars and contacts only, with no email (issue #61), at this CalDAV and CardDAV server.
    /// Not a kind of its own: it's a dialog of its own, and unticked it gives back the kind
    /// chosen before.
    pub calendar_only: bool,
    pub dav_url: String,
    /// Nextcloud All-in-One: include IMAP/SMTP mail alongside CalDAV/CardDAV.
    pub nc_mail: bool,
    /// Nextcloud All-in-One: skip calendar/tasks or contacts when unchecked.
    pub nc_skip_calendar: bool,
    pub nc_skip_contacts: bool,
    /// Nextcloud All-in-One: separate IMAP/SMTP username & password from Nextcloud.
    pub nc_separate_mail_creds: bool,
    pub nc_mail_username: String,
    pub nc_mail_password: String,
    /// Google Calendar & Contacts only (no Gmail scope).
    pub google_pim_only: bool,
    /// Google service toggles (Mail defaults off for PIM-only; Calendar & Contacts default on).
    pub google_mail: bool,
    pub google_skip_calendar: bool,
    pub google_skip_contacts: bool,
    /// Whether the Advanced Google Client ID section is expanded when a built-in ID exists.
    pub google_client_id_open: bool,
    /// Optional user-supplied Google OAuth client id for PIM-only accounts.
    pub google_client_id: String,
    /// The calendar and contacts servers the provider's settings named (issue #176), sent with
    /// an IMAP or POP account.
    pub found_caldav: String,
    pub found_carddav: String,
    /// Its settings checked before it's added (Connect).
    pub check: Check,
    /// It was opened: the account the person's organisation presets is put in then, once.
    pub opened: bool,
    /// The organisation preset the account (issue #478): its password is what's left to give,
    /// and is typed first.
    pub preset: bool,
    pub password_first: bool,
    /// Its kind of server is the one the organisation names for the address, not picked.
    pub kind_given: bool,
}

/// The kind of mail server an account added here works with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountKind {
    /// IMAP for incoming mail, SMTP for sending.
    #[default]
    Imap,
    /// POP3 downloads mail into folders on this computer; SMTP sends.
    Pop,
    /// JMAP, through its session address.
    Jmap,
    /// Exchange Online through Microsoft Graph (signs in with Microsoft in the browser).
    Graph,
    /// An organisation's own Exchange server through EWS.
    Ews,
}

impl AccountKind {
    /// An incoming server (IMAP or POP) with SMTP for sending.
    pub(super) fn imap_or_pop(self) -> bool {
        matches!(self, AccountKind::Imap | AccountKind::Pop)
    }
}

/// The outgoing server's own sign-in, as Outlook's "Log on using" for SMTP: for servers whose
/// user name and password aren't the incoming server's (issue #3).
#[derive(Clone, Debug, Default)]
pub struct SmtpSignIn {
    pub own: bool,
    pub username: String,
    pub password: String,
    /// Its password is kept already (an account being changed): left empty, it stays.
    pub kept: bool,
}

impl SmtpSignIn {
    pub(crate) fn of(c: &AccountConfig) -> SmtpSignIn {
        SmtpSignIn {
            own: c.smtp_username.is_some(),
            username: c.smtp_username.clone().unwrap_or_default(),
            password: String::new(),
            kept: c.smtp_username.is_some(),
        }
    }

    /// `smtpUsername` (null: the incoming server's sign-in) and `smtpPassword`.
    pub(crate) fn params(&self, p: &mut serde_json::Value) {
        if self.own {
            p["smtpUsername"] = json!(self.username.trim());
            if !self.password.is_empty() {
                p["smtpPassword"] = json!(self.password);
            }
        } else {
            p["smtpUsername"] = serde_json::Value::Null;
        }
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui, w: f32) {
        widgets::checkbox_wrapped(ui, &mut self.own, tl!("The outgoing server has its own user name and password"));
        if self.own {
            super::indented(ui, |ui| {
                let w = (w - 22.0).max(120.0);
                super::field_label(ui, "Outgoing server's user name");
                ui.add_sized([w, crate::sizes::CONTROL_H], crate::widgets::line_edit(&mut self.username));
                ui.add_space(6.0);
                super::field_label(ui, "Outgoing server's password");
                let hint = if self.kept { tl!("Saved: type to replace it") } else { "" };
                ui.allocate_ui(vec2(w, crate::sizes::CONTROL_H), |ui| widgets::password_field(ui, &mut self.password, hint));
            });
        }
    }
}

/// How the incoming and outgoing servers are signed in to with the password (issue #123), as
/// Outlook's Secure Password Authentication and "My outgoing server requires authentication"
/// choose it: left to MailCraft, the password, NTLM, or, for the outgoing server, no sign-in.
#[derive(Clone, Copy, Debug, Default)]
pub struct SignInMethods {
    pub incoming: SignInMethod,
    pub outgoing: SignInMethod,
}

impl SignInMethods {
    pub(crate) fn of(c: &AccountConfig) -> SignInMethods {
        SignInMethods { incoming: c.sign_in, outgoing: c.smtp_sign_in }
    }

    /// `signIn` and `smtpSignIn`.
    pub(crate) fn params(&self, p: &mut serde_json::Value) {
        p["signIn"] = json!(self.incoming.code());
        p["smtpSignIn"] = json!(self.outgoing.code());
    }

    /// Under the incoming server's row: how it's signed in to.
    pub(crate) fn incoming_ui(&mut self, ui: &mut Ui) {
        method_row(ui, "sign-in-incoming", &mut self.incoming, false);
    }

    /// Under the outgoing server's row: how it's signed in to, or that it isn't.
    pub(crate) fn outgoing_ui(&mut self, ui: &mut Ui) {
        method_row(ui, "sign-in-outgoing", &mut self.outgoing, true);
    }
}

/// "Sign in with" and a server's sign-in method; `none` offers No sign-in (the outgoing
/// server's alone).
fn method_row(ui: &mut Ui, id: &str, v: &mut SignInMethod, none: bool) {
    ui.horizontal(|ui| {
        let l = ui.label(RichText::new(tl!("Sign in with")).small());
        method_combo(ui, id, v, none, l.id);
    });
}

/// A sign-in method by its name, as the account's form and an agent's question say it.
pub(crate) fn sign_in_method_name(m: SignInMethod) -> &'static str {
    match m {
        SignInMethod::Automatic => tl!("Automatic"),
        SignInMethod::Password => tl!("Password"),
        SignInMethod::Ntlm => tl!("NTLM (Secure Password Authentication)"),
        SignInMethod::None => tl!("No sign-in"),
    }
}

/// The sign-in methods, named by the label beside them (`label`).
fn method_combo(ui: &mut Ui, id: &str, v: &mut SignInMethod, none: bool, label: egui::Id) {
    let name = sign_in_method_name;
    let mut methods = vec![SignInMethod::Automatic, SignInMethod::Password, SignInMethod::Ntlm];
    if none {
        methods.push(SignInMethod::None);
    }
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(name(*v))
        .show_choices(ui, |ui| {
            for m in methods.iter().copied() {
                ui.selectable_value(v, m, name(m));
            }
        })
        .response
        .labelled_by(label);
    crate::drop_down::keys(ui, &r, v, &methods);
}

/// When a POP server's copy of downloaded mail goes: kept (for so many days, or until it's deleted
/// here for good), or removed at once.
#[derive(Clone, Debug)]
pub struct PopKeep {
    pub keep: bool,
    pub for_days: bool,
    pub days: String,
    pub until_deleted: bool,
    /// Its part of the form opened (closed, a line says what it's set to).
    pub open: bool,
}

impl Default for PopKeep {
    /// A copy stays on the server for 14 days.
    fn default() -> Self {
        PopKeep { keep: true, for_days: true, days: "14".into(), until_deleted: false, open: false }
    }
}

impl PopKeep {
    pub(crate) fn of(c: &AccountConfig) -> PopKeep {
        PopKeep {
            keep: !c.pop_delete,
            for_days: c.pop_keep_days.is_some(),
            days: c.pop_keep_days.unwrap_or(14).to_string(),
            until_deleted: c.pop_delete_with_trash,
            open: false,
        }
    }

    /// For how many days a copy is kept (14 when what's typed isn't a number of days).
    fn days(&self) -> u32 {
        self.days.trim().parse::<u32>().ok().filter(|d| *d > 0).unwrap_or(14)
    }

    /// `popDelete`, `popKeepDays` (0: for good) and `popDeleteWithTrash`.
    pub(crate) fn params(&self, p: &mut serde_json::Value) {
        let days = if self.keep && self.for_days { self.days() } else { 0 };
        p["popDelete"] = json!(!self.keep);
        p["popKeepDays"] = json!(days);
        p["popDeleteWithTrash"] = json!(self.keep && self.until_deleted);
    }

    /// What's chosen, in brief, for when its part of the form is closed.
    fn summary(&self) -> String {
        match (self.keep, self.for_days, self.until_deleted) {
            (false, _, _) => tl!("None: mail is removed from the server once downloaded").to_string(),
            (true, true, false) if self.days() == 1 => tl!("Kept for 1 day").to_string(),
            (true, true, true) if self.days() == 1 => tl!("Kept for 1 day, or until deleted from Deleted Items").to_string(),
            (true, true, false) => tf!("Kept for {n} days", n = self.days()),
            (true, true, true) => tf!("Kept for {n} days, or until deleted from Deleted Items", n = self.days()),
            (true, false, true) => tl!("Kept until deleted from Deleted Items").to_string(),
            (true, false, false) => tl!("Kept for good").to_string(),
        }
    }

    /// A part of its own, closed at first: most leave it as it is.
    pub(crate) fn ui(&mut self, ui: &mut Ui, t: &Tokens) {
        let summary = self.summary();
        disclosure(ui, t, &mut self.open, "A copy on the server", Some(&summary));
        if !self.open {
            return;
        }
        indented(ui, |ui| self.choices(ui));
    }

    fn choices(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.keep, tl!("Keep a copy of downloaded mail on the server"));
        ui.add_enabled_ui(self.keep, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.checkbox(&mut self.for_days, tl!("Remove it from the server after"));
                ui.add_enabled(self.for_days, crate::widgets::line_edit(&mut self.days).desired_width(36.0).align(egui::Align2::CENTER_CENTER));
                ui.label(tl!("days"));
            });
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.checkbox(&mut self.until_deleted, tl!("Remove it from the server once it's deleted from Deleted Items"));
            });
        });
    }
}

impl AccountForm {
    /// The person's own account as their organisation presets it (issue #478), when there's one
    /// and nothing is typed yet.
    pub(crate) fn take_preset(&mut self, s: &Session) {
        // Not in the browser, where nobody is signed in to the computer for it to be theirs.
        if s.jmap_only || std::mem::replace(&mut self.opened, true) || !self.email.is_empty() || self.calendar_only {
            return;
        }
        let Some(p) = s.preset_account() else { return };
        self.email.clone_from(&p.address);
        self.name = p.name.clone().unwrap_or_default();
        (self.preset, self.password_first) = (true, true);
        self.guess();
        if let Some(c) = s.org_account_config(&self.email) {
            self.take_kind(&c);
        }
    }

    /// The kind of server the organisation names for the address, where it isn't IMAP's.
    pub(crate) fn take_kind(&mut self, c: &AccountConfig) {
        if let Some(url) = &c.ews {
            (self.kind, self.ews_url) = (AccountKind::Ews, url.clone());
        } else if let Some(url) = &c.jmap {
            (self.kind, self.jmap_url) = (AccountKind::Jmap, url.clone());
        } else if c.graph.is_some() {
            self.kind = AccountKind::Graph;
        } else {
            return;
        }
        self.kind_given = true;
    }

    /// Another address typed: what the organisation gave for the one before isn't this one's.
    pub(crate) fn address_changed(&mut self) {
        self.preset = false;
        if std::mem::take(&mut self.kind_given) {
            self.kind = AccountKind::default();
            self.ews_url.clear();
            self.jmap_url.clear();
        }
    }

    pub(crate) fn guess(&mut self) {
        let g = AccountConfig::guess(&self.email);
        self.imap_host = g.imap.host;
        self.imap_port = g.imap.port.to_string();
        self.imap_security = g.imap.security;
        self.smtp_host = g.smtp.host;
        self.smtp_port = g.smtp.port.to_string();
        self.smtp_security = g.smtp.security;
        self.guess_pop();
    }

    /// The POP server named after the IMAP one (pop.example.com for imap.example.com).
    pub(crate) fn guess_pop(&mut self) {
        self.pop_host = match self.imap_host.strip_prefix("imap.") {
            Some(rest) => format!("pop.{rest}"),
            None => self.imap_host.clone(),
        };
        self.pop_port = "995".into();
        self.pop_security = Security::Tls;
    }

    pub(crate) fn params(&self) -> serde_json::Value {
        let mut p = self.server_params();
        if self.online_only == Some(true) && self.kind != AccountKind::Pop {
            p["onlineOnly"] = json!(true);
        }
        p
    }

    pub(crate) fn server_params(&self) -> serde_json::Value {
        let port = |s: &str| s.trim().parse::<u64>().unwrap_or(0);
        let mut p = json!({"email": self.email.trim(), "name": self.name.trim()});
        // Microsoft Graph signs in with Microsoft in the browser: no password, no user name.
        if self.kind != AccountKind::Graph {
            p["password"] = json!(self.password);
            p["username"] = json!(if self.username.trim().is_empty() { self.email.trim() } else { self.username.trim() });
        }
        match self.kind {
            AccountKind::Graph => p["graph"] = json!(true),
            AccountKind::Ews => {
                // No server named: Autodiscover finds it.
                p["ews"] = if self.ews_url.trim().is_empty() { json!(true) } else { json!(self.ews_url.trim()) };
                p["userAgent"] = json!(self.user_agent.trim());
            }
            AccountKind::Jmap => p["jmap"] = json!(self.jmap_url.trim()),
            AccountKind::Pop => {
                p["pop"] = json!(true);
                p["popHost"] = json!(self.pop_host.trim());
                p["popPort"] = json!(port(&self.pop_port));
                p["popSecurity"] = json!(self.pop_security.code());
                self.pop_keep.params(&mut p);
                if !self.pst.trim().is_empty() {
                    p["pst"] = json!(self.pst.trim());
                }
            }
            AccountKind::Imap => {
                p["imapHost"] = json!(self.imap_host.trim());
                p["imapPort"] = json!(port(&self.imap_port));
                p["imapSecurity"] = json!(self.imap_security.code());
            }
        }
        if self.kind.imap_or_pop() {
            p["smtpHost"] = json!(self.smtp_host.trim());
            p["smtpPort"] = json!(port(&self.smtp_port));
            p["smtpSecurity"] = json!(self.smtp_security.code());
            self.smtp_sign_in.params(&mut p);
            self.sign_in.params(&mut p);
            if !self.found_caldav.is_empty() || !self.found_carddav.is_empty() {
                p["caldav"] = json!(self.found_caldav);
                p["carddav"] = json!(self.found_carddav);
            }
        }
        p
    }
}

/// The server settings of an existing account.
#[derive(Clone, Debug, Default)]
pub struct EditForm {
    pub account: String,
    pub email: String,
    pub name: String,
    pub username: String,
    pub jmap: bool,
    pub jmap_url: String,
    /// An Exchange server's EWS address (EWS accounts only).
    pub ews: Option<String>,
    /// The User-Agent its EWS requests name (issue #9); empty for MailCraft's.
    pub user_agent: String,
    /// A POP account's POP3 server (host, port, security).
    pub pop: Option<(String, String, Security)>,
    /// POP: when the server's copy of downloaded mail goes.
    pub pop_keep: PopKeep,
    pub imap_host: String,
    pub imap_port: String,
    pub imap_security: Security,
    /// The folder the IMAP server keeps the others in (issue #353, Outlook's Root folder path);
    /// empty: INBOX when every folder is under it.
    pub root_folder: String,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_security: Security,
    /// The outgoing server's own user name and password.
    pub smtp_sign_in: SmtpSignIn,
    /// How each server is signed in to (issue #123); not for an account signing in through the
    /// browser (`oauth`), which has no password to sign in with.
    pub sign_in: SignInMethods,
    pub oauth: bool,
    /// Keep none of its mail on this computer (issue #4; not for POP).
    pub online_only: bool,
    pub error: Option<String>,
    /// Changed servers checked before they're saved (Save), and what they were when it opened.
    pub check: Check,
    pub original: serde_json::Value,
}

impl EditForm {
    /// Whether the account's address can be changed here: an IMAP or POP account's, signing in
    /// with a password (the others' is the one they sign in as).
    pub(crate) fn address_editable(&self) -> bool {
        self.ews.is_none() && !self.jmap && !self.oauth
    }

    pub(crate) fn params(&self) -> serde_json::Value {
        let mut p = self.server_params();
        if self.address_editable() {
            p["email"] = json!(self.email.trim());
        }
        if self.pop.is_none() {
            p["onlineOnly"] = json!(self.online_only);
        }
        p
    }

    pub(crate) fn server_params(&self) -> serde_json::Value {
        let port = |s: &str| s.trim().parse::<u64>().unwrap_or(0);
        if let Some(u) = &self.ews {
            return json!({
                "account": self.account,
                "name": self.name.trim(),
                "username": self.username.trim(),
                "ews": u.trim(),
                "userAgent": self.user_agent.trim(),
            });
        }
        if self.jmap {
            return json!({"account": self.account, "name": self.name.trim(), "username": self.username.trim(), "jmap": self.jmap_url.trim()});
        }
        if let Some((host, p, security)) = &self.pop {
            let mut v = json!({
                "account": self.account,
                "name": self.name.trim(),
                "username": self.username.trim(),
                "popHost": host.trim(),
                "popPort": port(p),
                "popSecurity": security.code(),
                "smtpHost": self.smtp_host.trim(),
                "smtpPort": port(&self.smtp_port),
                "smtpSecurity": self.smtp_security.code(),
            });
            self.pop_keep.params(&mut v);
            self.smtp_sign_in.params(&mut v);
            if !self.oauth {
                self.sign_in.params(&mut v);
            }
            return v;
        }
        let mut v = json!({
            "account": self.account,
            "name": self.name.trim(),
            "username": self.username.trim(),
            "jmap": null,
            "imapHost": self.imap_host.trim(),
            "imapPort": port(&self.imap_port),
            "imapSecurity": self.imap_security.code(),
            "rootFolder": self.root_folder.trim(),
            "smtpHost": self.smtp_host.trim(),
            "smtpPort": port(&self.smtp_port),
            "smtpSecurity": self.smtp_security.code(),
        });
        self.smtp_sign_in.params(&mut v);
        if !self.oauth {
            self.sign_in.params(&mut v);
        }
        v
    }
}
