//! Microsoft Graph: other people's mailboxes (the shared mailboxes an account has Full Access
//! to, added by hand as Outlook's Open these additional mailboxes are). Their mail lives under
//! `/users/{mailbox}/…`, where the account's own would be `/me/…`: requests are aimed there
//! while one of their folders is worked in ([`Client::in_folder`]), and each mailbox's folders
//! are listed ([`Client::another_mailbox`]) for [`Folder::mailbox`] and [`Folder::mailbox_role`]
//! to say whose they are and what each is there.

use std::collections::HashMap;

use mailcraft_model::FolderRole;

use super::*;

/// Most shared mailboxes an account opens.
const MAX_SHARED: usize = 20;

/// How long after a shared mailbox's folders couldn't be listed they're asked for again: a
/// mailbox the account can't open costs a request a minute at most, not one a change.
pub(super) const SHARED_AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

impl Client {
    /// The shared mailboxes the account has added by hand (their addresses): only those
    /// ([`Client::added_shared`]) are listed; the folders a relist finds name the rest.
    pub fn set_shared(&self, addresses: &[String]) {
        *self.shared_added.borrow_mut() = addresses.iter().map(|a| a.trim().to_string()).filter(|a| a.contains('@')).take(MAX_SHARED).collect();
        self.shared_listed.set(false);
        self.shared_tried.set(None);
    }

    /// A test's wait before listing a shared mailbox again ([`SHARED_AGAIN`]).
    #[cfg(test)]
    pub(crate) fn list_shared_again_after(&self, wait: std::time::Duration) {
        self.shared_again.set(wait);
    }

    /// The shared mailboxes added that the last folder listing couldn't open: each one's
    /// address, and why.
    pub fn refused_shared(&self) -> Vec<(String, String)> {
        self.shared_refused.borrow().clone()
    }

    /// The addresses added by hand ([`Client::set_shared`]).
    pub(super) fn added_shared(&self) -> Vec<String> {
        self.shared_added.borrow().clone()
    }

    /// Whether the mailbox at `address` is the account's shared one: added by hand, or its
    /// folders listed ([`Client::another_mailbox`]) — its mail is read in it, and sent from it.
    pub(super) fn is_shared(&self, address: &str) -> bool {
        let a = address.trim();
        self.shared_added.borrow().iter().chain(self.shared_open.borrow().iter()).any(|m| m.eq_ignore_ascii_case(a))
    }

    /// Run `f` with its requests sent in the shared mailbox whose folder `id` is (its mail
    /// lives under `/users/{mailbox}/…`); as they are when it's the account's own. Their
    /// folders are listed first on a connection that hasn't (or a shared one's would be asked
    /// for in the account's own mailbox, where it isn't).
    pub(crate) fn in_folder<T>(&self, id: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.anchor.borrow().is_some() {
            return f();
        }
        self.list_shared();
        let shared = self.shared_roles.borrow().get(id).map(|(address, _)| address.clone());
        match shared {
            Some(address) => self.in_mailbox(&address, f),
            None => f(),
        }
    }

    /// The shared mailboxes' folders noted (`shared_roles`) on a connection that hasn't listed
    /// them all: those not noted yet, and again a while later ([`SHARED_AGAIN`]) for one that
    /// couldn't be (down a moment, or one the account can't open).
    fn list_shared(&self) {
        // Not from within another mailbox: its folders would be asked for there.
        if self.in_another_mailbox() || self.shared_listed.get() {
            return;
        }
        if self.shared_tried.get().is_some_and(|at| at.elapsed() < self.shared_again.get()) {
            return;
        }
        self.shared_tried.set(Some(std::time::Instant::now()));
        let mut all = true;
        for address in self.added_shared() {
            if self.shared_roles.borrow().values().any(|(a, _)| a.eq_ignore_ascii_case(&address)) {
                continue;
            }
            match self.another_mailbox(&address) {
                Ok(found) if found.len() > 1 => {}
                Ok(_) => all = false,
                Err(e) => {
                    log::info!("shared mailbox {address}: {e}");
                    all = false;
                }
            }
        }
        self.shared_listed.set(all);
    }

    /// Run `f` with its requests sent in the mailbox of `address`: under it, where the
    /// account's own path would be ([`Client::url`]). One already under way stays there.
    pub(crate) fn in_mailbox<T>(&self, address: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.anchor.borrow().is_some() {
            return f();
        }
        let before = self.anchor.replace(Some(address.trim().to_string()));
        let r = f();
        *self.anchor.borrow_mut() = before;
        r
    }

    /// Whether the folders with these ids are in one mailbox (`None`: one of the account's own,
    /// as a folder not of a shared mailbox is).
    pub(crate) fn one_mailbox(&self, a: Option<&str>, b: Option<&str>) -> bool {
        let whose = |id: Option<&str>| id.and_then(|id| self.mailbox_of(id)).map(|(address, _)| address);
        match (whose(a), whose(b)) {
            (Some(x), Some(y)) => x.eq_ignore_ascii_case(&y),
            (None, None) => true,
            _ => false,
        }
    }

    /// Whose mailbox the folder with `id` is in ([`Client::another_mailbox`]), and the role it
    /// has there: `None` for the account's own.
    pub(crate) fn mailbox_of(&self, id: &str) -> Option<(String, FolderRole)> {
        self.list_shared();
        self.shared_roles.borrow().get(id).cloned()
    }

    /// The mailbox's well-known folders' ids with their roles, and the bookkeeping ones left
    /// out with them; the id of the folder the top-level folders sit in too (the Inbox's
    /// parent), which the shared mailbox's folders are listed under.
    pub(super) fn known_folders(&self) -> Result<(HashMap<String, FolderRole>, Vec<String>, Option<String>)> {
        let roles = [
            ("inbox", FolderRole::Inbox),
            ("drafts", FolderRole::Drafts),
            ("sentitems", FolderRole::Sent),
            ("deleteditems", FolderRole::Trash),
            ("junkemail", FolderRole::Junk),
            ("archive", FolderRole::Archive),
        ];
        let hidden = ["outbox", "conversationhistory", "syncissues", "recoverableitemsdeletions"];
        let wk: Vec<(&str, String, Option<Value>)> =
            roles.iter().map(|(n, _)| *n).chain(hidden).map(|n| ("GET", format!("/me/mailFolders/{n}?$select=id,parentFolderId"), None)).collect();
        let batched = self.batch(&wk)?;
        let bodies: Vec<Option<Value>> = batched.iter().map(|(s, b)| (*s == 200).then_some(b.clone())).collect();
        let id = |b: &Option<Value>| b.as_ref().and_then(|v| v.get("id").and_then(Value::as_str)).map(str::to_string);
        let role_of: HashMap<String, FolderRole> = roles.iter().zip(&bodies).filter_map(|((_, r), b)| Some((id(b)?, *r))).collect();
        // Nothing came back, and Microsoft denied the mailbox itself (an account without the
        // sign-in's permission for other people's mailboxes, or without Full Access on it):
        // said, rather than a mailbox silently without folders.
        if role_of.is_empty()
            && batched.iter().any(|(s, b)| *s == 403 && b.pointer("/error/code").and_then(Value::as_str) == Some("ErrorAccessDenied"))
        {
            return Err(NetError::No(mailcraft_model::SHARED_MAILBOX_REFUSED.into()));
        }
        let skip: Vec<String> = bodies.iter().skip(roles.len()).filter_map(id).collect();
        let root = bodies.first().and_then(Option::as_ref).and_then(|b| b.get("parentFolderId").and_then(Value::as_str)).map(str::to_string);
        Ok((role_of, skip, root))
    }

    /// Each shared mailbox's folders added to `out` ([`Client::mailboxes`]), under a folder of
    /// its own; one the account can't open (no Full Access on it, or nothing of it there) is
    /// left out.
    pub(super) fn shared_mailboxes(&self, out: &mut Vec<Mailbox>) {
        let mut open = Vec::new();
        let mut refused = Vec::new();
        self.shared_tried.set(Some(std::time::Instant::now()));
        for address in self.added_shared() {
            match self.another_mailbox(&address) {
                Ok(mut theirs) if theirs.len() > 1 => {
                    log::info!("shared mailbox {}: {} folders", address, theirs.len().saturating_sub(1));
                    open.push(address.clone());
                    out.append(&mut theirs);
                }
                Ok(theirs) => {
                    log::info!("shared mailbox {}: no folders ({} came back)", address, theirs.len());
                    refused.push((address, mailcraft_model::SHARED_MAILBOX_EMPTY.to_string()));
                }
                Err(e) => {
                    log::warn!("shared mailbox {}: {e}", address);
                    refused.push((address, e.to_string()));
                }
            }
        }
        // One not listed is asked for again a while later ([`Client::in_folder`]).
        self.shared_listed.set(open.len() == self.added_shared().len());
        *self.shared_open.borrow_mut() = open;
        *self.shared_refused.borrow_mut() = refused;
    }

    /// A shared mailbox's mail folders, under a folder named for it (its address; the
    /// directory's name for the mailbox isn't the mail's to ask), asked for in that mailbox.
    /// Each folder's role there is noted ([`Folder::mailbox_role`] says it): `Other` for the
    /// top one and the folders that aren't special there. Nothing when the account can't open
    /// the mailbox (no Inbox found in it).
    pub(crate) fn another_mailbox(&self, address: &str) -> Result<Vec<Mailbox>> {
        self.in_mailbox(address, || {
            let (role_of, mut skip, top) = self.known_folders()?;
            let Some(top) = top else { return Ok(Vec::new()) };
            // Its folders, as many in all as the account's own; the one named for it on top.
            // Noted only once they're all listed: the top one noted alone would be taken for the
            // mailbox listed ([`Client::list_shared`]), and its folders never asked for again.
            let mailboxes = self.folders_of(&skip, &role_of, MAX_FOLDERS.saturating_sub(1))?;
            let mut out =
                vec![Mailbox { id: top.clone(), name: address.trim().to_string(), parent: None, role: FolderRole::Other, total: 0, unread: 0 }];
            {
                let mut roles = self.shared_roles.borrow_mut();
                roles.insert(top.clone(), (address.to_string(), FolderRole::Other));
                for m in mailboxes {
                    let role = role_of.get(&m.id).copied().unwrap_or(FolderRole::Other);
                    // One whose parent isn't said goes under the one named for it.
                    roles.entry(m.id.clone()).or_insert_with(|| (address.to_string(), role));
                    skip.push(m.id.clone());
                    out.push(Mailbox { parent: Some(m.parent.unwrap_or_else(|| top.clone())), role: FolderRole::Other, ..m });
                }
            }
            Ok(out)
        })
    }
}

impl Client {
    /// Whether requests are aimed at a shared mailbox now, not the account's own.
    pub(crate) fn in_another_mailbox(&self) -> bool {
        self.anchor.borrow().is_some()
    }
}
