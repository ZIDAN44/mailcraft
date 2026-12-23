//! News feeds (RSS and Atom, issue #543) where they're shown beside mail: the menus of their
//! heading and folders in the folder pane, what an empty one says, an item's page, and which of
//! mail's commands are for an item.

use egui::{Button, RichText, Ui};
use mailcraft_engine::model::feed::{FeedSubscription, FeedWait};
use mailcraft_engine::model::{Folder, MessageKey};
use mailcraft_engine::{AccountState, Session, View};
use serde_json::json;

use crate::icons::Icon;
use crate::theme::Tokens;
use crate::{Action, Dialog};

/// The feed whose items the folder shown holds.
pub(crate) fn shown(s: &Session) -> Option<&FeedSubscription> {
    let View::Folder { account, folder } = &s.view else { return None };
    s.feed_of(account, folder).filter(|_| s.search.is_none())
}

/// What the feeds' account is called wherever accounts are named; `None` for any other. (The
/// engine's own name for it, which no catalog translates, showed beside the folder pane's.)
pub(crate) fn heading(a: &AccountState) -> Option<String> {
    a.is_feeds().then(|| tl!("RSS feeds").to_string())
}

/// How far a download has come, in words.
pub(crate) fn downloading(d: &mailcraft_engine::FeedDownload) -> String {
    let done = crate::widgets::human_bytes(d.done);
    if d.total > 0 {
        tf!("Downloading… {done} of {total}", done = done, total = crate::widgets::human_bytes(d.total))
    } else {
        tf!("Downloading… {done}", done = done)
    }
}

/// A group's name as it's picked among others: with those it's in.
pub(crate) fn group_name(path: &str) -> String {
    mailcraft_engine::model::utf7::decode(path).split('/').collect::<Vec<_>>().join(" › ")
}

/// Whether mail dragged over a folder of the feeds' account may be dropped there: the items
/// selected, back into their own feed's folder or into Deleted Items.
pub(crate) fn takes_drop(ui: &Ui, s: &Session, f: &Folder) -> bool {
    egui::DragAndDrop::has_payload_of_type::<crate::list::DragKeys>(ui.ctx()) && s.feed_folders_for(&s.selection).contains(&f.path.as_str())
}

/// Whether Quick Step `q` is for the messages selected: one that moves mail where the feeds have
/// no folder isn't for their items.
pub(crate) fn quick_step(s: &Session, q: &mailcraft_engine::QuickStep) -> bool {
    !any_selected(s) || s.quick_move_ready(q).is_ok()
}

/// Whether command `id` is for the messages selected: an item of a feed has nobody to answer or
/// to block, so what's for mail from people is greyed.
pub(crate) fn for_the_selection(s: &Session, id: &str) -> bool {
    s.selection.iter().all(|k| for_message(s, id, k))
}

/// Whether command `id` is for message `key` ([`for_the_selection`]).
pub(crate) fn for_message(s: &Session, id: &str, key: &MessageKey) -> bool {
    s.feed_item_refuses(id, key).is_none()
}

/// Whether anything selected is a feed's item.
pub(crate) fn any_selected(s: &Session) -> bool {
    s.selection.iter().any(|k| s.is_feed_item(k))
}

/// The menu of the feeds' heading: another feed, all of them read again, their place among the
/// mailboxes (`place`), and all of them left.
pub(crate) fn heading_menu(
    ui: &mut Ui,
    s: &Session,
    t: &Tokens,
    account: &str,
    acts: &mut Vec<Action>,
    place: impl FnOnce(&mut Ui, &mut Vec<Action>),
) {
    if ui.add_enabled(!s.prefs.work_offline, Button::new(tl!("Add feed…"))).clicked() {
        acts.push(Action::Dialog(Dialog::add_feed(None)));
        ui.close();
    }
    if ui.button(tl!("New group…")).clicked() {
        acts.push(Action::Dialog(Dialog::new_folder(account, None)));
        ui.close();
    }
    if ui.add_enabled(!s.prefs.work_offline, Button::new(tl!("Refresh"))).clicked() {
        acts.push(Action::Run("feed.refresh", json!({})));
        ui.close();
    }
    if ui.add_enabled(s.folders_ordered(account), Button::new(tl!("Sort folders A to Z"))).clicked() {
        acts.push(Action::Run("folder.sortAZ", json!({"account": account})));
        ui.close();
    }
    place(ui, acts);
    ui.separator();
    if ui.add_enabled(!s.prefs.work_offline, Button::new(tl!("Import feeds…"))).clicked() {
        acts.push(Action::ImportFeeds);
        ui.close();
    }
    if ui.add_enabled(!s.feeds().is_empty(), Button::new(tl!("Export feeds…"))).clicked() {
        acts.push(Action::ExportFeeds);
        ui.close();
    }
    ui.separator();
    if ui.button(RichText::new(tl!("Remove all feeds…")).color(t.danger)).clicked() {
        acts.push(Action::Dialog(Dialog::RemoveFeeds { feed: None, name: String::new() }));
        ui.close();
    }
}

/// The menu of a group of feeds, a folder with no items of its own.
pub(crate) fn group_menu(ui: &mut Ui, s: &Session, t: &Tokens, f: &Folder, acts: &mut Vec<Action>) {
    if ui.add_enabled(!s.prefs.work_offline, Button::new(tl!("Add feed…"))).clicked() {
        acts.push(Action::Dialog(Dialog::add_feed(Some(&f.path))));
        ui.close();
    }
    if ui.button(tl!("New group…")).clicked() {
        acts.push(Action::Dialog(Dialog::new_folder(&f.account, Some(&f.path))));
        ui.close();
    }
    ui.separator();
    if ui.button(tl!("Rename group…")).clicked() {
        acts.push(Action::Dialog(Dialog::rename_folder(f)));
        ui.close();
    }
    group_item(ui, s, f, acts);
    if ui.button(RichText::new(tl!("Remove group…")).color(t.danger)).clicked() {
        acts.push(Action::Dialog(Dialog::delete_folder(f)));
        ui.close();
    }
}

/// Move to group…, for a feed or a group, once there's another group to move it to or it's in one.
fn group_item(ui: &mut Ui, s: &Session, f: &Folder, acts: &mut Vec<Action>) {
    if s.feed_groups().any(|g| g.path != f.path) && ui.button(tl!("Move to group…")).clicked() {
        acts.push(Action::Dialog(Dialog::move_folder(f)));
        ui.close();
    }
}

/// The unread items of the feeds in group `f`: its row has them while they're out of sight.
pub(crate) fn unread_in(s: &Session, f: &Folder) -> u32 {
    let inside = |x: &&Folder| x.path != f.path && mailcraft_engine::model::is_within(&x.path, &f.path, f.delimiter);
    s.account(&f.account).map_or(0, |a| a.folders.iter().filter(inside).fold(0, |n, x| n.saturating_add(x.unread)))
}

/// What a feed that waits for the user has them do, as its menu and its page offer it.
fn wanted(s: &Session, feed: &FeedSubscription) -> Option<(&'static str, Action)> {
    let label = match feed.waits {
        FeedWait::Nothing => return None,
        FeedWait::Choice => tl!("Choose a feed…"),
        FeedWait::SignIn => tl!("Sign in…"),
    };
    Dialog::for_waiting_feed(s, feed).map(|d| (label, Action::Dialog(d)))
}

/// What a feed's folder has in its menu for reading it again, or what that waits for.
pub(crate) fn refresh_item(ui: &mut Ui, s: &Session, feed: &FeedSubscription, acts: &mut Vec<Action>) {
    if let Some((label, act)) = wanted(s, feed) {
        if ui.add_enabled(!s.prefs.work_offline, Button::new(label)).clicked() {
            acts.push(act);
            ui.close();
        }
        // (Read again, a page would only ask the same.)
        if feed.waits == FeedWait::Choice {
            return;
        }
    }
    if ui.add_enabled(!s.prefs.work_offline, Button::new(tl!("Refresh"))).clicked() {
        acts.push(Action::Run("feed.refresh", json!({"feed": feed.id})));
        ui.close();
    }
}

/// What a feed's folder has in its menu where a mail folder has New folder, Move and Delete: its
/// web site, its address, and leaving it.
pub(crate) fn folder_items(ui: &mut Ui, s: &Session, t: &Tokens, f: &Folder, feed: &FeedSubscription, acts: &mut Vec<Action>) {
    if !feed.site.is_empty() && ui.button(tl!("Open website")).clicked() {
        acts.push(Action::OpenUrl(feed.site.clone()));
        ui.close();
    }
    if ui.button(tl!("Copy feed address")).clicked() {
        ui.ctx().copy_text(feed.url.clone());
        ui.close();
    }
    if ui.button(tl!("Rename feed…")).clicked() {
        acts.push(Action::Dialog(Dialog::rename_folder(f)));
        ui.close();
    }
    group_item(ui, s, f, acts);
    // Another password, for one that has one.
    if feed.waits == FeedWait::Nothing && !feed.user.is_empty() && ui.button(tl!("Sign in again…")).clicked() {
        acts.push(Action::Dialog(Dialog::sign_in_feed(s, feed)));
        ui.close();
    }
    if ui.button(RichText::new(tl!("Remove feed…")).color(t.danger)).clicked() {
        acts.push(Action::Dialog(Dialog::RemoveFeeds { feed: Some(feed.id.clone()), name: crate::i18n::folder(f) }));
        ui.close();
    }
}

/// Why a feed isn't read, as shown: what it waits for, or how its last read failed.
pub(crate) fn trouble(feed: &FeedSubscription) -> Option<String> {
    match feed.waits {
        FeedWait::Choice => return Some(tl!("This website has several feeds: choose the one to follow.").to_string()),
        FeedWait::SignIn => return Some(tl!("This feed's server asks for a user name and a password.").to_string()),
        FeedWait::Nothing => {}
    }
    feed.error.as_deref().map(|e| tf!("The last refresh failed: {error}", error = crate::i18n::error(e)))
}

/// What the list says of a feed with nothing in it, where that isn't just that it's empty: it's
/// being read for the first time, couldn't be, or waits for the user, with the button for that.
#[allow(clippy::type_complexity)] // one place, one use
pub(crate) fn empty_says(s: &Session) -> Option<(Icon, String, Option<(&'static str, Action)>)> {
    let feed = shown(s)?;
    if s.feed_reading(&feed.id) {
        return Some((Icon::Sync, tl!("Reading the feed…").to_string(), None));
    }
    trouble(feed).map(|e| (if feed.waits.is_nothing() { Icon::Warning } else { Icon::News }, e, wanted(s, feed)))
}

/// Whether the item open gives a page on the web: read from it once, not every frame.
pub(crate) fn has_page(ctx: &egui::Context, s: &Session, key: &MessageKey) -> bool {
    let id = egui::Id::unique("feed-item-has-page").with(ctx.viewport_id());
    // (One item after another can have the same key: a feed's folder made again counts from one.)
    let key = (key.clone(), s.summary(key).map(|m| m.message_id.clone()).unwrap_or_default());
    if let Some((of, has)) = ctx.data(|d| d.get_temp::<((MessageKey, String), bool)>(id))
        && of == key
    {
        return has;
    }
    let has = s.feed_page(&key.0).is_some();
    ctx.data_mut(|d| d.insert_temp(id, (key, has)));
    has
}

/// Open web page: the page the item open is of, in the browser.
pub(crate) fn open_page() -> Action {
    Action::Run("feed.openPage", json!({}))
}
