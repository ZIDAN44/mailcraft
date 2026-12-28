//! Dialogs: rules, Search Folders, Quick Steps and the toolbar.

use super::*;
use crate::menus::Choices as _;

mod key_list;
mod quick_steps;
mod rules_list;
mod search_folders;
mod server_rules;
mod toolbar;
pub use key_list::KeyList;
pub use quick_steps::{QuickStepForm, StepMove};
pub use search_folders::{PresetKind, SEARCH_PRESETS, SearchFolderForm};
pub use server_rules::ServerTarget;
pub use toolbar::ToolbarForm;

pub(super) fn draw(ui: &mut Ui, d: &mut Dialog, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    match d {
        Dialog::Rules => rules_list::rules_list(ui, s, t, acts),
        Dialog::EditRule(f) => {
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, if f.index.is_some() { "Edit rule" } else { "New rule" });
            crate::widgets::Grid::new("rule").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |g| {
                g.cell(|ui| ui.label(tl!("Name")));
                g.cell(|ui| ui.add(crate::widgets::line_edit(&mut f.name).desired_width(ui.available_width())));
                g.end_row();
                // Mail arriving, or mail sent (issue #202): a rule on a server is for arriving mail.
                if f.server.is_none() {
                    let l = g.cell(|ui| ui.label(tl!("Applies to")));
                    let kinds = [false, true];
                    let said = |sent: bool| if sent { tl!("Mail you send") } else { tl!("Mail that arrives") };
                    g.cell(|ui| {
                        let r = egui::ComboBox::from_id_salt("rule-sent")
                            .width(ui.available_width())
                            .selected_text(said(f.sent))
                            .show_choices(ui, |ui| {
                                for k in kinds {
                                    ui.selectable_value(&mut f.sent, k, said(k));
                                }
                            })
                            .response
                            .labelled_by(l.id);
                        crate::drop_down::keys(ui, &r, &mut f.sent, &kinds);
                    });
                    g.end_row();
                    // The feeds send none.
                    if f.sent && f.scope.as_deref().is_some_and(mailcraft_engine::is_feeds_id) {
                        f.scope = None;
                    }
                    // Mail sent isn't list mail.
                    if f.sent && !f.test.for_sent() {
                        f.test = RuleTest::To;
                    }
                }
                // (The news feeds' own rules: for items arriving, never for mail sent.)
                let feeds = s.feeds_account().filter(|_| !f.sent).map(str::to_string);
                if f.server.is_none() && (s.mail_accounts().count() > 1 || feeds.is_some()) {
                    let l = g.cell(|ui| ui.label(tl!("For mail to")));
                    let mut scopes: Vec<Option<String>> = vec![None];
                    scopes.extend(s.mail_accounts().map(|a| Some(a.config.id.clone())));
                    scopes.extend(feeds.clone().map(Some));
                    let said = |x: &Option<String>| match x {
                        None => tl!("Every account").to_string(),
                        // (With none followed now, it's for those followed next.)
                        Some(id) if mailcraft_engine::is_feeds_id(id) => tl!("RSS feeds").to_string(),
                        Some(id) => s.account(id).map_or_else(|| id.clone(), |a| a.config.email.clone()),
                    };
                    g.cell(|ui| {
                        let r = egui::ComboBox::from_id_salt("rule-scope")
                            .width(ui.available_width())
                            .selected_text(said(&f.scope))
                            .show_choices(ui, |ui| {
                                for x in &scopes {
                                    ui.selectable_value(&mut f.scope, x.clone(), said(x));
                                }
                            })
                            .response
                            .labelled_by(l.id);
                        crate::drop_down::keys(ui, &r, &mut f.scope, &scopes);
                    });
                    g.end_row();
                }
                // What an item of a feed has to look at, and what can be done with one.
                let for_feeds = f.scope.as_deref().is_some_and(mailcraft_engine::is_feeds_id);
                let named_a_feed = f.test == RuleTest::Feed;
                if for_feeds && !f.test.for_feeds() || !for_feeds && f.test == RuleTest::Feed {
                    f.test = RuleTest::Subject;
                }
                if for_feeds && !f.action.for_feeds() {
                    f.action = RuleDo::MarkRead;
                    f.target.clear();
                }
                let l = g.cell(|ui| ui.label(tl!("Condition")));
                // What the server can run: Exchange's rules say less than MailCraft's; Sieve's
                // say what MailCraft's do (issue #243).
                let exchange = f.server.as_ref().is_some_and(|t| s.account(&t.account).is_some_and(|a| a.config.ews.is_some()));
                let tests: Vec<RuleTest> = RuleTest::ALL
                    .into_iter()
                    .filter(|x| {
                        (!exchange || x.on_server()) && (!f.sent || x.for_sent()) && if for_feeds { x.for_feeds() } else { *x != RuleTest::Feed }
                    })
                    .collect();
                g.cell(|ui| {
                    let r = egui::ComboBox::from_id_salt("rule-test")
                        .width(ui.available_width())
                        .selected_text(f.test.label())
                        .show_choices(ui, |ui| {
                            for x in tests.iter().copied() {
                                ui.selectable_value(&mut f.test, x, x.label());
                            }
                        })
                        .response
                        .labelled_by(l.id);
                    crate::drop_down::keys(ui, &r, &mut f.test, &tests);
                });
                g.end_row();
                // The feed's id isn't words to look for.
                if named_a_feed && f.test != RuleTest::Feed {
                    f.text.clear();
                }
                if f.test.needs_text() {
                    g.cell(|ui| ui.label(""));
                    g.cell(|ui| ui.add(crate::widgets::line_edit(&mut f.text).hint_text(tl!("Text or address")).desired_width(ui.available_width())));
                    g.end_row();
                }
                // The feed, by its id: a word looked for isn't one, nor the other way about.
                let feeds: Vec<String> = s.feeds().iter().map(|x| x.id.clone()).collect();
                if f.test == RuleTest::Feed {
                    let was = f.original.as_ref().map(shown).filter(|(test, ..)| *test == RuleTest::Feed).map(|(_, id, ..)| id);
                    if !feeds.contains(&f.text) && was.as_ref() != Some(&f.text) {
                        f.text = was.or_else(|| feeds.first().cloned()).unwrap_or_default();
                    }
                    g.cell(|ui| ui.label(""));
                    g.cell(|ui| {
                        let r = egui::ComboBox::from_id_salt("rule-feed")
                            .width(ui.available_width())
                            .selected_text(feed_label(s, &f.text))
                            .show_choices(ui, |ui| {
                                for x in &feeds {
                                    ui.selectable_value(&mut f.text, x.clone(), feed_label(s, x));
                                }
                            })
                            .response
                            .labelled_by(l.id);
                        crate::drop_down::keys(ui, &r, &mut f.text, &feeds);
                    });
                    g.end_row();
                }
                let l = g.cell(|ui| ui.label(tl!("Action")));
                let actions: Vec<RuleDo> =
                    RuleDo::ALL.into_iter().filter(|x| (!exchange || x.on_server()) && (!for_feeds || x.for_feeds())).collect();
                g.cell(|ui| {
                    let r = egui::ComboBox::from_id_salt("rule-do")
                        .width(ui.available_width())
                        .selected_text(f.action.label())
                        .show_choices(ui, |ui| {
                            for x in actions.iter().copied() {
                                if ui.selectable_value(&mut f.action, x, x.label()).changed() {
                                    f.target.clear();
                                }
                            }
                        })
                        .response
                        .labelled_by(l.id);
                    let was = f.action;
                    crate::drop_down::keys(ui, &r, &mut f.action, &actions);
                    if f.action != was {
                        f.target.clear();
                    }
                });
                g.end_row();
                match f.action {
                    RuleDo::MoveTo | RuleDo::CopyTo => {
                        let l = g.cell(|ui| ui.label(tl!("Folder")));
                        let shown = f
                            .account
                            .as_deref()
                            .and_then(|a| s.folder(a, &f.target))
                            .map(|x| format!("{} ({})", crate::i18n::folder(x), s.account(&x.account).map(|a| a.shown_name()).unwrap_or_default()))
                            .unwrap_or_else(|| tl!("Choose…").into());
                        // A rule on a server moves (or copies) mail to that mailbox's folders alone.
                        let server = f.server.as_ref().map(|x| x.account.clone());
                        let accounts: Vec<_> = s.mail_accounts().filter(|a| server.as_ref().is_none_or(|x| *x == a.config.id)).collect();
                        g.cell(|ui| {
                            let r = egui::ComboBox::from_id_salt("rule-folder")
                                .width(ui.available_width())
                                .selected_text(shown)
                                .show_choices(ui, |ui| {
                                    for a in &accounts {
                                        ui.label(RichText::new(a.shown_name()).small().color(t.faint));
                                        for x in a.folders.iter().filter(|x| x.selectable) {
                                            let on = f.account.as_deref() == Some(a.config.id.as_str()) && f.target == x.path;
                                            if ui.selectable_label(on, format!("{}{}", "    ".repeat(x.depth()), crate::i18n::folder(x))).clicked() {
                                                f.account = Some(a.config.id.clone());
                                                f.target = x.path.clone();
                                            }
                                        }
                                    }
                                })
                                .response
                                .labelled_by(l.id);
                            let folders: Vec<(Option<String>, String)> = accounts
                                .iter()
                                .flat_map(|a| a.folders.iter().filter(|x| x.selectable).map(|x| (Some(a.config.id.clone()), x.path.clone())))
                                .collect();
                            let mut at = (f.account.clone(), f.target.clone());
                            crate::drop_down::keys(ui, &r, &mut at, &folders);
                            (f.account, f.target) = at;
                        });
                        g.end_row();
                    }
                    RuleDo::Categorize => {
                        let l = g.cell(|ui| ui.label(tl!("Category")));
                        let shown = if f.target.is_empty() { tl!("Choose…").to_string() } else { tl!(&f.target).to_string() };
                        g.cell(|ui| {
                            let r = egui::ComboBox::from_id_salt("rule-cat")
                                .width(ui.available_width())
                                .selected_text(shown)
                                .show_choices(ui, |ui| {
                                    for c in &s.prefs.categories {
                                        ui.selectable_value(&mut f.target, c.name.clone(), &c.name);
                                    }
                                })
                                .response
                                .labelled_by(l.id);
                            let names: Vec<String> = s.prefs.categories.iter().map(|c| c.name.clone()).collect();
                            crate::drop_down::keys(ui, &r, &mut f.target, &names);
                        });
                        g.end_row();
                    }
                    _ => {}
                }
            });
            ui.checkbox(&mut f.stop, tl!("Don't run later rules on mail this one matches"));
            if f.server.is_none() {
                let now = if f.sent {
                    tl!("Run it now on the mail already in Sent")
                } else if f.scope.is_some() && f.scope.as_deref() == s.feeds_account() {
                    tl!("Run it now on the items already here")
                } else {
                    tl!("Run it now on the mail already in the Inbox")
                };
                ui.checkbox(&mut f.run_now, now);
            }
            if let Some(e) = &f.error {
                field_error(ui, t, e);
            }
            let (ok, cancel) = buttons(ui, t, "Save", true);
            if ok {
                match (f.to_rule().and_then(|rule| Ok((rule, f.place_in(&s.rules)?))), &f.server) {
                    // A rule on the server: saved there (it's shown as the server has it).
                    (Ok((rule, _)), Some(x)) => {
                        f.error = None;
                        let p = json!({"account": x.account, "id": x.id, "rule": rule, "dropOutlookList": x.drop_outlook_list});
                        acts.push(Action::Submit("rules.serverSave", p));
                    }
                    (Ok((rule, place)), None) => {
                        let mut rules = s.rules.clone();
                        let at = match place {
                            Some(i) => {
                                let enabled = rules.get(i).is_none_or(|r| r.enabled);
                                if let Some(slot) = rules.get_mut(i) {
                                    *slot = Rule { enabled, ..rule };
                                }
                                i
                            }
                            None => {
                                rules.push(rule);
                                rules.len() - 1
                            }
                        };
                        f.error = None;
                        // Run once it's saved, and only then (`runNow`, read where the save is
                        // answered): run whatever came of the save, a save refused left the rule
                        // as it was before, and that one ran over the Inbox.
                        let run = if f.run_now { json!(at) } else { serde_json::Value::Null };
                        acts.push(Action::Submit("rules.set", json!({"rules": rules, "runNow": run})));
                    }
                    (Err(e), _) => f.error = Some(e),
                }
            }
            !cancel
        }
        Dialog::SearchFolder(f) => {
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, if f.original.is_some() { "Edit Search Folder" } else { "New Search Folder" });
            ui.add(
                egui::Label::new(RichText::new(tl!("Shows the mail it finds in every folder, except Deleted Items and Junk Email.")).color(t.dim))
                    .wrap(),
            );
            ui.add_space(8.0);
            let l = ui.label(RichText::new(tl!("Show")).color(t.dim).small());
            let before = f.preset;
            let r = egui::ComboBox::from_id_salt("search-folder-preset")
                .width(ui.available_width())
                .selected_text(tl!(f.preset.label()))
                .show_choices(ui, |ui| {
                    for (label, kind) in SEARCH_PRESETS {
                        ui.selectable_value(&mut f.preset, kind, tl!(label));
                    }
                })
                .response
                .labelled_by(l.id);
            let kinds: Vec<PresetKind> = SEARCH_PRESETS.iter().map(|(_, kind)| *kind).collect();
            crate::drop_down::keys(ui, &r, &mut f.preset, &kinds);
            if f.preset != before {
                f.apply_preset(before);
            }
            if f.preset == PresetKind::People {
                ui.add_space(6.0);
                ui.label(RichText::new(tl!("From these people (addresses or names, separated by commas)")).color(t.dim).small());
                ui.add(crate::widgets::line_edit(&mut f.people).hint_text("ana@example.com, Jun").desired_width(f32::INFINITY));
            }
            if f.preset == PresetKind::Custom {
                ui.add_space(6.0);
                ui.label(RichText::new(tl!("Search for")).color(t.dim).small());
                ui.add(crate::widgets::line_edit(&mut f.query).hint_text("from:ana subject:invoice has:attachment").desired_width(f32::INFINITY));
            }
            ui.add_space(6.0);
            ui.label(RichText::new(tl!("Name")).color(t.dim).small());
            let r = ui.add(crate::widgets::line_edit(&mut f.name).desired_width(f32::INFINITY));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if let Some(e) = &f.error {
                ui.add_space(4.0);
                field_error(ui, t, e);
            }
            let query = f.final_query();
            let ready = !f.name.trim().is_empty() && !query.trim().is_empty();
            let (ok, cancel) = buttons(ui, t, if f.original.is_some() { "Save" } else { "Create" }, ready);
            if (ok || enter) && ready {
                let p = match &f.original {
                    Some(old) => json!({"name": old, "newName": f.name.trim(), "query": query}),
                    None => json!({"name": f.name.trim(), "query": query}),
                };
                acts.push(Action::Submit(if f.original.is_some() { "searchFolder.edit" } else { "searchFolder.create" }, p));
            }
            !cancel
        }
        Dialog::Keys(f) => key_list::show(ui, f, t),
        Dialog::Toolbar(f) => toolbar::customize(ui, f, s, t, acts),
        Dialog::QuickStep(f) => {
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, if f.original.is_some() { "Edit Quick Step" } else { "New Quick Step" });
            ui.add(
                egui::Label::new(
                    RichText::new(tl!("Done to the selected mail in one click; the first nine also with Ctrl+Shift+1 to 9.")).color(t.dim),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            ui.label(RichText::new(tl!("Name")).color(t.dim).small());
            let r = ui.add(crate::widgets::line_edit(&mut f.name).hint_text(tl!("Done")).desired_width(f32::INFINITY));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            quick_steps::forward_fields(ui, t, f);
            ui.checkbox(&mut f.read, tl!("Mark as read"));
            ui.checkbox(&mut f.flag, tl!("Flag"));
            ui.checkbox(&mut f.pin, tl!("Pin"));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let l = ui.label(tl!("Categorize"));
                let shown = if f.category.is_empty() { tl!("None").to_string() } else { f.category.clone() };
                let r = egui::ComboBox::from_id_salt("quick-step-category")
                    .width(220.0)
                    .selected_text(shown)
                    .show_choices(ui, |ui| {
                        ui.selectable_value(&mut f.category, String::new(), tl!("None"));
                        for c in &s.prefs.categories {
                            ui.selectable_value(&mut f.category, c.name.clone(), c.name.as_str());
                        }
                    })
                    .response
                    .labelled_by(l.id);
                let names: Vec<String> = std::iter::once(String::new()).chain(s.prefs.categories.iter().map(|c| c.name.clone())).collect();
                crate::drop_down::keys(ui, &r, &mut f.category, &names);
            });
            ui.horizontal(|ui| {
                let l = ui.label(tl!("Then move to"));
                let mut choices =
                    vec![StepMove::Stay, StepMove::Role(FolderRole::Archive), StepMove::Role(FolderRole::Trash), StepMove::Role(FolderRole::Junk)];
                choices.extend(f.folders.iter().map(|p| StepMove::Folder(p.clone())));
                let r = egui::ComboBox::from_id_salt("quick-step-move")
                    .width(220.0)
                    .selected_text(QuickStepForm::move_label(s, &f.move_to))
                    .show_choices(ui, |ui| {
                        for c in &choices {
                            let label = QuickStepForm::move_label(s, c);
                            ui.selectable_value(&mut f.move_to, c.clone(), label);
                        }
                    })
                    .response
                    .labelled_by(l.id);
                crate::drop_down::keys(ui, &r, &mut f.move_to, &choices);
            });
            if let Some(e) = &f.error {
                ui.add_space(4.0);
                field_error(ui, t, e);
            }
            let ready = !f.name.trim().is_empty() && f.does_something() && f.forward_bad().is_none();
            if let Some(old) = f.original.clone() {
                ui.add_space(6.0);
                if ui.button(RichText::new(tl!("Delete this Quick Step")).color(t.danger)).clicked() {
                    acts.push(Action::Submit("quickStep.delete", json!({"name": old})));
                }
            }
            let (ok, cancel) = buttons(ui, t, if f.original.is_some() { "Save" } else { "Create" }, ready);
            if (ok || enter) && ready {
                let p = match &f.original {
                    Some(old) => json!({"name": old, "newName": f.name.trim(), "actions": f.actions(), "forward": f.forward()}),
                    None => json!({"name": f.name.trim(), "actions": f.actions(), "forward": f.forward()}),
                };
                acts.push(Action::Submit(if f.original.is_some() { "quickStep.edit" } else { "quickStep.create" }, p));
            }
            !cancel
        }
        // Every other kind is shown by its own group (`body`).
        _ => true,
    }
}

/// What the rule editor offers: one test and one action (rules made elsewhere can have more).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleTest {
    From,
    To,
    Subject,
    AnyText,
    HasAttachment,
    Bulk,
    ListId,
    /// One of a news feed's items: its text is the feed's id (issue #543).
    Feed,
    Every,
}

impl RuleTest {
    pub(super) const ALL: [RuleTest; 9] = [
        RuleTest::Feed,
        RuleTest::From,
        RuleTest::To,
        RuleTest::Subject,
        RuleTest::AnyText,
        RuleTest::HasAttachment,
        RuleTest::Bulk,
        RuleTest::ListId,
        RuleTest::Every,
    ];
    pub(super) fn label(self) -> &'static str {
        tl!(match self {
            RuleTest::From => "From contains",
            RuleTest::To => "To or Cc contains",
            RuleTest::Subject => "Subject contains",
            RuleTest::AnyText => "Sender, recipients or subject contain",
            RuleTest::HasAttachment => "Has attachments",
            RuleTest::Bulk => "Is a newsletter or list mail",
            RuleTest::ListId => "Mailing list (List-Id) contains",
            RuleTest::Feed => "Is from the feed",
            RuleTest::Every => "Every message",
        })
    }
    pub(super) fn needs_text(self) -> bool {
        !matches!(self, RuleTest::HasAttachment | RuleTest::Bulk | RuleTest::Feed | RuleTest::Every)
    }
    /// Whether a rule on an Exchange server can look at it (issue #139).
    pub(super) fn on_server(self) -> bool {
        !matches!(self, RuleTest::AnyText | RuleTest::Bulk | RuleTest::ListId | RuleTest::Feed | RuleTest::Every)
    }
    /// Whether it says anything of a news feed's item, which is to nobody and has no files
    /// attached (issue #543).
    pub(super) fn for_feeds(self) -> bool {
        matches!(self, RuleTest::Feed | RuleTest::From | RuleTest::Subject | RuleTest::Every)
    }
    /// Whether it says anything of mail the user sends (issue #202).
    pub(super) fn for_sent(self) -> bool {
        !matches!(self, RuleTest::Bulk | RuleTest::ListId | RuleTest::Feed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleDo {
    MoveTo,
    CopyTo,
    Archive,
    Delete,
    Categorize,
    MarkRead,
    Flag,
    Pin,
}

impl RuleDo {
    /// Whether a rule on an Exchange server can do it (issue #139).
    pub(super) fn on_server(self) -> bool {
        !matches!(self, RuleDo::CopyTo | RuleDo::Flag | RuleDo::Pin)
    }
    /// Whether it can be done with a news feed's item, which stays in its feed's folder or goes to
    /// Deleted Items (issue #543).
    pub(super) fn for_feeds(self) -> bool {
        !matches!(self, RuleDo::MoveTo | RuleDo::CopyTo | RuleDo::Archive)
    }
    pub(super) const ALL: [RuleDo; 8] =
        [RuleDo::MoveTo, RuleDo::CopyTo, RuleDo::Archive, RuleDo::Delete, RuleDo::Categorize, RuleDo::MarkRead, RuleDo::Flag, RuleDo::Pin];
    pub(super) fn label(self) -> &'static str {
        tl!(match self {
            RuleDo::MoveTo => "Move to folder",
            RuleDo::CopyTo => "Copy to folder",
            RuleDo::Archive => "Archive",
            RuleDo::Delete => "Delete",
            RuleDo::Categorize => "Categorize",
            RuleDo::MarkRead => "Mark as read",
            RuleDo::Flag => "Flag",
            RuleDo::Pin => "Pin",
        })
    }
}

#[derive(Clone, Debug)]
pub struct RuleForm {
    /// The rule being changed (`None`: a new one).
    pub index: Option<usize>,
    pub name: String,
    pub test: RuleTest,
    pub text: String,
    pub action: RuleDo,
    /// A folder path (`MoveTo`, `CopyTo`) or a category name (`Categorize`).
    pub target: String,
    /// The account `target`'s folder is in (`MoveTo`, `CopyTo`).
    pub account: Option<String>,
    /// The account whose mail the rule is for (`None`: every account's). Apart from the move's
    /// folder's: a rule moves mail into another account's folder too, as Outlook's can (it
    /// became the rule's account, and the mail it was meant for never matched).
    pub scope: Option<String>,
    pub stop: bool,
    /// Run it on the mail already in the Inbox (or Sent) once saved (Outlook's "run this rule
    /// now").
    pub run_now: bool,
    /// On mail the user sends, not mail arriving (issue #202).
    pub sent: bool,
    pub error: Option<String>,
    /// The rule as it was when opened: what the editor doesn't show of it (more conditions or
    /// actions, "any" of them, the account it's for) is kept, and of what it shows only what was
    /// changed goes in.
    pub original: Option<Rule>,
    /// A rule on an Exchange account's server (issue #139); `None`: MailCraft's own.
    pub server: Option<ServerTarget>,
}

/// The texts of a rule that looks for any of several of one kind (a rule made in Outlook from
/// several people, or with several words, issue #214), and that kind.
fn any_of(r: &Rule) -> Option<(RuleTest, Vec<&str>)> {
    if r.match_all || r.conditions.len() < 2 {
        return None;
    }
    let mut test = None;
    let mut texts = Vec::new();
    for c in &r.conditions {
        let (kind, text) = match c {
            Condition::From(t) => (RuleTest::From, t),
            Condition::To(t) => (RuleTest::To, t),
            Condition::Subject(t) => (RuleTest::Subject, t),
            Condition::AnyText(t) => (RuleTest::AnyText, t),
            Condition::ListId(t) => (RuleTest::ListId, t),
            Condition::HasAttachment | Condition::Bulk | Condition::Feed(_) | Condition::Every => return None,
        };
        if *test.get_or_insert(kind) != kind {
            return None;
        }
        texts.push(text.as_str());
    }
    Some((test?, texts))
}

/// Between the texts of a rule that looks for any of several, as the editor shows them.
const ANY_OF: &str = "; ";

/// What the editor shows of a rule: its first condition (all its texts, separated by ";", when
/// it looks for any of several of one kind) and its first action.
fn shown(r: &Rule) -> (RuleTest, String, RuleDo, String) {
    let (test, text) = match (any_of(r), r.conditions.first()) {
        (Some((test, texts)), _) => (test, texts.join(ANY_OF)),
        (None, first) => shown_condition(first),
    };
    let (action, target) = match r.actions.first() {
        Some(RuleAction::MoveTo(f)) | Some(RuleAction::MoveToAccount { folder: f, .. }) => (RuleDo::MoveTo, f.clone()),
        Some(RuleAction::CopyTo { folder, .. }) => (RuleDo::CopyTo, folder.clone()),
        Some(RuleAction::MoveToRole(FolderRole::Trash)) | Some(RuleAction::Delete) => (RuleDo::Delete, String::new()),
        Some(RuleAction::MoveToRole(_)) => (RuleDo::Archive, String::new()),
        Some(RuleAction::Categorize(c)) => (RuleDo::Categorize, c.clone()),
        Some(RuleAction::MarkRead) => (RuleDo::MarkRead, String::new()),
        Some(RuleAction::Flag) => (RuleDo::Flag, String::new()),
        Some(RuleAction::Pin) | None => (RuleDo::Pin, String::new()),
    };
    (test, text, action, target)
}

/// What the editor shows of one condition.
fn shown_condition(c: Option<&Condition>) -> (RuleTest, String) {
    match c {
        Some(Condition::From(t)) => (RuleTest::From, t.clone()),
        Some(Condition::To(t)) => (RuleTest::To, t.clone()),
        Some(Condition::Subject(t)) => (RuleTest::Subject, t.clone()),
        Some(Condition::AnyText(t)) => (RuleTest::AnyText, t.clone()),
        Some(Condition::HasAttachment) => (RuleTest::HasAttachment, String::new()),
        Some(Condition::ListId(t)) => (RuleTest::ListId, t.clone()),
        Some(Condition::Feed(id)) => (RuleTest::Feed, id.clone()),
        Some(Condition::Every) => (RuleTest::Every, String::new()),
        Some(Condition::Bulk) | None => (RuleTest::Bulk, String::new()),
    }
}

/// The account the folder of `r`'s move or copy is in: the one it names, else the rule's own.
fn folder_account(r: &Rule) -> Option<String> {
    match r.actions.first() {
        Some(RuleAction::MoveToAccount { account, .. } | RuleAction::CopyTo { account: Some(account), .. }) => Some(account.clone()),
        _ => r.account.clone(),
    }
}

/// A move into `path` of `folder_account`, for a rule for `scope`'s mail: named by its account
/// when that isn't the rule's own.
fn move_action(scope: Option<&str>, folder_account: Option<&str>, path: &str) -> RuleAction {
    match folder_account {
        Some(a) if scope != Some(a) => RuleAction::MoveToAccount { account: a.to_string(), folder: path.to_string() },
        _ => RuleAction::MoveTo(path.to_string()),
    }
}

/// `new` in the place of a list's first, or as its only one.
fn put_first<T>(list: &mut Vec<T>, new: T) {
    match list.first_mut() {
        Some(first) => *first = new,
        None => list.push(new),
    }
}

impl RuleForm {
    pub(crate) fn to_rule(&self) -> Result<Rule, String> {
        if self.name.trim().is_empty() {
            return Err(tl!("Give the rule a name").to_string());
        }
        if self.test.needs_text() && self.text.trim().is_empty() {
            return Err(tl!("Say what to look for").to_string());
        }
        let make = |t: &str| {
            let t = t.trim().to_string();
            match self.test {
                RuleTest::From => Condition::From(t),
                RuleTest::To => Condition::To(t),
                RuleTest::Subject => Condition::Subject(t),
                RuleTest::AnyText => Condition::AnyText(t),
                RuleTest::HasAttachment => Condition::HasAttachment,
                RuleTest::Bulk => Condition::Bulk,
                RuleTest::Every => Condition::Every,
                RuleTest::ListId => Condition::ListId(t),
                RuleTest::Feed => Condition::Feed(t),
            }
        };
        let condition = make(&self.text);
        let action = match self.action {
            RuleDo::MoveTo | RuleDo::CopyTo if self.target.is_empty() => return Err(tl!("Pick a folder").to_string()),
            RuleDo::MoveTo => move_action(self.scope.as_deref(), self.account.as_deref(), &self.target),
            // Named by its account when that isn't the rule's own, as a move.
            RuleDo::CopyTo => {
                RuleAction::CopyTo { account: self.account.clone().filter(|a| self.scope.as_ref() != Some(a)), folder: self.target.clone() }
            }
            RuleDo::Archive => RuleAction::MoveToRole(FolderRole::Archive),
            RuleDo::Delete => RuleAction::Delete,
            RuleDo::Categorize if self.target.is_empty() => return Err(tl!("Pick a category").to_string()),
            RuleDo::Categorize => RuleAction::Categorize(self.target.clone()),
            RuleDo::MarkRead => RuleAction::MarkRead,
            RuleDo::Flag => RuleAction::Flag,
            RuleDo::Pin => RuleAction::Pin,
        };
        let Some(original) = &self.original else {
            return Ok(Rule {
                name: self.name.trim().to_string(),
                enabled: true,
                account: self.scope.clone(),
                conditions: vec![condition],
                match_all: true,
                actions: vec![action],
                stop: self.stop,
                sent: self.sent,
            });
        };
        let (test, text, act, target) = shown(original);
        let mut rule = Rule { name: self.name.trim().to_string(), stop: self.stop, sent: self.sent, account: self.scope.clone(), ..original.clone() };
        if self.test != test || self.text.trim() != text.trim() {
            match any_of(original) {
                // Any of several (issue #214): each the box holds, separated by ";".
                Some(_) if self.test.needs_text() => {
                    let each: Vec<Condition> = self.text.split(';').filter(|t| !t.trim().is_empty()).map(make).collect();
                    if each.is_empty() {
                        return Err(tl!("Say what to look for").to_string());
                    }
                    rule.conditions = each;
                }
                Some(_) => rule.conditions = vec![condition],
                None => put_first(&mut rule.conditions, condition),
            }
        }
        // A move named again when its folder, or whose mail the rule is for, changed (a folder of
        // the rule's own account is named without it).
        let moved_elsewhere =
            matches!(self.action, RuleDo::MoveTo | RuleDo::CopyTo) && (self.account != folder_account(original) || self.scope != original.account);
        if self.action != act || self.target != target || moved_elsewhere {
            put_first(&mut rule.actions, action);
        }
        Ok(rule)
    }

    /// Where the rule being edited is in `rules` now: at its place, or wherever it went to (on
    /// or off by now). Never another put in its place meanwhile, which Save wrote over (found
    /// in GHSA-j6hp-9m89-5m2c's twenty-eighth review). `None`: a new one.
    /// One on the server has none here: it's told by its id there (found in the twenty-ninth
    /// review: looked for here too, no change to one could be saved).
    fn place_in(&self, rules: &[Rule]) -> Result<Option<usize>, String> {
        if self.server.is_some() {
            return Ok(None);
        }
        let (Some(at), Some(was)) = (self.index, &self.original) else { return Ok(None) };
        let same = |r: &Rule| Rule { enabled: was.enabled, ..r.clone() } == *was;
        if rules.get(at).is_some_and(same) {
            return Ok(Some(at));
        }
        match rules.iter().position(same) {
            Some(at) => Ok(Some(at)),
            None => Err(tl!("This rule changed after you opened it: open it again").to_string()),
        }
    }

    pub(crate) fn from_rule(index: usize, r: &Rule) -> RuleForm {
        let (test, text, action, target) = shown(r);
        RuleForm {
            index: Some(index),
            name: r.name.clone(),
            test,
            text,
            action,
            target,
            account: folder_account(r),
            scope: r.account.clone(),
            stop: r.stop,
            run_now: false,
            sent: r.sent,
            error: None,
            original: Some(r.clone()),
            server: None,
        }
    }

    /// A rule on an account's server: a new one (moving to one of its folders, the first
    /// offered), or `existing` as MailCraft can say it.
    pub(crate) fn for_server(target: ServerTarget, existing: Option<&mailcraft_engine::model::organize::ServerRule>) -> RuleForm {
        let account = Some(target.account.clone());
        match existing.and_then(|r| r.rule.as_ref()) {
            Some(rule) => RuleForm { server: Some(target), ..RuleForm::from_rule(0, rule) },
            None => RuleForm {
                index: None,
                name: String::new(),
                test: RuleTest::Subject,
                text: String::new(),
                action: RuleDo::MoveTo,
                target: String::new(),
                scope: account.clone(),
                account,
                stop: false,
                run_now: false,
                sent: false,
                error: None,
                original: None,
                server: Some(target),
            },
        }
    }
}

/// What each rule does, in words, and its name and that in lower case for the find box: kept
/// between frames, and made again only when the rules, the language or the folders change.
struct RuleLines {
    rules: Vec<Rule>,
    key: u64,
    what: Vec<String>,
    found: Vec<(String, String)>,
}

/// The Rules dialog's lines for `s.rules` (see `RuleLines`).
fn rule_lines(ctx: &egui::Context, s: &Session) -> std::sync::Arc<RuleLines> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // The language the lines are in, itself: two languages can word a template alike.
    crate::i18n::current().code().hash(&mut h);
    // A move names its folder as the folder pane does, by each folder's delimiter.
    for f in s.accounts.iter().flat_map(|a| &a.folders) {
        (&f.path, f.delimiter).hash(&mut h);
    }
    let key = h.finish();
    let id = egui::Id::unique("rules-lines");
    if let Some(kept) = ctx.data(|d| d.get_temp::<std::sync::Arc<RuleLines>>(id))
        && kept.key == key
        && kept.rules == s.rules
    {
        return kept;
    }
    let what: Vec<String> = s.rules.iter().map(|r| describe(s, r)).collect();
    let found = s.rules.iter().zip(&what).map(|(r, w)| (r.name.to_lowercase(), w.to_lowercase())).collect();
    let lines = std::sync::Arc::new(RuleLines { rules: s.rules.clone(), key, what, found });
    ctx.data_mut(|d| d.insert_temp(id, lines.clone()));
    lines
}

/// A folder as the folder pane names it, with the folders it's in: `Inbox › gzamer`.
pub(super) fn folder_path_label(s: &Session, path: &str) -> String {
    // The folder's own delimiter; "/" (the commonest) for one not synced yet.
    let delimiter = s.accounts.iter().flat_map(|a| &a.folders).find(|f| f.path == path).map_or(Some('/'), |f| f.delimiter);
    path_label(path, delimiter)
}

/// [`folder_path_label`] of a folder whose delimiter is known: another account's of the same path
/// may have another.
pub(crate) fn path_label(path: &str, delimiter: Option<char>) -> String {
    let decoded = mailcraft_engine::model::utf7::decode(path);
    let parts: Vec<&str> = match delimiter {
        Some(d) => decoded.split(d).collect(),
        None => vec![decoded.as_str()],
    };
    parts
        .iter()
        .enumerate()
        .map(|(i, p)| if i == 0 && p.eq_ignore_ascii_case("INBOX") { tl!("Inbox").to_string() } else { crate::i18n::tc("folder", p).to_string() })
        .collect::<Vec<_>>()
        .join(" › ")
}

/// The feed whose id is `id` as the folder pane calls it.
fn feed_label(s: &Session, id: &str) -> String {
    let folder = s.feeds().iter().find(|f| f.id == id).and_then(|f| s.folder(s.feeds_account()?, &f.folder));
    folder.map_or_else(|| tl!("A feed you no longer follow").to_string(), crate::i18n::folder)
}

/// One line describing a rule.
pub(crate) fn describe(s: &Session, r: &Rule) -> String {
    let cond = r
        .conditions
        .iter()
        // (Beside others it says nothing: alone, it's said below.)
        .filter(|c| **c != Condition::Every)
        .map(|c| match c {
            Condition::From(t) => tf!("from “{text}”", text = t),
            Condition::To(t) => tf!("to “{text}”", text = t),
            Condition::Subject(t) => tf!("subject has “{text}”", text = t),
            Condition::AnyText(t) => tf!("mentions “{text}”", text = t),
            Condition::HasAttachment => tl!("has attachments").to_string(),
            Condition::Bulk => tl!("is list mail").to_string(),
            Condition::ListId(t) => tf!("is from the list “{text}”", text = t),
            Condition::Feed(id) => tf!("is from the feed “{feed}”", feed = feed_label(s, id)),
            Condition::Every => tl!("Every message").to_string(),
        })
        .collect::<Vec<_>>()
        .join(&format!(" {} ", if r.match_all { tl!("and") } else { tl!("or") }));
    let act = describe_actions(s, &r.actions);
    let every = |c: &Condition| *c == Condition::Every;
    if !r.conditions.is_empty() && if r.match_all { r.conditions.iter().all(every) } else { r.conditions.iter().any(every) } {
        return if r.sent { tf!("Every message you send: {action}", action = act) } else { tf!("Every message: {action}", action = act) };
    }
    if r.sent {
        tf!("If mail you send {condition}: {action}", condition = cond, action = act)
    } else {
        tf!("If it {condition}: {action}", condition = cond, action = act)
    }
}

/// What a rule or a Quick Step does, in words: each action, in order.
pub(crate) fn describe_actions(s: &Session, actions: &[RuleAction]) -> String {
    actions
        .iter()
        .map(|a| match a {
            RuleAction::MoveTo(f) => tf!("move to {folder}", folder = folder_path_label(s, f)),
            RuleAction::MoveToAccount { account, folder } => {
                let email = s.account(account).map_or(account.as_str(), |a| a.config.email.as_str());
                tf!("move to {folder}", folder = format!("{} ({email})", folder_path_label(s, folder)))
            }
            RuleAction::CopyTo { account: None, folder } => tf!("copy to {folder}", folder = folder_path_label(s, folder)),
            RuleAction::CopyTo { account: Some(account), folder } => {
                let email = s.account(account).map_or(account.as_str(), |a| a.config.email.as_str());
                tf!("copy to {folder}", folder = format!("{} ({email})", folder_path_label(s, folder)))
            }
            RuleAction::MoveToRole(role) => tf!("move to {folder}", folder = crate::i18n::tc("folder", role.label().unwrap_or("folder"))),
            RuleAction::MarkRead => tl!("mark read").to_string(),
            RuleAction::Flag => tl!("flag").to_string(),
            RuleAction::Pin => tl!("pin").to_string(),
            RuleAction::Categorize(c) => tf!("categorize {category}", category = c),
            RuleAction::Delete => tl!("delete").to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
