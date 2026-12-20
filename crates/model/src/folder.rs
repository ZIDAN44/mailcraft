//! Folders: what each is for (RFC 6154 special-use roles, or the usual names), how one is
//! named and nested, and their order in the folder pane.

use serde::{Deserialize, Serialize};

use super::*;

/// What a folder is for (RFC 6154 special-use attributes, or the usual names when a server has
/// none).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderRole {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    #[default]
    Other,
}

/// What Sent Items is called in other languages by mail servers and programs, lower case and
/// `|` between (issue #19: a Sent folder by one of these names wasn't known for one).
const SENT_NAMES: &str = "gesendet|gesendete elemente|gesendete objekte|gesendete nachrichten|envoyés|éléments envoyés|messages envoyés|\
     enviados|elementos enviados|mensajes enviados|itens enviados|mensagens enviadas|inviati|posta inviata|\
     elementi inviati|verzonden|verzonden items|verzonden berichten|skickat|skickade objekt|sendt|sendte elementer|\
     lähetetyt|wysłane|elementy wysłane|odeslané|odeslaná pošta|elküldött|elküldött elemek|gönderilmiş öğeler|\
     gönderilenler|отправленные|надіслані|送信済み|送信済みアイテム|已发送|已发送邮件|寄件備份|보낸 편지함|보낸편지함|المرسلة|פריטים שנשלחו";

impl FolderRole {
    /// The role an RFC 6154 attribute (`\Sent`) names.
    pub fn from_attribute(attr: &str) -> Option<FolderRole> {
        match attr.trim_start_matches('\\').to_ascii_lowercase().as_str() {
            "sent" => Some(FolderRole::Sent),
            "drafts" => Some(FolderRole::Drafts),
            "trash" => Some(FolderRole::Trash),
            "junk" | "spam" => Some(FolderRole::Junk),
            "archive" | "all" => Some(FolderRole::Archive),
            _ => None,
        }
    }

    /// The role a folder name suggests, for servers without special-use attributes: the English
    /// names, and the ones mail servers and programs give them in other languages (the name as
    /// the server writes it, modified UTF-7, or as read). Only at the top or right in the Inbox
    /// (`INBOX.Sent`, as cPanel has it): one further down is the user's own (`Clients/Sent`,
    /// issue #19: one such took Sent Items, and sent mail's copies went in it).
    pub fn from_name(path: &str, delimiter: Option<char>) -> FolderRole {
        if path.eq_ignore_ascii_case("INBOX") {
            return FolderRole::Inbox;
        }
        let (parent, leaf) = delimiter.and_then(|d| path.rsplit_once(d)).unwrap_or(("", path));
        if !parent.is_empty() && !parent.eq_ignore_ascii_case("INBOX") {
            return FolderRole::Other;
        }
        let leaf = utf7::decode(leaf).to_lowercase();
        if SENT_NAMES.split('|').any(|n| n == leaf) {
            return FolderRole::Sent;
        }
        match leaf.as_str() {
            "sent" | "sent items" | "sent mail" | "sent messages" => FolderRole::Sent,
            "drafts" | "draft" => FolderRole::Drafts,
            "trash" | "deleted" | "deleted items" | "deleted messages" | "bin" => FolderRole::Trash,
            "junk" | "spam" | "junk e-mail" | "junk email" | "bulk mail" => FolderRole::Junk,
            "archive" | "archives" | "all mail" => FolderRole::Archive,
            _ => FolderRole::Other,
        }
    }

    pub fn is_other(&self) -> bool {
        *self == FolderRole::Other
    }

    /// Display order in the folder pane: Inbox first, then the usual folders, then the rest.
    pub fn rank(self) -> u8 {
        match self {
            FolderRole::Inbox => 0,
            FolderRole::Drafts => 1,
            FolderRole::Sent => 2,
            FolderRole::Archive => 3,
            FolderRole::Junk => 4,
            FolderRole::Trash => 5,
            FolderRole::Other => 6,
        }
    }

    /// The display name for a special folder (servers name them in many ways).
    pub fn label(self) -> Option<&'static str> {
        match self {
            FolderRole::Inbox => Some("Inbox"),
            FolderRole::Drafts => Some("Drafts"),
            FolderRole::Sent => Some("Sent Items"),
            FolderRole::Archive => Some("Archive"),
            FolderRole::Junk => Some("Junk Email"),
            FolderRole::Trash => Some("Deleted Items"),
            FolderRole::Other => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            FolderRole::Inbox => "inbox",
            FolderRole::Drafts => "drafts",
            FolderRole::Sent => "sent",
            FolderRole::Archive => "archive",
            FolderRole::Junk => "junk",
            FolderRole::Trash => "trash",
            FolderRole::Other => "other",
        }
    }

    pub fn from_code(s: &str) -> Option<FolderRole> {
        [FolderRole::Inbox, FolderRole::Drafts, FolderRole::Sent, FolderRole::Archive, FolderRole::Junk, FolderRole::Trash, FolderRole::Other]
            .into_iter()
            .find(|r| r.code().eq_ignore_ascii_case(s.trim()))
    }
}

/// A mailbox on the server.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub account: String,
    /// The server's name for it (modified UTF-7, as sent on the wire).
    pub path: String,
    /// Hierarchy delimiter, if the server has a hierarchy.
    pub delimiter: Option<char>,
    #[serde(default)]
    pub role: FolderRole,
    /// `false` for `\Noselect` containers.
    #[serde(default = "yes")]
    pub selectable: bool,
    #[serde(default)]
    pub unread: u32,
    #[serde(default)]
    pub total: u32,
    /// The server's own name for a special folder, shown instead of the role's label: Exchange
    /// names them in the language the mailbox was made in ("Postvak IN"), as Outlook shows them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Another mailbox's folder (an Exchange shared mailbox the account opens): that mailbox's
    /// address; the account's own address for its online archive. Its top folder is shown as a
    /// mailbox of its own, beside the account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mailbox: Option<String>,
    /// In another mailbox, the role the folder has there: its icon and place follow it, while
    /// `role` stays `Other`, so that it isn't taken for the account's own Inbox or Sent Items.
    #[serde(default, skip_serializing_if = "FolderRole::is_other")]
    pub mailbox_role: FolderRole,
    /// The bytes its path starts with that are the account's root folder and its delimiter
    /// (issue #353): `INBOX.` of `INBOX.Sent` on a server that keeps every folder under INBOX, as
    /// cPanel's and Courier's do. It's shown as a top folder, beside the Inbox ([`mark_root`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub root: usize,
}

fn yes() -> bool {
    true
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Folder {
    /// The decoded leaf name (`Projects/Café` → `Café`), or the role's label for special folders
    /// (the server's own name for one, when it gives it).
    pub fn display_name(&self) -> String {
        if let Some(n) = self.server_name() {
            return n.to_string();
        }
        if let Some(l) = self.role.label() {
            return l.to_string();
        }
        let decoded = utf7::decode(&self.path);
        match self.delimiter {
            Some(d) => decoded.rsplit(d).next().unwrap_or(&decoded).to_string(),
            None => decoded,
        }
    }

    /// The name the server gives a special folder, when it's shown as it is (not translated).
    pub fn server_name(&self) -> Option<&str> {
        self.name.as_deref().map(str::trim).filter(|n| !n.is_empty() && self.role != FolderRole::Other)
    }

    /// A folder that can't be renamed, moved or deleted: the Inbox and the other special
    /// folders, and in another mailbox (a shared one, the online archive) its top folder and its
    /// special folders too.
    pub fn is_fixed(&self) -> bool {
        self.role != FolderRole::Other
            || self.path.eq_ignore_ascii_case("INBOX")
            || (self.mailbox.is_some() && (self.mailbox_role != FolderRole::Other || self.depth() == 0))
    }

    /// The role the folder has where it is: its own mailbox's, or the shared mailbox's it's in.
    pub fn look(&self) -> FolderRole {
        if self.mailbox.is_some() { self.mailbox_role } else { self.role }
    }

    /// Nesting depth (0 for top-level folders, those under the account's root folder too).
    pub fn depth(&self) -> usize {
        match self.delimiter {
            Some(d) if !self.path.eq_ignore_ascii_case("INBOX") => self.tree_path().matches(d).count(),
            _ => 0,
        }
    }

    /// The folders it's inside (`A/B/C` → `A`, `A/B`), as the starts of its own path. Not the
    /// account's root folder (issue #353): `INBOX.Sent` is beside the Inbox, not in it.
    pub fn ancestors(&self) -> impl Iterator<Item = &str> {
        let d = self.delimiter.unwrap_or('/');
        self.path.char_indices().filter(move |&(i, c)| c == d && i >= self.root).filter_map(|(i, _)| self.path.get(..i))
    }

    /// Its path below the account's root folder ([`Folder::root`]): `Projects.2026` of
    /// `INBOX.Projects.2026` when INBOX is the root; the whole path otherwise.
    pub fn tree_path(&self) -> &str {
        self.path.get(self.root..).filter(|p| !p.is_empty()).unwrap_or(&self.path)
    }
}

/// The root folder of a server that keeps every folder under INBOX (`INBOX.Sent`,
/// `INBOX.Projects`), as cPanel's and Courier's do: `INBOX`. `None` when one is elsewhere.
pub fn inbox_root(folders: &[Folder]) -> Option<String> {
    let d = folders.iter().find_map(|f| f.delimiter)?;
    let inbox = folders.iter().find(|f| f.path.eq_ignore_ascii_case("INBOX"))?;
    let mut others = folders.iter().filter(|f| !f.path.eq_ignore_ascii_case("INBOX")).peekable();
    others.peek()?;
    others.all(|f| f.path.strip_prefix(inbox.path.as_str()).is_some_and(|rest| rest.starts_with(d))).then(|| inbox.path.clone())
}

/// Mark the folders under `root` (the account's root folder as its name reads, given with or
/// without its delimiter, case aside), each one's [`Folder::root`]; none, with no root.
pub fn mark_root(folders: &mut [Folder], root: Option<&str>) {
    for f in folders {
        f.root = match (root.map(str::trim).filter(|r| !r.is_empty()), f.delimiter) {
            (Some(r), Some(d)) if f.mailbox.is_none() => {
                // As the server names it: modified UTF-7 (`Entrée` is `Entr&AOk-e`).
                let encoded = utf7::encode(r);
                let r = encoded.strip_suffix(d).unwrap_or(&encoded);
                let under = f.path.get(..r.len()).is_some_and(|p| p.eq_ignore_ascii_case(r))
                    && f.path.get(r.len()..).is_some_and(|rest| rest.starts_with(d) && rest.len() > d.len_utf8());
                if under { r.len() + d.len_utf8() } else { 0 }
            }
            _ => 0,
        };
    }
}

/// Mark the folders under the account's root folder (`root`, the one its settings give; else,
/// with `guess` (an IMAP account's), INBOX when every folder is under it, [`inbox_root`]) and
/// sort them for the folder pane. A data file's or a web API's folders are never guessed at.
pub fn arrange_folders(folders: &mut [Folder], root: Option<&str>, guess: bool) {
    let given = root.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string);
    let found = given.or_else(|| if guess { inbox_root(folders) } else { None });
    mark_root(folders, found.as_deref());
    sort_folders(folders);
}

/// Whether `path` is `parent` itself or a folder inside it.
pub fn is_within(path: &str, parent: &str, delimiter: Option<char>) -> bool {
    path == parent || delimiter.is_some_and(|d| path.strip_prefix(parent).is_some_and(|rest| rest.starts_with(d)))
}

/// `path` with its `from` prefix replaced by `to` (for folders inside a renamed folder).
pub fn rebase_path(path: &str, from: &str, to: &str, delimiter: Option<char>) -> Option<String> {
    if path == from {
        return Some(to.to_string());
    }
    let d = delimiter?;
    let rest = path.strip_prefix(from)?.strip_prefix(d)?;
    Some(format!("{to}{d}{rest}"))
}

/// The server path for a new folder called `name` (a display name, encoded to modified UTF-7)
/// inside `parent` (`None`: top level). Errors are user-facing.
pub fn child_path(parent: Option<&str>, delimiter: Option<char>, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("the folder name is empty".into());
    }
    if name.chars().any(|c| c.is_control()) || name.chars().count() > 200 {
        return Err("the folder name has characters that can't be used".into());
    }
    if let Some(d) = delimiter
        && name.contains(d)
    {
        return Err(format!("folder names can't contain `{d}` on this server"));
    }
    if matches!(name, "." | "..") || name.contains('*') || name.contains('%') {
        return Err(format!("`{name}` can't be used as a folder name"));
    }
    let leaf = utf7::encode(name);
    match parent.filter(|p| !p.is_empty()) {
        None => Ok(leaf),
        Some(p) => match delimiter {
            Some(d) => Ok(format!("{p}{d}{leaf}")),
            None => Err("this server has no subfolders".into()),
        },
    }
}

/// Sort folders for the folder pane: special folders in their usual order, then the others by
/// path so children follow their parents. A folder of the user's goes with the nearest special
/// folder above it, else the folder at the top of its path, so one made in the Inbox shows under
/// the Inbox, as Outlook shows it, and one in a special folder under that (issue #94: the
/// subfolders of `INBOX/archive`, the account's Archive, were shown among the Inbox's). A folder
/// under the account's root folder is placed by its path below it ([`Folder::tree_path`]).
pub fn sort_folders(folders: &mut [Folder]) {
    let roles: std::collections::HashMap<String, FolderRole> = folders.iter().map(|f| (f.path.clone(), f.look())).collect();
    folders.sort_by_cached_key(|f| {
        let tree = f.tree_path();
        let mut parts: Vec<String> = match f.delimiter {
            Some(d) => tree.split(d).map(|p| utf7::decode(p).to_lowercase()).collect(),
            None => vec![utf7::decode(&f.path).to_lowercase()],
        };
        let top_role = |n: usize| {
            let base = f.path.get(..f.path.len().saturating_sub(tree.len())).unwrap_or_default();
            let top = f
                .delimiter
                .map(|d| format!("{base}{}", tree.split(d).take(n).collect::<Vec<_>>().join(&d.to_string())))
                .unwrap_or_else(|| f.path.clone());
            roles.get(&top).copied().unwrap_or(FolderRole::Other)
        };
        // Another mailbox's folders come after the account's own, each mailbox together, and
        // inside it as the account's are: its top folder, then its special folders in their places.
        if f.mailbox.is_some() {
            let mailbox = if parts.is_empty() { String::new() } else { parts.remove(0) };
            let role = if f.mailbox_role == FolderRole::Other { top_role(2) } else { f.mailbox_role };
            return (7, mailbox, if parts.is_empty() { 0 } else { 1 + role.rank() }, parts);
        }
        // A special folder keeps its own place; another goes where the nearest special folder
        // above it is, else its top folder.
        let above = (1..parts.len()).rev().map(top_role).find(|r| *r != FolderRole::Other);
        let role = if f.role == FolderRole::Other { above.unwrap_or_else(|| top_role(1)) } else { f.role };
        (role.rank(), String::new(), 0, parts)
    });
}

/// Whether a folder can be put in an order of the user's own among its siblings (issue #183): one
/// of theirs, in their own mailbox. Special folders keep their places, as a shared mailbox's do.
pub fn is_orderable(f: &Folder) -> bool {
    f.role == FolderRole::Other && f.mailbox.is_none() && !f.path.starts_with('\0')
}

/// The folders' places in the folder pane with `order` (paths, the user's own order; issue #183):
/// indices into `folders`, which are as [`sort_folders`] leaves them. Each folder's folders follow
/// it; among siblings, those [not orderable](is_orderable) keep their places first, then the
/// others in `order`'s, those it doesn't name after them as they were (A to Z).
pub fn pane_order(folders: &[Folder], order: &[String]) -> Vec<usize> {
    let at: std::collections::HashMap<&str, usize> = order.iter().enumerate().map(|(i, p)| (p.as_str(), i)).collect();
    let index: std::collections::HashMap<&str, usize> = folders.iter().enumerate().map(|(i, f)| (f.path.as_str(), i)).collect();
    // Each folder's parent among them: its path less its last name. One at the top under the
    // account's root folder has none: it's beside the root, not in it.
    let parent = |f: &Folder| -> Option<usize> {
        let tree = f.tree_path();
        let base = f.path.len().saturating_sub(tree.len());
        f.delimiter.and_then(|d| tree.rsplit_once(d)).and_then(|(up, _)| f.path.get(..base + up.len())).and_then(|up| index.get(up).copied())
    };
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); folders.len()];
    let mut roots = Vec::new();
    for (i, f) in folders.iter().enumerate() {
        match parent(f) {
            Some(p) if p != i => children.get_mut(p).into_iter().for_each(|c| c.push(i)),
            _ => roots.push(i),
        }
    }
    let key = |&i: &usize| match folders.get(i) {
        Some(f) if is_orderable(f) => (1, at.get(f.path.as_str()).copied().unwrap_or(usize::MAX), i),
        _ => (0, 0, i),
    };
    roots.sort_by_key(key);
    for c in &mut children {
        c.sort_by_key(key);
    }
    // Depth first, a stack rather than recursion (a folder list is the server's).
    let mut out = Vec::with_capacity(folders.len());
    let mut seen = vec![false; folders.len()];
    let mut stack: Vec<usize> = roots.into_iter().rev().collect();
    while let Some(i) = stack.pop() {
        if std::mem::replace(seen.get_mut(i).unwrap_or(&mut true), true) {
            continue;
        }
        out.push(i);
        stack.extend(children.get(i).into_iter().flatten().rev().copied());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #353: under the root folder INBOX, `INBOX.Projects` is a top folder (its own folders
    /// in it), in the user's order among the others; a folder elsewhere, a shared mailbox's and a
    /// name that only starts like the root's are left as they are.
    #[test]
    fn folders_under_the_root_are_top_folders() {
        let f = |path: &str, role| Folder { path: path.into(), delimiter: Some('.'), role, selectable: true, ..Default::default() };
        let mut folders = vec![
            f("INBOX.Projects.2026", FolderRole::Other),
            f("INBOX.Alpha", FolderRole::Other),
            f("INBOX.Projects", FolderRole::Other),
            f("INBOX", FolderRole::Inbox),
            f("INBOX.Sent", FolderRole::Sent),
            f("INBOXES", FolderRole::Other),
            Folder { mailbox: Some("desk@x".into()), ..f("INBOX.Desk", FolderRole::Other) },
        ];
        assert_eq!(inbox_root(&folders), None, "INBOXES isn't under it");
        assert_eq!(inbox_root(&folders[..5]).as_deref(), Some("INBOX"));
        let mut kept = folders[..5].to_vec();
        arrange_folders(&mut kept, None, false);
        assert!(kept.iter().all(|x| x.root == 0), "not guessed but for IMAP");
        arrange_folders(&mut kept, None, true);
        assert_eq!(kept.iter().find(|x| x.path == "INBOX.Sent").map(|x| x.root), Some(6), "guessed");
        arrange_folders(&mut folders, Some("inbox."), false);
        let root = |p: &str| folders.iter().find(|x| x.path == p).map(|x| (x.root, x.depth(), x.tree_path().to_string()));
        assert_eq!(root("INBOX.Projects.2026"), Some((6, 1, "Projects.2026".into())));
        assert_eq!(root("INBOX"), Some((0, 0, "INBOX".into())), "the root itself");
        assert_eq!(root("INBOXES"), Some((0, 0, "INBOXES".into())));
        assert_eq!(root("INBOX.Desk").map(|r| r.0), Some(0), "another mailbox's");
        let mut named = vec![f("Entr&AOk-e", FolderRole::Other), f("Entr&AOk-e.Plans", FolderRole::Other)];
        mark_root(&mut named, Some("Entrée"));
        assert_eq!(named.iter().map(Folder::depth).collect::<Vec<_>>(), [0, 0], "its name as it reads");
        let paths: Vec<&str> = pane_order(&folders, &["INBOX.Projects".into(), "INBOX.Alpha".into()])
            .into_iter()
            .filter_map(|i| folders.get(i))
            .filter(|x| x.mailbox.is_none())
            .map(|x| x.path.as_str())
            .collect();
        assert_eq!(paths, ["INBOX", "INBOX.Sent", "INBOX.Projects", "INBOX.Projects.2026", "INBOX.Alpha", "INBOXES"]);
        mark_root(&mut folders, None);
        assert!(folders.iter().all(|x| x.root == 0));
    }

    /// Issue #183: the user's order among siblings, folders inside following theirs, special
    /// folders in their places; A to Z for what the order doesn't name.
    #[test]
    fn folders_go_in_the_users_order() {
        let f = |path: &str, role| Folder { path: path.into(), delimiter: Some('/'), role, selectable: true, ..Default::default() };
        let mut folders = vec![
            f("INBOX", FolderRole::Inbox),
            f("INBOX/Alpha", FolderRole::Other),
            f("INBOX/Beta", FolderRole::Other),
            f("Sent", FolderRole::Sent),
            f("Clients", FolderRole::Other),
            f("Clients/Acme", FolderRole::Other),
            f("Projects", FolderRole::Other),
            f("Zeta", FolderRole::Other),
        ];
        sort_folders(&mut folders);
        let paths = |order: &[&str]| -> Vec<String> {
            let order: Vec<String> = order.iter().map(|s| s.to_string()).collect();
            pane_order(&folders, &order).into_iter().map(|i| folders[i].path.clone()).collect()
        };
        let az = paths(&[]);
        assert_eq!(az, ["INBOX", "INBOX/Alpha", "INBOX/Beta", "Sent", "Clients", "Clients/Acme", "Projects", "Zeta"], "no order: A to Z");
        assert_eq!(
            paths(&["Zeta", "Clients", "INBOX/Beta"]),
            ["INBOX", "INBOX/Beta", "INBOX/Alpha", "Sent", "Zeta", "Clients", "Clients/Acme", "Projects"],
            "named first, Acme with Clients, the rest A to Z after; Inbox and Sent where they were"
        );
        assert_eq!(paths(&["Sent", "Gone"]), az, "a special folder, and one that's gone, change nothing");
    }

    #[test]
    fn a_folder_made_in_another_follows_it() {
        let f = |path: &str, role: FolderRole| Folder {
            account: "a".into(),
            path: path.into(),
            delimiter: Some('/'),
            role,
            selectable: true,
            ..Default::default()
        };
        let mut list = vec![
            f("Projects", FolderRole::Other),
            f("Deleted Items", FolderRole::Trash),
            f("INBOX/gzamer", FolderRole::Other),
            f("Sent Items", FolderRole::Sent),
            f("INBOX", FolderRole::Inbox),
            f("Projects/Short film", FolderRole::Other),
            f("[Gmail]/Sent Mail", FolderRole::Sent),
            f("[Gmail]", FolderRole::Other),
        ];
        sort_folders(&mut list);
        let order: Vec<&str> = list.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            order,
            ["INBOX", "INBOX/gzamer", "[Gmail]/Sent Mail", "Sent Items", "Deleted Items", "[Gmail]", "Projects", "Projects/Short film"],
        );
    }

    #[test]
    fn folder_roles_from_names_and_attributes() {
        assert_eq!(FolderRole::from_name("INBOX", Some('/')), FolderRole::Inbox);
        assert_eq!(FolderRole::from_name("INBOX.Sent", Some('.')), FolderRole::Sent);
        // In other languages (issue #19), as the server writes them (modified UTF-7) or as read.
        assert_eq!(FolderRole::from_name("INBOX.Gesendet", Some('.')), FolderRole::Sent);
        assert_eq!(FolderRole::from_name("Gesendete Elemente", None), FolderRole::Sent);
        assert_eq!(FolderRole::from_name("Envoy&AOk-s", Some('/')), FolderRole::Sent);
        assert_eq!(FolderRole::from_name("&BB4EQgQ,BEAEMAQyBDsENQQ9BD0ESwQ1-", Some('/')), FolderRole::Sent);
        assert_eq!(FolderRole::from_name("Elementos enviados", None), FolderRole::Sent);
        assert_eq!(FolderRole::from_name("Gesendet/Alt", Some('/')), FolderRole::Other, "a folder inside it is just a folder");
        // Further down, a folder of the user's own (issue #19).
        assert_eq!(FolderRole::from_name("INBOX.Clients.Sent", Some('.')), FolderRole::Other);
        assert_eq!(FolderRole::from_name("Clients/Sent", Some('/')), FolderRole::Other);
        assert_eq!(FolderRole::from_name("INBOX/Drafts", Some('/')), FolderRole::Drafts);
        assert_eq!(FolderRole::from_name("Deleted Items", None), FolderRole::Trash);
        assert_eq!(FolderRole::from_name("Projects", Some('/')), FolderRole::Other);
        assert_eq!(FolderRole::from_attribute("\\Junk"), Some(FolderRole::Junk));
        assert_eq!(FolderRole::from_attribute("\\HasChildren"), None);
    }

    #[test]
    fn folder_names_and_depth() {
        let f = Folder { path: "Projects/Caf&AOk-".into(), delimiter: Some('/'), ..Default::default() };
        assert_eq!(f.display_name(), "Café");
        assert_eq!(f.depth(), 1);
        let inbox = Folder { path: "INBOX".into(), delimiter: Some('.'), role: FolderRole::Inbox, ..Default::default() };
        assert_eq!(inbox.display_name(), "Inbox");
        assert_eq!(inbox.depth(), 0);
    }

    #[test]
    fn folder_paths() {
        assert!(is_within("A/B", "A", Some('/')));
        assert!(is_within("A", "A", Some('/')));
        assert!(!is_within("AB", "A", Some('/')));
        assert!(!is_within("A/B", "A", None));
        assert_eq!(rebase_path("A/B/C", "A/B", "X", Some('/')).as_deref(), Some("X/C"));
        assert_eq!(rebase_path("A/BC", "A/B", "X", Some('/')), None);
        assert_eq!(child_path(Some("Projects"), Some('/'), "Café").as_deref(), Ok("Projects/Caf&AOk-"));
        assert_eq!(child_path(None, Some('.'), " Plans ").as_deref(), Ok("Plans"));
        assert!(child_path(None, Some('/'), "a/b").is_err());
        assert!(child_path(Some("X"), None, "a").is_err());
        assert!(child_path(None, None, "  ").is_err());
        assert!(child_path(None, None, "*").is_err());
    }

    #[test]
    fn folders_sort_special_first() {
        let mk = |p: &str, r| Folder { path: p.into(), role: r, delimiter: Some('/'), ..Default::default() };
        let mut v =
            vec![mk("Zeta", FolderRole::Other), mk("Trash", FolderRole::Trash), mk("INBOX", FolderRole::Inbox), mk("Alpha", FolderRole::Other)];
        sort_folders(&mut v);
        let names: Vec<_> = v.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, ["INBOX", "Trash", "Alpha", "Zeta"]);
        // Issue #94: a special folder in the Inbox (`INBOX/archive`, taken for the Archive by its
        // name) has its own folders under it, not among the Inbox's.
        let mut v = vec![
            mk("INBOX/archive/001 privat", FolderRole::Other),
            mk("INBOX/LibreNMS", FolderRole::Other),
            mk("INBOX/archive", FolderRole::Archive),
            mk("INBOX/001 privat", FolderRole::Other),
            mk("INBOX", FolderRole::Inbox),
            mk("INBOX/archive/099 Bittel TV", FolderRole::Other),
        ];
        sort_folders(&mut v);
        let names: Vec<_> = v.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            names,
            ["INBOX", "INBOX/001 privat", "INBOX/LibreNMS", "INBOX/archive", "INBOX/archive/001 privat", "INBOX/archive/099 Bittel TV"]
        );
    }
}
