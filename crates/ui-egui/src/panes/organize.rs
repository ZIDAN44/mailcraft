//! Menus and marks for organising mail: Categorize, Snooze, rules.

use egui::{RichText, Sense, Ui, vec2};
use mailcraft_engine::Session;
use mailcraft_engine::model::dates;
use mailcraft_engine::model::organize::SnoozeUntil;
use serde_json::json;

use crate::theme::{self, Tokens};
use crate::{Action, Dialog};

/// A coloured dot for a category.
pub fn dot(ui: &mut Ui, color: u8, dark: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, theme::category_color(color, dark));
}

/// The Categorize menu: tick or untick a category on the selection; the selected message's
/// keywords that aren't in the list (another program's tags) too, by their keyword; make a new
/// one, or see them all (Outlook's All Categories).
pub fn categorize_menu(ui: &mut Ui, s: &Session, t: &Tokens, acts: &mut Vec<Action>) {
    let first = s.first_selected();
    for c in &s.prefs.categories {
        let on = first.as_ref().is_some_and(|m| m.flags.has(&c.keyword));
        let clicked = ui
            .horizontal(|ui| {
                dot(ui, c.color, t.dark);
                // A built-in one in the language shown; the user's own as they named it (any name
                // a catalog happened to have was translated).
                ui.selectable_label(on, crate::i18n::category(&c.name)).clicked()
            })
            .inner;
        if clicked {
            acts.push(Action::Run("mail.categorize", json!({"category": c.name, "on": !on})));
            ui.close();
        }
    }
    let unlisted: Vec<_> = first
        .as_ref()
        .map(|m| s.categories_of(m))
        .unwrap_or_default()
        .into_iter()
        .filter(|c| s.category_with_keyword(&c.keyword).is_none())
        .collect();
    for c in unlisted {
        let clicked = ui
            .horizontal(|ui| {
                dot(ui, c.color, t.dark);
                ui.selectable_label(true, c.name.as_str()).on_hover_text(tl!("Not in the category list")).clicked()
            })
            .inner;
        if clicked {
            acts.push(Action::Run("mail.categorize", json!({"keyword": c.keyword, "on": false})));
            ui.close();
        }
    }
    ui.separator();
    if ui.button(tl!("New category…")).clicked() {
        acts.push(Action::Dialog(Dialog::new_category(s)));
        ui.close();
    }
    if ui.button(tl!("All categories…")).clicked() {
        acts.push(Action::Dialog(Dialog::Categories));
        ui.close();
    }
}

/// The Snooze menu: the usual times, shown in local time.
pub fn snooze_menu(ui: &mut Ui, s: &Session, t: &Tokens, acts: &mut Vec<Action>) {
    for p in SnoozeUntil::ALL {
        let at = p.at(&s.clock);
        let when = dates::full_time(at, &s.clock);
        let clicked = ui
            .horizontal(|ui| {
                let r = ui.selectable_label(false, tl!(p.label()));
                ui.label(RichText::new(crate::i18n::date(&when)).color(t.faint).small());
                r.clicked()
            })
            .inner;
        if clicked {
            acts.push(Action::Run("mail.snooze", json!({"preset": p.code()})));
            ui.close();
        }
    }
    // A time of the user's own (issue #274).
    ui.separator();
    if ui.selectable_label(false, tl!("Choose a date…")).clicked() {
        if let Some(f) = crate::pim_dialogs::SnoozeForm::for_selection(s) {
            acts.push(Action::Dialog(Dialog::Snooze(Box::new(f))));
        }
        ui.close();
    }
}

/// The Follow Up menu, as Outlook's: flag for today, tomorrow, this week, next week or no day
/// (each with its date), a day and reminder of its own (Custom…, Add reminder…), Mark complete,
/// Clear flag.
pub fn follow_up_menu(ui: &mut Ui, s: &Session, t: &Tokens, acts: &mut Vec<Action>) {
    for f in dates::FollowUp::ALL {
        let label = crate::i18n::date(&dates::day_short(f.due(&s.clock), &s.clock));
        let clicked = ui
            .horizontal(|ui| {
                let r = ui.selectable_label(false, tl!(f.label()));
                ui.label(RichText::new(label).color(t.faint).small());
                r.clicked()
            })
            .inner;
        if clicked {
            acts.push(Action::Run("mail.flag", json!({"due": f.code()})));
            ui.close();
        }
    }
    if ui.selectable_label(false, tl!("No date")).clicked() {
        acts.push(Action::Run("mail.flag", json!({"due": "none"})));
        ui.close();
    }
    let custom = ui.selectable_label(false, tl!("Custom…")).clicked();
    let reminder = ui.selectable_label(false, tl!("Add reminder…")).clicked();
    if custom || reminder {
        if let Some(f) = crate::pim_dialogs::FollowUpForm::for_selection(s, reminder) {
            acts.push(Action::Dialog(crate::Dialog::FollowUp(Box::new(f))));
        }
        ui.close();
    }
    ui.separator();
    let flagged = s.selected_iter().any(|m| m.flags.flagged);
    if ui.add_enabled(flagged, egui::Button::new(tl!("Mark complete"))).clicked() {
        acts.push(Action::Run("mail.flag", json!({"complete": true})));
        ui.close();
    }
    if ui.add_enabled(flagged, egui::Button::new(tl!("Clear flag"))).clicked() {
        acts.push(Action::Run("mail.flag", json!({"on": false})));
        ui.close();
    }
}

/// Every organising item of the message context menu.
pub fn context_items(ui: &mut Ui, s: &Session, t: &Tokens, acts: &mut Vec<Action>, pinned: bool) {
    crate::menus::submenu(ui, tl!("Categorize"), |ui| categorize_menu(ui, s, t, acts));
    if ui.button(tl!(if pinned { "Unpin" } else { "Pin" })).clicked() {
        acts.push(Action::Run("mail.pin", json!({"on": !pinned})));
        ui.close();
    }
    crate::menus::submenu(ui, tl!("Snooze"), |ui| snooze_menu(ui, s, t, acts));
    // A feed's item isn't sorted by who sent it.
    if crate::feeds::any_selected(s) {
        if let Some(m) = s.first_selected()
            && let Some(feed) = s.feed_of_item(&m.key)
            && ui.button(tl!("Create rule…")).clicked()
        {
            let name = s.folder(&m.key.account, &feed.folder).map(crate::i18n::folder).unwrap_or_default();
            acts.push(Action::Dialog(Dialog::rule_for_feed(&feed.id, &name, &m.key.account)));
            ui.close();
        }
        return;
    }
    if s.focus_split() {
        let (id, label) = if s.focus_other { ("mail.moveToFocused", "Always move to Focused") } else { ("mail.moveToOther", "Always move to Other") };
        if ui.button(tl!(label)).clicked() {
            acts.push(Action::Run(id, json!({})));
            ui.close();
        }
    }
    if let Some(m) = s.first_selected()
        && ui.button(tl!("Create rule…")).clicked()
    {
        acts.push(Action::Dialog(Dialog::rule_from(&m.from.email, Some(&m.key.account))));
        ui.close();
    }
}
