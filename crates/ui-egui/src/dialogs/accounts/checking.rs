//! An account's settings checked before it's added (Connect) or its servers are saved (Save):
//! each server signed in to once, then the account added or saved as it was checked. What failed
//! is said under the field it's about, while the window is open: a mistyped server, port,
//! security or password was found only after the account was made, and fixed in Options. A
//! server's own certificate is asked about here; one that may only be down for now can be added
//! (or saved) anyway.

use super::*;
use mailcraft_engine::AccountCheck;
use mailcraft_engine::model::{Checked, CheckedAt, UntrustedCertificate};

/// A form's check: what was checked, the answer acted on, certificates trusted on the way.
#[derive(Clone, Debug, Default)]
pub struct Check {
    /// The session's latest check before this form asked (a check past it is the form's), and
    /// the params checked: what's added or saved once they pass, whatever was typed since.
    asked: Option<(u64, serde_json::Value)>,
    /// The answer already acted on, by its number.
    seen: u64,
    /// The fingerprints of certificates trusted as the settings were checked.
    pub trusted: Vec<String>,
}

/// What a check said, by where: the window says each under its field.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub password: Option<String>,
    pub incoming: Option<String>,
    pub outgoing: Option<String>,
    /// The outgoing server's own password (its own user name signs in to it).
    pub smtp_password: Option<String>,
    pub certificate: Option<UntrustedCertificate>,
    /// What failed may not be the settings (no network, a server down for now).
    pub anyway: bool,
}

/// The fields a check says something under, in the window's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Password,
    Incoming,
    Outgoing,
    SmtpPassword,
}

impl Said {
    /// Something to say about the servers' rows (Server settings opens for it).
    pub fn in_servers(&self) -> bool {
        self.incoming.is_some() || self.outgoing.is_some() || self.smtp_password.is_some()
    }

    /// What's said under `field`.
    pub fn at(&self, field: Field) -> Option<&String> {
        match field {
            Field::Password => self.password.as_ref(),
            Field::Incoming => self.incoming.as_ref(),
            Field::Outgoing => self.outgoing.as_ref(),
            Field::SmtpPassword => self.smtp_password.as_ref(),
        }
    }

    /// The first field something is said under.
    pub fn first(&self) -> Option<Field> {
        [Field::Password, Field::Incoming, Field::Outgoing, Field::SmtpPassword].into_iter().find(|f| self.at(*f).is_some())
    }
}

impl Check {
    /// Check `params` (`account.check`'s, the certificates trusted so far put in).
    pub(crate) fn ask(&mut self, s: &Session, mut params: serde_json::Value, acts: &mut Vec<Action>) {
        if !self.trusted.is_empty() {
            params["trustedCertificates"] = json!(self.trusted);
        }
        self.asked = Some((s.account_check().map_or(0, |c| c.check), params.clone()));
        acts.push(Action::Submit("account.check", params));
    }

    /// The command refused the params (said on the form's error line): nothing is being checked.
    pub(crate) fn refused(&mut self) {
        self.asked = None;
    }

    /// The form's check, when it asked for one.
    fn current<'a>(&self, s: &'a Session) -> Option<&'a AccountCheck> {
        let (after, _) = self.asked.as_ref()?;
        s.account_check().filter(|c| c.check > *after)
    }

    /// Being checked: asked, and not answered yet.
    pub(crate) fn running(&self, s: &Session) -> bool {
        self.asked.is_some() && !self.current(s).is_some_and(AccountCheck::done)
    }

    /// The answer, the first frame it's there (to act on once), with the params it checked.
    pub(crate) fn fresh<'a>(&mut self, s: &'a Session) -> Option<(&'a AccountCheck, serde_json::Value)> {
        let c = self.current(s).filter(|c| c.done() && c.check != self.seen)?;
        self.seen = c.check;
        Some((c, self.asked.as_ref().map(|(_, p)| p.clone()).unwrap_or_default()))
    }

    /// The params checked, to add or save anyway.
    pub(crate) fn checked_params(&self) -> Option<serde_json::Value> {
        self.asked.as_ref().map(|(_, p)| p.clone())
    }

    /// What the form's last answer said, by field (`own_smtp`: the outgoing server has its own
    /// user name and password).
    pub(crate) fn said(&self, s: &Session, own_smtp: bool) -> Said {
        let Some(c) = self.current(s).filter(|c| c.done()) else { return Said::default() };
        let mut said = Said { anyway: c.may_add_anyway(), ..Said::default() };
        for (checked, outgoing) in [(&c.incoming, false), (&c.outgoing, true)] {
            let Some(Checked::Failed { error, at, certificate }) = checked else { continue };
            let slot = match at {
                CheckedAt::Certificate => {
                    if said.certificate.is_none() {
                        said.certificate = certificate.as_deref().cloned();
                    }
                    continue;
                }
                CheckedAt::Password if outgoing && own_smtp => &mut said.smtp_password,
                CheckedAt::Password => &mut said.password,
                _ if outgoing => &mut said.outgoing,
                _ => &mut said.incoming,
            };
            if slot.is_none() {
                *slot = Some(error.clone());
            }
        }
        said
    }
}

/// Where the window is told to scroll to what a check said.
fn scroll_id() -> egui::Id {
    egui::Id::unique("account-check-said")
}

/// A check failed: the window scrolls to the first thing it says. The form scrolls, and what
/// was said under a server's row, or of its certificate, was below the fold, a new button all
/// there was in sight.
pub(crate) fn scroll_to_said(ui: &Ui) {
    ui.data_mut(|d| d.insert_temp(scroll_id(), true));
}

/// Something said at `r`: scrolled to, when it's the first since the answer.
fn shown_at(ui: &Ui, r: egui::Rect) {
    if ui.data_mut(|d| d.remove_temp::<bool>(scroll_id())).unwrap_or(false) {
        ui.scroll_to_rect(r, Some(egui::Align::Center));
    }
}

/// While the servers are tried, what the button row says beside its buttons.
pub(crate) const RUNNING: &str = "Checking the settings…";

/// A failure under its field, when there's one; under the first, why it may be added (or saved)
/// anyway, when it may: the window scrolls there, and the note was out of sight at its end.
pub(crate) fn under(ui: &mut Ui, t: &Tokens, said: &Said, field: Field) {
    let Some(e) = said.at(field) else { return };
    ui.add_space(2.0);
    let r = ui
        .scope(|ui| {
            crate::dialogs::field_error(ui, t, e);
            if said.anyway && said.first() == Some(field) {
                ui.add_space(2.0);
                let note = tl!("A server didn't answer as expected. Check the settings, or go on anyway: MailCraft keeps trying to connect.");
                ui.add(egui::Label::new(RichText::new(note).color(t.dim).small()).wrap());
            }
        })
        .response
        .rect;
    shown_at(ui, r);
}

/// A certificate the check was refused for: what it says of itself, and Trust this certificate
/// (whether it was clicked), where the organisation allows it.
pub(crate) fn certificate(ui: &mut Ui, s: &Session, t: &Tokens, shown: &UntrustedCertificate) -> bool {
    let mut trusted = false;
    ui.add_space(8.0);
    let shown = egui::Frame::new().fill(t.chrome).corner_radius(8).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        super::trust::about(ui, s, t, shown);
        let allowed = !s.org.no_certificate_exceptions;
        ui.add_space(8.0);
        if allowed {
            trusted = widgets::secondary_button(ui, "Trust this certificate", t, true).clicked();
        } else {
            let no = tl!("Your organisation doesn't allow trusting a certificate by hand.");
            ui.add(egui::Label::new(RichText::new(no).color(t.warn).small()).wrap());
        }
    });
    shown_at(ui, shown.response.rect);
    trusted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each failure lands under its field: the outgoing server's own password apart, the first
    /// certificate kept, and a refused password never added anyway.
    #[test]
    fn each_failure_is_said_under_its_field() {
        let mut s = Session::open(None, mailcraft_engine::model::dates::Clock::new(0, 0));
        let mut acts = Vec::new();
        let mut c = Check::default();
        c.ask(&s, json!({"email": "riley@studio.example", "password": "pw"}), &mut acts);
        assert!(matches!(acts.as_slice(), [Action::Submit("account.check", _)]) && c.running(&s));
        let n = s.run("account.check", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["check"].as_u64().unwrap();
        assert!(c.running(&s));
        let failed = |at, error: &str| Checked::Failed { error: error.into(), at, certificate: None };
        s.apply(mailcraft_engine::model::Event::AccountChecked {
            check: n,
            incoming: failed(CheckedAt::Port, "nothing answered"),
            outgoing: failed(CheckedAt::Password, "refused"),
        });
        assert!(!c.running(&s));
        let said = c.said(&s, true);
        assert_eq!(said.incoming.as_deref(), Some("nothing answered"));
        assert_eq!((said.smtp_password.as_deref(), said.password.as_deref()), (Some("refused"), None));
        assert!(said.in_servers() && !said.anyway, "a refused password is never added anyway");
        assert_eq!(c.said(&s, false).password.as_deref(), Some("refused"));
        // Acted on once.
        assert!(c.fresh(&s).is_some() && c.fresh(&s).is_none());
        c.refused();
        assert!(!c.running(&s) && c.said(&s, false) == Said::default());
    }
}
