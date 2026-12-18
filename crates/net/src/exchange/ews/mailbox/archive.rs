//! EWS: the account's online archive (its second mailbox, on the same server), listed as a
//! mailbox of its own beside the account, as Outlook shows it.

use super::*;

/// The distinguished folder an online archive's mail folders hang under.
const ARCHIVE_ROOT: &str = "archivemsgfolderroot";
/// The archive's own Deleted Items, where what's deleted in it goes.
const ARCHIVE_TRASH: &str = "archivedeleteditems";

impl Client {
    /// The online archive's mail folders, under a folder named for it (`top`), or none when the
    /// account has no archive. The archive is the account's own, so its folders are asked for
    /// as the account's, with no mailbox named and no other routing; they're noted in
    /// `archive_roles`, the archive's Deleted Items as its bin.
    pub(super) fn archive_folders(&self, top: &str) -> Result<Vec<Mailbox>> {
        let ids: String = [ARCHIVE_ROOT, ARCHIVE_TRASH].iter().map(|n| format!("<t:DistinguishedFolderId Id=\"{n}\"/>")).collect();
        let found = self.call(&format!(
            "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
             <t:FieldURI FieldURI=\"folder:DisplayName\"/></t:AdditionalProperties></m:FolderShape><m:FolderIds>{ids}</m:FolderIds></m:GetFolder>"
        ));
        let (found, trash_name) = match found {
            Ok(doc) => {
                let name = messages(&doc).get(1).and_then(|m| m.find("DisplayName")).map(|n| n.text.trim().to_string()).filter(|n| !n.is_empty());
                (folder_ids(&doc), name)
            }
            // A server that refuses to be asked (one whose schema hasn't the archive's
            // folders): none.
            Err(e @ (NetError::Protocol(_) | NetError::Bad(_))) => {
                log::info!("no online archive: {e}");
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        // No archive (one may be turned on later, so it's asked for at each listing): left out.
        let Some(root_id) = found.first().cloned().flatten() else { return Ok(Vec::new()) };
        let trash = found.get(1).cloned().flatten();
        let root = format!("<t:DistinguishedFolderId Id=\"{ARCHIVE_ROOT}\"/>");
        let mut out = vec![Mailbox { id: root_id.clone(), name: top.to_string(), parent: None, role: FolderRole::Other, total: 0, unread: 0 }];
        for mut m in self.mail_folders(&root, &[], MAX_FOLDERS.saturating_sub(1))? {
            // One whose parent isn't said goes under the one named for the archive.
            m.parent = m.parent.or_else(|| Some(root_id.clone()));
            // Its Outbox stays out, as the mailbox's own does.
            if m.parent.as_deref() == Some(root_id.as_str()) && is_outbox(&m) {
                continue;
            }
            out.push(m);
        }
        if let Some(t) = &trash {
            with_bin(&mut out, t, trash_name);
        }
        keep_rooted(&mut out);
        let mut roles = self.archive_roles.borrow_mut();
        roles.clear();
        for m in &out {
            let role = if trash.as_deref() == Some(m.id.as_str()) { FolderRole::Trash } else { FolderRole::Other };
            roles.insert(m.id.clone(), role);
        }
        Ok(out)
    }
}

/// Whether a folder right under the archive's root is one of the server's bookkeeping folders
/// the mailbox's own listing keeps out (its Outbox).
fn is_outbox(m: &Mailbox) -> bool {
    m.name.eq_ignore_ascii_case("outbox")
}

/// The name the archive's folder has in the list (as Outlook names it, with the address).
pub(crate) fn archive_name(email: &str) -> String {
    format!("Online Archive - {email}")
}

/// The archive's Deleted Items (`bin`, named `name`) among its folders `out` (its root first),
/// even past the folders listed: what's deleted in the archive goes there.
fn with_bin(out: &mut Vec<Mailbox>, bin: &str, name: Option<String>) {
    let Some(root) = out.first().map(|m| m.id.clone()) else { return };
    if !out.iter().any(|m| m.id == bin) {
        let name = name.unwrap_or_else(|| "Deleted Items".into());
        out.push(Mailbox { id: bin.to_string(), name, parent: Some(root), role: FolderRole::Other, total: 0, unread: 0 });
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
        with_bin(&mut out, "B", Some("Éléments supprimés".into()));
        let bin = out.iter().find(|m| m.id == "B").unwrap();
        assert_eq!((bin.name.as_str(), bin.parent.as_deref()), ("Éléments supprimés", Some("R")));
        with_bin(&mut out, "B", None);
        assert_eq!(out.iter().filter(|m| m.id == "B").count(), 1);
    }
}
