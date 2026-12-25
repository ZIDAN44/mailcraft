//! File › Info's card for an organisation's profile (issue #245): who set MailCraft up here and
//! who to ask, where the profile was read, what it locks and holds to, what of it couldn't be
//! taken; and the person's details its signature takes, for the account shown.

use mailcraft_engine::AccountState;

use super::*;

/// The card, when there's a profile, or one that couldn't be taken (none: nothing drawn).
pub(super) fn show(s: &Session, t: &Tokens, a: &AccountState, ui: &mut Ui, acts: &mut Vec<Action>) {
    if s.organisation.is_empty() && s.organisation.ignored.is_empty() {
        return;
    }
    let o = &s.org;
    let title = o.organisation.as_deref().map_or_else(|| tl!("Your organisation").to_string(), str::to_string);
    let about = tl!("Your organisation set up MailCraft on this computer. What it locked, you can't change.");
    card(ui, t, &title, Some(about), |ui| {
        if let Some(c) = &o.contact {
            line(ui, t, tl!("Questions"), c);
        }
        if !s.organisation.sources.is_empty() {
            line(ui, t, tl!("Read from"), &s.organisation.sources.join("\n"));
        }
        if let Some(p) = &s.organisation.top.preset {
            line(ui, t, tl!("Account"), &p.address);
        }
        // What it locks, by the names the settings have in MailCraft.
        let registry = s.registry();
        let mut locked: Vec<String> = o
            .settings
            .iter()
            .filter(|(_, g)| g.locked)
            .map(|(k, _)| {
                let by = registry.all().iter().find(|c| c.setting.split(',').any(|f| mailcraft_engine::setting_key(f.trim()) == *k));
                by.map_or_else(|| k.clone(), |c| tl!(c.label).to_string())
            })
            .collect();
        if o.theme.as_ref().is_some_and(|g| g.locked) {
            locked.push(tl!("Theme").to_string());
        }
        if o.language.as_ref().is_some_and(|g| g.locked) {
            locked.push(tl!("Language").to_string());
        }
        if s.organisation.top.preset.as_ref().is_some_and(|p| p.locked) {
            locked.push(tl!("Account").to_string());
        }
        locked.sort();
        locked.dedup();
        if !locked.is_empty() {
            line(ui, t, tl!("Locked"), &locked.join(", "));
        }
        let mut held: Vec<String> = Vec::new();
        if o.require_encryption {
            held.push(tl!("Encrypted connections only").to_string());
        }
        if o.no_certificate_exceptions {
            held.push(tl!("No certificate trusted by hand").to_string());
        }
        if let Some(d) = &o.allowed_domains {
            held.push(tf!("Accounts of {domains} only", domains = d.join(", ")));
        }
        if s.organisation.disclaimer_for(&a.config.email).is_some() {
            held.push(tl!("A notice under every message sent").to_string());
        }
        let directories: Vec<&str> = s.ldap_given().iter().map(|d| d.name.as_str()).collect();
        if !directories.is_empty() {
            line(ui, t, tl!("Directories"), &directories.join(", "));
        }
        if !held.is_empty() {
            line(ui, t, tl!("Rules"), &held.join("\n"));
        }
        let unread: Vec<&String> = s.organisation.ignored.iter().chain(&o.notes).collect();
        if !unread.is_empty() {
            let text = unread.iter().take(20).map(|u| u.as_str()).collect::<Vec<_>>().join("\n");
            line(ui, t, tl!("Not taken"), &text);
        }
        if s.organisation.signature_for(&a.config.email).is_some() {
            details(s, t, a, ui, acts);
        }
    });
}

/// A labelled line of the card.
fn line(ui: &mut Ui, t: &Tokens, label: &str, text: &str) {
    ui.add_space(4.0);
    ui.horizontal_top(|ui| {
        // From the card's edge, one under another (they were in the middle of their column).
        ui.allocate_ui_with_layout(vec2(140.0, 18.0), crate::bidi::column(), |ui| {
            ui.set_min_width(140.0);
            ui.label(RichText::new(label).color(t.dim));
        });
        ui.add(egui::Label::new(RichText::new(text).color(t.text)).wrap());
    });
}

/// The person's details for the organisation's signature, for account `a`: each edited in place,
/// kept with Save. What the organisation knows shows in its place until they type their own, and
/// can't be changed where its signature is locked.
fn details(s: &Session, t: &Tokens, a: &AccountState, ui: &mut Ui, acts: &mut Vec<Action>) {
    ui.add_space(10.0);
    ui.label(RichText::new(tl!("Your details for its signature")).strong().color(t.text));
    let labels = [tl!("Name"), tl!("Job title"), tl!("Department"), tl!("Phone"), tl!("Mobile"), tl!("Office"), tl!("Company")];
    let id = egui::Id::unique(("org-details", a.config.id.as_str()));
    let mut values: Vec<String> = ui
        .data_mut(|d| d.get_temp::<Vec<String>>(id))
        .unwrap_or_else(|| mailcraft_engine::policy::DETAILS.iter().map(|k| a.config.details.get(*k).cloned().unwrap_or_default()).collect());
    values.resize(mailcraft_engine::policy::DETAILS.len(), String::new());
    crate::widgets::Grid::new(("org-details-grid", a.config.id.as_str())).num_columns(2).spacing(vec2(12.0, 6.0)).show(ui, |g| {
        for ((label, key), value) in labels.iter().zip(mailcraft_engine::policy::DETAILS).zip(values.iter_mut()) {
            let (known, locked) = s.org_detail(&a.config, key).unwrap_or_default();
            g.cell(|ui| ui.label(RichText::new(*label).color(t.dim)));
            g.cell(|ui| {
                let mut shown = known.to_string();
                let text = if locked { &mut shown } else { &mut *value };
                let edit = crate::widgets::line_edit(text).desired_width(280.0).char_limit(200).hint_text(known);
                ui.add_enabled(!locked, edit).on_disabled_hover_text(tl!("Set by your organisation")).accessible_name(*label)
            });
            g.end_row();
        }
    });
    let saved: Vec<String> = mailcraft_engine::policy::DETAILS.iter().map(|k| a.config.details.get(*k).cloned().unwrap_or_default()).collect();
    ui.add_space(4.0);
    if ui.add_enabled(values != saved, egui::Button::new(tl!("Save"))).clicked() {
        let mut params = json!({"account": a.config.id});
        for (k, v) in mailcraft_engine::policy::DETAILS.iter().zip(&values) {
            params[*k] = json!(v);
        }
        acts.push(Action::Run("account.details", params));
        ui.data_mut(|d| d.remove::<Vec<String>>(id));
    } else {
        ui.data_mut(|d| d.insert_temp(id, values));
    }
}
