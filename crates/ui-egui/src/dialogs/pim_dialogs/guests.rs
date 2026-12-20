//! A meeting's guests in its form (issue #253), as a message's To: each a chip by name (issue
//! #314), the people known suggested as a name is typed, Ctrl+K checking the names typed (Check
//! Names, issue #211: one person put in, several offered here to pick from, none said), and
//! Invite… opening the address book. And who the guests are, with their answers, and whom a guest
//! handed their place to (issue #254).

use super::*;
use crate::look::people_box;
use crate::reading::compose_chips as chips;
use mailcraft_engine::model::{EmailAddress, addr};

/// A name Check Names found several people for, to pick from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NameAsk {
    pub typed: String,
    pub people: Vec<EmailAddress>,
}

/// The guests' row: their box, its address book button, and the names to pick people for.
pub(super) fn row(ui: &mut Ui, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    form_row(ui, t, true, Some(Icon::People), "Invite", |ui| {
        crate::bidi::vertical(ui, |ui| {
            // Invite… by the box's first line, as it grows.
            ui.horizontal_top(|ui| {
                let book = tl!("Invite…");
                let w = (ui.available_width() - ui.spacing().item_spacing.x - crate::widgets::button_width(ui, book)).max(120.0);
                if guests_box(ui, t, f, w) {
                    acts.push(Action::CheckGuestNames(false));
                }
                if ui
                    .add_sized(vec2(crate::widgets::button_width(ui, book), FIELD_H), egui::Button::new(book))
                    .on_hover_text(tl!("Pick guests from the address book"))
                    .clicked()
                {
                    acts.push(Action::GuestsFromBook);
                }
            });
            let mut picked = None;
            for (i, ask) in f.name_asks.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tf!("Who is “{name}”?", name = ask.typed)).color(t.dim).small());
                    // Each by name (their address on hover), so several fit on a line.
                    for p in &ask.people {
                        let name = if p.name.trim().is_empty() { p.email.as_str() } else { p.name.as_str() };
                        if ui.small_button(name).on_hover_text(p.to_string()).clicked() {
                            picked = Some((i, p.clone()));
                        }
                    }
                });
            }
            if let Some((i, person)) = picked
                && let Some(ask) = f.name_asks.get(i).cloned()
            {
                if let Some(text) = mailcraft_engine::model::addr::check_names::pick(&f.guests, &ask.typed, &person) {
                    f.guests = text;
                }
                f.name_asks.retain(|a| a.typed != ask.typed);
            }
        });
    });
}

/// The guests' box, `width` wide: each a chip by name, its address on hover, × or Backspace
/// taking one out, a double-click putting one back to edit; what's typed after them suggesting
/// people; the box a line taller as they need (issue #314: a line of addresses apart by `;`, cut
/// off once there were more than fit). Whether Ctrl+K was pressed in it (Check Names).
fn guests_box(ui: &mut Ui, t: &Tokens, f: &mut EventForm, width: f32) -> bool {
    let id = ui.make_persistent_id(("people", "guests"));
    let v = ui.visuals();
    // Framed as a text box is, its edge lit while it's typed in.
    let stroke = if ui.memory(|m| m.has_focus(id)) { v.selection.stroke } else { v.widgets.inactive.bg_stroke };
    let frame = egui::Frame::new()
        .fill(v.text_edit_bg_color())
        .stroke(stroke)
        .corner_radius(v.widgets.inactive.corner_radius)
        .inner_margin(egui::Margin::symmetric(4, 2));
    frame
        .show(ui, |ui| {
            ui.set_width(width - 10.0);
            let (list, _) = chips::entries(&f.guests);
            let (_, at) = addr::split_entries(&f.guests);
            let mut typing = f.guests.get(at..).unwrap_or_default().to_string();
            let before = typing.clone();
            // The keys on the chips, before the text box sees them (Backspace with nothing typed
            // selects the last, a second takes it out).
            let mut done = Vec::new();
            chips::keys(ui, id, list.len(), &typing, &mut done);
            let suggestions = f.guest_box.shown(&typing);
            let hint = if list.is_empty() { tl!("Add guests") } else { "" };
            let state = people_box::Typing { index: &mut f.guest_box.index, dismissed: &mut f.guest_box.dismissed, refocus: f.guest_box.refocus };
            let (typed, drawn) = chips::chips_and_typing(ui, t, (None, &std::collections::HashMap::new()), &f.guests, id, |ui| {
                people_box::edit(ui, t, id, &mut typing, &suggestions, state, |ui, e| {
                    let w = ui.available_width();
                    ui.add(e.frame(egui::Frame::NONE).hint_text(hint).desired_width(w)).accessible_name(tl!("Invite"))
                })
            });
            done.extend(drawn);
            if typing != before {
                f.guests = format!("{}{typing}", f.guests.get(..at).unwrap_or_default());
            }
            if !done.is_empty() {
                // Kept by their places, which changed.
                chips::let_go(ui.ctx(), id);
            }
            // A chip put back to edit: the box has the keyboard, at the end of it.
            if chips::apply_one(&mut f.guests, done) {
                ui.memory_mut(|m| m.request_focus(id));
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(usize::MAX))));
                    state.store(ui.ctx(), id);
                }
            }
            f.guest_box.after(ui, &typed);
            typed.check
        })
        .inner
}

impl crate::Dialog {
    /// The suggestions of a dialog's boxes of people, made for what's typed in them (before it's
    /// drawn: drawing can't change the session); a meeting's Check Names asked again once the
    /// directory it waited on answered.
    pub(crate) fn refresh_people(&mut self, s: &mut Session, acts: &mut Vec<Action>) {
        match self {
            crate::Dialog::Event(f) => {
                f.guest_box.refresh(s, &f.guests);
                if f.names_pending.is_some_and(|rev| rev != s.directory.rev) {
                    f.names_pending = None;
                    acts.push(Action::CheckGuestNames(true));
                }
            }
            crate::Dialog::PassMeeting(f) => f.people.refresh(s, &f.to),
            _ => {}
        }
    }
}

/// The place's row: its box, and Rooms… beside it where the calendar's account lists meeting
/// rooms (issue #293), as Outlook's: a room picked is invited as a guest its server answers for,
/// and its name goes into the place; equipment is invited alone.
pub(super) fn location_row(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    let account = f.calendars.get(f.calendar).map(|c| c.0.clone()).unwrap_or_default();
    let rooms = f.can_invite && !f.read_only && s.lists_rooms(&account);
    form_row(ui, t, true, Some(Icon::Location), "Location", |ui| {
        if !rooms {
            field(ui, &mut f.location, tl!("Add a place"), f32::INFINITY);
            return;
        }
        let label = tl!("Rooms…");
        let bw = crate::widgets::button_width(ui, label);
        let w = (ui.available_width() - ui.spacing().item_spacing.x - bw).max(120.0);
        field(ui, &mut f.location, tl!("Add a place"), w);
        let r = ui.add_sized(vec2(bw, FIELD_H), egui::Button::new(label)).on_hover_text(tl!("The meeting rooms and equipment your server lists"));
        if r.clicked() {
            acts.push(Action::Run("event.rooms", json!({"account": account})));
        }
        // Against the side the interface's text starts on (the right in Arabic and Hebrew);
        // closed by a click outside it or a room chosen, not one on its scroll bar.
        crate::menus::drop_down(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(ROOMS_LIST_W);
            crate::bidi::vertical(ui, |ui| room_list(ui, s, t, f, &account))
        });
    });
}

/// The tallest the list of rooms is before it scrolls, and its width (a long name wraps).
const ROOMS_LIST_H: f32 = 320.0;
const ROOMS_LIST_W: f32 = 280.0;

/// The rooms the account's server lists, to pick one from: those invited already ticked.
fn room_list(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, account: &str) {
    let note = |ui: &mut Ui, text: &str| {
        ui.add(egui::Label::new(RichText::new(text).color(t.dim)).wrap());
    };
    let rooms = match s.rooms_of(account) {
        mailcraft_engine::RoomsState::Asking => return note(ui, tl!("Finding rooms…")),
        mailcraft_engine::RoomsState::Failed(why) => return note(ui, &tf!("Rooms can't be listed: {why}", why = why)),
        mailcraft_engine::RoomsState::Known([]) => return note(ui, tl!("Your server lists no rooms")),
        mailcraft_engine::RoomsState::Known(rooms) => rooms,
    };
    let invited = invited(&f.guests);
    // As tall as its rooms, up to a point (a popup's scrolled list kept the height of two).
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let tall = (row * rooms.len() as f32).min(ROOMS_LIST_H);
    egui::ScrollArea::vertical().id_salt("event-rooms").max_height(ROOMS_LIST_H).min_scrolled_height(tall).show(ui, |ui| {
        for r in rooms {
            let on = invited.iter().any(|e| e.eq_ignore_ascii_case(&r.email));
            let name = if r.cutype == "RESOURCE" { tf!("{name} (equipment)", name = r.shown()) } else { r.shown().to_string() };
            if ui.add(egui::Button::selectable(on, name)).on_hover_text(&r.email).clicked() {
                if !on {
                    invite_room(f, r);
                }
                ui.close();
            }
        }
    });
}

/// The addresses among the guests typed.
fn invited(guests: &str) -> Vec<String> {
    let (list, _) = addr::split_entries(guests);
    list.into_iter().filter_map(|r| guests.get(r)).flat_map(|e| addr::parse_list(e).unwrap_or_default()).map(|a| a.email).collect()
}

/// Invite a room picked (issue #293): among the guests before what's being typed, and a room's
/// name into the place (after what's there), as Outlook puts it; equipment isn't a place.
fn invite_room(f: &mut EventForm, r: &mailcraft_engine::model::pim::rooms::Room) {
    let (_, at) = addr::split_entries(&f.guests);
    // What's typed last, when it's a whole address already, is a guest before the room.
    let last = f.guests.get(at..).unwrap_or_default().trim();
    let at = if addr::parse_list(last).is_ok_and(|l| !l.is_empty()) { f.guests.len() } else { at };
    let head = f.guests.get(..at).unwrap_or_default().trim_end().trim_end_matches([',', ';']).trim_end();
    let typing = f.guests.get(at..).unwrap_or_default().trim();
    let entry = EmailAddress::new(&r.name, &r.email).to_string();
    f.guests = if head.is_empty() { format!("{entry}, {typing}") } else { format!("{head}, {entry}, {typing}") };
    let email = r.email.to_ascii_lowercase();
    if !f.rooms.contains(&email) {
        f.rooms.push(email);
    }
    let name = r.shown();
    if r.cutype != "RESOURCE" && !f.location.to_lowercase().contains(&name.to_lowercase()) {
        let place = f.location.trim();
        f.location = if place.is_empty() { name.to_string() } else { format!("{place}; {name}") };
    }
}

/// A guest of a meeting opened, as its answers list them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guest {
    /// Their name (their address when they have none), and address.
    pub name: String,
    pub email: String,
    /// Their answer (`ACCEPTED`, `NEEDS-ACTION`…), and whom they handed their place to (issue #254).
    pub answer: String,
    pub delegate: String,
    /// Invited as optional (issue #429); a room (`ROOM`) or equipment (`RESOURCE`) rather than a
    /// person (empty).
    pub optional: bool,
    pub cutype: String,
}

impl Guest {
    /// What their place is, as the window says it: Required or Optional, or a room or equipment.
    pub(super) fn role(&self) -> &'static str {
        match self.cutype.as_str() {
            "ROOM" => tl!("Room"),
            "RESOURCE" => tl!("Equipment"),
            _ if self.optional => tl!("Optional"),
            _ => tl!("Required"),
        }
    }
}

/// A guest as a group of answers lists them: what's shown of them, who they are, and what their
/// place is ([`Guest::role`]).
pub(super) struct Listed {
    pub shown: String,
    pub who: EmailAddress,
    pub role: &'static str,
}

/// A meeting's guests by their answers (issue #384): its organizer apart, then a group for each
/// answer someone gave, in [`ANSWERS`]' order, headed by the answer and how many gave it.
pub(super) fn grouped(f: &EventForm) -> (Option<EmailAddress>, Vec<(String, Vec<Listed>)>) {
    let host = f.organizer.as_deref().and_then(|o| addr::parse_list(o).ok()).and_then(|l| l.into_iter().next());
    // The organizer among their guests (Exchange lists them) is listed once, as the organizer.
    let hosting = |g: &Guest| host.as_ref().is_some_and(|h| h.email.eq_ignore_ascii_case(&g.email));
    let mut groups = Vec::new();
    for answer in ANSWERS {
        let these: Vec<Listed> = f
            .attendees
            .iter()
            .filter(|g| partstat_label(&g.answer) == answer && !hosting(g))
            .map(|g| {
                let shown = if answer == "Delegated" && !g.delegate.is_empty() {
                    tf!("{name} (delegated to {delegate})", name = g.name, delegate = g.delegate)
                } else {
                    g.name.clone()
                };
                // One with no name is shown by their address (`Guest::name`).
                let name = if g.name == g.email { "" } else { g.name.as_str() };
                Listed { shown, who: EmailAddress::new(name, &g.email), role: g.role() }
            })
            .collect();
        if !these.is_empty() {
            groups.push((tf!("{answer}: {n}", answer = tl!(answer), n = crate::i18n::number(these.len() as u64)), these));
        }
    }
    (host, groups)
}

/// The answers' groups, in their order (`partstat_label`'s words): each guest is in one.
const ANSWERS: [&str; 5] = ["Accepted", "Tentative", "Declined", "Delegated", "No answer yet"];

/// Who a meeting's guests are, by their answers (issue #384): the organizer first, then those who
/// accepted, said maybe, declined, sent another, and haven't answered, each group with how many,
/// each guest with their photo or initials, their address on hover. Above the notes, where it's
/// seen without scrolling past them (it was a line of text under them).
pub(super) fn answers(ui: &mut Ui, s: &Session, t: &Tokens, f: &EventForm) {
    if f.attendees.is_empty() {
        return;
    }
    let (host, groups) = grouped(f);
    form_row(ui, t, true, Some(Icon::People), "Guests", |ui| {
        crate::bidi::vertical(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if let Some(h) = &host {
                people(ui, s, t, tl!("Organizer"), &[(h.display().to_string(), h.clone())]);
            }
            for (head, these) in groups {
                let these: Vec<(String, EmailAddress)> = these.into_iter().map(|l| (l.shown, l.who)).collect();
                people(ui, s, t, &head, &these);
            }
        });
    });
}

/// The longest a guest's name is shown in the list (their whole name and address on hover).
const NAME_MAX: usize = 48;

/// A group of guests (what's shown, who) after its heading, side by side as many as fit on a
/// line (a line a group, as long as they fit: a guest a line made a form of a dozen guests a
/// page long): each their photo or initials, and their name.
fn people(ui: &mut Ui, s: &Session, t: &Tokens, head: &str, these: &[(String, EmailAddress)]) {
    const PHOTO: f32 = 20.0;
    // From where the interface's text starts (the right in Arabic and Hebrew), as the rows are.
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, PHOTO + 4.0), crate::bidi::row_from_start(egui::Align::Center).with_main_wrap(true), |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(16.0, 4.0);
        ui.label(RichText::new(head).font(theme::semibold(crate::sizes::CAPTION)).color(t.dim));
        for (shown, who) in these {
            let text = widgets::shorten(shown, NAME_MAX);
            let galley = ui.painter().layout_no_wrap(text.clone(), theme::regular(crate::sizes::BODY), t.text);
            let (r, resp) = ui.allocate_exact_size(vec2(PHOTO + 6.0 + galley.size().x, PHOTO + 4.0), Sense::hover());
            let m = crate::bidi::Mirror::new(r);
            let photo = m.rect(egui::Rect::from_min_size(egui::pos2(r.left(), r.center().y - PHOTO / 2.0), vec2(PHOTO, PHOTO)));
            crate::photos::avatar(ui, s, photo.center(), PHOTO / 2.0, &who.email, &who.initials(), theme::avatar_color(&who.email, t.dark));
            let at = egui::pos2(m.start(r.left() + PHOTO + 6.0, galley.size().x), r.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, t.text);
            let hover = if who.name.is_empty() || who.email.is_empty() { shown.clone() } else { format!("{shown} <{}>", who.email) };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
            resp.on_hover_text(hover);
        }
    });
}

/// The Scheduling Assistant as a page of the form (issue #525: a few rows under the guests, its
/// day alone): what finding a time goes by (when it is, where, who comes), and everyone's times
/// over as many days as fit, in all the room the window has.
pub(super) fn assistant_page(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    title_field(ui, &mut f.summary);
    when_row(ui, t, f);
    location_row(ui, s, t, f, acts);
    row(ui, t, f, acts);
    scheduling(ui, s, t, f, acts);
}

/// The Scheduling Assistant (issue #277), under the guests: how many are free at the meeting's
/// time, Next free time, and, opened, everyone's times from its day on (`assistant`). The guests'
/// times are asked for of the calendar's account's server as they're named, and as the day
/// changes.
pub(super) fn scheduling(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    // Not the user's own address among them: they have a row already, and no server is asked for
    // their times (issue #523: theirs stayed "Asking their server…").
    let mine = my_addresses(s);
    let others = mailcraft_engine::model::addr::parse_list(&f.guests).unwrap_or_default().into_iter();
    let guests: Vec<(String, String)> = others.filter(|a| !mine.contains(&a.email.trim().to_ascii_lowercase())).map(|a| (a.name, a.email)).collect();
    let at = |date: &str, time: &str| mailcraft_engine::parse_local(&format!("{}T{}", date.trim(), time_param(time)), &s.clock).map(|(t, _)| t);
    let (Some(start), false) = (at(&f.date, &f.start), (guests.is_empty() && !f.assist) || f.all_day) else { return };
    let end = at(&f.end_date, &f.end).filter(|e| *e > start).unwrap_or(start + 1800);
    let account = f.calendars.get(f.calendar).map(|c| c.0.clone()).unwrap_or_default();
    let day = s.clock.local_day(start);
    let asked = (f.guests.clone(), day);
    if !guests.is_empty() && f.assist_asked.as_ref() != Some(&asked) {
        f.assist_asked = Some(asked);
        acts.push(Action::Run("event.scheduling", json!({"account": account, "attendees": f.guests, "date": dates::day_string(day)})));
    }
    // The rooms among them (issue #293): those its server listed, and those it had as it opened.
    let rooms: Vec<String> = guests
        .iter()
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| f.rooms.contains(e) || s.room_kind(e).is_some_and(mailcraft_engine::model::ical::is_room_type))
        .collect();
    let m = crate::panes::calendar::assistant::Meeting { account: &account, guests: &guests, rooms: &rooms, start, end, uid: f.uid.as_deref() };
    let known = guests.iter().any(|(_, e)| matches!(s.guest_times(&account, e), mailcraft_engine::GuestTimes::Known { .. }));
    let mut moved = None;
    form_row(ui, t, true, None, "", |ui| {
        ui.horizontal_wrapped(|ui| {
            let label = if f.assist { tl!("Hide Scheduling Assistant") } else { tl!("Scheduling Assistant") };
            if ui.button(label).clicked() {
                f.assist = !f.assist;
            }
            if ui.button(tl!("Next free time")).on_hover_text(tl!("The next time you and your guests are all free")).clicked() {
                let emails: Vec<String> = guests.iter().map(|(_, e)| e.clone()).collect();
                let (free, all) = crate::panes::calendar::assistant::free_count(s, &m);
                // After a time that's free already: half an hour on, or its length if that's less.
                let from = if free == all { start + (end - start).clamp(900, 1800) } else { start };
                f.assist_note = match s.next_free_with(&account, &emails, from, (end - start).max(900), f.uid.as_deref()) {
                    Ok(Some(t)) => {
                        moved = Some(t);
                        None
                    }
                    Ok(None) => Some(tl!("No time when everyone is free in the next six weeks").to_string()),
                    Err(_) => Some(tl!("Their free/busy times haven't come yet: try again in a moment").to_string()),
                };
            }
            if known {
                let (free, all) = crate::panes::calendar::assistant::free_count(s, &m);
                let c = if free == all { t.ok } else { t.warn };
                ui.label(RichText::new(tf!("{free} of {all} free", free = free, all = all)).color(c).small());
            }
        });
        if let Some(note) = &f.assist_note {
            ui.label(RichText::new(note.as_str()).color(t.dim).small());
        }
    });
    if f.assist
        && let Some(t0) = crate::panes::calendar::assistant::draw(ui, s, t, &m)
    {
        moved = Some(t0);
    }
    if let Some(t0) = moved {
        let before = typed_moment(&f.date, &f.start, false);
        f.length = Some((end - start) / 60);
        f.date = dates::day_string(s.clock.local_day(t0));
        f.start = local_time(t0, s);
        end_follows_start(f, before);
    }
}
