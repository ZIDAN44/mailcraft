//! Invitations in the Inbox (issue #237): the meetings waiting for an answer there that the
//! calendar hasn't got (mail that was there before the account came here), each with a box to
//! tick; those ticked go into the calendar unanswered. Offered, not done unasked: one deleted
//! from the calendar on purpose looks the same.

use mailcraft_engine::WaitingSearch;
use mailcraft_engine::model::MessageKey;

use super::*;

/// How often the messages still being read for it are looked for again (seconds).
const AGAIN_AFTER: f64 = 2.0;
/// The longest a frame looks through the mail (issue #538: all of it at once froze the window).
/// A test's looks through all of it: what's drawn doesn't hang on how fast the machine is.
const STEP: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 60_000 } else { 8 });

/// One invitation found: its message, what it's for, and whether it's ticked.
#[derive(Clone, Debug)]
pub struct Waiting {
    pub key: MessageKey,
    pub summary: String,
    pub start: i64,
    pub end: i64,
    pub organizer: String,
    pub picked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WaitingForm {
    pub found: Vec<Waiting>,
    /// The look through every account's Inbox (`None`: not begun).
    search: Option<WaitingSearch>,
    /// When the last of its messages here was looked at.
    looked: Option<f64>,
    /// Its messages still being read, as it was last looked through to the end (`None`: not
    /// yet). Those looked at again keep the dialog as it is.
    reading: Option<usize>,
}

impl WaitingForm {
    /// Look through a little more of the mail, before each frame: begun at the first, with the
    /// dialog drawn before any of it is read. Messages still being read for it are looked for
    /// again every [`AGAIN_AFTER`]. What was ticked stays ticked.
    pub fn refresh(&mut self, s: &mut Session, ctx: &egui::Context) {
        // Once a frame: one drawn again (egui's second pass) reads no more.
        if ctx.current_pass_index() > 0 {
            return;
        }
        let now = ctx.input(|i| i.time);
        let Some(search) = &mut self.search else {
            let accounts: Vec<String> = s.accounts.iter().map(|a| a.config.id.clone()).collect();
            self.search = Some(s.search_waiting(&accounts));
            ctx.request_repaint();
            return;
        };
        if let Some(at) = self.looked {
            if search.reading() == 0 {
                return;
            }
            if now - at < AGAIN_AFTER {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(AGAIN_AFTER));
                return;
            }
            search.look_again();
            self.looked = None;
        }
        let began = web_time::Instant::now();
        // One message at least, however long it takes to read.
        let mut any = false;
        if s.look_for_waiting(search, || !std::mem::replace(&mut any, true) || began.elapsed() < STEP) {
            ctx.request_repaint();
        } else {
            self.looked = Some(now);
            self.reading = Some(search.reading());
        }
        let was = std::mem::take(&mut self.found);
        self.found = search
            .found(s.clock.now)
            .into_iter()
            .map(|w| {
                let picked = was.iter().find(|o| o.key == w.key).is_none_or(|o| o.picked);
                Waiting { key: w.key, summary: w.summary, start: w.start, end: w.end, organizer: w.organizer, picked }
            })
            .collect();
    }
}

pub fn waiting(ui: &mut Ui, f: &mut WaitingForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_L);
    form_header(ui, t, Ok(Icon::Calendar), "Invitations in the Inbox");
    ui.label(
        RichText::new(tl!("Meetings waiting for your answer that your calendar doesn't have yet. Those you tick go in unanswered."))
            .color(t.dim)
            .small(),
    );
    ui.add_space(6.0);
    let reading = f.reading.unwrap_or(0);
    if f.reading.is_none() {
        ui.label(RichText::new(tl!("Looking through the Inbox…")).color(t.dim));
        let permille = f.search.as_ref().map(WaitingSearch::permille);
        crate::look::progress::bar(ui, t, permille.or(Some(0)), vec2(ui.available_width(), 4.0));
        ui.add_space(4.0);
    } else if f.found.is_empty() && reading == 0 {
        ui.label(RichText::new(tl!("None: every invitation in the Inbox is in your calendar or answered.")).color(t.text));
    }
    egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for w in &mut f.found {
            let when = crate::i18n::date(&dates::when_text(w.start, &s.clock));
            let line =
                if w.organizer.is_empty() { format!("{} · {when}", w.summary) } else { format!("{} · {when} · {}", w.summary, w.organizer) };
            ui.checkbox(&mut w.picked, line);
        }
    });
    if reading > 0 {
        let still = if reading == 1 { tl!("Still reading 1 message…").to_string() } else { tf!("Still reading {n} messages…", n = reading) };
        ui.label(RichText::new(still).color(t.dim).small());
    }
    let keys: Vec<String> = f.found.iter().filter(|w| w.picked).map(|w| w.key.to_id()).collect();
    footer_rule(ui, t);
    let mut keep = true;
    crate::dialogs::button_row(ui, |ui| {
        if widgets::secondary(ui, "Close").clicked() {
            keep = false;
        }
        if widgets::primary_button(ui, "Put in calendar", t, !keys.is_empty()).clicked() {
            acts.push(Action::Submit("invite.placeWaiting", json!({"keys": keys})));
        }
    });
    keep
}
