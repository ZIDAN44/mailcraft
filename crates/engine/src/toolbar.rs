//! The toolbar each module shows on its Home tab (issue #380): the commands that can be on it, in
//! the order they come, which of them are there until the user changes it, and the user's own
//! set ([`crate::Prefs::toolbars`], changed with `view.toolbar`).

use crate::Module;

/// One button (or a few that go together) that can be on a module's toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolbarItem {
    /// Its id: the command it runs (`mail.delete`), or for one opening a menu of commands, the
    /// command they're about (`rules.list` for Rules).
    pub id: &'static str,
    /// What it's called, in English (the window translates it).
    pub label: &'static str,
    /// The group it's drawn in: named under it on the classic ribbon, a line before the next.
    pub group: &'static str,
    /// On the toolbar until the user changes it.
    pub default: bool,
}

const fn on(id: &'static str, label: &'static str, group: &'static str) -> ToolbarItem {
    ToolbarItem { id, label, group, default: true }
}

const fn off(id: &'static str, label: &'static str, group: &'static str) -> ToolbarItem {
    ToolbarItem { id, label, group, default: false }
}

/// Mail's: Home's buttons, then what can be added.
const MAIL: &[ToolbarItem] = &[
    on("mail.new", "New mail", "New"),
    on("mail.delete", "Delete", "Delete"),
    on("mail.archive", "Archive", "Delete"),
    on("mail.junk", "Report junk", "Delete"),
    on("mail.move", "Move to", "Move"),
    on("quickStep.list", "Quick steps", "Move"),
    on("rules.list", "Rules", "Move"),
    on("mail.reply", "Reply", "Respond"),
    on("mail.replyAll", "Reply all", "Respond"),
    on("mail.forward", "Forward", "Respond"),
    on("mail.toggleRead", "Mark read or unread", "Tags"),
    on("mail.flag", "Flag", "Tags"),
    on("mail.categorize", "Categorize", "Tags"),
    on("mail.pin", "Pin", "Tags"),
    on("mail.snooze", "Snooze", "Tags"),
    on("list.filter", "Filter", "Find"),
    off("mail.markAllRead", "Mark all as read", "Tags"),
    off("mail.sync", "Send / Receive all folders", "Send & Receive"),
    off("folder.sync", "Update folder", "Send & Receive"),
    off("outbox.send", "Send all", "Send & Receive"),
    off("event.create", "New event", "New"),
    off("task.create", "New task", "New"),
    off("contact.create", "New contact", "New"),
    off("note.create", "New note", "New"),
];

const CALENDAR: &[ToolbarItem] = &[
    on("event.create", "New event", "New"),
    on("calendar.findFree", "Meeting length", "Free time"),
    on("calendar.sideBySide", "Side by side", "Free time"),
    on("calendar.exportPdf", "Print", "Print"),
    off("calendar.view", "Calendar views", "Views"),
    off("mail.new", "New mail", "New"),
    off("task.create", "New task", "New"),
    off("contact.create", "New contact", "New"),
    off("note.create", "New note", "New"),
    off("mail.sync", "Send / Receive all folders", "Send & Receive"),
];

const PEOPLE: &[ToolbarItem] = &[
    on("contact.create", "New contact", "New"),
    on("contact.update", "Edit", "Contact"),
    on("contact.delete", "Delete", "Contact"),
    on("people.exportPdf", "Print", "Print"),
    on("view.people", "People views", "Views"),
    off("mail.new", "New mail", "New"),
    off("event.create", "New event", "New"),
    off("task.create", "New task", "New"),
    off("note.create", "New note", "New"),
    off("mail.sync", "Send / Receive all folders", "Send & Receive"),
];

const TASKS: &[ToolbarItem] = &[
    on("task.create", "New task", "New"),
    on("task.update", "Open", "Task"),
    on("task.complete", "Mark complete", "Task"),
    on("task.delete", "Delete", "Task"),
    on("tasks.exportPdf", "Print", "Print"),
    on("task.arrange", "Arrange by", "Views"),
    off("mail.new", "New mail", "New"),
    off("event.create", "New event", "New"),
    off("contact.create", "New contact", "New"),
    off("note.create", "New note", "New"),
    off("mail.sync", "Send / Receive all folders", "Send & Receive"),
];

const NOTES: &[ToolbarItem] = &[
    on("note.create", "New note", "New"),
    on("note.delete", "Delete", "Note"),
    on("note.update", "Color", "Note"),
    on("note.arrange", "Arrange by", "Views"),
    off("mail.new", "New mail", "New"),
    off("event.create", "New event", "New"),
    off("task.create", "New task", "New"),
    off("contact.create", "New contact", "New"),
    off("mail.sync", "Send / Receive all folders", "Send & Receive"),
];

/// Every module with a toolbar, as `view.module` names them.
pub const TOOLBAR_MODULES: [(Module, &str); 5] =
    [(Module::Mail, "mail"), (Module::Calendar, "calendar"), (Module::People, "people"), (Module::Tasks, "tasks"), (Module::Notes, "notes")];

/// How many buttons a toolbar holds at most (more than any module has to offer).
pub const TOOLBAR_MAX: usize = 64;

/// What can be on `module`'s toolbar, in the order the toolbar has them by default.
pub fn toolbar_items(module: Module) -> &'static [ToolbarItem] {
    match module {
        Module::Mail => MAIL,
        Module::Calendar => CALENDAR,
        Module::People => PEOPLE,
        Module::Tasks => TASKS,
        Module::Notes => NOTES,
    }
}

/// The module `code` names (`mail`, `calendar`…).
pub fn toolbar_module(code: &str) -> Option<Module> {
    TOOLBAR_MODULES.iter().find(|(_, c)| *c == code).map(|(m, _)| *m)
}

/// `module`'s code, as `view.module` and [`crate::Prefs::toolbars`] name it.
pub fn toolbar_code(module: Module) -> &'static str {
    TOOLBAR_MODULES.iter().find(|(m, _)| *m == module).map_or("mail", |(_, c)| c)
}

/// `module`'s toolbar as it stands: the user's own set when there's one (what it names that
/// isn't, or is no longer, one of the module's is left out, and each is there once), else the
/// default.
pub fn toolbar_shown(module: Module, saved: Option<&Vec<String>>) -> Vec<ToolbarItem> {
    let items = toolbar_items(module);
    match saved {
        None => items.iter().filter(|i| i.default).copied().collect(),
        Some(ids) => {
            let mut shown: Vec<ToolbarItem> = Vec::new();
            for id in ids.iter().take(TOOLBAR_MAX) {
                if let Some(item) = items.iter().find(|i| i.id == id)
                    && !shown.iter().any(|s| s.id == item.id)
                {
                    shown.push(*item);
                }
            }
            shown
        }
    }
}
