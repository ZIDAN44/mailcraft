//! The calendar's side pane: the months to jump around in, then each account's calendars, which
//! to show, which new events go to, and moving those kept on this computer to the server.

use egui::{RichText, Sense, Ui, pos2, vec2};
use mailcraft_engine::model::pim::{CalendarInfo, is_server_calendar};
use mailcraft_engine::{CalendarWay, FreeBusyState, LocalEvents, Session};
use serde_json::json;

use super::*;

/// The side pane: a month to jump around in, then the calendars.
pub fn nav(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let tall = ui.available_height();
    let count = months_shown(s, st, tall);
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("calendar-nav").show(ui, |ui| {
        // From where the interface's text starts: the right in Arabic and Hebrew.
        crate::bidi::vertical(ui, |ui| {
            // New event is the ribbon's (a second, here, was 75 points from it).
            let month = months(s, st, ui, acts, count);
            let under = ui.cursor().top();
            ui.add_space(12.0);
            ui.label(RichText::new(tl!("Calendars")).font(theme::semibold(crate::sizes::CAPTION)).color(t.faint));
            let groups = groups(s);
            let grouped = groups.len() > 1;
            for (a, mailbox, cals) in groups {
                let Some(p) = s.pim.get(&a.config.id) else { continue };
                if grouped {
                    group_heading(ui, &t, a, &s.account_heading(&a.config.id), mailbox.as_deref());
                }
                let rows = Rows {
                    a,
                    p,
                    grouped,
                    default: p.default_calendar().map(|c| c.id.clone()),
                    choices: p.calendars.iter().filter(|c| !c.read_only && is_server_calendar(&c.id)).count(),
                };
                for c in cals {
                    calendar_row(s, &t, ui, &rows, c, acts);
                }
                // Events kept on this computer while the server's calendars weren't known: offered
                // to move there (issue #30), once per account.
                if mailbox.is_none()
                    && let Some(offer) = s.local_events(&a.config.id)
                {
                    local_events(ui, &t, &a.config.id, &offer, acts);
                }
            }
            // Calendar groups (issue #140), under the accounts' calendars.
            for a in &s.accounts {
                let Some(p) = s.pim.get(&a.config.id) else { continue };
                let rows = Rows {
                    a,
                    p,
                    grouped: true,
                    default: p.default_calendar().map(|c| c.id.clone()),
                    choices: p.calendars.iter().filter(|c| !c.read_only && is_server_calendar(&c.id)).count(),
                };
                for (g, shown) in s.calendar_groups(&a.config.id) {
                    let folded = s.calendar_group_folded(&a.config.id, &g.name);
                    calendar_group_heading(&t, ui, (&a.config.id, &g.name), (shown, folded), acts);
                    // Folded to its heading (issue #435): its calendars shown or hidden as they were.
                    if folded {
                        continue;
                    }
                    for e in &g.members {
                        let id = mailcraft_engine::model::pim::shared_calendar_id(e);
                        if let Some(c) = p.calendars.iter().find(|c| c.id == id) {
                            calendar_row(s, &t, ui, &rows, c, acts);
                        }
                    }
                }
            }
            for a in &s.accounts {
                if let Some(way) = s.calendar_way(&a.config.id) {
                    not_synced(ui, &t, &a.config.id, &a.config.email, way, acts);
                }
            }
            more(s, ui, acts);
            // The grip is over where this starts, and as tall as it's drawn.
            let room = Some((month, ui.cursor().top() - under + GRIP_H + ui.spacing().item_spacing.y));
            st.months_room = room;
        });
        // A calendar more or fewer: drawn over with the months that fit now, before it's shown.
        // Not when something was clicked, which would count twice.
        if months_shown(s, st, tall) != count {
            if acts.is_empty() {
                ui.ctx().request_discard("the months that fit changed");
            } else {
                ui.ctx().request_repaint();
            }
        }
    });
}

/// An account's calendars, with the name of the shared mailbox they're of.
type Group<'a> = (&'a mailcraft_engine::AccountState, Option<String>, Vec<&'a CalendarInfo>);

/// Several mailboxes: each one's calendars under its address, in its colour (as Outlook groups
/// them), since each has its own "Calendar"; a shared mailbox's under its own name, in the
/// folder pane's order (issue #1).
fn groups(s: &Session) -> Vec<Group<'_>> {
    let sections = s.pane_sections();
    sections
        .iter()
        .filter_map(|sec| {
            let a = s.account(&sec.account)?;
            let p = s.pim.get(&a.config.id)?;
            let mailbox = sec.key.split_once('|').map(|(_, m)| m.to_string());
            // A calendar group's people are listed under the group (issue #140).
            let in_group = |o: &str| p.groups.iter().any(|g| g.members.iter().any(|m| m == o));
            let in_section = |c: &&CalendarInfo| {
                let owner = c.id.strip_prefix("shared:").map(str::to_ascii_lowercase);
                if owner.as_deref().is_some_and(in_group) {
                    return false;
                }
                match &mailbox {
                    Some(m) => owner.as_deref() == Some(m.as_str()),
                    None => owner.is_none_or(|o| !sections.iter().any(|x| x.key == format!("{}|{o}", a.config.id))),
                }
            };
            let cals: Vec<_> = p.calendars.iter().filter(in_section).filter(|c| s.calendar_listed(&a.config.id, &c.id)).collect();
            let label = match (&mailbox, sec.mailbox.as_ref().and_then(|path| a.folders.iter().find(|f| &f.path == path))) {
                (Some(m), Some(top)) => Some(format!("{} ({m})", crate::i18n::folder(top))),
                (Some(m), None) => Some(m.clone()),
                _ => None,
            };
            (!cals.is_empty()).then_some((a, label, cals))
        })
        .collect()
}

/// A group's heading: the account's colour and address, or a shared mailbox's name.
fn group_heading(ui: &mut Ui, t: &Tokens, a: &mailcraft_engine::AccountState, heading: &str, mailbox: Option<&str>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        if mailbox.is_some() {
            icons::paint(ui.painter(), r.expand(3.0), Icon::People, t.dim);
        } else {
            ui.painter().circle_filled(r.center(), 4.0, theme::account_color(a.config.color));
        }
        let name = mailbox.unwrap_or(heading);
        ui.add(egui::Label::new(RichText::new(name).font(theme::semibold(crate::sizes::CAPTION)).color(t.dim)).truncate());
    });
}

/// A calendar group's heading: an arrow that folds it to the heading and unfolds it (issue
/// #435, kept as the folder pane's folders are), ticked when all its calendars are shown (a
/// click shows or hides them together), its name; right-click to delete it.
fn calendar_group_heading(t: &Tokens, ui: &mut Ui, (account, name): (&str, &str), (shown, folded): (bool, bool), acts: &mut Vec<Action>) {
    ui.add_space(4.0);
    let row = ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = 4.0;
        let (fr, fold) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
        crate::widgets::named(ui, &fold, &format!("{name}: {}", tl!(if folded { "Expand" } else { "Collapse" })), true, None);
        let arrow = if folded { crate::bidi::Mirror::new(fr).closed() } else { Icon::ChevronDown };
        icons::paint(ui.painter(), fr.shrink(1.0), arrow, if fold.hovered() { t.text } else { t.dim });
        if fold.clicked() {
            acts.push(Action::Run("view.collapse", json!({"key": Session::calendar_group_fold_key(account, name), "collapsed": !folded})));
        }
        let (r, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
        if shown {
            ui.painter().rect_filled(r, 3.0, t.accent);
            let p = |x: f32, y: f32| pos2(r.min.x + r.width() * x, r.min.y + r.height() * y);
            ui.painter().line_segment([p(0.22, 0.52), p(0.42, 0.72)], egui::Stroke::new(1.8, egui::Color32::WHITE));
            ui.painter().line_segment([p(0.42, 0.72), p(0.78, 0.3)], egui::Stroke::new(1.8, egui::Color32::WHITE));
        } else {
            ui.painter().rect_stroke(r.shrink(0.5), 3.0, egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        }
        let tip = if shown { tl!("Shown: click to hide them") } else { tl!("Hidden: click to show them") };
        crate::widgets::named(ui, &resp, &format!("{name}: {tip}"), true, Some(shown));
        if resp.on_hover_text(tip).clicked() {
            acts.push(Action::Run("calendar.groupShow", json!({"account": account, "name": name, "shown": !shown})));
        }
        ui.add(egui::Label::new(RichText::new(name).font(theme::semibold(crate::sizes::CAPTION)).color(t.dim)).selectable(false).truncate());
    });
    let (account, name) = (account.to_string(), name.to_string());
    crate::menus::right_click(&row.response.interact(Sense::click()), |ui| {
        // More people put in it (issue #209), picked as a new group's are.
        if ui.button(tl!("Add people…")).clicked() {
            let mut d = Dialog::names_for(crate::dialogs::NamesFor::Group, "");
            if let Dialog::SelectNames(f) = &mut d {
                f.group.clone_from(&name);
                f.adding = true;
            }
            acts.push(Action::Dialog(d));
            ui.close();
        }
        if ui.button(tl!("Delete calendar group")).clicked() {
            acts.push(Action::Run("calendar.groupDelete", json!({"account": account, "name": name})));
            ui.close();
        }
    });
}

/// What an account's calendar rows share.
struct Rows<'a> {
    a: &'a mailcraft_engine::AccountState,
    p: &'a mailcraft_engine::model::pim::Pim,
    /// Under a group's heading: set in.
    grouped: bool,
    /// The calendar new events go to, and how many it could be.
    default: Option<String>,
    choices: usize,
}

/// A calendar's row: ticked when shown, its name (where it's from, on hover) and what it is
/// (read-only, the default); right-click for what can be done with it.
fn calendar_row(s: &Session, t: &Tokens, ui: &mut Ui, rows: &Rows<'_>, c: &CalendarInfo, acts: &mut Vec<Action>) {
    let Rows { a, p, grouped, ref default, choices } = *rows;
    let shared = c.id.strip_prefix("shared:").map(str::to_string);
    // A shared mailbox's calendar comes with the mailbox; only one opened by hand closes.
    let opened = shared.as_ref().is_some_and(|e| p.shared.iter().any(|x| x.eq_ignore_ascii_case(e)));
    let shown = s.calendar_shown(&a.config.id, &c.id);
    // Subscribed to by its link (issue #7): where it's read from, and how that went.
    let web = p.subscribed.iter().find(|w| w.id == c.id);
    // The width of the pane, its name and tags no more than drawn on it: a right-click anywhere on
    // it opens its menu (issue #119: its name, a text that could be selected, took the click, and
    // the row was as wide as what's in it, so Remove couldn't be reached).
    let row = ui.horizontal(|ui| {
        ui.set_min_width(ui.available_width());
        if grouped {
            ui.add_space(10.0);
        }
        // Ticked: shown (in its colour); click to leave it out, as Outlook's boxes.
        let (r, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
        let c32 = color(Session::calendar_color(a, p, c), t);
        if shown {
            ui.painter().rect_filled(r, 3.0, c32);
            let p = |x: f32, y: f32| pos2(r.min.x + r.width() * x, r.min.y + r.height() * y);
            // White, or black in a box too light for it (a server's colour can be any).
            let tick = egui::Stroke::new(1.8, theme::ink_on(c32));
            ui.painter().line_segment([p(0.22, 0.52), p(0.42, 0.72)], tick);
            ui.painter().line_segment([p(0.42, 0.72), p(0.78, 0.3)], tick);
        } else {
            ui.painter().rect_stroke(r.shrink(0.5), 3.0, egui::Stroke::new(1.5, c32), egui::StrokeKind::Inside);
        }
        let tip = if shown { tl!("Shown: click to hide it") } else { tl!("Hidden: click to show it") };
        if resp.on_hover_text(tip).clicked() {
            acts.push(Action::Run("calendar.show", json!({"account": a.config.id, "calendar": c.id, "shown": !shown})));
        }
        let name = calendar_name(&c.id, &c.name);
        // Shared for its free/busy time alone (issue #140): how asking for those went.
        let free_busy = s.free_busy_state(&a.config.id, &c.id);
        let tip = if let Some(owner) = shared.as_ref().filter(|_| !opened) {
            tf!("Shared mailbox {address}, opened by {email}", address = owner, email = a.config.email)
        } else if shared.is_some() {
            tf!("Shared with you, opened from {account}", account = a.config.email)
        } else if let Some(w) = web {
            let state = match &w.error {
                Some(e) => tf!("Couldn't be read: {error}", error = e),
                None if w.fetched == 0 => tl!("Reading it…").to_string(),
                None => tf!("Read {time}", time = crate::i18n::date(&mailcraft_engine::model::dates::list_time(w.fetched, &s.clock))),
            };
            format!("{}\n{state}", w.url)
        } else {
            s.account_heading(&a.config.id)
        };
        let tip = match free_busy {
            None => tip,
            Some(state) => {
                let how = match state {
                    FreeBusyState::Asking => tl!("Asking for its free/busy time…").to_string(),
                    FreeBusyState::Shown => tl!("Shared for its free/busy time alone").to_string(),
                    FreeBusyState::Failed(e) => tf!("Its free/busy time couldn't be had: {error}", error = e),
                };
                format!("{tip}\n{how}")
            }
        };
        let status = if web.is_some_and(|w| w.error.is_some()) || matches!(free_busy, Some(FreeBusyState::Failed(_))) {
            Some((tl!("couldn't be read"), t.danger, None))
        } else if free_busy.is_some() {
            Some((tl!("free/busy"), t.faint, None))
        } else if c.read_only {
            Some((tl!("read-only"), t.faint, None))
        } else if default.as_deref() == Some(c.id.as_str()) && choices > 1 {
            Some((tl!("default"), t.faint, Some(tl!("New events and invitations go to this calendar"))))
        } else {
            None
        };
        // Long names must fit the room left by the status, or the pane grows in every module.
        let gap = ui.spacing().item_spacing.x;
        let room = ui.available_width();
        let status = status.map(|(text, ink, tip)| {
            let font = egui::TextStyle::Small.resolve(ui.style());
            (crate::widgets::one_line(ui, text, font, ink, room - gap - 1.0), tip)
        });
        let name_room = status.as_ref().map_or(room, |(label, _)| room - label.size().x - gap);
        ui.scope(|ui| {
            ui.set_max_width(name_room.max(1.0));
            ui.add(egui::Label::new(RichText::new(name).color(t.text)).selectable(false).truncate()).on_hover_text(tip);
        });
        if let Some((label, tip)) = status {
            let response = ui.add(egui::Label::new(label).selectable(false));
            if let Some(tip) = tip {
                response.on_hover_text(tip);
            }
        }
    });
    // Right-click: its colour, as Outlook's Color (issue #337); then what else can be done with it.
    crate::menus::right_click(&row.response.interact(Sense::click()), |ui| {
        crate::menus::submenu(ui, tl!("Colour"), |ui| colour_menu(ui, t, rows, c, acts));
        let (account, id) = (a.config.id.clone(), c.id.clone());
        // One of the account's that can be added to: made the one new events and invitations go
        // to (issue #30).
        if choices > 1 && !c.read_only && is_server_calendar(&c.id) && default.as_deref() != Some(c.id.as_str()) {
            ui.separator();
            if ui.button(tl!("Use as default calendar")).clicked() {
                acts.push(Action::Run("calendar.setDefault", json!({"account": account, "calendar": id})));
                ui.close();
            }
        }
        // An alert for every event of a calendar others fill is a lot to answer (issue #567).
        if Session::can_remind(&c.id) {
            let on = s.calendar_reminds(&account, &c.id);
            if ui.button(if on { tl!("Turn off reminders") } else { tl!("Turn on reminders") }).clicked() {
                acts.push(Action::Run("calendar.reminders", json!({"account": account, "calendar": id, "on": !on})));
                ui.close();
            }
        }
        // Which are listed here (issue #496): an account can have more than are ever shown.
        if shared.is_none() && crate::dialogs::can_choose(s, &a.config.id) && ui.button(tl!("Choose calendars…")).clicked() {
            acts.push(Action::Dialog(Dialog::ChooseCalendars { account: a.config.id.clone() }));
            ui.close();
        }
        // Subscribed to: read again, or removed.
        if web.is_some() {
            ui.separator();
            if ui.button(tl!("Refresh")).clicked() {
                acts.push(Action::Run("calendar.refreshSubscribed", json!({"calendar": id})));
                ui.close();
            }
            if ui.button(tl!("Remove this calendar")).clicked() {
                acts.push(Action::Run("calendar.unsubscribe", json!({"calendar": id})));
                ui.close();
            }
        }
        // Someone else's calendar opened by hand: closed.
        if let Some(email) = shared.as_ref().filter(|_| opened) {
            ui.separator();
            if ui.button(tl!("Remove this calendar")).clicked() {
                acts.push(Action::Run("calendar.closeShared", json!({"email": email})));
                ui.close();
            }
        }
    });
}

/// A calendar's colours to choose from: its own (Automatic: the server's, or the one given it),
/// then the calendar palette's, each with its dot and name, the one it has ticked.
fn colour_menu(ui: &mut Ui, t: &Tokens, rows: &Rows<'_>, c: &CalendarInfo, acts: &mut Vec<Action>) {
    let chosen = rows.p.chosen_colors.get(&c.id).copied();
    let choices = std::iter::once((None, Session::own_calendar_color(rows.a, c), tl!("Automatic")))
        .chain((0..mailcraft_engine::CALENDAR_COLORS).map(|i| (Some(i), CalColor::Palette(i), crate::dialogs::colour_name(i))));
    for (i, shown_as, name) in choices {
        let clicked = ui
            .horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, color(shown_as, t));
                ui.selectable_label(chosen == i, name).clicked()
            })
            .inner;
        if clicked {
            acts.push(Action::Run("calendar.color", json!({"account": rows.a.config.id, "calendar": c.id, "color": i})));
            ui.close();
        }
    }
}

/// Under the calendars: side by side, opening a shared calendar, subscribing to one.
fn more(s: &Session, ui: &mut Ui, acts: &mut Vec<Action>) {
    // (Side by side is the ribbon's: a checkbox here read as one of the calendars.)
    // Outlook's Open Calendar: someone's calendar shared with an Exchange account (or their
    // free/busy time from a CalDAV server that schedules, issue #242); and its calendar groups
    // (issue #140).
    if s.accounts.iter().any(|a| s.opens_others(&a.config.id)) {
        ui.add_space(6.0);
        if ui.link(RichText::new(tl!("Open shared calendar…")).small()).clicked() {
            acts.push(Action::Dialog(Dialog::OpenSharedCalendar { email: String::new(), error: None }));
        }
        ui.add_space(4.0);
        if ui.link(RichText::new(tl!("New calendar group…")).small()).clicked() {
            acts.push(Action::Dialog(Dialog::names_for(crate::dialogs::NamesFor::Group, "")));
        }
    }
    // Outlook's Add Calendar › From Internet (issue #7).
    if s.has_mail_account() {
        ui.add_space(4.0);
        if ui.link(RichText::new(tl!("Subscribe to a calendar…")).small()).clicked() {
            acts.push(Action::Dialog(Dialog::SubscribeCalendar {
                url: String::new(),
                name: String::new(),
                google: None,
                account: None,
                error: None,
            }));
        }
        // Meetings in the Inbox from before the account came here (issue #237).
        ui.add_space(4.0);
        if ui.link(RichText::new(tl!("Invitations in the Inbox…")).small()).clicked() {
            acts.push(Action::Dialog(Dialog::WaitingInvites(Box::default())));
        }
    }
}

/// "The calendar of zoe@gmail.com isn't synced — Show it here… · Hide" (issue #420).
fn not_synced(ui: &mut Ui, t: &Tokens, account: &str, email: &str, way: CalendarWay, acts: &mut Vec<Action>) {
    ui.add_space(8.0);
    egui::Frame::new().fill(t.hover).corner_radius(4.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(tf!("The calendar of {email} isn't synced", email = email)).color(t.dim).small()).wrap());
        ui.horizontal_wrapped(|ui| {
            if ui.link(RichText::new(tl!("Show it here…")).small()).clicked() {
                acts.push(Action::Dialog(match way {
                    CalendarWay::Graph => Dialog::GraphCalendar { account: account.into(), email: email.into() },
                    CalendarWay::PrivateAddress => {
                        Dialog::SubscribeCalendar { url: String::new(), name: email.into(), google: Some(account.into()), account: None, error: None }
                    }
                }));
            }
            if ui.link(RichText::new(tl!("Hide")).small()).clicked() {
                acts.push(Action::Run("calendar.keepLocal", json!({"account": account})));
            }
        });
    });
}

/// "Events kept on this computer only: 3 — Move them to Personal Calendar · Keep them here".
fn local_events(ui: &mut Ui, t: &Tokens, account: &str, offer: &LocalEvents, acts: &mut Vec<Action>) {
    ui.add_space(4.0);
    egui::Frame::new().fill(t.hover).corner_radius(4.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        ui.label(RichText::new(tf!("Events kept on this computer only: {count}", count = offer.count)).color(t.dim).small());
        ui.horizontal_wrapped(|ui| {
            if ui.link(RichText::new(tf!("Move them to {calendar}", calendar = offer.calendar.name)).small()).clicked() {
                acts.push(Action::Run("calendar.moveLocal", json!({"account": account, "calendar": offer.calendar.id})));
            }
            if ui.link(RichText::new(tl!("Keep them here")).small()).clicked() {
                acts.push(Action::Run("calendar.keepLocal", json!({"account": account})));
            }
        });
    });
}
