//! Passing on a meeting the user is invited to: forwarding it (issue #234: one more guest) or
//! delegating it (issue #254: someone else goes in the user's place). Who to is asked in a box of
//! people that suggests them as a message's To does; a series opened on one occurrence can be
//! passed on for that occurrence alone (issue #234: forwarded, the whole series went).

use super::*;
use crate::look::people_box::{self, PeopleBox};

/// What's done with the meeting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passing {
    Forward,
    Delegate,
}

/// The form asking whom a meeting is passed on to.
#[derive(Clone, Debug)]
pub struct PassForm {
    pub passing: Passing,
    /// Whose copy of the meeting it is, opened from the calendar (issue #469: another of the
    /// user's accounts may organize it); `None`, the open invitation's.
    pub account: Option<String>,
    pub uid: String,
    /// The message with the invitation, where it was opened from its card: it's the one passed on.
    pub message: Option<mailcraft_engine::model::MessageKey>,
    pub summary: String,
    /// Who to, as typed.
    pub to: String,
    pub people: PeopleBox,
    /// The occurrence of a series the meeting's form was open on: it alone may be passed on.
    pub occurrence: Option<i64>,
    /// That occurrence alone, not the series.
    pub only_this: bool,
}

impl PassForm {
    pub fn new(passing: Passing, account: Option<&str>, uid: &str, summary: &str, occurrence: Option<i64>) -> Box<PassForm> {
        Box::new(PassForm {
            passing,
            account: account.map(str::to_string),
            uid: uid.to_string(),
            message: None,
            summary: summary.to_string(),
            to: String::new(),
            people: PeopleBox::default(),
            occurrence,
            only_this: occurrence.is_some(),
        })
    }

    /// Opened from the invitation in message `key`.
    pub fn from_message(mut self: Box<PassForm>, key: &mailcraft_engine::model::MessageKey) -> Box<PassForm> {
        self.message = Some(key.clone());
        self
    }
}

/// A meeting dialog's answer, done on the invitation it was opened from, if it was from one.
pub(super) fn submit_for(message: Option<&mailcraft_engine::model::MessageKey>, id: &'static str, p: Value) -> Action {
    match message {
        Some(key) => Action::SubmitForInvitation(key.clone(), id, p),
        None => Action::Submit(id, p),
    }
}

/// The form; whether it stays open.
pub fn pass(ui: &mut Ui, f: &mut PassForm, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    let delegate = f.passing == Passing::Delegate;
    crate::dialogs::title(ui, t, if delegate { "Delegate meeting" } else { "Forward meeting" });
    ui.add(egui::Label::new(RichText::new(f.summary.as_str()).color(t.dim)).truncate());
    if delegate {
        ui.add(
            egui::Label::new(
                RichText::new(tl!("Someone else goes in your place: they get the invitation to answer, and the organizer is told."))
                    .color(t.dim)
                    .small(),
            )
            .wrap(),
        );
    }
    ui.add_space(6.0);
    let name = tl!(if delegate { "Who goes instead of you" } else { "To" });
    ui.label(name);
    let hint = if delegate { tl!("Name <address>") } else { tl!("Add recipients") };
    people_box::in_dialog(ui, t, "pass", name, &mut f.to, hint, f32::INFINITY, &mut f.people);
    if f.occurrence.is_some() {
        ui.add_space(4.0);
        ui.radio_value(&mut f.only_this, true, tl!("This occurrence"));
        ui.radio_value(&mut f.only_this, false, tl!("The whole series"));
    }
    let (ok, cancel) = crate::dialogs::buttons(ui, t, if delegate { "Delegate" } else { "Forward" }, !f.to.trim().is_empty());
    if ok {
        let mut p = json!({"uid": f.uid, "to": f.to.trim()});
        if let Some(a) = &f.account {
            p["account"] = json!(a);
        }
        if f.only_this {
            p["occurrence"] = json!(f.occurrence);
        }
        acts.push(submit_for(f.message.as_ref(), if delegate { "invite.delegate" } else { "invite.forward" }, p));
    }
    !cancel
}
