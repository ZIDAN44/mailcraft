//! How much the list holds (issue #441): under its name, "7 items · 3 unread", or "3 selected"
//! while several are, as Thunderbird's and Apple Mail's lists say it (the status bar said it
//! before 0.43); and a folder's own, said on hover in the folder pane, as new Outlook's.

use mailcraft_engine::model::{Folder, FolderRole};
use mailcraft_engine::{Session, View};

use crate::i18n::number;

/// "7 items · 3 unread" (no unread: "7 items").
pub(crate) fn items(total: u32, unread: u32) -> String {
    let items = if total == 1 { tl!("1 item").to_string() } else { tf!("{n} items", n = number(total.into())) };
    match unread {
        0 => items,
        1 => format!("{items} · {}", tl!("1 unread")),
        n => format!("{items} · {}", tf!("{n} unread", n = number(n.into()))),
    }
}

/// A folder's unread mail as the folder pane counts it: none for Sent, Drafts, Deleted Items
/// and Archive, where unread mail isn't what's waiting for you.
pub(crate) fn unread_of(f: &Folder) -> u32 {
    if matches!(f.look(), FolderRole::Sent | FolderRole::Drafts | FolderRole::Trash | FolderRole::Archive) { 0 } else { f.unread }
}

/// What the list's head says of it: how many are selected while several are; else a folder's
/// mail, all of it (on its server too, not only what's kept here); else (a search, All Inboxes,
/// a Search Folder) the list's. Nothing for an empty list.
pub(super) fn of_list(s: &Session) -> Option<String> {
    let n = s.selection.len();
    if n > 1 {
        return Some(tf!("{n} selected", n = number(n as u64)));
    }
    let listed = || {
        let total = u32::try_from(s.list.len()).unwrap_or(u32::MAX);
        let unread = u32::try_from(s.list.iter().filter(|m| !m.flags.seen).count()).unwrap_or(u32::MAX);
        (total, unread)
    };
    let (total, unread) = match &s.view {
        View::Folder { account, folder } if s.search.is_none() && s.open_search_folder_name().is_none() => match s.folder(account, folder) {
            // The server's count may lag what's kept here a moment: never fewer than are kept.
            Some(f) => (f.total.max(s.kept_in(account, folder)), unread_of(f)),
            None => listed(),
        },
        _ => listed(),
    };
    (total > 0).then(|| items(total, unread))
}
