//! Dialogs: an account's automatic replies.

use super::*;
use mailcraft_engine::model::dates;

pub(super) fn draw(ui: &mut Ui, d: &mut Dialog, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    match d {
        Dialog::Signature(f) => super::writing::signatures::draw(ui, f, s, t, acts),
        Dialog::Vacation(f) => vacation(ui, f, s, t, acts),
        // Every other kind is shown by its own group (`body`).
        _ => true,
    }
}

/// Automatic replies being edited.
#[derive(Clone, Debug, Default)]
pub struct VacationForm {
    pub account: String,
    pub enabled: bool,
    pub subject: String,
    pub text: String,
    /// Only between two days, at these times of day (issue #330; empty: the whole day).
    pub dated: bool,
    pub from: String,
    pub from_time: String,
    pub until: String,
    pub until_time: String,
    /// Exchange keeps a reply for people inside the organisation and one for those outside.
    pub exchange: bool,
    /// Outside gets a reply of its own.
    pub split: bool,
    pub external: String,
    /// Who outside gets one.
    pub outside: Outside,
    /// IMAP (issue #243): the replies shown are another program's filters' (that script's),
    /// changed there; and another program's filters run in place of MailCraft's.
    pub sent_by: Option<String>,
    pub instead: Option<String>,
    /// IMAP (issue #330): another program's filters, run with MailCraft's, send a reply too.
    pub also: Option<String>,
    /// Exchange and JMAP (issue #330): a reply the server keeps formatted, kept so while its
    /// words aren't changed here.
    pub formatted: bool,
    /// IMAP: MailCraft's Sieve script sends them, never to a list or bulk mail (issue #330).
    pub sieve: bool,
    pub error: Option<String>,
}

/// Who outside the organisation gets an automatic reply (Exchange).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outside {
    #[default]
    Anyone,
    /// The user's contacts only.
    Known,
    NoOne,
}

impl Outside {
    /// As the account's replies say it (`Vacation::outside`): `known`, `none`, else (empty or
    /// `all`) anyone.
    pub fn from_code(code: &str) -> Outside {
        match code {
            "known" => Outside::Known,
            "none" => Outside::NoOne,
            _ => Outside::Anyone,
        }
    }

    /// As `account.setVacation` takes it.
    pub fn code(self) -> &'static str {
        match self {
            Outside::Anyone => "all",
            Outside::Known => "known",
            Outside::NoOne => "none",
        }
    }
}

/// One end of the replies as the form shows it: its day (`YYYY-MM-DD`) and time of day on
/// `clock`, from its moment when the server has one, else its day alone. A time at midnight is
/// the whole day: the first's from its start, the last's (the next day's midnight) to its end.
pub(crate) fn shown_end(exact: Option<&str>, day: Option<&str>, end: bool, clock: &dates::Clock) -> (String, String) {
    let Some(t) = exact.and_then(mailcraft_engine::model::job::moment) else { return (day.unwrap_or_default().to_string(), String::new()) };
    let local = clock.local(t);
    if local.rem_euclid(86_400) == 0 {
        let d = local.div_euclid(86_400).saturating_sub(i64::from(end));
        return (dates::day_string(d), String::new());
    }
    let c = dates::civil(t, clock);
    (dates::day_string(clock.local_day(t)), crate::i18n::time_box(c.hour, c.minute, clock.style))
}

/// Whether the replies' last moment (or day) has gone by: the server sends no more, though
/// they're on (issue #330).
pub(crate) fn replies_ended(v: &mailcraft_engine::model::job::Vacation, clock: &dates::Clock) -> bool {
    match (v.ends.as_deref().and_then(mailcraft_engine::model::job::moment), v.until.as_deref()) {
        (Some(t), _) => clock.now >= t,
        (None, Some(d)) => dates::day_string(clock.local_day(clock.now)).as_str() > d,
        (None, None) => false,
    }
}

/// Whether the server is sending these replies now: on, and inside their times (or days).
pub(crate) fn replies_now(v: &mailcraft_engine::model::job::Vacation, clock: &dates::Clock) -> bool {
    let started = match (v.starts.as_deref().and_then(mailcraft_engine::model::job::moment), v.from.as_deref()) {
        (Some(t), _) => clock.now >= t,
        (None, Some(d)) => dates::day_string(clock.local_day(clock.now)).as_str() >= d,
        (None, None) => true,
    };
    v.enabled && started && !replies_ended(v, clock)
}

/// When the replies start and stop, as the window writes a day (`dates::day_short`) or a moment
/// (`dates::when_text`), in the interface's language: a whole day as its day alone.
pub(crate) fn shown_when(v: &mailcraft_engine::model::job::Vacation, clock: &dates::Clock) -> (Option<String>, Option<String>) {
    let one = |exact: Option<&str>, day: Option<&str>, end: bool| {
        if let Some(t) = exact.and_then(mailcraft_engine::model::job::moment) {
            let local = clock.local(t);
            return Some(crate::i18n::date(&if local.rem_euclid(86_400) == 0 {
                dates::day_short(local.div_euclid(86_400).saturating_sub(i64::from(end)), clock)
            } else {
                dates::when_text(t, clock)
            }));
        }
        let d = day?;
        let num = |a: usize, z: usize| d.get(a..z).and_then(|x| x.parse::<u32>().ok());
        let n = dates::days_from_civil(i64::from(num(0, 4)?), num(5, 7)?, num(8, 10)?);
        Some(crate::i18n::date(&dates::day_short(n, clock)))
    };
    (one(v.starts.as_deref(), v.from.as_deref(), false), one(v.ends.as_deref(), v.until.as_deref(), true))
}

impl VacationForm {
    pub(crate) fn params(&self) -> serde_json::Value {
        let day = |d: &str| if self.dated && !d.trim().is_empty() { json!(d.trim()) } else { serde_json::Value::Null };
        let mut p = json!({
            "account": self.account,
            "enabled": self.enabled,
            "subject": self.subject.trim(),
            "text": self.text,
            "from": day(&self.from),
            "until": day(&self.until),
        });
        // The times typed, as the command takes them; empty, the whole day.
        if self.dated {
            p["fromTime"] = json!(crate::pim_dialogs::time_param(&self.from_time));
            p["untilTime"] = json!(crate::pim_dialogs::time_param(&self.until_time));
        }
        if self.exchange {
            p["outside"] = json!(self.outside.code());
            if self.split && self.outside != Outside::NoOne {
                p["external"] = json!(self.external);
            }
        }
        p
    }
}

pub(super) fn vacation(ui: &mut Ui, f: &mut VacationForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_L);
    title(ui, t, "Automatic replies");
    ui.label(
        RichText::new(tl!(
            "Each sender gets one reply, not one for every message. They're kept on your mail server, so they work while this computer is off."
        ))
        .color(t.dim)
        .small(),
    );
    // MailCraft's Sieve script answers no list (issue #330), whatever the server skips itself.
    if f.sieve {
        ui.label(RichText::new(tl!("Mailing lists, bulk mail and mail sent automatically get no reply.")).color(t.dim).small());
    }
    // Another program's filters on the server (issue #243: SOGo's took over, and its replies
    // showed as off here).
    if let Some(name) = &f.instead {
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(tf!(
                    "MailCraft's automatic replies and rules on the server aren't running: another program made its own filters (“{name}”) the ones that run.",
                    name = name
                ))
                .color(t.warn)
                .small(),
            )
            .wrap(),
        );
    }
    // Theirs on beside MailCraft's (issue #330): the server would send neither.
    if let Some(name) = &f.also {
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(tf!(
                    "Your other filters on the server (“{name}”) send an automatic reply too. The server sends one at a time: with both on, it may send none and run none of your rules. Turn one of them off.",
                    name = name
                ))
                .color(t.warn)
                .small(),
            )
            .wrap(),
        );
    }
    let theirs = f.sent_by.clone();
    if let Some(name) = &theirs {
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(tf!(
                    "These are the replies your other filters on the server (“{name}”) send: change them in the program that made them. MailCraft's can be on only while those are off: the server sends one reply.",
                    name = name
                ))
                .color(t.dim)
                .small(),
            )
            .wrap(),
        );
    }
    ui.add_space(8.0);
    ui.add_enabled_ui(theirs.is_none(), |ui| form(ui, f, s.clock.style, t));
    if let Some(e) = &f.error {
        ui.add_space(6.0);
        field_error(ui, t, e);
    }
    let (ok, cancel) = buttons(ui, t, "Save", theirs.is_none() && (!f.enabled || !f.text.trim().is_empty()));
    if ok {
        f.error = None;
        acts.push(Action::Submit("account.setVacation", f.params()));
    }
    !cancel
}

/// The replies' fields.
fn form(ui: &mut Ui, f: &mut VacationForm, style: mailcraft_engine::model::dates::DateStyle, t: &Tokens) {
    ui.radio_value(&mut f.enabled, false, tl!("Don't send automatic replies"));
    ui.radio_value(&mut f.enabled, true, tl!("Send automatic replies"));
    ui.add_enabled_ui(f.enabled, |ui| {
        ui.add_space(4.0);
        ui.checkbox(&mut f.dated, tl!("Only between these times"));
        if f.dated {
            // Picked from a month or typed in the user's own order, as an event's days are (they
            // were typed as YYYY-MM-DD), each with its time of day as Outlook has them (issue
            // #330): empty, from the day's start or to its end.
            ui.horizontal(|ui| {
                ui.label(tl!("From"));
                crate::pim_dialogs::date_field(ui, t, "vacation-from", &mut f.from, style.order, None);
                crate::pim_dialogs::time_field_hinted(ui, &mut f.from_time, (0, 0), style);
                ui.add_space(8.0);
                ui.label(tl!("Until"));
                crate::pim_dialogs::date_field(ui, t, "vacation-until", &mut f.until, style.order, None);
                crate::pim_dialogs::time_field_hinted(ui, &mut f.until_time, (23, 59), style);
            });
        }
        ui.add_space(4.0);
        label_over(ui, &Tokens::of(ui), "Subject");
        ui.add_sized([ui.available_width(), crate::sizes::CONTROL_H], crate::widgets::line_edit(&mut f.subject).hint_text(tl!("Subject (optional)")));
        ui.add_space(4.0);
        let rows = if f.exchange { 4 } else { 6 };
        if f.exchange {
            ui.label(RichText::new(tl!("Inside my organization")).strong().small());
        }
        label_over(ui, &Tokens::of(ui), "Message");
        ui.add(crate::widgets::text_area(&mut f.text).hint_text(tl!("I'm away until…")).desired_rows(rows).desired_width(f32::INFINITY));
        if f.formatted {
            let note = tl!("It's formatted on your server: changing its words here saves it as plain text.");
            ui.add(egui::Label::new(RichText::new(note).color(t.dim).small()).wrap());
        }
        // Exchange: who outside the organisation gets a reply, and which (Outlook's two tabs).
        if f.exchange {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tl!("Outside my organization")).strong().small());
                for (who, label) in [(Outside::Anyone, "Anyone"), (Outside::Known, "My contacts only"), (Outside::NoOne, "No one")] {
                    ui.radio_value(&mut f.outside, who, tl!(label));
                }
            });
            if f.outside != Outside::NoOne {
                ui.checkbox(&mut f.split, tl!("A different reply for them"));
                if f.split {
                    ui.add(
                        crate::widgets::text_area(&mut f.external).hint_text(tl!("I'm away until…")).desired_rows(rows).desired_width(f32::INFINITY),
                    );
                }
            }
        }
    });
}
