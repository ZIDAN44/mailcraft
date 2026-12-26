//! Mail's categories on Exchange and Microsoft 365 (issue #568). The server keeps a message's
//! categories by name, and the user's list of them (Outlook's Color Categories) with a colour
//! each; MailCraft marks a message with a category's keyword. A name on the server is the
//! category of that name in MailCraft's list, whatever its keyword, else the keyword made from it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use mailcraft_model::organize::Category;
use mailcraft_model::organize::keywords::{is_system_keyword, readable};
use mailcraft_model::{Flags, keyword_for};
use mailcraft_store::Store;
use serde_json::{Value, json};

use super::window::Window;
use crate::jmap::{State, VALIDITY};
use crate::xml::{El, esc, parse};
use crate::{NetError, Result};

/// MailCraft's list of categories, as the window last gave it, shared by every account.
pub(crate) type Listed = Arc<Mutex<Vec<Category>>>;

/// The longest name taken for a category's (Outlook's own limit), and the most on a message.
const NAME_MAX: usize = 255;
const PER_MESSAGE: usize = 32;
/// The most categories taken from a server's list, and the longest document one is read from.
const LIST_MAX: usize = 500;
const DOC_MAX: usize = 256 * 1024;

/// What a connection knows of categories.
#[derive(Default)]
pub(crate) struct Categories {
    pub listed: Listed,
    /// The names in the server's list (lower-case), once read.
    pub on_server: RefCell<Option<HashSet<String>>>,
}

/// The keywords of the categories a server named on a message, put on its flags.
pub(crate) fn put_on<'a>(f: &mut Flags, names: impl Iterator<Item = &'a str>) {
    for name in names.map(str::trim).filter(|n| !n.is_empty() && n.len() <= NAME_MAX).take(PER_MESSAGE) {
        let k = keyword_for(name);
        if !is_system_keyword(&k) {
            f.set_keyword(&k, true);
        }
    }
}

/// `kept`'s flags with the categories the server said (`server`) for its own; the keywords with
/// other uses (pinned, done) stay.
pub(crate) fn merged(kept: &mut Flags, server: &Flags) {
    kept.keywords.retain(|k| is_system_keyword(k));
    for k in server.keywords.iter().filter(|k| !is_system_keyword(k)) {
        kept.set_keyword(k, true);
    }
}

impl Categories {
    fn list(&self) -> Vec<Category> {
        self.listed.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The keywords made from the names the server gave, each as its category's in the list
    /// (`Work` is `$label2` there, as Thunderbird's).
    pub fn settle(&self, f: &mut Flags) {
        if !f.keywords.iter().any(|k| !is_system_keyword(k)) {
            return;
        }
        for c in self.list() {
            let made = keyword_for(&c.name);
            if !made.eq_ignore_ascii_case(&c.keyword) && !is_system_keyword(&made) && f.has(&made) {
                f.set_keyword(&made, false);
                f.set_keyword(&c.keyword, true);
            }
        }
    }

    /// Whether the category the server calls `name` is the one marked with `keyword`.
    fn is(list: &[Category], name: &str, keyword: &str) -> bool {
        let named = list.iter().find(|c| keyword_for(&c.name).eq_ignore_ascii_case(&keyword_for(name)));
        named.map_or_else(|| keyword_for(name).eq_ignore_ascii_case(keyword), |c| c.keyword.eq_ignore_ascii_case(keyword))
    }

    /// The category marked with `keyword`: the list's, else one named from it.
    fn of_keyword(&self, keyword: &str) -> (String, Option<u8>) {
        let listed = self.list().into_iter().find(|c| c.keyword.eq_ignore_ascii_case(keyword));
        listed.map_or_else(|| (readable(keyword), None), |c| (c.name, Some(c.color)))
    }

    /// A message's categories (`names`, as the server has them) with the one marked `keyword` put
    /// on or taken off; `None` when that's how they are.
    pub fn changed(&self, names: &[String], keyword: &str, on: bool) -> Option<Vec<String>> {
        let list = self.list();
        let has = names.iter().any(|n| Self::is(&list, n, keyword));
        if has == on {
            return None;
        }
        let mut out: Vec<String> = names.iter().filter(|n| on || !Self::is(&list, n, keyword)).cloned().collect();
        if on {
            out.push(self.of_keyword(keyword).0);
        }
        Some(out)
    }

    /// The category marked `keyword`, when it's in MailCraft's list and not in the server's (as
    /// far as that was read): its name and colour, to put there.
    fn missing(&self, keyword: &str) -> Option<(String, u8)> {
        let (name, color) = self.of_keyword(keyword);
        let there = self.on_server.borrow().as_ref()?.contains(&name.to_lowercase());
        color.filter(|_| !there).map(|c| (name, c))
    }

    fn read(&self, list: &[Category]) {
        *self.on_server.borrow_mut() = Some(list.iter().map(|c| c.name.to_lowercase()).collect());
    }
}

/// The categories on folder `path`'s mail here go to the server, the first time the folder is
/// synced by a version that keeps them there: they were on this computer alone, and what the
/// server says takes their place from then on. One refused stays here ([`State::categories_here`]:
/// a mailbox only to be read); a connection that fails, or a server that can't for now, has it
/// done again at the next sync. Its delta link goes too: that of a round that didn't ask for
/// categories.
pub(crate) fn give<W: Window>(c: &W, st: &mut State, store: &Store, (account, seen): (&str, u64), path: &str) -> Result<()> {
    let id = st.mailbox(path)?.to_string();
    if st.categorized.contains(&id) {
        return Ok(());
    }
    let here = store.load_folder(account, path)?;
    let mut marked: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for m in here.messages.iter().filter(|_| here.validity == VALIDITY) {
        let Some(item) = st.id(m.key.uid) else { continue };
        for k in m.flags.keywords.iter().filter(|k| !is_system_keyword(k)) {
            marked.entry(k.to_ascii_lowercase()).or_default().push(item.to_string());
        }
    }
    for (keyword, ids) in marked {
        for ids in ids.chunks(crate::ews::BATCH) {
            let Err(e) = c.categorize(ids, &keyword, true) else { continue };
            // (`ErrorInternalServerError` is what a damaged message answers for ever: waited for,
            // the folder never synced again. A server that's down doesn't answer below.)
            let for_now = |e: &NetError| crate::ews::for_now(e) && !matches!(e, NetError::No(why) if why.contains("ErrorInternalServerError"));
            if !matches!(e, NetError::No(_)) || for_now(&e) {
                return Err(e);
            }
            log::warn!("{account}/{path}: a category kept here isn't kept by the server: {e}");
            // Those it didn't take it for: another in the same request may have it now.
            for (item, mut f) in c.still_in_folder(&id, ids)? {
                c.categories().settle(&mut f);
                if !f.has(&keyword) {
                    let n = st.number(&item);
                    st.categories_here.entry(n).or_default().insert(keyword.clone());
                }
            }
        }
    }
    st.categorized.insert(id.clone());
    st.deltas.remove(&id);
    st.rounds.remove(&id);
    crate::sync::if_kept(store, account, seen, || Ok(st.save(store, account)))??;
    Ok(())
}

/// Outlook's colours of categories, by number (`preset0` … `preset24`; -1, no colour), as the
/// nearest of MailCraft's eight: red, orange, green, blue, purple, yellow, teal, pink.
const COLORS: [u8; 25] = [0, 1, 1, 5, 2, 6, 5, 3, 4, 7, 3, 3, 3, 3, 3, 0, 1, 1, 5, 2, 6, 5, 3, 4, 7];
/// MailCraft's eight as Outlook's.
const PRESETS: [u8; 8] = [0, 1, 4, 7, 8, 3, 5, 9];

/// A category of the server's list, unless its name can't be one's.
fn listed(name: &str, color: Option<usize>) -> Option<Category> {
    let name = name.trim();
    if name.is_empty() || name.len() > NAME_MAX || is_system_keyword(&keyword_for(name)) {
        return None;
    }
    Some(Category::new(name, color.and_then(|c| COLORS.get(c)).copied().unwrap_or(3)))
}

/// The categories in Exchange's `CategoryList` document (MS-OXOCFG 2.2.5.1).
fn from_document(doc: &str) -> Vec<Category> {
    let doc = parse(doc);
    let list = doc.find("categories").map(|l| l.kids.as_slice()).unwrap_or_default();
    let of = |c: &El| listed(c.attr("name")?, c.attr("color").and_then(|n| n.trim().parse().ok()));
    list.iter().filter(|c| c.name == "category").filter_map(of).take(LIST_MAX).collect()
}

impl crate::graph::Client {
    /// The user's list of categories, as Outlook has it.
    pub(crate) fn category_list(&self) -> Result<Vec<Category>> {
        let of = |c: &Value| {
            let color = c.get("color").and_then(Value::as_str).and_then(|p| p.strip_prefix("preset")).and_then(|n| n.parse().ok());
            listed(c.get("displayName")?.as_str()?, color)
        };
        let list: Vec<Category> = self.all("/me/outlook/masterCategories", LIST_MAX)?.iter().filter_map(of).collect();
        self.categories.read(&list);
        Ok(list)
    }

    /// Put the category marked `keyword` on these messages, or take it off: each message's others
    /// stay, so they're read first (Graph takes the whole list of them). One that's gone is fine.
    pub(crate) fn categorize_items(&self, ids: &[String], keyword: &str, on: bool) -> Result<()> {
        if on && !self.in_another_mailbox() {
            self.add_to_list(keyword);
        }
        let ask: Vec<(&str, String, Option<Value>)> =
            ids.iter().map(|id| ("GET", format!("/me/messages/{}?$select=id,categories", crate::graph::seg(id)), None)).collect();
        let mut patches = Vec::new();
        let mut refused = Ok(());
        for (id, (status, m)) in ids.iter().zip(self.batch(&ask)?) {
            if status == 404 {
                continue;
            }
            if status != 200 {
                refused = refused.and_then(|()| crate::graph::status_error_of(status, Some(&m)));
                continue;
            }
            let names: Vec<String> =
                m.get("categories").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            patches.extend(self.categories.changed(&names, keyword, on).map(|n| (id.clone(), json!({ "categories": n }))));
        }
        crate::graph::patch_each(self, patches).and(refused)
    }

    /// A category of MailCraft's list new to the server's goes in it, with its colour: Outlook
    /// shows one that isn't there without any. Not worth failing the change for.
    fn add_to_list(&self, keyword: &str) {
        let unread = self.categories.on_server.borrow().is_none();
        if unread && let Err(e) = self.category_list() {
            log::info!("the server's list of categories couldn't be read: {e}");
            return;
        }
        let Some((name, color)) = self.categories.missing(keyword) else { return };
        let preset = PRESETS.get(usize::from(color)).copied().unwrap_or(7);
        if let Err(e) = self.post("/me/outlook/masterCategories", &json!({"displayName": name, "color": format!("preset{preset}")})) {
            log::info!("a category couldn't be added to the server's list: {e}");
        }
        if let Some(there) = self.categories.on_server.borrow_mut().as_mut() {
            there.insert(name.to_lowercase());
        }
    }
}

impl crate::ews::Client {
    /// The user's list of categories, as Outlook has it; none when it was never made.
    pub(crate) fn category_list(&self) -> Result<Vec<Category>> {
        let list = self.calendar_document("CategoryList", DOC_MAX)?.map(|d| from_document(&d)).unwrap_or_default();
        self.categories.read(&list);
        Ok(list)
    }

    /// Put the category marked `keyword` on these messages, or take it off, as
    /// [`crate::graph::Client::categorize_items`]. (Its colour isn't put in the server's list:
    /// that's one document, Outlook's, which would be written over.)
    pub(crate) fn categorize_items(&self, ids: &[String], keyword: &str, on: bool) -> Result<()> {
        // One refused doesn't keep the others from theirs.
        let mut refused = Ok(());
        for chunk in ids.chunks(crate::ews::BATCH) {
            let doc = self.call(&format!(
                "<m:GetItem><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties><t:FieldURI FieldURI=\"item:Categories\"/>\
                 </t:AdditionalProperties></m:ItemShape><m:ItemIds>{}</m:ItemIds></m:GetItem>",
                crate::ews::item_ids(chunk)
            ))?;
            let mut items = crate::ews::into_messages(doc);
            items.retain(|m| match crate::ews::check_message(m) {
                Ok(()) => true,
                Err(e) => {
                    if !matches!(&e, NetError::No(why) if why.starts_with(crate::ews::GONE)) {
                        refused = std::mem::replace(&mut refused, Ok(())).and(Err(e));
                    }
                    false
                }
            });
            let mut changes = String::new();
            for it in items.into_iter().filter_map(|m| m.kids.into_iter().find(|k| k.name == "Items")).flat_map(|i| i.kids) {
                let Some(id) = it.child("ItemId").and_then(|i| i.attr("Id")) else { continue };
                let names: Vec<String> = names_of(&it).map(str::to_string).collect();
                let Some(names) = self.categories.changed(&names, keyword, on) else { continue };
                let field = "<t:FieldURI FieldURI=\"item:Categories\"/>";
                let update = if names.is_empty() {
                    format!("<t:DeleteItemField>{field}</t:DeleteItemField>")
                } else {
                    let list: String = names.iter().map(|n| format!("<t:String>{}</t:String>", esc(n))).collect();
                    format!("<t:SetItemField>{field}<t:Message><t:Categories>{list}</t:Categories></t:Message></t:SetItemField>")
                };
                changes.push_str(&format!("<t:ItemChange><t:ItemId Id=\"{}\"/><t:Updates>{update}</t:Updates></t:ItemChange>", esc(id)));
            }
            if !changes.is_empty() {
                match self.call_all(&format!(
                    "<m:UpdateItem MessageDisposition=\"SaveOnly\" ConflictResolution=\"AlwaysOverwrite\"><m:ItemChanges>{changes}</m:ItemChanges></m:UpdateItem>"
                )) {
                    Err(e @ NetError::No(_)) => refused = refused.and(Err(e)),
                    r => r?,
                }
            }
        }
        refused
    }
}

/// The categories named on an Exchange item.
pub(crate) fn names_of(it: &El) -> impl Iterator<Item = &str> {
    it.child("Categories").into_iter().flat_map(|c| c.kids.iter()).map(|k| k.text.trim()).filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(list: &[(&str, &str)]) -> Categories {
        let c = Categories::default();
        *c.listed.lock().unwrap() = list.iter().map(|(n, k)| Category { name: (*n).into(), keyword: (*k).into(), color: 1 }).collect();
        c
    }

    /// Issue #568: a category goes by its name on the server, whatever its keyword here, both ways.
    #[test]
    fn a_name_on_the_server_is_the_category_of_that_name() {
        let c = known(&[("Work", "$label2"), ("Rückfrage", "r=c3=bcckfrage")]);
        let mut f = Flags::default();
        put_on(&mut f, ["work", "Rückfrage", "Red category", "$Junk", " "].into_iter());
        c.settle(&mut f);
        assert_eq!(f.keywords, ["$label2", "r=c3=bcckfrage", "red=20category"]);
        // The user's pin stays; a category the server no longer has goes.
        let mut kept = Flags { keywords: vec![mailcraft_model::PINNED.into(), "old".into()], ..Default::default() };
        merged(&mut kept, &f);
        assert!(kept.has(mailcraft_model::PINNED) && kept.has("$label2") && !kept.has("old"), "{kept:?}");
        let names = |l: &[&str]| l.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(c.changed(&names(&["Red category"]), "$label2", true), Some(names(&["Red category", "Work"])));
        assert_eq!(c.changed(&names(&["WORK"]), "$label2", true), None, "there already");
        assert_eq!(c.changed(&names(&["WORK", "Red category"]), "$label2", false), Some(names(&["Red category"])));
        assert_eq!(c.changed(&names(&["Red category"]), "red=20category", false), Some(vec![]));
        assert_eq!(c.changed(&[], "$label2", false), None);
    }

    /// Exchange's document, with what a server could put in it.
    #[test]
    fn exchanges_list_is_read() {
        let doc = "\u{feff}<?xml version=\"1.0\"?><categories default=\"Red Category\" xmlns=\"CategoryList.xsd\">\
                   <category name=\"Red Category\" color=\"0\" keyboardShortcut=\"0\"/><category name=\"Client &amp; Co\" color=\"7\"/>\
                   <category name=\"Plain\" color=\"-1\"/><category name=\"Odd\" color=\"999\"/><category color=\"1\"/><category name=\"$Junk\" color=\"1\"/></categories>";
        let list: Vec<(String, u8)> = from_document(doc).into_iter().map(|c| (c.name, c.color)).collect();
        assert_eq!(list, [("Red Category".into(), 0), ("Client & Co".into(), 3), ("Plain".into(), 3), ("Odd".into(), 3)]);
        for junk in ["", "<categories", "<x/>", "\0\0"] {
            assert!(from_document(junk).is_empty());
        }
        assert!((0..8u8).all(|i| COLORS[usize::from(PRESETS[usize::from(i)])] == i), "a colour comes back as it went");
    }
}
