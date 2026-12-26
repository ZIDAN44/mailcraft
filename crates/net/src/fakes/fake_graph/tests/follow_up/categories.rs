//! Issue #568: a message's categories on Microsoft 365. Those given in Outlook come with the
//! sync, those given here go to the message by their names, and what was given here by a version
//! that kept them on this computer goes there first.

use mailcraft_model::organize::Category;
use mailcraft_model::{Op, PINNED};
use mailcraft_store::Store;

use super::*;

struct Box365 {
    server: Server,
    c: crate::graph::Client,
    st: crate::jmap::State,
    store: Store,
    id: String,
}

impl Box365 {
    fn new(name: &str) -> Box365 {
        let mut d = Data::default();
        let inbox = d.folder("Inbox", None, Some("inbox"));
        let id = d.deliver(&inbox, &mail("Budget", "m1"), false, "2026-12-18T09:00:00Z");
        d.master = vec![("Red category".into(), "preset0".into()), ("Client".into(), "preset9".into())];
        let server = serve(d);
        let store = Store::open(crate::data_files::scratch::scratch(name)).unwrap();
        let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
        *c.categories.listed.lock().unwrap() =
            vec![Category { name: "Work".into(), keyword: "$label2".into(), color: 1 }, Category::new("Red category", 0)];
        let mut st = crate::jmap::State::default();
        crate::graph::list_folders(&c, &mut st, "a1").unwrap();
        Box365 { server, c, st, store, id }
    }

    fn sync(&mut self) {
        crate::graph::sync_folder(&self.c, &mut self.st, &self.store, "a1", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
    }

    fn kept(&self) -> mailcraft_model::Summary {
        self.store.load_folder("a1", "INBOX").unwrap().messages.first().map(|m| (**m).clone()).unwrap()
    }

    fn on_server(&self) -> Vec<String> {
        self.server.data.lock().unwrap().message(&self.id).unwrap().categories.clone()
    }

    fn in_outlook(&self, names: &[&str]) {
        for m in self.server.data.lock().unwrap().messages.iter_mut().filter(|m| m.id == self.id) {
            m.categories = names.iter().map(|n| n.to_string()).collect();
        }
    }

    fn mark(&self, keyword: &str, on: bool) {
        let op = Op::SetKeyword { keys: vec![self.kept().key.clone()], keyword: keyword.into(), on };
        crate::graph::apply_remote(&self.c, &self.st, &op).unwrap();
    }
}

#[test]
fn categories_go_both_ways() {
    let mut b = Box365::new("graph-categories");
    b.in_outlook(&["Red category", "work"]);
    b.sync();
    assert_eq!(b.kept().flags.keywords, ["$label2", "red=20category"], "by its name, the user's own category");
    // Changed in Outlook since, seen by the delta query.
    b.in_outlook(&["Red category"]);
    b.sync();
    assert_eq!(b.kept().flags.keywords, ["red=20category"]);
    assert_eq!(b.st.deltas.len(), 1);

    // Given here: the message's others stay, and Outlook's list gets it with its colour.
    b.mark("$label2", true);
    assert_eq!(b.on_server(), ["Red category", "Work"]);
    let master = || b.server.data.lock().unwrap().master.clone();
    assert_eq!(master().last(), Some(&("Work".to_string(), "preset1".to_string())));
    b.mark("$label2", true);
    assert_eq!((b.on_server().len(), master().len()), (2, 3), "there already");
    b.mark("red=20category", false);
    assert_eq!(b.on_server(), ["Work"]);
    // A pin is this computer's alone.
    b.mark(PINNED, true);
    assert_eq!(b.on_server(), ["Work"]);
    b.mark("$label2", false);
    assert!(b.on_server().is_empty());
}

/// A mailbox synced before: its categories were here alone, and its delta link was made by a
/// round that didn't ask for them.
#[test]
fn categories_kept_here_go_to_the_server_first() {
    let mut b = Box365::new("graph-categories-before");
    b.sync();
    b.st.categorized.clear();
    let mut fs = b.store.load_folder("a1", "INBOX").unwrap();
    for m in &mut fs.messages {
        let mut one = (**m).clone();
        one.flags.set_keyword("$label2", true);
        one.flags.set_keyword(PINNED, true);
        *m = one.into();
    }
    b.store.save_folder("a1", "INBOX", &fs).unwrap();
    b.in_outlook(&["Client"]);
    let link = b.st.deltas.values().next().cloned();
    b.sync();
    assert_eq!(b.on_server(), ["Client", "Work"], "neither side's lost");
    let f = b.kept().flags;
    assert!(f.has("$label2") && f.has("client") && f.has(PINNED), "{f:?}");
    assert_ne!(b.st.deltas.values().next().cloned(), link, "a new round, with categories");
    // Once: taken off in Outlook after, it stays off.
    b.in_outlook(&[]);
    b.sync();
    assert_eq!(b.kept().flags.keywords, [PINNED]);
    assert!(b.on_server().is_empty());
}

#[test]
fn outlooks_list_is_read_with_its_colours() {
    let b = Box365::new("graph-category-list");
    let list: Vec<(String, u8)> = b.c.category_list().unwrap().into_iter().map(|c| (c.name, c.color)).collect();
    assert_eq!(list, [("Red category".to_string(), 0), ("Client".to_string(), 7)]);
}
