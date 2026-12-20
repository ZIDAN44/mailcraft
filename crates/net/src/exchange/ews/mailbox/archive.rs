//! EWS: the account's online archive (its second mailbox, on the same server), listed as a
//! mailbox of its own beside the account, as Outlook shows it.

use super::*;

/// The distinguished folder an online archive's mail folders hang under.
const ARCHIVE_ROOT: &str = "archivemsgfolderroot";
/// The archive's own Deleted Items, where what's deleted in it goes.
const ARCHIVE_TRASH: &str = "archivedeleteditems";

/// What a server answers when the archive can't be read for now. Any other refusal: the account
/// has none (one turned off isn't kept for ever).
pub(crate) const FOR_NOW: [&str; 15] = [
    "ErrorADUnavailable",
    "ErrorArchiveMailboxServiceDiscoveryFailed",
    "ErrorConnectionFailed",
    "ErrorExceededConnectionCount",
    "ErrorFindRemoteArchiveFolderFailed",
    "ErrorGetRemoteArchiveFolderFailed",
    "ErrorInsufficientResources",
    "ErrorInternalServerError",
    "ErrorInternalServerTransientError",
    "ErrorMailboxFailover",
    "ErrorMailboxMoveInProgress",
    "ErrorMailboxStoreUnavailable",
    "ErrorServerBusy",
    "ErrorTimeoutExpired",
    "ErrorTooManyObjectsOpened",
];

/// Whether a refusal was for now ([`FOR_NOW`]): its code is kept in what it says
/// ([`check_message`]).
pub(crate) fn for_now(e: &NetError) -> bool {
    matches!(e, NetError::No(m) if FOR_NOW.iter().any(|code| m.contains(code)))
}

/// Whether `f` is a folder of the online archive of the account at `email`: of a mailbox of the
/// account's own address.
pub(crate) fn in_archive(f: &Folder, email: &str) -> bool {
    f.mailbox.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(email))
}

/// The top folder in `folders` of the archive of the account at `email`, which every one of its
/// folders is in, and the delimiter of their paths.
pub(crate) fn archive_top<'a>(folders: &'a [Folder], email: &str) -> Option<(&'a str, Option<char>)> {
    let f = folders.iter().find(|f| in_archive(f, email))?;
    let top = f.delimiter.and_then(|d| f.path.split(d).next()).unwrap_or(&f.path);
    Some((top, f.delimiter))
}

impl Client {
    /// Whether the online archive couldn't be read when it was last tried: its folders stay as
    /// they were, and aren't asked for again before the next listing.
    pub(crate) fn archive_unread(&self) -> bool {
        self.archive_unread.get()
    }

    /// The online archive is left alone until the next listing.
    pub(crate) fn leave_archive(&self, why: &NetError) {
        log::info!("the online archive isn't read for now: {why}");
        self.archive_unread.set(true);
    }

    /// Whether the account's own mailbox answers (its Inbox): what failed in the archive is then
    /// the archive's trouble, not the connection's.
    pub(crate) fn answers(&self) -> bool {
        self.get_one("inbox").is_ok()
    }

    /// Whether the archive answers again; it's read from then on.
    pub(crate) fn archive_back(&self) -> bool {
        let back = self.get_one(ARCHIVE_ROOT).is_ok();
        if back {
            self.archive_unread.set(false);
        }
        back
    }

    /// One of Exchange's own folders asked for by its name: an error when it's refused too.
    fn get_one(&self, name: &str) -> Result<El> {
        self.call_one(&format!(
            "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape>\
             <m:FolderIds><t:DistinguishedFolderId Id=\"{name}\"/></m:FolderIds></m:GetFolder>"
        ))
    }

    /// The online archive's mail folders, under a folder named for it (`top`), or none when the
    /// account has no archive; an error when that can't be told. The archive is the account's
    /// own, so its folders are asked for as the account's, with no mailbox named and no other
    /// routing; they're noted in `archive_roles`, the archive's Deleted Items as its bin.
    pub(super) fn archive_folders(&self, top: &str) -> Result<Vec<Mailbox>> {
        // What the last listing found isn't taken for this one's, whatever comes.
        self.archive_roles.borrow_mut().clear();
        let ids: String = [ARCHIVE_ROOT, ARCHIVE_TRASH].iter().map(|n| format!("<t:DistinguishedFolderId Id=\"{n}\"/>")).collect();
        let doc = self.call(&format!(
            "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
             <t:FieldURI FieldURI=\"folder:DisplayName\"/><t:FieldURI FieldURI=\"folder:TotalCount\"/>\
             <t:FieldURI FieldURI=\"folder:UnreadCount\"/></t:AdditionalProperties></m:FolderShape><m:FolderIds>{ids}</m:FolderIds></m:GetFolder>"
        ))?;
        for m in messages(&doc) {
            if m.text_of("ResponseCode").is_some_and(|code| FOR_NOW.contains(&code.trim())) {
                check_message(m)?;
            }
        }
        // The bin as the server has it: its name and counts.
        let bin = messages(&doc).get(1).and_then(|m| m.find("Folder")).map(|f| {
            let name = f.text_of("DisplayName").map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
            (name, count_of(f, "TotalCount"), count_of(f, "UnreadCount"))
        });
        let found = folder_ids(&doc);
        // No archive (one may be turned on later, so it's asked for at each listing): left out.
        let Some(root_id) = found.first().cloned().flatten() else { return Ok(Vec::new()) };
        let trash = found.get(1).cloned().flatten();
        let root = format!("<t:DistinguishedFolderId Id=\"{ARCHIVE_ROOT}\"/>");
        let mut out = vec![Mailbox { id: root_id.clone(), name: top.to_string(), parent: None, role: FolderRole::Other, total: 0, unread: 0 }];
        for mut m in self.mail_folders(&root, &[], MAX_FOLDERS.saturating_sub(1))? {
            // One whose parent isn't said goes under the one named for the archive.
            m.parent = m.parent.or_else(|| Some(root_id.clone()));
            out.push(m);
        }
        if let (Some(t), Some(bin)) = (&trash, bin) {
            with_bin(&mut out, t, bin);
        }
        keep_rooted(&mut out);
        let mut roles = self.archive_roles.borrow_mut();
        for m in &out {
            let role = if trash.as_deref() == Some(m.id.as_str()) { FolderRole::Trash } else { FolderRole::Other };
            roles.insert(m.id.clone(), role);
        }
        Ok(out)
    }
}

/// The name the archive's folder has in the list (as Outlook names it, with the address).
pub(crate) fn archive_name(email: &str) -> String {
    format!("Online Archive - {email}")
}

/// The archive's Deleted Items (`bin`, its name and counts as the server gave them) among its
/// folders `out` (its root first), even past the folders listed: what's deleted in the archive
/// goes there.
fn with_bin(out: &mut Vec<Mailbox>, bin: &str, (name, total, unread): (Option<String>, u32, u32)) {
    let Some(root) = out.first().map(|m| m.id.clone()) else { return };
    if !out.iter().any(|m| m.id == bin) {
        let name = name.unwrap_or_else(|| "Deleted Items".into());
        out.push(Mailbox { id: bin.to_string(), name, parent: Some(root), role: FolderRole::Other, total, unread });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(id: &str, parent: Option<&str>) -> Mailbox {
        Mailbox { id: id.into(), name: id.into(), parent: parent.map(str::to_string), role: FolderRole::Other, total: 0, unread: 0 }
    }

    /// Past the folders listed, the bin is put under the archive's root; listed, it isn't twice.
    #[test]
    fn the_bin_is_there_past_the_folders_listed() {
        let mut out = vec![folder("R", None), folder("F1", Some("R"))];
        with_bin(&mut out, "B", (Some("Éléments supprimés".into()), 12, 3));
        let bin = out.iter().find(|m| m.id == "B").unwrap();
        assert_eq!((bin.name.as_str(), bin.parent.as_deref(), bin.total, bin.unread), ("Éléments supprimés", Some("R"), 12, 3));
        with_bin(&mut out, "B", (None, 0, 0));
        assert_eq!(out.iter().filter(|m| m.id == "B").count(), 1);
    }
}
