//! The Rules dialog: a mailbox's own rules on its server, under MailCraft's own, each account's in
//! a section of its own: turned on or off, moved, edited when MailCraft can say what they do,
//! deleted, and new ones made there. An Exchange mailbox's Inbox rules (issue #139), and on an
//! IMAP server MailCraft's rules run through Sieve (issue #243).

use mailcraft_engine::ServerRulesState;
use mailcraft_engine::model::organize::{ServerRule, ServerRules};

use super::*;

/// Where a rule being edited goes: an account's server (and which of its rules, `None` for a new
/// one), and whether Outlook's own copy of the rules may be removed for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerTarget {
    pub account: String,
    pub id: Option<String>,
    pub drop_outlook_list: bool,
}

/// A change to an account's rules on the server: a command and its params (the account and rule
/// among them), a new rule, or one to edit (its id).
#[derive(Clone, Debug)]
enum Change {
    Run(&'static str, serde_json::Value),
    New,
    Edit(String),
}

/// The id remembering that the user let an account's rules be changed beside Outlook's own copy.
fn allowed_id(account: &str) -> egui::Id {
    egui::Id::unique(("server-rules-allowed", account))
}

/// The id of the change waiting for that yes ([`Change`]).
fn asked_id(account: &str) -> egui::Id {
    egui::Id::unique(("server-rules-asked", account))
}

/// The id saying the question about that change is yet to be scrolled into sight.
fn to_show_id(account: &str) -> egui::Id {
    egui::Id::unique(("server-rules-asked-shown", account))
}

/// The dialog closed: a change still waiting for its yes is dropped, not asked again when it opens.
pub(super) fn forget_asked(ui: &Ui, s: &Session) {
    for account in s.server_rule_accounts() {
        ui.ctx().data_mut(|d| d.remove::<Change>(asked_id(&account)));
    }
}

/// Each Exchange account's rules on its server, after MailCraft's own.
pub(super) fn sections(ui: &mut Ui, s: &Session, t: &Tokens, acts: &mut Vec<Action>) {
    for account in s.server_rule_accounts() {
        let email = s.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
        let state = s.server_rules(&account);
        ui.add_space(12.0);
        // New rule on the server by the heading, in sight before the rules (issue #214: it was
        // under them all, seen once they were scrolled to their end).
        let mut new = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tf!("On the server: {account}", account = email)).strong());
            if matches!(state, ServerRulesState::Loaded { .. }) {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    new = ui.button(tl!("New rule on the server…")).clicked();
                });
            }
        });
        ui.label(RichText::new(tl!("The server runs these on new mail, even while MailCraft is closed.")).color(t.dim).small());
        ui.add_space(4.0);
        match state {
            ServerRulesState::Unknown => acts.push(Action::Run("rules.server", json!({"account": account}))),
            ServerRulesState::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tl!("Reading the rules on the server…")).color(t.dim));
                });
            }
            // Filtered out above: the server keeps none.
            ServerRulesState::NotOffered => {}
            ServerRulesState::Failed(e) => {
                ui.label(RichText::new(e.as_str()).color(t.faint).small());
                if ui.button(tl!("Try again")).clicked() {
                    acts.push(Action::Run("rules.server", json!({"account": account})));
                }
            }
            ServerRulesState::Loaded { rules, error } => {
                if let Some(e) = error {
                    crate::dialogs::field_error(ui, t, e);
                }
                loaded(ui, s, t, &account, rules, new.then_some(Change::New), acts);
            }
        }
    }
}

/// An account's rules as the server has them, and what's done to them (`new`: New rule on the
/// server pressed).
fn loaded(ui: &mut Ui, s: &Session, t: &Tokens, account: &str, rules: &ServerRules, new: Option<Change>, acts: &mut Vec<Action>) {
    // Outlook's copy of the rules (issue #214): those it keeps turned off, or runs only on its
    // computer, are there alone, which MailCraft doesn't read; and the server changes the rules
    // only once that copy goes. Each change works, asking once first: that can't be undone.
    let allowed: bool = ui.ctx().data(|d| d.get_temp(allowed_id(account))).unwrap_or(false);
    let drop = rules.outlook_list;
    if rules.outlook_list {
        ui.label(
            RichText::new(tl!(
                "Rules turned off in Outlook, or run only on its computer, are in Outlook's own copy of the rules, and aren't listed here."
            ))
            .color(t.dim)
            .small(),
        );
        if !allowed {
            ask(ui, t, account, rules, acts);
        }
    }
    // Sieve (issue #243): another program's filters, run first and left alone; and MailCraft's
    // rules not running, that program having made its own run instead.
    if let Some(other) = &rules.other_script {
        ui.label(
            RichText::new(tf!("Your other filters on the server (“{name}”) run first, and are left as they are.", name = other)).color(t.dim).small(),
        );
    }
    if rules.not_running {
        ui.label(
            RichText::new(tl!(
                "These rules aren't running: another program made its own filters the ones that run. Run them again here, with that program's."
            ))
            .color(t.warn)
            .small(),
        );
        if ui.button(tl!("Run my rules again")).clicked() {
            acts.push(Action::Run("rules.serverResume", json!({"account": account})));
        }
    }
    if rules.rules.is_empty() {
        ui.label(RichText::new(tl!("No rules yet.")).color(t.faint));
    }
    let mut wanted = new;
    let last = rules.rules.len().saturating_sub(1);
    egui::Frame::new().stroke(egui::Stroke::new(1.0, t.border)).corner_radius(crate::sizes::SURFACE_RADIUS).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, r) in rules.rules.iter().enumerate() {
            if let Some(c) = rule_row(ui, s, t, account, r, (i == 0, i == last)) {
                wanted = Some(c);
            }
        }
    });
    let Some(change) = wanted else { return };
    if drop && !allowed {
        ui.ctx().data_mut(|d| {
            d.insert_temp(asked_id(account), change);
            d.insert_temp(to_show_id(account), true);
        });
    } else if let Some(act) = act_of(account, rules, change, drop) {
        acts.push(act);
    }
}

/// The question a change waits on while Outlook keeps its own copy of the rules, when one does:
/// a yes makes it (and the rest, without asking again), Cancel leaves it.
fn ask(ui: &mut Ui, t: &Tokens, account: &str, rules: &ServerRules, acts: &mut Vec<Action>) {
    let Some(change) = ui.ctx().data(|d| d.get_temp::<Change>(asked_id(account))) else { return };
    ui.add_space(4.0);
    let shown = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, t.warn))
        .corner_radius(crate::sizes::SURFACE_RADIUS)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tl!("Change the rules on the server?")).strong());
            ui.label(
                RichText::new(tl!(
                    "Outlook keeps its own copy of these rules. Changing them here removes it, and with it the rules Outlook keeps turned off or runs only on its computer. This can't be undone."
                ))
                .color(t.dim),
            );
            // Not the dialog's own row of buttons, which goes under it, in Close's place.
            ui.add_space(8.0);
            let (mut yes, mut cancel) = (false, false);
            ui.horizontal(|ui| {
                let mut main = |ui: &mut Ui| yes = widgets::dialog_button(ui, widgets::ButtonKind::Danger, "Change the rules", t, true).clicked();
                if MAIN_FIRST {
                    main(ui);
                }
                cancel = widgets::secondary_button(ui, "Cancel", t, true).clicked();
                if !MAIN_FIRST {
                    main(ui);
                }
            });
            (yes, cancel)
        });
    // Asked by a rule further down: the question is brought into sight.
    if ui.ctx().data_mut(|d| d.remove_temp::<bool>(to_show_id(account))).unwrap_or(false) {
        ui.scroll_to_rect(shown.response.rect, Some(egui::Align::Center));
    }
    let (yes, cancel) = shown.inner;
    if yes || cancel {
        ui.ctx().data_mut(|d| d.remove::<Change>(asked_id(account)));
    }
    if yes {
        ui.ctx().data_mut(|d| d.insert_temp(allowed_id(account), true));
        if let Some(act) = act_of(account, rules, change, true) {
            acts.push(act);
        }
    }
}

/// What a change does: its command, or its rule's form; `drop`, Outlook's copy of the rules goes
/// with it. `None` for a rule no longer there.
fn act_of(account: &str, rules: &ServerRules, change: Change, drop: bool) -> Option<Action> {
    let target = |id: Option<String>| ServerTarget { account: account.to_string(), id, drop_outlook_list: drop };
    Some(match change {
        Change::Run(cmd, mut params) => {
            if let Some(p) = params.as_object_mut() {
                p.insert("dropOutlookList".into(), json!(drop));
            }
            Action::Run(cmd, params)
        }
        Change::New => Action::Dialog(Dialog::EditRule(Box::new(RuleForm::for_server(target(None), None)))),
        Change::Edit(id) => {
            let r = rules.rules.iter().find(|r| r.id == id)?;
            Action::Dialog(Dialog::EditRule(Box::new(RuleForm::for_server(target(Some(id)), Some(r)))))
        }
    })
}

/// One rule on the server: its switch, name, what it does, and its buttons; the change asked
/// for, if any.
fn rule_row(ui: &mut Ui, s: &Session, t: &Tokens, account: &str, r: &ServerRule, (first, last): (bool, bool)) -> Option<Change> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("server-rule", account, &r.id))
            .max_rect(row.shrink2(vec2(8.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let ui = &mut inner;
    let run = |id: &'static str, extra: serde_json::Value| {
        let mut p = json!({"account": account, "id": r.id});
        if let (Some(p), Some(extra)) = (p.as_object_mut(), extra.as_object()) {
            p.extend(extra.clone());
        }
        Change::Run(id, p)
    };
    let mut wanted = None;
    let mut on = r.enabled;
    if ui.checkbox(&mut on, "").on_hover_text(tl!("On / off")).changed() {
        wanted = Some(run("rules.serverSwitch", json!({"on": on})));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        // Apart enough that Delete isn't hit for Edit beside it.
        ui.spacing_mut().item_spacing.x = 6.0;
        if !r.not_supported && widgets::tiny_icon_button(ui, Icon::Delete, "Delete", t).clicked() {
            wanted = Some(run("rules.serverDelete", json!({})));
        }
        if r.rule.is_some() && !r.not_supported && widgets::tiny_icon_button(ui, Icon::Edit, "Edit", t).clicked() {
            wanted = Some(Change::Edit(r.id.clone()));
        }
        if ui.add_enabled_ui(!last, |ui| widgets::tiny_icon_button(ui, Icon::ChevronDown, "Move down", t)).inner.clicked() {
            wanted = Some(run("rules.serverMove", json!({"up": false})));
        }
        if ui.add_enabled_ui(!first, |ui| widgets::tiny_icon_button(ui, Icon::ChevronUp, "Move up", t)).inner.clicked() {
            wanted = Some(run("rules.serverMove", json!({"up": true})));
        }
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if r.in_error {
                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                crate::icons::paint(ui.painter(), ir, Icon::Warning, t.warn);
            }
            let what = match &r.rule {
                Some(rule) => describe(s, rule),
                None => tl!("Made in another program: it can be turned on or off, moved or deleted here").to_string(),
            };
            let what = if r.in_error { format!("{} · {what}", tl!("The server can't run this rule as it is")) } else { what };
            let mut job = egui::text::LayoutJob::default();
            let strong = egui::TextFormat {
                font_id: theme::semibold(crate::sizes::BODY),
                color: if r.enabled { t.text } else { t.faint },
                ..Default::default()
            };
            job.append(&r.name, 0.0, strong);
            job.append(&what, 10.0, egui::TextFormat { font_id: theme::regular(crate::sizes::CAPTION), color: t.dim, ..Default::default() });
            // Cut short by the label itself (issue #214): a job's own wrapping gives way to the row's,
            // which runs on, and the note went under the row's buttons and past the dialog's edge.
            ui.add(egui::Label::new(job).selectable(false).truncate()).on_hover_text(format!("{}\n{what}", r.name));
        });
    });
    wanted
}
