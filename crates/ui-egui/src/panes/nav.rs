//! The folder pane: Favorites, then each account's folders as a tree with unread counts, and
//! after it the shared mailboxes it opens, each a mailbox of its own as Outlook shows them.
//! Messages dragged from the list drop onto a folder to move them; a folder dragged onto another
//! moves inside it; an account dragged onto another takes its place; held at the pane's top or
//! bottom, any of them scrolls it. Right-click a folder to create, rename, move, delete or pin it
//! to Favorites. Favorites, accounts and folders with folders in them collapse, and stay so from
//! one start to the next.

use egui::{RichText, Sense, Ui, vec2};
use mailcraft_engine::model::{Folder, FolderRole};
use mailcraft_engine::{Session, View};
use serde_json::json;

use crate::icons::{self, Icon};
use crate::list::DragKeys;
use crate::theme::{self, Tokens};
use crate::{Action, Dialog};

mod edges;
mod folder_rows;
mod mailboxes;
mod rows;
use folder_rows::{dropped_mail, folder_row};
use mailboxes::{move_items, section_drag, shared_section};
use rows::{CORNER, Count, RowIs, corner_inset, corner_row, corner_top, row, section_header};

pub(crate) fn role_icon(role: FolderRole) -> Icon {
    match role {
        FolderRole::Inbox => Icon::Inbox,
        FolderRole::Drafts => Icon::Drafts,
        FolderRole::Sent => Icon::Sent,
        FolderRole::Archive => Icon::Archive,
        FolderRole::Junk => Icon::Junk,
        FolderRole::Trash => Icon::Delete,
        FolderRole::Other => Icon::Folder,
    }
}

/// What a dragged folder carries.
pub struct DragFolder {
    pub account: String,
    pub path: String,
}

/// What a dragged account carries (its id).
pub struct DragAccount(pub String);

/// What of kind `P` was dropped on `resp` this frame. egui takes what's carried before it looks
/// at its kind (`DragAndDrop::take_payload`), so asking for another kind first threw a dropped
/// folder away (issue #181): it's taken only when it's this kind.
fn dropped<P: std::any::Any + Send + Sync>(resp: &egui::Response) -> Option<std::sync::Arc<P>> {
    if egui::DragAndDrop::has_payload_of_type::<P>(&resp.ctx) { resp.dnd_release_payload::<P>() } else { None }
}

/// The key a folder is collapsed under (see `Prefs::collapsed`).
fn folder_key(account: &str, path: &str) -> String {
    format!("folder:{account}/{path}")
}

/// An account's folder tree as the pane shows it this frame: which folders have folders in them
/// and which of those are collapsed, read from slices of the folders' paths (no string is made
/// for a folder or its ancestors).
struct Tree<'a> {
    /// Every folder some folder is inside.
    parents: std::collections::HashSet<&'a str>,
    /// The account's folders collapsed (`Prefs::collapsed`'s `folder:{account}/{path}`).
    collapsed: std::collections::HashSet<&'a str>,
    /// The unread mail in each collapsed folder's folders, out of sight in it ([`waits_inside`]).
    inside: std::collections::HashMap<&'a str, u32>,
}

/// A folder with folders in it, as its row shows it.
#[derive(Clone, Copy)]
struct Fold {
    collapsed: bool,
    /// The unread mail in the folders it hides; 0 for one that's open.
    inside: u32,
}

/// Whether a folder's unread mail is counted on the collapsed folder it's hidden in (issue #622):
/// not junk, nor a folder that was deleted (`trash`, the account's Deleted Items); nor Gmail's
/// own folders beside those (Starred, Important), which list mail that's in the Inbox too.
fn waits_inside(f: &Folder, trash: &std::collections::HashSet<&str>) -> bool {
    f.look() != FolderRole::Junk
        && !["[Gmail]/", "[Google Mail]/"].iter().any(|top| f.path.starts_with(top))
        && !f.ancestors().any(|up| trash.contains(up))
}

impl<'a> Tree<'a> {
    fn new(s: &'a Session, a: &'a mailcraft_engine::AccountState) -> Self {
        let id = a.config.id.as_str();
        let collapsed: std::collections::HashSet<&str> = s
            .prefs
            .collapsed
            .iter()
            .filter_map(|k| k.strip_prefix("folder:").and_then(|k| k.strip_prefix(id)).and_then(|k| k.strip_prefix('/')))
            .collect();
        let mut inside = std::collections::HashMap::new();
        if !collapsed.is_empty() {
            let trash = a.folders.iter().filter(|f| f.look() == FolderRole::Trash).map(|f| f.path.as_str()).collect();
            for f in &a.folders {
                let unread = crate::list::unread_of(f);
                if unread == 0 || !waits_inside(f, &trash) {
                    continue;
                }
                for up in f.ancestors().filter(|up| collapsed.contains(up)) {
                    let n = inside.entry(up).or_insert(0u32);
                    *n = n.saturating_add(unread);
                }
            }
        }
        Tree { parents: a.folders.iter().flat_map(Folder::ancestors).collect(), collapsed, inside }
    }

    /// Whether a folder is inside a collapsed one.
    fn hidden(&self, f: &Folder) -> bool {
        !self.collapsed.is_empty() && f.ancestors().any(|up| self.collapsed.contains(up))
    }

    /// For a folder with folders in it, whether it's collapsed and what's unread in them.
    fn fold(&self, f: &Folder) -> Option<Fold> {
        let path = f.path.as_str();
        let inside = self.inside.get(path).copied().unwrap_or(0);
        self.parents.contains(path).then(|| Fold { collapsed: self.collapsed.contains(path), inside })
    }
}

/// The folder to open for a file: the one it's in (itself, when it's a folder).
pub(crate) fn folder_of(file: &std::path::Path) -> std::path::PathBuf {
    if file.is_dir() { file.to_path_buf() } else { file.parent().unwrap_or(file).to_path_buf() }
}

/// An account updating: what it's doing, in words, and how far in thousandths when Send /
/// Receive says (a download of so many messages); `None` when it isn't.
fn updating(s: &Session, a: &mailcraft_engine::AccountState) -> Option<(String, Option<u16>)> {
    use mailcraft_engine::model::SyncStatus;
    use mailcraft_engine::model::job::TransferState;
    if let Some(r) = s.send_receive.open().find(|r| r.account == a.config.id && r.transfer.state == TransferState::Working) {
        return Some((crate::app::send_receive::going(s, r), r.transfer.permille()));
    }
    matches!(a.status, SyncStatus::Syncing { .. } | SyncStatus::Connecting).then(|| (crate::app::activity::account_words(s, a), None))
}

/// Whether more than one account has mail: one with calendars and contacts only has none to
/// gather with another's, nor a folder to tell from another's (issue #86).
fn several_mailboxes(s: &Session) -> bool {
    s.mail_accounts().filter(|a| !a.config.is_calendar_only()).count() > 1
}

/// Where the folder pane keeps its current folder's row for the frame (F6 puts the keyboard there).
const CURRENT_ROW: &str = "folder pane's current row";

/// The row of the folder shown, drawn last frame: where F6 puts the keyboard in the folder pane,
/// as in Outlook (issue #175).
pub(crate) fn current_row(ctx: &egui::Context) -> Option<egui::Id> {
    ctx.data(|d| d.get_temp(egui::Id::unique(CURRENT_ROW)))
}

/// The folder open was stepped to with a key (issue #414): its row is brought into view, in its
/// mailbox, not in Favorites.
pub(crate) fn stepped(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<(String, String)>(folder_rows::favorite_pick_id());
        d.insert_temp(egui::Id::unique(STEPPED), true);
    });
}

const STEPPED: &str = "folder pane stepped";

/// The folder pane; `minimize`, with Minimize at the end of its first row.
pub fn show(s: &Session, t: &Tokens, ui: &mut Ui, minimize: bool, acts: &mut Vec<Action>) {
    let ctx = ui.ctx().clone();
    // The keyboard on the folder shown, last frame.
    let was = current_row(&ctx).filter(|id| ctx.memory(|m| m.focused()) == Some(*id));
    ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::unique(CURRENT_ROW)));
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        rows::set_density(ui, s.prefs.folder_density);
        let top = ui.cursor().min.y;
        ui.data_mut(|d| {
            d.remove::<egui::Rect>(corner_row());
            if minimize {
                d.insert_temp(corner_top(), top);
            } else {
                d.remove::<f32>(corner_top());
            }
        });
        // Hidden altogether (View › Favorites), or collapsed to its heading.
        let favorites_open = s.prefs.show_favorites && !s.prefs.collapsed.contains("favorites");
        if s.prefs.show_favorites {
            let heading = section_header(ui, t, "Favorites", favorites_open);
            if heading.clicked() {
                acts.push(Action::Run("view.collapse", json!({"key": "favorites"})));
            }
            if several_mailboxes(s) {
                all_accounts(s, t, ui, acts, &heading, favorites_open);
            }
        }
        for fav in s.favorites().into_iter().filter(|_| favorites_open) {
            if let Some(f) = s.folder(&fav.account, &fav.folder) {
                folder_row(s, t, ui, acts, f, 0, true, None);
            }
        }
        if !s.outbox.is_empty() {
            let sel = s.view == View::Outbox && s.search.is_none();
            let n = u32::try_from(s.outbox.len()).unwrap_or(u32::MAX);
            if row(ui, t, Icon::Outbox, tl!("Outbox"), Count::Unread(n), 0, RowIs::selected(sel))
                .on_hover_text(tl!("Messages waiting to be sent"))
                .clicked()
            {
                acts.push(Action::Run("folder.outbox", json!({})));
            }
        }
        // Apart from what's above, when there's anything (issue #188: room above the first
        // account too).
        if ui.cursor().min.y > top {
            ui.add_space(8.0);
        }
        // Accounts, and the shared mailboxes they open, each a mailbox of its own in the order
        // the user put them (issue #1).
        // (An account with calendars and contacts only has no mailbox to show, issue #86.)
        let sections = s.mail_sections();
        if sections.is_empty() && !s.accounts.is_empty() {
            // Nothing but such accounts: what they have is a click away.
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let what = ui.add(egui::Label::new(RichText::new(tl!("Calendars and contacts")).color(t.faint).small()).sense(Sense::click()));
                if what.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    acts.push(Action::Run("view.module", json!({"name": "calendar"})));
                }
            });
        }
        for (at, sec) in sections.iter().enumerate() {
            let Some(a) = s.account(&sec.account) else { continue };
            if let Some(top) = sec.mailbox.as_ref().and_then(|p| a.folders.iter().find(|f| &f.path == p)) {
                shared_section(s, t, ui, acts, a, top, &sections, at);
                continue;
            }
            let key = format!("account:{}", a.config.id);
            let open = !s.prefs.collapsed.contains(&key);
            // Dragged onto another mailbox, it takes its place (above or below it).
            let size = rows::sizes(ui);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), size.row), Sense::click_and_drag());
            let inset = corner_inset(ui, rect);
            if crate::menus::lit(&resp) || resp.dragged() {
                ui.painter().rect_filled(rect, f32::from(crate::sizes::CONTROL_RADIUS), t.hover_row);
            }
            section_drag(ui, t, &resp, rect, &sections, at, acts);
            let m = crate::bidi::Mirror::new(rect);
            let chev = m.rect(egui::Rect::from_min_size(egui::pos2(rect.min.x + 6.0, rect.center().y - 6.0), vec2(12.0, 12.0)));
            icons::paint(ui.painter(), chev, if open { Icon::ChevronDown } else { m.closed() }, t.dim);
            ui.painter().circle_filled(m.pos(egui::pos2(rect.min.x + 26.0, rect.center().y)), 4.0, theme::account_color(a.config.color));
            // By the name given to it (issue #450), else its address.
            let label = match a.config.account_name.trim() {
                _ if let Some(feeds) = crate::feeds::heading(a) => feeds,
                "" if a.is_local() && !a.is_data_file() => tf!("{email} (sample)", email = a.config.email),
                _ => a.shown_name().to_string(),
            };
            // Updating: a ring at the row's end, how far Send / Receive has come when it says (the
            // Activity panel has the rest), and its words for a screen reader too.
            // Shown once it has lasted, a moment after it's done, and faded in and out, as the
            // Activity panel's lines (`activity::Held`): an account checked is over in a moment,
            // and the ring blinked with each.
            let now = ui.input(|i| i.time);
            let held_id = egui::Id::unique(("updating-held", &a.config.id));
            let updating = updating(s, a);
            let held = ui.data_mut(|d| {
                let held = crate::app::activity::Held::note(d.get_temp(held_id), now, updating.is_some(), true);
                match held {
                    Some(h) => {
                        d.insert_temp(held_id, h);
                    }
                    None => d.remove::<crate::app::activity::Held>(held_id),
                }
                held
            });
            if let Some(wake) = held.and_then(|h| h.wake(now)) {
                ui.ctx().request_repaint_after(std::time::Duration::try_from_secs_f64(wake).unwrap_or_default().max(crate::progress::TURN_STEP));
            }
            let lit = held.map_or(0.0, |h| h.opacity(ui.ctx(), now));
            let spoken = updating.as_ref().filter(|_| lit > 0.0).map_or_else(|| label.clone(), |(words, _)| format!("{label}, {words}"));
            crate::widgets::named(ui, &resp, &spoken, true, Some(open));
            let ring = if held.is_some_and(|h| h.shown()) { 18.0 } else { 0.0 };
            if lit > 0.0 {
                let at = m.pos(egui::pos2(rect.max.x - inset - 12.0, rect.center().y));
                // Done and staying a moment: still turning, not stopped part way.
                let share = updating.as_ref().and_then(|(_, p)| *p).map(|p| f32::from(p) / 1000.0);
                crate::progress::ring(ui, at, 5.0, share, t.accent.gamma_multiply(lit), now);
                if let Some((words, _)) = &updating {
                    ui.interact(egui::Rect::from_center_size(at, vec2(14.0, 14.0)), ui.scope_id().with(("updating", &a.config.id)), Sense::hover())
                        .on_hover_text(words);
                }
            }
            let g = crate::widgets::one_line(ui, &label, theme::semibold(size.heading), t.text, rect.width() - 44.0 - inset - ring);
            // Shown by a name of its own, its address is said when it's pointed at.
            let resp = match (g.elided, a.config.account_name.trim().is_empty() || a.is_feeds()) {
                (true, true) => resp.on_hover_text(&label),
                (true, false) => resp.on_hover_text(format!("{label}\n{}", a.config.email)),
                (false, false) => resp.on_hover_text(&a.config.email),
                (false, true) => resp,
            };
            ui.painter().galley(egui::pos2(m.start(rect.min.x + 36.0, g.size().x), rect.center().y - g.size().y / 2.0), g, t.text);
            if resp.clicked() {
                acts.push(Action::Run("view.collapse", json!({"key": key})));
            }
            let config = &a.config;
            crate::menus::right_click(&resp, |ui| {
                if a.is_feeds() {
                    crate::feeds::heading_menu(ui, s, t, &config.id, acts, |ui, acts| move_items(ui, &sections, at, acts));
                    return;
                }
                // This account's mail (issue #104: it was every account's).
                if ui.button(tl!("Send / Receive")).clicked() {
                    acts.push(Action::Run("mail.sync", json!({"account": config.id})));
                    ui.close();
                }
                // A Microsoft account with a password (refused there) switches to Microsoft sign-in.
                let switch = mailcraft_engine::model::microsoft_password_account(config) && s.oauth_available.iter().any(|p| p == "microsoft");
                if a.config.has_server() && ui.button(if switch { tl!("Sign in with Microsoft…") } else { tl!("Sign in again…") }).clicked() {
                    acts.push(Action::SignInAgain(config.id.clone()));
                    ui.close();
                }
                // The account's data file, as Outlook's Open File Location; its settings.
                if let Some(file) = s.store.as_ref().map(|store| store.account_path(&config.id)).filter(|p| p.exists())
                    && ui.button(tl!("Open file location")).clicked()
                {
                    acts.push(Action::OpenFolder(folder_of(&file)));
                    ui.close();
                }
                if !a.is_local() && ui.button(tl!("Account settings…")).clicked() {
                    acts.push(Action::Dialog(Dialog::edit_account(config)));
                    ui.close();
                }
                // All an Outlook data file has, into the mail account it's to live in (issue #583).
                if s.can_copy_folders(&config.id) && ui.button(tl!("Copy to another account…")).clicked() {
                    acts.push(Action::Dialog(Dialog::copy_folder(&config.id, None)));
                    ui.close();
                }
                if ui.button(tl!("Rename account…")).clicked() {
                    acts.push(Action::Dialog(Dialog::rename_account(config)));
                    ui.close();
                }
                if ui.button(tl!("Signature…")).clicked() {
                    acts.push(Action::EditSignature { account: config.id.clone(), insert: false });
                    ui.close();
                }
                // Exchange (EWS, Microsoft 365): another mailbox opened beside this one, as
                // Outlook's Open these additional mailboxes.
                let exchange = config.ews.is_some() || config.graph.is_some();
                if exchange && ui.button(tl!("Add shared mailbox…")).clicked() {
                    acts.push(Action::Dialog(Dialog::AddSharedMailbox { account: config.id.clone(), address: String::new(), error: None }));
                    ui.close();
                }
                if ui.button(tl!("New folder…")).clicked() {
                    // In the folder open now (as Outlook's New Folder starts), else at the top.
                    let here = match &s.view {
                        View::Folder { account, folder } if *account == config.id => Some(folder.as_str()),
                        _ => None,
                    };
                    acts.push(Action::Dialog(Dialog::new_folder(&config.id, here)));
                    ui.close();
                }
                // Its folders back in A to Z order (issue #183), as Outlook's Show All Folders A
                // to Z, once they're in an order of the user's own.
                if ui.add_enabled(s.folders_ordered(&config.id), egui::Button::new(tl!("Sort folders A to Z"))).clicked() {
                    acts.push(Action::Run("folder.sortAZ", json!({"account": config.id})));
                    ui.close();
                }
                // Its data file's import: stop it, go on with it, or what it came to.
                crate::app::importing::menu(ui, s, &config.id, acts);
                // Its place among the mailboxes, as Outlook moves a mailbox up or down.
                move_items(ui, &sections, at, acts);
                ui.separator();
                if ui.button(RichText::new(tl!("Remove account…")).color(t.danger)).clicked() {
                    acts.push(Action::Dialog(Dialog::RemoveAccount { account: config.id.clone(), email: config.email.clone() }));
                    ui.close();
                }
            });
            if open {
                // Folders with folders in them collapse; what's inside a collapsed one is hidden.
                let tree = Tree::new(s, a);
                // A data file being imported says how far it is; its folders come as each is done.
                let importing = crate::app::importing::nav_line(s, t, ui, acts, &a.config.id);
                if a.folders.is_empty() && !importing {
                    ui.label(RichText::new(tl!("  Loading folders…")).color(t.faint).small());
                }
                // In the user's order, when they put them in one (issue #183).
                for f in s.pane_folders(a).into_iter().filter(|f| f.mailbox.is_none()) {
                    if tree.hidden(f) {
                        continue;
                    }
                    folder_row(s, t, ui, acts, f, f.depth() + 1, false, tree.fold(f));
                }
                // The folders its import will bring in, not in yet.
                crate::app::importing::outline(s, t, ui, &a.config.id, &a.folders);
                ui.add_space(6.0);
            }
        }
        search_folders(s, t, ui, acts);
        edges::scroll(ui);
        // Minimize at the end of the first row, drawn last so it takes the click over it; at
        // the top when nothing is there.
        if minimize {
            let first = ui.data_mut(|d| {
                d.remove::<f32>(corner_top());
                let r = d.get_temp::<egui::Rect>(corner_row());
                d.remove::<egui::Rect>(corner_row());
                r
            });
            let row = first.unwrap_or_else(|| egui::Rect::from_min_size(egui::pos2(ui.min_rect().left(), top), vec2(ui.available_width(), 26.0)));
            let m = crate::bidi::Mirror::new(row);
            let at = m.rect(egui::Rect::from_min_size(egui::pos2(row.max.x - CORNER + 2.0, row.center().y - 11.0), vec2(22.0, 22.0)));
            let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let chevron = if crate::i18n::current().rtl() { Icon::ChevronRight } else { Icon::ChevronLeft };
            if crate::widgets::tiny_icon_button(&mut corner, chevron, "Minimize the folder pane", t).clicked() {
                acts.push(Action::Run("view.folderPane", json!({"minimized": true})));
            }
        }
    });
    // Its row made again under another id (the window laid out anew: Ctrl+F1 hiding the
    // ribbon), the keyboard stays on it; it went nowhere, and a screen reader with it.
    if was.is_some()
        && let Some(now) = current_row(&ctx).filter(|now| Some(*now) != was)
    {
        ctx.memory_mut(|m| m.request_focus(now));
    }
}

/// The commands that put every account's Deleted Items, or Junk Email, together in Favorites.
fn all_command(role: FolderRole) -> Option<(&'static str, &'static str)> {
    match role {
        FolderRole::Trash => Some(("view.allDeleted", "Show All Deleted Items in Favorites")),
        FolderRole::Junk => Some(("view.allJunk", "Show All Junk Email in Favorites")),
        _ => None,
    }
}

/// All Inboxes and All Sent, in Favorites with several accounts, and All Deleted Items and All
/// Junk Email once they're asked for (issue #606): each comes off with its right-click menu, and
/// back with the heading's (issue #408).
fn all_accounts(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>, heading: &egui::Response, open: bool) {
    let rows = [
        (s.prefs.all_inboxes, "view.allInboxes", "All Inboxes", Icon::Inbox, FolderRole::Inbox, "inbox"),
        (s.prefs.all_sent, "view.allSent", "All Sent", Icon::Sent, FolderRole::Sent, "sent"),
        (s.prefs.all_deleted, "view.allDeleted", "All Deleted Items", Icon::Delete, FolderRole::Trash, "trash"),
        (s.prefs.all_junk, "view.allJunk", "All Junk Email", Icon::Junk, FolderRole::Junk, "junk"),
    ];
    // Held by the organisation: greyed.
    let free = |id: &str| s.command_locked(id).is_none();
    crate::menus::right_click(heading, |ui| {
        for (shown, id, name, ..) in rows {
            let mut on = shown;
            if ui.add_enabled(free(id), egui::Checkbox::new(&mut on, tl!(name))).changed() {
                acts.push(Action::Run(id, json!({"on": on})));
                ui.close();
            }
        }
    });
    for (_, id, name, icon, role, param) in rows.into_iter().filter(|r| open && r.0) {
        // As each folder's own row counts it: mail sent or deleted isn't.
        let unread = s.accounts.iter().filter_map(|a| a.folder(role)).fold(0u32, |n, f| n.saturating_add(crate::list::unread_of(f)));
        let selected = s.view == View::Unified { role } && s.search.is_none();
        let r = row(ui, t, icon, tl!(name), Count::Unread(unread), 0, RowIs::selected(selected));
        if r.clicked() {
            acts.push(Action::Run("folder.unified", json!({"role": param})));
        }
        crate::menus::right_click(&r, |ui| {
            if ui.add_enabled(free(id), egui::Button::new(tl!("Remove from Favorites"))).clicked() {
                acts.push(Action::Run(id, json!({"on": false})));
                ui.close();
            }
        });
    }
}

/// Search Folders, after the mailboxes: each a saved search, opened with a click; New Search
/// Folder from the heading's menu (or the row when there are none).
fn search_folders(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    if s.accounts.is_empty() {
        return;
    }
    // News feeds and no mailbox: the way to one, which the welcome had until a feed was followed.
    if !s.has_mail_account() && row(ui, t, Icon::Plus, tl!("Add account…"), Count::Unread(0), 0, RowIs::default()).clicked() {
        acts.push(Action::Dialog(Dialog::add_account()));
    }
    let open = !s.prefs.collapsed.contains("searchFolders");
    ui.add_space(2.0);
    let new = |ui: &mut Ui, acts: &mut Vec<Action>| {
        if ui.button(tl!("New Search Folder…")).clicked() {
            acts.push(Action::Dialog(Dialog::SearchFolder(Box::new(crate::dialogs::SearchFolderForm::new()))));
            ui.close();
        }
    };
    let resp = section_header(ui, t, "Search Folders", open);
    if resp.clicked() {
        acts.push(Action::Run("view.collapse", json!({"key": "searchFolders"})));
    }
    crate::menus::right_click(&resp, |ui| new(ui, acts));
    if !open {
        return;
    }
    if s.prefs.search_folders.is_empty() {
        if row(ui, t, Icon::Plus, tl!("New Search Folder…"), Count::Unread(0), 0, RowIs::default()).clicked() {
            acts.push(Action::Dialog(Dialog::SearchFolder(Box::new(crate::dialogs::SearchFolderForm::new()))));
        }
        return;
    }
    let showing = s.open_search_folder_name();
    for f in &s.prefs.search_folders {
        let selected = showing == Some(f.name.as_str());
        let r = row(ui, t, Icon::Search, &f.name, Count::Unread(0), 0, RowIs::selected(selected)).on_hover_text(&f.query);
        if r.clicked() {
            acts.push(Action::Run("searchFolder.open", json!({"name": f.name})));
        }
        crate::menus::right_click(&r, |ui| {
            if ui.button(tl!("Customize this Search Folder…")).clicked() {
                acts.push(Action::Dialog(Dialog::SearchFolder(Box::new(crate::dialogs::SearchFolderForm::edit(f)))));
                ui.close();
            }
            new(ui, acts);
            ui.separator();
            // Only the search goes; its mail stays where it is, so no question is asked.
            if ui.button(RichText::new(tl!("Delete Search Folder")).color(t.danger)).clicked() {
                acts.push(Action::Run("searchFolder.delete", json!({"name": f.name})));
                ui.close();
            }
        });
    }
}
