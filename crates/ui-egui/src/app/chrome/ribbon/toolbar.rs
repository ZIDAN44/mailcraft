//! A module's toolbar as the user made it (issue #380): its buttons in their order, in groups,
//! what any module's toolbar can have (another module's New, Send / Receive), and the way to
//! change it.

use mailcraft_engine::toolbar::{ToolbarItem, toolbar_code, toolbar_shown};

use super::mail_tabs::enabled;
use crate::*;

/// The buttons of `module`'s toolbar as they stand, one after another: a line between two
/// groups, and on the classic ribbon (`captions`) each group's name under it. What isn't to be
/// drawn now (`shows`: Side by side with one calendar) leaves no line of its own.
pub(super) fn row(
    ui: &mut Ui,
    s: &Session,
    t: &Tokens,
    module: Module,
    captions: bool,
    shows: impl Fn(&ToolbarItem) -> bool,
    mut draw: impl FnMut(&mut Ui, &ToolbarItem, &mut Vec<Action>),
    acts: &mut Vec<Action>,
) {
    let items: Vec<ToolbarItem> = toolbar_shown(module, s.prefs.toolbars.get(toolbar_code(module))).into_iter().filter(|i| shows(i)).collect();
    // Nothing on it: the way to put something there, in its place.
    if items.is_empty() {
        if widgets::tool_button(ui, Icon::Plus, "Customize toolbar…", t, true).clicked() {
            acts.push(Action::Dialog(Dialog::customize_toolbar(module)));
        }
        return;
    }
    for (n, item) in items.iter().enumerate() {
        if let Some(before) = n.checked_sub(1).and_then(|b| items.get(b))
            && before.group != item.group
        {
            if captions {
                widgets::group(ui, t, before.group, false);
            } else {
                widgets::group_sep(ui, t);
            }
        }
        draw(ui, item, acts);
    }
    if captions && let Some(last) = items.last() {
        widgets::group(ui, t, last.group, true);
    }
}

/// What any module's toolbar can have, drawn: another module's New (as a button, the module's
/// own being the filled one) and Send / Receive. False for what isn't one of them.
pub(super) fn shared_item(ui: &mut Ui, s: &Session, t: &Tokens, id: &'static str, acts: &mut Vec<Action>) -> bool {
    let any = !s.accounts.is_empty();
    match id {
        "mail.new" => {
            if widgets::tool_button(ui, Icon::NewMail, "New mail", t, enabled(s, id)).on_hover_text(tl!("New mail (Ctrl+N)")).clicked() {
                acts.push(Action::Run("mail.new", json!({})));
            }
        }
        "event.create" => {
            if widgets::tool_button(ui, Icon::Calendar, "New event", t, any).clicked() {
                acts.push(Action::Dialog(Dialog::new_event(s, None)));
            }
        }
        "task.create" => {
            if widgets::tool_button(ui, Icon::Task, "New task", t, any).clicked() {
                acts.push(Action::Dialog(Dialog::new_task(s, None)));
            }
        }
        "contact.create" => {
            if widgets::tool_button(ui, Icon::PersonAdd, "New contact", t, any).clicked() {
                acts.push(Action::Dialog(Dialog::new_contact()));
            }
        }
        "note.create" => {
            if widgets::tool_button(ui, Icon::Note, "New note", t, any).clicked() {
                acts.push(Action::NewNote);
            }
        }
        "mail.sync" => {
            if widgets::tool_button(ui, Icon::Sync, "Send / Receive all folders", t, enabled(s, id)).on_hover_text("F9").clicked() {
                acts.push(Action::Run(id, json!({})));
            }
        }
        "folder.sync" => {
            if widgets::tool_button(ui, Icon::Folder, "Update folder", t, enabled(s, id)).on_hover_text("Shift+F9").clicked() {
                acts.push(Action::Run(id, json!({})));
            }
        }
        "outbox.send" => {
            if widgets::tool_button(ui, Icon::Send, "Send all", t, enabled(s, id) && !s.prefs.work_offline)
                .on_hover_text(tl!("Send what's waiting in the Outbox"))
                .clicked()
            {
                acts.push(Action::Run(id, json!({})));
            }
        }
        "mail.markAllRead" => {
            if widgets::tool_button(ui, Icon::Read, "Mark all as read", t, enabled(s, id)).clicked() {
                acts.push(Action::Run(id, json!({})));
            }
        }
        _ => return false,
    }
    true
}

/// A toolbar button's icon, as the list of them shows it (Customize toolbar).
pub(crate) fn icon(id: &str) -> Icon {
    match id {
        "mail.new" => Icon::NewMail,
        "mail.delete" | "contact.delete" | "task.delete" | "note.delete" => Icon::Delete,
        "mail.archive" => Icon::Archive,
        "mail.junk" => Icon::Junk,
        "mail.move" => Icon::Move,
        "quickStep.list" => Icon::Steps,
        "rules.list" => Icon::Rules,
        "mail.reply" => Icon::Reply,
        "mail.replyAll" => Icon::ReplyAll,
        "mail.forward" => Icon::Forward,
        "mail.toggleRead" => Icon::Unread,
        "mail.markAllRead" => Icon::Read,
        "mail.flag" => Icon::Flag,
        "mail.categorize" | "note.update" => Icon::Tag,
        "mail.pin" => Icon::Pin,
        "mail.snooze" => Icon::Clock,
        "list.filter" => Icon::Funnel,
        "mail.sync" => Icon::Sync,
        "folder.sync" => Icon::Folder,
        "outbox.send" => Icon::Send,
        "event.create" | "calendar.sideBySide" => Icon::Calendar,
        "task.create" | "task.complete" => Icon::Task,
        "contact.create" => Icon::PersonAdd,
        "note.create" => Icon::Note,
        "calendar.findFree" => Icon::Timer,
        "calendar.exportPdf" | "people.exportPdf" | "tasks.exportPdf" => Icon::Print,
        "calendar.view" => Icon::ViewWeek,
        "contact.update" => Icon::Edit,
        "view.people" => Icon::People,
        "task.update" => Icon::PopOut,
        "task.arrange" | "note.arrange" => Icon::Sort,
        _ => Icon::Plus,
    }
}

/// The ribbon's right-click menu: the module's toolbar changed.
pub(crate) fn customize_menu(ui: &mut Ui, s: &Session, acts: &mut Vec<Action>) {
    if ui.button(tl!("Customize toolbar…")).clicked() {
        acts.push(Action::Dialog(Dialog::customize_toolbar(s.module)));
        ui.close();
    }
}
