//! An LDAP directory people are looked up in (issue #536), added or changed: its server, where in
//! it people are searched for and which of them, the sign-in it asks for, and the other servers
//! it's kept on. Test tries it as it's filled in; Save tries it first too, where what it connects
//! with changed, and each failure is said under its field. Of one the organisation gave, only
//! the sign-in is the user's to fill in.

use super::*;
use mailcraft_engine::LdapCheck;
use mailcraft_engine::model::{Checked, CheckedAt, LdapCertificate, LdapDirectory, LdapFilter, LdapSignIn, ServerConfig};

mod certificate;
mod others;

use certificate::Choosing;

/// What the dialog holds while it's open.
#[derive(Clone, Debug, Default)]
pub struct LdapForm {
    /// The directory changed; `None`: a new one.
    pub directory: Option<LdapDirectory>,
    pub name: String,
    pub host: String,
    pub port: String,
    pub security: Security,
    pub base: String,
    /// Which of its people are found, as typed.
    pub filter: String,
    /// How it's signed in to; `None`: it isn't.
    pub sign_in: Option<LdapSignIn>,
    pub user: String,
    pub password: String,
    pub certificate: Option<LdapCertificate>,
    choosing: Choosing,
    /// The other servers it named, each with whether it's asked too.
    pub(crate) others: Vec<(ServerConfig, bool)>,
    /// The server that named them.
    others_of: String,
    /// A portable copy keeps the password on this computer; `None`: as it does now (what it does
    /// is only known once its keychain was asked).
    remember: Option<bool>,
    pub error: Option<String>,
    /// The check asked for.
    asked: Option<Asked>,
}

/// A check of what was filled in.
#[derive(Clone, Debug)]
struct Asked {
    /// Its number, once it's under way.
    check: Option<u64>,
    /// What it checks. Changed since, its answer says nothing of what's in the window.
    params: serde_json::Value,
    /// Saved once it passes.
    save: bool,
    /// Its answer was acted on.
    done: bool,
}

impl LdapForm {
    /// The dialog for `d`, or a new directory.
    pub fn of(d: Option<&LdapDirectory>) -> LdapForm {
        let Some(d) = d else { return LdapForm { port: LdapDirectory::port_for(Security::Tls).to_string(), ..Default::default() } };
        LdapForm {
            directory: Some(d.clone()),
            // One named after its server has no name of its own to show.
            name: if d.name == d.server.host { String::new() } else { d.name.clone() },
            host: d.server.host.clone(),
            port: d.server.port.to_string(),
            security: d.server.security,
            base: d.base.clone(),
            filter: d.filter.clone(),
            sign_in: (!d.anonymous()).then_some(d.sign_in),
            user: d.user.clone(),
            certificate: d.certificate.clone(),
            others_of: d.server.host.to_ascii_lowercase(),
            others: d.others.iter().map(|o| (o.clone(), true)).collect(),
            ..Default::default()
        }
    }

    /// The directory as it's filled in (its id aside).
    fn filled(&self) -> LdapDirectory {
        let mut d = self.directory.clone().unwrap_or_default();
        d.name = self.name.trim().to_string();
        d.server.host = self.host.trim().to_string();
        d.server.port = self.port.trim().parse().unwrap_or(0);
        d.server.security = self.security;
        d.base = self.base.trim().to_string();
        d.filter = self.filter.trim().to_string();
        d.sign_in = self.sign_in.unwrap_or_default();
        let named = matches!(self.sign_in, Some(LdapSignIn::Password | LdapSignIn::Domain));
        d.user = if named { self.user.trim().to_string() } else { String::new() };
        d.certificate = self.certificate.clone().filter(|_| self.sign_in == Some(LdapSignIn::Certificate));
        d.others = self.others.iter().filter(|(o, on)| *on && self.reaches(o)).map(|(o, _)| o.clone()).collect();
        d
    }

    /// `ldap.add`'s and `ldap.check`'s params, and `ldap.update`'s for one there already.
    pub(crate) fn params(&self) -> serde_json::Value {
        let d = self.filled();
        let mut p = json!({
            "name": d.name,
            "host": d.server.host,
            "port": d.server.port,
            "security": d.server.security.code(),
            "base": d.base,
            "user": d.user,
            "filter": d.filter,
            "signIn": d.sign_in.code(),
            "others": d.others,
        });
        if let Some(c) = &d.certificate {
            p["certificate"] = json!(c.fingerprint);
        }
        if let Some(old) = &self.directory {
            p["directory"] = json!(old.id);
        }
        // Not trimmed: a password is what's typed.
        if matches!(self.sign_in, Some(LdapSignIn::Password | LdapSignIn::Domain)) && !self.password.is_empty() {
            p["password"] = json!(self.password);
        }
        if let Some(on) = self.remember.filter(|_| self.sign_in.is_some()) {
            p["remember"] = json!(on);
        }
        p
    }

    /// Whether another server is asked as the directory is reached now: never without encryption
    /// where the directory itself has it.
    fn reaches(&self, o: &ServerConfig) -> bool {
        o.security != Security::None || self.security == Security::None
    }

    /// The command that saves it.
    fn save(&self) -> &'static str {
        if self.directory.is_some() { "ldap.update" } else { "ldap.add" }
    }

    /// Nothing it connects with changed (its name alone, at most).
    fn connects_as_before(&self) -> bool {
        let d = self.filled();
        self.password.is_empty() && self.directory.as_ref().is_some_and(|old| LdapDirectory { name: old.name.clone(), ..d } == *old)
    }

    fn check(&mut self, save: bool, acts: &mut Vec<Action>) {
        self.error = None;
        let params = self.params();
        self.asked = Some(Asked { check: None, params: params.clone(), save, done: false });
        acts.push(Action::Submit("ldap.check", params));
    }

    /// The command refused what was filled in: nothing is being checked.
    pub(crate) fn refused(&mut self, e: String) {
        self.error = Some(e);
        self.asked = None;
    }

    /// The check asked for is under way, as number `check`.
    pub(crate) fn checking(&mut self, check: Option<u64>) {
        if let Some(a) = &mut self.asked {
            a.check = check;
        }
    }

    /// The form's own check, once it's answered. One that's no longer about what is filled in, or
    /// that another took the place of (an agent's), is forgotten.
    fn answered(&mut self, s: &Session) -> Option<LdapCheck> {
        let a = self.asked.as_ref()?;
        let check = a.check?;
        let latest = s.ldap_check().filter(|c| c.check == check);
        if latest.is_none() || a.params != self.params() {
            self.asked = None;
            return None;
        }
        latest.filter(|c| c.result.is_some()).cloned()
    }

    /// Why it can't be tested or saved yet, under the server and under the sign-in.
    fn wanting(&self, s: &Session) -> (Option<&'static str>, Option<&'static str>) {
        let d = self.filled();
        let port = (d.server.port == 0).then_some("Give a port from 1 to 65535");
        let sign_in = match self.sign_in {
            None => None,
            Some(LdapSignIn::Certificate) if d.server.security == Security::None => Some(mailcraft_engine::LDAP_CERTIFICATE_ENCRYPTED),
            Some(LdapSignIn::Certificate) => {
                let ready = d.certificate.is_some() && (s.ldap_chosen() == d.certificate.as_ref() || !s.ldap_needs_password(&d));
                (!ready).then_some(mailcraft_engine::LDAP_CERTIFICATE_NEEDED)
            }
            Some(LdapSignIn::Password) if d.user.is_empty() => Some(mailcraft_engine::LDAP_NAME_NEEDED),
            Some(LdapSignIn::Domain) if d.user.is_empty() => Some(mailcraft_engine::LDAP_USER_NEEDED),
            Some(_) => (self.password.is_empty() && s.ldap_needs_password(&d)).then_some(mailcraft_engine::LDAP_PASSWORD_NEEDED),
        };
        (port, sign_in)
    }

    /// Why the filter can't be read, once there's one.
    fn filter_refused(&self) -> Option<String> {
        let filter = self.filter.trim();
        if filter.is_empty() { None } else { LdapFilter::parse(filter).err().map(|e| e.to_string()) }
    }
}

/// A field's name over it: what the field is `labelled_by`.
fn named(ui: &mut Ui, name: &str) -> egui::Id {
    ui.scope(|ui| crate::dialogs::label_over(ui, &Tokens::of(ui), name)).inner
}

/// What a field still needs, in the words of its other notes.
fn needed(ui: &mut Ui, t: &Tokens, what: Option<&str>) {
    if let Some(what) = what {
        about(ui, t, &crate::dialogs::frame::sentence(what));
    }
}

/// The server, where in it people are looked for, and which of them.
#[allow(clippy::too_many_arguments)]
fn where_it_is(
    ui: &mut Ui,
    f: &mut LdapForm,
    s: &Session,
    t: &Tokens,
    port: Option<&str>,
    under: &dyn Fn(&mut Ui, Option<String>),
    failed: &dyn Fn(fn(&CheckedAt) -> bool) -> Option<String>,
) {
    let (w, h) = (ui.available_width(), crate::sizes::CONTROL_H);
    let before = f.security;
    server_row(ui, w, Server::Ldap, "ldap-", &mut f.host, &mut f.port, &mut f.security, !s.org.require_encryption);
    // The usual port goes with the security, unless another was typed.
    if f.security != before && f.port.trim() == LdapDirectory::port_for(before).to_string() {
        f.port = LdapDirectory::port_for(f.security).to_string();
    }
    needed(ui, t, port);
    under(ui, failed(|at| !matches!(at, CheckedAt::Password | CheckedAt::SearchBase)));
    if f.security == Security::None && f.sign_in.is_none() {
        let warning = tl!("Without encryption, others on the network can see whom you look up and change what the directory answers.");
        ui.add(egui::Label::new(RichText::new(warning).color(t.warn).small()).wrap());
    }
    ui.add_space(crate::sizes::GAP_M);

    let label = named(ui, "Search base (optional)");
    ui.add_sized([w, h], crate::widgets::line_edit(&mut f.base).hint_text("ou=people,dc=example,dc=org").char_limit(1_000)).labelled_by(label);
    about(ui, t, tl!("Left empty: where the server says people are"));
    under(ui, failed(|at| matches!(at, CheckedAt::SearchBase)));
    ui.add_space(crate::sizes::GAP_M);

    let label = named(ui, "Search filter (optional)");
    ui.add_sized([w, h], crate::widgets::line_edit(&mut f.filter).hint_text("(department=Sales)").char_limit(1_000)).labelled_by(label);
    match f.filter_refused() {
        Some(e) => crate::dialogs::field_error(ui, t, &e),
        None => about(ui, t, tl!("Only the people it fits are found")),
    }
}

/// How it's signed in to, and what that takes. `given`: the organisation says how, and perhaps who.
fn signing_in(ui: &mut Ui, f: &mut LdapForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>, wanting: Option<&str>, given: bool) {
    let (w, h) = (ui.available_width(), crate::sizes::CONTROL_H);
    if !given {
        named(ui, "Sign-in");
        const HOW: [Option<LdapSignIn>; 4] = [None, Some(LdapSignIn::Password), Some(LdapSignIn::Domain), Some(LdapSignIn::Certificate)];
        let r = egui::ComboBox::from_id_salt("ldap-sign-in")
            .width(w)
            .selected_text(how(f.sign_in))
            .show_choices(ui, |ui| {
                for one in HOW {
                    ui.selectable_value(&mut f.sign_in, one, how(one));
                }
            })
            .response
            .accessible_name(tl!("Sign-in"));
        crate::drop_down::keys(ui, &r, &mut f.sign_in, &HOW);
    }
    let Some(sign_in) = f.sign_in else { return };
    if !given {
        ui.add_space(crate::sizes::GAP_S);
    }
    if sign_in == LdapSignIn::Certificate {
        certificate::draw(ui, f, s, t, acts, wanting);
    } else {
        let theirs = f.directory.as_ref().is_none_or(|d| !given || s.ldap_user_is_theirs(&d.id));
        let (user, password) = if f.user.trim().is_empty() { (wanting, None) } else { (None, wanting) };
        if theirs {
            let label = named(ui, "User name");
            let hint = if sign_in == LdapSignIn::Domain { r"CORP\riley" } else { "uid=riley,ou=people,dc=example,dc=org" };
            ui.add_sized([w, h], crate::widgets::line_edit(&mut f.user).hint_text(hint).char_limit(1_000)).labelled_by(label);
            needed(ui, t, user);
        } else {
            ui.add(egui::Label::new(RichText::new(tf!("Signs in as: {user}", user = f.user)).color(t.text)).wrap());
        }
        ui.add_space(crate::sizes::GAP_S);
        let label = named(ui, "Password");
        let kept = f.directory.is_some() && !s.ldap_needs_password(&f.filled());
        widgets::password_field(ui, &mut f.password, if kept { tl!("Saved: type to replace it") } else { "" }).labelled_by(label);
        needed(ui, t, password);
        if sign_in == LdapSignIn::Domain {
            about(ui, t, tl!("Signed in with Kerberos, or NTLM where there's none: your password itself is never sent."));
        } else {
            clear_text_warning(ui, t, f.security, f.security);
        }
    }
    // A portable copy holds it in memory unless asked to keep it here (issue #260).
    if s.portable {
        ui.add_space(crate::sizes::GAP_S);
        let mut on = f.remember.unwrap_or_else(|| f.directory.as_ref().is_some_and(|d| s.remembered.contains(&d.id)));
        if widgets::checkbox_wrapped(ui, &mut on, tl!("Remember on this computer")).changed() {
            f.remember = Some(on);
        }
        if on {
            about(ui, t, tl!("Kept in this computer's system keychain, not in the MailCraft folder: on another computer, it's asked for again."));
        }
    }
}

fn how(sign_in: Option<LdapSignIn>) -> &'static str {
    match sign_in {
        None => tl!("No sign-in"),
        Some(LdapSignIn::Password) => tl!("User name and password"),
        Some(LdapSignIn::Domain) => tl!("Windows account"),
        Some(LdapSignIn::Certificate) => tl!("Certificate"),
    }
}

pub(crate) fn draw(ui: &mut Ui, f: &mut LdapForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    title(ui, t, if f.directory.is_some() { "Directory settings" } else { "Add a directory" });
    // The organisation's: its server is shown, not changed.
    let given = f.directory.as_ref().is_some_and(|d| s.ldap_is_given(&d.id));
    if given && f.sign_in.is_none() {
        f.sign_in = f.directory.as_ref().map(|d| d.sign_in);
    }
    let answer = f.answered(s);
    // Named for the first time: seen, and allowed or not, before it's saved. (The organisation
    // says which of its own's are asked.)
    if !given
        && others::heard(f, s, answer.as_ref())
        && let Some(a) = &mut f.asked
    {
        a.save = false;
    }
    let result = answer.as_ref().and_then(|c| c.result.as_ref());
    let save_now = result.is_some_and(Checked::passed) && f.asked.as_ref().is_some_and(|a| a.save && !a.done);
    if save_now && let Some(a) = &mut f.asked {
        a.done = true;
        acts.push(Action::Submit(f.save(), f.params()));
    }
    // A server that may only be down for now is saved anyway, if wanted.
    let anyway = result.is_some_and(Checked::may_be_passing) && f.asked.as_ref().is_some_and(|a| a.save);
    let failed = |there: fn(&CheckedAt) -> bool| match result {
        Some(Checked::Failed { error, at, .. }) if there(at) => Some(error.clone()),
        _ => None,
    };
    let under = |ui: &mut Ui, e: Option<String>| {
        if let Some(e) = e {
            ui.add_space(2.0);
            crate::dialogs::field_error(ui, t, &e);
            if anyway {
                checking::why_anyway(ui, t);
            }
        }
    };
    let (port, sign_in) = f.wanting(s);
    about(ui, t, tl!("People in it are found as you address mail, beside your contacts. MailCraft only reads it."));
    ui.add_space(crate::sizes::GAP_M);

    let (w, h) = (ui.available_width(), crate::sizes::CONTROL_H);
    if let Some(d) = f.directory.as_ref().filter(|_| given) {
        ui.label(RichText::new(&d.name).color(t.text));
        about(ui, t, &format!("{} · {}", others::said(&d.server), tl!("Set by your organisation")));
        under(ui, failed(|at| !matches!(at, CheckedAt::Password)));
    } else {
        where_it_is(ui, f, s, t, port, &under, &failed);
    }
    ui.add_space(crate::sizes::GAP_M);
    signing_in(ui, f, s, t, acts, sign_in, given);
    under(ui, failed(|at| matches!(at, CheckedAt::Password)));

    if !given {
        others::draw(ui, f, t);
        ui.add_space(crate::sizes::GAP_M);
        let label = named(ui, "Name (optional)");
        ui.add_sized([w, h], crate::widgets::line_edit(&mut f.name).hint_text(f.host.trim()).char_limit(100)).labelled_by(label);
    }
    if let Some(e) = &f.error {
        ui.add_space(crate::sizes::GAP_S);
        crate::dialogs::field_error(ui, t, e);
    }
    let running = f.asked.is_some() && answer.is_none();
    // Tested, not saved: how it went.
    if let Some(c) = answer.as_ref().filter(|c| c.result.as_ref().is_some_and(Checked::passed)) {
        let said = if c.found {
            tl!("The directory answered, and people were found in it.")
        } else {
            tl!("The directory answered, but no one with an email address was found in it.")
        };
        ui.add_space(crate::sizes::GAP_S);
        ui.add(egui::Label::new(RichText::new(said).color(if c.found { t.dim } else { t.warn }).small()).wrap());
    }

    let ready = !running && !f.host.trim().is_empty() && f.wanting(s) == (None, None) && f.filter_refused().is_none();
    // Tried just now, as it is: saved without another try.
    let tried = result.is_some_and(Checked::passed);
    let (mut test, mut save, mut save_anyway, mut cancel) = (false, false, false, false);
    button_row_from(
        ui,
        |ui| {
            if running {
                ui.spinner();
                ui.label(RichText::new(tl!(checking::RUNNING)).color(t.dim).small());
            } else {
                test = widgets::secondary_button(ui, "Test", t, ready).clicked();
            }
        },
        |ui| {
            cancel = widgets::secondary_button(ui, "Cancel", t, true).clicked();
            save_anyway = anyway && widgets::secondary_button(ui, "Save anyway", t, true).clicked();
            save = widgets::dialog_button(ui, widgets::ButtonKind::Primary, if given { "Sign in" } else { "Save" }, t, ready).clicked();
        },
    );
    save |= ready && enter_pressed(ui) && ui.memory(|m| m.focused().is_none());
    if save && (tried || f.connects_as_before()) {
        acts.push(Action::Submit(f.save(), f.params()));
    } else if save || test {
        f.check(save, acts);
    } else if save_anyway {
        acts.push(Action::Submit(f.save(), f.params()));
    }
    !cancel
}

/// Removing one asks first: its password is forgotten, and Undo couldn't bring that back.
pub(crate) fn remove(ui: &mut Ui, id: &str, name: &str, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_S);
    title(ui, t, "Remove directory?");
    let text = tf!("People in “{name}” are no longer found from MailCraft. Nothing changes in the directory itself.", name = name);
    ui.add(egui::Label::new(RichText::new(text).color(t.dim)).wrap());
    let (ok, cancel) = danger_buttons(ui, t, "Remove", true);
    if ok {
        acts.push(Action::Run("ldap.remove", json!({"directory": id})));
        return false;
    }
    !cancel
}
