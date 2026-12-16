//! EWS: other people's mailboxes (shared, found with Autodiscover) and public folders.

use super::*;

/// Run `f` with `slot` (where requests are anchored, or routed) set to `mailbox`, then as it was.
fn with_mailbox<T>(slot: &RefCell<Option<String>>, mailbox: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let before = slot.replace(Some(mailbox.to_string()));
    let r = f();
    *slot.borrow_mut() = before;
    r
}

/// A folder found walking the public folders.
pub(super) struct TreeFolder {
    mailbox: Mailbox,
    class: String,
    children: bool,
    replica: Option<String>,
}

/// `PR_REPLICA_LIST`'s property tag, asked for with public folders.
pub(super) const REPLICA_TAG: u32 = 0x6698;

/// `PR_REPLICA_LIST` as a property asked for (its tag in decimal, as it has always been sent).
pub(super) fn replica_list() -> String {
    format!("<t:ExtendedFieldURI PropertyTag=\"{REPLICA_TAG}\" PropertyType=\"Binary\"/>")
}

/// Whether a property tag as an answer writes it (`0x6698`, or `26264` in decimal) is
/// `PR_REPLICA_LIST`'s.
pub(super) fn is_replica_tag(tag: &str) -> bool {
    tag_number(tag) == Some(REPLICA_TAG)
}

/// The mailbox GUID in a `PR_REPLICA_LIST` value (base64 of the GUID as ASCII, NUL-ended).
pub(super) fn replica_guid(value: &str) -> Option<String> {
    let bytes = unb64(value.trim())?;
    let guid = String::from_utf8(bytes.get(..36)?.to_vec()).ok()?;
    let ok = guid.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() });
    ok.then(|| guid.to_ascii_lowercase())
}

/// The Autodiscover address on the EWS address `url`'s own server: the scheme, host and port
/// it was parsed as.
pub(super) fn own_autodiscover(url: &str) -> Option<String> {
    http::Url::parse(url).ok().map(|u| format!("{}/autodiscover/autodiscover.xml", u.origin()))
}

/// The address in an Autodiscover answer about a mailbox.
pub(super) fn autodiscover_smtp(xml: &str) -> Option<String> {
    let doc = parse(xml);
    doc.find("AutoDiscoverSMTPAddress").map(|a| a.text.trim().to_string()).filter(|a| a.contains('@') && a.len() < 320)
}

/// The public folder hierarchy mailbox in an Autodiscover answer about the account (Exchange
/// 2013 and later: `PublicFolderInformation`'s `SmtpAddress`).
pub(super) fn autodiscover_public(xml: &str) -> Option<String> {
    let doc = parse(xml);
    doc.find("PublicFolderInformation")
        .and_then(|p| p.find("SmtpAddress"))
        .map(|a| a.text.trim().to_string())
        .filter(|a| a.contains('@') && a.len() < 320)
}

/// A mailbox Autodiscover maps to the account (Outlook opens these by itself).
pub(super) struct Alternative {
    name: String,
    smtp: Option<String>,
    legacy_dn: Option<String>,
}

/// The mailboxes an Autodiscover answer maps to the account: `AlternativeMailbox` entries for
/// mailboxes it may open (`Delegate`, `TeamMailbox`), not its archive.
pub(super) fn alternative_mailboxes(xml: &str) -> Vec<Alternative> {
    let doc = parse(xml);
    let mut alts = Vec::new();
    doc.all("AlternativeMailbox", &mut alts);
    alts.iter()
        .filter(|a| a.text_of("Type").is_some_and(|t| matches!(t.trim(), "Delegate" | "TeamMailbox")))
        .map(|a| {
            let text = |k: &str| a.text_of(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty() && v.len() < 500);
            Alternative {
                name: text("DisplayName").unwrap_or_default(),
                smtp: text("SmtpAddress").filter(|v| v.contains('@')),
                legacy_dn: text("LegacyDN"),
            }
        })
        .take(MAX_SHARED)
        .collect()
}

impl Client {
    /// The shared mailboxes added to the account by hand.
    pub fn set_shared(&self, addresses: &[String]) {
        *self.shared_added.borrow_mut() = addresses.iter().map(|a| a.trim().to_string()).filter(|a| a.contains('@')).take(MAX_SHARED).collect();
        self.shared_listed.borrow_mut().take();
    }

    /// The shared mailboxes added by hand that the last folder listing couldn't open: each one's
    /// address, and why.
    pub fn refused_shared(&self) -> Vec<(String, String)> {
        self.shared_refused.borrow().clone()
    }

    /// [`Client::shared_mailboxes`]: those the folder listing just found, else asked now.
    pub(crate) fn listed_shared_mailboxes(&self) -> Vec<SharedMailbox> {
        Listed::take(&self.shared_listed).unwrap_or_else(|| self.shared_mailboxes())
    }

    /// The account's Autodiscover answer, asked once.
    pub(super) fn discovery(&self) -> Option<String> {
        if let Some(known) = self.discovered.borrow().clone() {
            return known;
        }
        let found = self.ask_autodiscover(&self.email).ok();
        *self.discovered.borrow_mut() = Some(found.clone());
        found
    }

    /// The mailboxes this account opens besides its own: those added by hand, then those the
    /// server maps to it (Autodiscover's `AlternativeMailbox`, the mailboxes it has full access
    /// to, as Outlook opens them by itself). Its own address isn't one; each is there once.
    pub fn shared_mailboxes(&self) -> Vec<SharedMailbox> {
        let mut out: Vec<SharedMailbox> = Vec::new();
        let add = |out: &mut Vec<SharedMailbox>, address: String, name: String| {
            let a = address.trim().to_string();
            if a.contains('@')
                && !a.eq_ignore_ascii_case(&self.email)
                && !out.iter().any(|x| x.address.eq_ignore_ascii_case(&a))
                && out.len() < MAX_SHARED
            {
                let name = if name.trim().is_empty() { a.clone() } else { name.trim().chars().take(120).collect() };
                out.push(SharedMailbox { address: a, name });
            }
        };
        // Added by hand: named as the server knows it (its address when it doesn't say).
        for a in self.shared_added.borrow().clone() {
            let name = self.resolve(&a).map(|(_, name)| name).unwrap_or_default();
            add(&mut out, a, name);
        }
        if let Some(xml) = self.discovery() {
            for alt in alternative_mailboxes(&xml) {
                // An older server names it by its Exchange address only: asked for its email address.
                let address = alt.smtp.or_else(|| alt.legacy_dn.as_deref().and_then(|dn| self.resolve(dn)).map(|(a, _)| a));
                match address {
                    Some(a) => add(&mut out, a, alt.name),
                    None => log::info!("shared mailbox {}: no address for it", alt.name),
                }
            }
        }
        out
    }

    /// A mailbox the server knows by an address (an email address, or an Exchange address
    /// `/o=…`): its email address and name.
    pub(super) fn resolve(&self, entry: &str) -> Option<(String, String)> {
        let m = self
            .call_one(&format!(
                "<m:ResolveNames ReturnFullContactData=\"false\"><m:UnresolvedEntry>{}</m:UnresolvedEntry></m:ResolveNames>",
                esc(entry)
            ))
            .ok()?;
        let b = m.find("Mailbox")?;
        let address = b.text_of("EmailAddress").map(|a| a.trim().to_string()).filter(|a| a.contains('@'))?;
        Some((address, b.text_of("Name").unwrap_or("").trim().to_string()))
    }

    /// Run `f` with every request routed to another mailbox (a shared one).
    pub(super) fn anchored_to<T>(&self, mailbox: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        with_mailbox(&self.anchor, mailbox, f)
    }

    /// Run `f` with its requests sent where folder `id` (its EWS id) is kept: to the shared
    /// mailbox it was listed in, or to the public folder mailbox holding its content (Exchange
    /// 2013 and later answer only there); as they are for the account's own folders. Nothing
    /// is asked again elsewhere when it isn't found.
    pub(crate) fn in_folder<T>(&self, id: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        if self.route.borrow().is_some() || self.anchor.borrow().is_some() {
            return f();
        }
        let shared = self.shared_roles.borrow().get(id).map(|(address, _)| address.clone());
        if let Some(address) = shared {
            return self.anchored_to(&address, f);
        }
        let replica = self.pf_folders.borrow().get(id).cloned();
        if let Some(guid) = replica {
            match self.public_folder_mailbox(&guid) {
                Ok(mailbox) => return self.routed_to(&mailbox, f),
                Err(e) => log::info!("public folder mailbox {guid}: {e}"),
            }
        }
        f()
    }

    /// Run `f` with its requests sent to the mailbox of `address` when it's a shared mailbox
    /// whose folders were listed (its calendar, say); as they are otherwise.
    pub(crate) fn in_mailbox<T>(&self, address: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let open = self.shared_open.borrow().iter().any(|a| a.eq_ignore_ascii_case(address));
        if open && self.route.borrow().is_none() && self.anchor.borrow().is_none() { self.anchored_to(address, f) } else { f() }
    }

    /// A shared mailbox's mail folders, under a folder named for it (`top`): asked for in that
    /// mailbox (its root named with the `Mailbox` element), routed there. Its special folders'
    /// roles there are noted (`shared_roles`), for their icons and places.
    pub(super) fn shared_folders(&self, sm: &SharedMailbox, top: &str) -> Result<Vec<Mailbox>> {
        let mb = format!("<t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox>", esc(&sm.address));
        self.anchored_to(&sm.address, || {
            let root = self.call_one(&format!(
                "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape>\
                 <m:FolderIds><t:DistinguishedFolderId Id=\"msgfolderroot\">{mb}</t:DistinguishedFolderId></m:FolderIds></m:GetFolder>"
            ))?;
            let Some(root_id) = root.find("FolderId").and_then(|f| f.attr("Id")).map(str::to_string) else { return Ok(Vec::new()) };
            // Its special folders, and its Outbox and the like, which stay out as the account's
            // own do; one it hasn't is an error in its place.
            let hidden = ["outbox"];
            let ids: String = SPECIAL
                .iter()
                .map(|(n, _)| *n)
                .chain(hidden)
                .map(|n| format!("<t:DistinguishedFolderId Id=\"{n}\">{mb}</t:DistinguishedFolderId>"))
                .collect();
            let doc = self.call(&format!(
                "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape><m:FolderIds>{ids}</m:FolderIds></m:GetFolder>"
            ))?;
            let found = folder_ids(&doc);
            let mut skip: Vec<String> = found.iter().skip(SPECIAL.len()).flatten().cloned().collect();
            {
                let mut roles = self.shared_roles.borrow_mut();
                roles.insert(root_id.clone(), (sm.address.clone(), FolderRole::Other));
                for ((_, role), id) in SPECIAL.iter().zip(&found) {
                    if let Some(id) = id {
                        roles.insert(id.clone(), (sm.address.clone(), *role));
                    }
                }
            }
            for (name, id) in self.newer_ids(&mb) {
                if name == "archive" {
                    self.shared_roles.borrow_mut().entry(id).or_insert_with(|| (sm.address.clone(), FolderRole::Archive));
                } else {
                    skip.push(id);
                }
            }
            // Its folders, after the one named for it: as many in all as the account's own.
            let root = format!("<t:DistinguishedFolderId Id=\"msgfolderroot\">{mb}</t:DistinguishedFolderId>");
            let folders = self.mail_folders(&root, &skip, MAX_FOLDERS.saturating_sub(1))?;
            let mut out = vec![Mailbox { id: root_id.clone(), name: top.to_string(), parent: None, role: FolderRole::Other, total: 0, unread: 0 }];
            let mut roles = self.shared_roles.borrow_mut();
            for mut m in folders {
                // One whose parent isn't said goes under the one named for it.
                m.parent = m.parent.or_else(|| Some(root_id.clone()));
                roles.entry(m.id.clone()).or_insert_with(|| (sm.address.clone(), FolderRole::Other));
                out.push(m);
            }
            drop(roles);
            keep_rooted(&mut out);
            Ok(out)
        })
    }

    /// Ask Autodiscover about an address (at the Exchange server's own Autodiscover first, then
    /// the domain's): the first answer.
    pub(super) fn ask_autodiscover(&self, address: &str) -> Result<String> {
        let body = autodiscover_request(address);
        let mut urls = Vec::new();
        urls.extend(own_autodiscover(&self.url));
        // A token goes to the server it was given for alone.
        if !self.uses_token() {
            urls.extend(autodiscover_urls(address));
        }
        let mut last = NetError::No("Autodiscover didn't answer".into());
        for url in urls {
            let c = match Client::new(&url, &self.user, &self.password, &self.email) {
                Ok(c) if self.uses_token() => c.with_agent(self.user_agent.as_deref()).with_token(&self.password),
                Ok(c) => c.with_agent(self.user_agent.as_deref()),
                Err(e) => {
                    last = e;
                    continue;
                }
            };
            match c.post(body.clone().into_bytes()) {
                Ok(resp) if resp.ok() => return Ok(String::from_utf8_lossy(&resp.body).into_owned()),
                Ok(resp) => last = NetError::Protocol(format!("Autodiscover answered HTTP {}", resp.status)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// The account's public folder hierarchy mailbox, from Autodiscover (asked once): where
    /// listing public folders is routed on Exchange 2013 and later.
    pub(crate) fn public_hierarchy_mailbox(&self) -> Option<String> {
        if let Some(known) = self.pf_hierarchy.borrow().clone() {
            return known;
        }
        let found = self.discovery().as_deref().and_then(autodiscover_public);
        *self.pf_hierarchy.borrow_mut() = Some(found.clone());
        found
    }

    /// Run `f` with every request routed to a public folder mailbox.
    pub(crate) fn routed_to<T>(&self, mailbox: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        with_mailbox(&self.route, mailbox, f)
    }

    /// The address of the public folder mailbox with this GUID, from Autodiscover (asked at
    /// the Exchange server's own Autodiscover first, then the domain's), kept once found.
    pub(crate) fn public_folder_mailbox(&self, guid: &str) -> Result<String> {
        if let Some(m) = self.pf_mailboxes.borrow().get(guid) {
            return Ok(m.clone());
        }
        let domain = self.email.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).unwrap_or_default();
        if domain.is_empty() {
            return Err(NetError::No("no domain to ask about public folders".into()));
        }
        let answer = self.ask_autodiscover(&format!("{guid}@{domain}"))?;
        let found = autodiscover_smtp(&answer).ok_or_else(|| NetError::No("Autodiscover didn't find the public folder mailbox".into()))?;
        self.pf_mailboxes.borrow_mut().insert(guid.to_string(), found.clone());
        Ok(found)
    }

    /// Exchange's public folders (the organization's shared folders): their mail folders, under
    /// a "Public Folders" folder. Public folders only list one level at a time, so the tree is
    /// walked, a few levels deep and up to a few hundred folders; it's kept for the calendars
    /// and contacts read next ([`Listed`]).
    pub(super) fn public_folders(&self) -> Result<Vec<Mailbox>> {
        // One that can't be walked now leaves none kept from before.
        self.pf_listed.borrow_mut().take();
        let (root_id, all) = self.public_tree()?;
        // Calendars and contacts kept as public folders aren't mail; a folder holding others is
        // kept for them.
        let mut out: Vec<Mailbox> = all.iter().filter(|t| is_mail_class(&t.class) || t.children).map(|t| t.mailbox.clone()).collect();
        if !out.is_empty() {
            out.insert(0, Mailbox { id: root_id.clone(), name: PUBLIC_FOLDERS.into(), parent: None, role: FolderRole::Other, total: 0, unread: 0 });
        }
        *self.pf_listed.borrow_mut() = Listed::now((root_id, all));
        Ok(out)
    }

    /// Exchange's public contact folders and calendars (shared address books and calendars):
    /// from the tree the folder listing just walked, else walked now.
    pub(crate) fn public_pim_folders(&self) -> Result<Vec<PublicFolder>> {
        let (_, all) = match Listed::take(&self.pf_listed) {
            Some(tree) => tree,
            None => self.public_tree()?,
        };
        let path = |m: &Mailbox| {
            let mut parts = vec![m.name.clone()];
            let mut up = m.parent.clone();
            while let Some(p) = up.take() {
                if let Some(t) = all.iter().find(|t| t.mailbox.id == p)
                    && parts.len() < PUBLIC_DEPTH + 1
                {
                    parts.push(t.mailbox.name.clone());
                    up = t.mailbox.parent.clone();
                }
            }
            parts.reverse();
            parts.join(" › ")
        };
        Ok(all
            .iter()
            .filter(|t| t.class.starts_with("IPF.Contact") || t.class.starts_with("IPF.Appointment"))
            .map(|t| PublicFolder {
                id: t.mailbox.id.clone(),
                path: path(&t.mailbox),
                class: t.class.clone(),
                total: t.mailbox.total,
                replica: t.replica.clone(),
            })
            .collect())
    }

    /// Every public folder: asked plainly (older servers, one public folder mailbox), else
    /// routed to the account's public folder hierarchy mailbox, as Exchange 2013 and later want.
    pub(super) fn public_tree(&self) -> Result<(String, Vec<TreeFolder>)> {
        let plain = self.public_tree_walk();
        if plain.as_ref().is_ok_and(|(_, all)| !all.is_empty()) {
            return plain;
        }
        match self.public_hierarchy_mailbox() {
            Some(mailbox) => match self.routed_to(&mailbox, || self.public_tree_walk()) {
                Ok(t) => Ok(t),
                Err(e) => Err(NetError::No(format!("public folders ({mailbox}): {e}"))),
            },
            None => plain,
        }
    }

    /// Walk the public folders a level at a time, a few levels deep: the root's id, and each
    /// folder with its class, whether it holds others and where its content is kept. A folder
    /// that won't list its own is passed over.
    pub(super) fn public_tree_walk(&self) -> Result<(String, Vec<TreeFolder>)> {
        let root = self.call_one(
            "<m:GetFolder><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape></m:FolderShape>\
             <m:FolderIds><t:DistinguishedFolderId Id=\"publicfoldersroot\"/></m:FolderIds></m:GetFolder>",
        )?;
        let Some(root_id) = root.find("FolderId").and_then(|f| f.attr("Id")).map(str::to_string) else { return Ok((String::new(), Vec::new())) };
        let mut out: Vec<TreeFolder> = Vec::new();
        let mut queue: std::collections::VecDeque<(String, usize)> = std::collections::VecDeque::from([(root_id.clone(), 0)]);
        while let Some((parent, depth)) = queue.pop_front() {
            if depth >= PUBLIC_DEPTH || out.len() >= MAX_PUBLIC {
                break;
            }
            // A page of its folders at a time, as every listing here.
            let mut offset = 0usize;
            loop {
                let m = self.call_one(&format!(
                    "<m:FindFolder Traversal=\"Shallow\"><m:FolderShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                     <t:FieldURI FieldURI=\"folder:DisplayName\"/><t:FieldURI FieldURI=\"folder:TotalCount\"/>\
                     <t:FieldURI FieldURI=\"folder:UnreadCount\"/><t:FieldURI FieldURI=\"folder:FolderClass\"/>\
                     <t:FieldURI FieldURI=\"folder:ChildFolderCount\"/>{}</t:AdditionalProperties></m:FolderShape>\
                     <m:IndexedPageFolderView MaxEntriesReturned=\"200\" Offset=\"{offset}\" BasePoint=\"Beginning\"/>\
                     <m:ParentFolderIds><t:FolderId Id=\"{}\"/></m:ParentFolderIds></m:FindFolder>",
                    replica_list(),
                    esc(&parent)
                ));
                let m = match m {
                    Ok(m) => m,
                    Err(e) if depth == 0 => return Err(e),
                    Err(e) => {
                        log::info!("a public folder's folders: {e}");
                        break;
                    }
                };
                let Some(rf) = m.child("RootFolder") else { break };
                let before = out.len();
                let n = self.take_public_page(rf, &parent, depth, &mut out, &mut queue);
                offset = offset.saturating_add(n);
                // A page that brought no folder is the last, whatever the server says of more to
                // come (one of folders without ids, over and over, would be asked for without end).
                if rf.attr("IncludesLastItemInRange").is_none_or(|v| v == "true") || out.len() == before || out.len() >= MAX_PUBLIC {
                    break;
                }
            }
        }
        Ok((root_id, out))
    }

    /// One page of a public folder's folders (`rf`, those of `parent`, `depth` down) into `out`,
    /// and those holding others into `queue`: how many the page had.
    fn take_public_page(
        &self,
        rf: &El,
        parent: &str,
        depth: usize,
        out: &mut Vec<TreeFolder>,
        queue: &mut std::collections::VecDeque<(String, usize)>,
    ) -> usize {
        let folders = rf.folders();
        let n = folders.len();
        for f in folders {
            let Some(id) = f.child("FolderId").and_then(|i| i.attr("Id")).map(str::to_string) else { continue };
            let count = |k: &str| count_of(f, k);
            let class = f.text_of("FolderClass").unwrap_or("").to_string();
            let replica = f
                .children("ExtendedProperty")
                .find(|p| p.child("ExtendedFieldURI").and_then(|u| u.attr("PropertyTag")).is_some_and(is_replica_tag))
                .and_then(|p| p.text_of("Value"))
                .and_then(replica_guid);
            if let Some(g) = &replica {
                let mut known = self.pf_folders.borrow_mut();
                if known.len() < MAX_PUBLIC * 2 || known.contains_key(&id) {
                    known.insert(id.clone(), g.clone());
                }
            }
            out.push(TreeFolder {
                mailbox: Mailbox {
                    name: f.text_of("DisplayName").unwrap_or_default().chars().take(255).collect(),
                    parent: Some(parent.to_string()),
                    role: FolderRole::Other,
                    total: count("TotalCount"),
                    unread: count("UnreadCount"),
                    id: id.clone(),
                },
                class,
                children: count("ChildFolderCount") > 0,
                replica,
            });
            if count("ChildFolderCount") > 0 {
                queue.push_back((id, depth + 1));
            }
            if out.len() >= MAX_PUBLIC {
                break;
            }
        }
        n
    }
}
