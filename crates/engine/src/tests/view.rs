//! Engine tests: the interface's text size (the comment on issue #267), kept with the
//! preferences and stepped by its keys; the single-line list's columns (issue #345); each
//! module's toolbar made the user's own (issue #380).

use super::*;

#[test]
fn the_text_size_is_kept_and_stepped_by_its_keys() {
    let mut s = Session::blank();
    assert_eq!(s.prefs.text_size, 100, "the interface's own");
    assert_eq!(s.run("view.textSize", &json!({"percent": 150})).unwrap()["percent"], 150);
    // Outside what's kept, or not a number: refused, the size kept.
    for bad in [json!({"percent": 79}), json!({"percent": 201}), json!({"percent": "150"}), json!({"percent": 1.5}), json!({"percent": -100})] {
        assert!(s.run("view.textSize", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.text_size, 150);

    // Ctrl and +, − and 0, whichever key types the plus.
    let reg = s.registry();
    for (key, id) in [
        ("Mod+Plus", "view.textBigger"),
        ("Mod+Shift+Plus", "view.textBigger"),
        ("Mod+Equals", "view.textBigger"),
        ("Mod+Minus", "view.textSmaller"),
        ("Mod+0", "view.textNormal"),
    ] {
        assert_eq!(reg.by_shortcut(key).map(|c| c.id), Some(id), "{key}");
    }
    // By tens, from a size between them too, and no further than kept.
    assert_eq!(s.run("view.textBigger", &json!({})).unwrap()["percent"], 160);
    for (from, id, to) in [
        (125, "view.textBigger", 130),
        (125, "view.textSmaller", 120),
        (100, "view.textSmaller", 90),
        (200, "view.textBigger", 200),
        (80, "view.textSmaller", 80),
        (175, "view.textNormal", 100),
    ] {
        s.run("view.textSize", &json!({"percent": from})).unwrap();
        assert_eq!(s.run(id, &json!({})).unwrap()["percent"], to, "{id} from {from}");
    }
    assert_eq!(s.run("view.textSize", &json!({"percent": null})).unwrap()["percent"], 100);

    // Kept with the preferences (left out at its own size); read back only within what's kept.
    s.run("view.textSize", &json!({"percent": 175})).unwrap();
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["textSize"], 175);
    for (on_disk, read) in [(json!(175), 175), (json!(500), 100), (json!(10), 100), (json!("big"), 100), (json!(null), 100)] {
        let mut p = saved.clone();
        p["textSize"] = on_disk.clone();
        assert_eq!(serde_json::from_value::<crate::Prefs>(p).unwrap().text_size, read, "{on_disk}");
    }
    s.run("view.textNormal", &json!({})).unwrap();
    assert!(serde_json::to_value(&s.prefs).unwrap().get("textSize").is_none());
}

/// Issue #358: the single-line list's columns moved, the order kept with the preferences, named
/// columns first and the rest as they stand, back to their own order at once; nothing kept while
/// they stand in their own.
#[test]
fn the_list_columns_are_moved_and_kept() {
    use crate::ListColumn;
    let mut s = Session::blank();
    assert_eq!(s.prefs.list_columns.ordered(), ListColumn::ALL);
    let r = s.run("view.listColumns", &json!({"order": ["from", "subject", "received", "flag", "attachment", "importance"]})).unwrap();
    assert_eq!(r["order"], json!(["from", "subject", "received", "flag", "attachment", "importance", "select", "size", "categories"]));
    // One named alone goes first, the others keep their places.
    let r = s.run("view.listColumns", &json!({"order": ["received"]})).unwrap();
    assert_eq!(r["order"], json!(["received", "from", "subject", "flag", "attachment", "importance", "select", "size", "categories"]));
    for bad in [json!({"order": ["nope"]}), json!({"order": "from"}), json!({"order": [3]})] {
        assert!(s.run("view.listColumns", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.list_columns.ordered().first(), Some(&ListColumn::Received), "refused, nothing changed");

    // Kept, and read back; a hand-edited file's unknown or repeated columns are left out, and
    // the ones it doesn't name stand after it.
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["listColumns"]["order"][0], "received");
    let (back, _) = crate::Prefs::from_saved(&saved).unwrap();
    assert_eq!(back.list_columns.ordered(), s.prefs.list_columns.ordered());
    let mut edited = saved.clone();
    edited["listColumns"]["order"] = json!(["flag", "flag", "later", "from"]);
    let (back, _) = crate::Prefs::from_saved(&edited).unwrap();
    // (the checkboxes, which it doesn't name, first: they came after orders were kept)
    assert_eq!(&back.list_columns.ordered()[..4], [ListColumn::Select, ListColumn::Flag, ListColumn::From, ListColumn::Importance]);

    // Their own order again: nothing kept.
    s.run("view.listColumns", &json!({"resetOrder": true})).unwrap();
    assert_eq!(s.prefs.list_columns.ordered(), ListColumn::ALL);
    assert!(serde_json::to_value(&s.prefs).unwrap().get("listColumns").is_none());
    // Moved into their own order: nothing kept either.
    s.run("view.listColumns", &json!({"order": ["select", "importance", "attachment"]})).unwrap();
    assert!(s.prefs.list_columns.order.is_empty());
}

/// Issue #358: the checkboxes' column, hidden at first, shown when chosen and kept so; it stands
/// first, an order from before it was there included; and nothing selected at once.
#[test]
fn the_checkboxes_are_chosen_and_kept() {
    use crate::ListColumn;
    let mut s = Session::blank();
    assert!(!s.prefs.list_columns.shown(ListColumn::Select));
    let r = s.run("view.listColumns", &json!({"column": "select", "shown": true})).unwrap();
    assert_eq!((r["checkboxes"].clone(), r["hidden"].clone()), (json!(true), json!([])));
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["listColumns"], json!({"checkboxes": true}));
    let (back, _) = crate::Prefs::from_saved(&saved).unwrap();
    assert!(back.list_columns.shown(ListColumn::Select));
    // An order kept before the checkboxes were a column: they stand first all the same.
    let mut older = saved.clone();
    older["listColumns"]["order"] = json!(["received", "from"]);
    let (back, _) = crate::Prefs::from_saved(&older).unwrap();
    assert_eq!(&back.list_columns.ordered()[..3], [ListColumn::Select, ListColumn::Received, ListColumn::From]);
    // A file saying `hidden: ["select"]`, or not a yes or no: no checkboxes, nothing refused.
    let (back, _) = crate::Prefs::from_saved(&json!({"listColumns": {"hidden": ["select"], "checkboxes": "yes"}})).unwrap();
    assert!(!back.list_columns.shown(ListColumn::Select) && back.list_columns.hidden.is_empty());
    s.run("view.listColumns", &json!({"column": "select", "shown": false})).unwrap();
    assert!(serde_json::to_value(&s.prefs).unwrap().get("listColumns").is_none(), "nothing kept");
}

/// Issue #345: the single-line list's columns, each shown or hidden and its width as dragged,
/// kept with the preferences; From and Subject are never both hidden, a width is kept within
/// what a column can be, and every width goes back to its own at once.
#[test]
fn the_list_columns_are_chosen_and_kept() {
    use crate::ListColumn;
    let mut s = Session::blank();
    assert!(ListColumn::ALL.iter().all(|c| s.prefs.list_columns.shown(*c) != (*c == ListColumn::Select)), "each shown at first, the checkboxes not");
    assert!(serde_json::to_value(&s.prefs).unwrap().get("listColumns").is_none(), "nothing saved while as they start");

    let r = s.run("view.listColumns", &json!({"column": "size", "shown": false})).unwrap();
    assert_eq!(r["hidden"], json!(["size"]));
    s.run("view.listColumns", &json!({"column": "from", "shown": false})).unwrap();
    let both = s.run("view.listColumns", &json!({"column": "subject", "shown": false})).unwrap_err().to_string();
    assert!(both.contains("can't both be hidden"), "{both}");
    assert!(s.prefs.list_columns.shown(ListColumn::Subject), "refused, nothing changed");
    s.run("view.listColumns", &json!({"column": "from", "shown": true})).unwrap();

    let r = s.run("view.listColumns", &json!({"column": "from", "width": 180})).unwrap();
    assert_eq!(r["widths"], json!({"from": 180}));
    // Out of what a column can be: brought into it. Not a width: refused.
    assert_eq!(s.run("view.listColumns", &json!({"column": "received", "width": 1e12})).unwrap()["widths"]["received"], 1200);
    assert_eq!(s.run("view.listColumns", &json!({"column": "received", "width": -40})).unwrap()["widths"]["received"], 16);
    for bad in [
        json!({"column": "received", "width": "wide"}),
        json!({"column": "nope", "shown": false}),
        json!({"width": 100}),
        json!({"column": "size", "shown": "no"}),
    ] {
        assert!(s.run("view.listColumns", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.list_columns.widths.get(&ListColumn::Received), Some(&16));
    // One back to its own.
    s.run("view.listColumns", &json!({"column": "received", "width": null})).unwrap();
    assert_eq!(s.prefs.list_columns.widths.keys().copied().collect::<Vec<_>>(), vec![ListColumn::From]);

    // Kept with the preferences, and read back.
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["listColumns"], json!({"hidden": ["size"], "widths": {"from": 180}}));
    let (back, unread) = crate::Prefs::from_saved(&saved).unwrap();
    assert!(unread.is_empty(), "{unread:?}");
    assert_eq!(back.list_columns, s.prefs.list_columns);

    // Every width back to its own; the columns shown stay as chosen.
    s.run("view.listColumns", &json!({"resetWidths": true})).unwrap();
    assert!(s.prefs.list_columns.widths.is_empty());
    assert!(!s.prefs.list_columns.shown(ListColumn::Size));
}

/// Issue #345: a hand-edited or damaged file's columns: one this version doesn't know is left
/// out, a width that isn't one too, an absurd one brought into range, and From and Subject both
/// hidden shows the subject; the other settings are read as ever.
#[test]
fn the_list_columns_from_a_hand_edited_file() {
    use crate::ListColumn;
    let saved = json!({
        "compact": true,
        "listColumns": {
            "hidden": ["from", "subject", "sparkles", 7, null],
            "widths": {"from": 1e300, "size": -3, "received": "wide", "mood": 90, "subject": 120.6}
        }
    });
    let (p, unread) = crate::Prefs::from_saved(&saved).unwrap();
    assert!(unread.is_empty(), "{unread:?}");
    assert!(p.compact);
    let c = &p.list_columns;
    assert!(!c.shown(ListColumn::From) && c.shown(ListColumn::Subject), "{c:?}");
    assert_eq!(c.widths.get(&ListColumn::From), Some(&1200));
    assert_eq!(c.widths.get(&ListColumn::Size), Some(&16));
    assert_eq!(c.widths.get(&ListColumn::Subject), Some(&121));
    assert_eq!(c.widths.len(), 3, "{c:?}");
    // Not columns at all: as they start, the rest kept.
    let (p, _) = crate::Prefs::from_saved(&json!({"compact": true, "listColumns": "wide"})).unwrap();
    assert!(p.compact);
    assert_eq!(p.list_columns, crate::ListColumns::default());
}

/// Issue #380: a module's toolbar holds the buttons the user picks, in their order, kept with
/// the settings; its own again with `reset`. Only buttons the module has are taken.
#[test]
fn a_modules_toolbar_is_the_users_own() {
    use crate::Module;
    use crate::toolbar::{TOOLBAR_MODULES, toolbar_items, toolbar_shown};
    let mut s = Session::blank();
    let ids = |r: &Value| r["items"].as_array().unwrap().iter().map(|i| i.as_str().unwrap().to_string()).collect::<Vec<_>>();
    // As it stands: its own, and what it can have.
    let r = s.run("view.toolbar", &json!({"module": "mail"})).unwrap();
    assert_eq!(ids(&r).first().map(String::as_str), Some("mail.new"));
    assert!(ids(&r).contains(&"mail.reply".to_string()) && !ids(&r).contains(&"mail.markAllRead".to_string()));
    assert_eq!(r["own"], true);
    assert!(r["available"].as_array().unwrap().iter().any(|a| a["id"] == "event.create" && a["default"] == false));
    // Delete, Flag, Read / Unread, Mark all as read, Send / Receive and New event (the issue's).
    let mine = json!(["mail.delete", "mail.flag", "mail.toggleRead", "mail.markAllRead", "mail.sync", "event.create", "mail.flag"]);
    let r = s.run("view.toolbar", &json!({"module": "mail", "items": mine})).unwrap();
    assert_eq!(ids(&r), ["mail.delete", "mail.flag", "mail.toggleRead", "mail.markAllRead", "mail.sync", "event.create"], "each once");
    assert_eq!(r["own"], false);
    assert_eq!(toolbar_shown(Module::Mail, s.prefs.toolbars.get("mail")).len(), 6);
    // The other modules keep theirs.
    assert!(!s.prefs.toolbars.contains_key("calendar"));
    // Kept with the settings, read back as they were.
    let saved = serde_json::to_value(&s.prefs).unwrap();
    let (p, unread) = crate::Prefs::from_saved(&saved).unwrap();
    assert!(unread.is_empty());
    assert_eq!(p.toolbars, s.prefs.toolbars);
    // What a module can't have is refused, its toolbar as it was.
    for bad in [
        json!({"module": "mail", "items": ["mail.delete", "task.complete"]}),
        json!({"module": "mail", "items": ["mail.delete", 7]}),
        json!({"module": "mail", "items": "mail.delete"}),
        json!({"module": "journal", "items": []}),
        json!({"module": "mail", "items": vec!["mail.delete"; 65]}),
    ] {
        assert!(s.run("view.toolbar", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.toolbars["mail"].len(), 6);
    // Nothing on it at all is a toolbar too.
    s.run("view.toolbar", &json!({"module": "notes", "items": []})).unwrap();
    assert!(toolbar_shown(Module::Notes, s.prefs.toolbars.get("notes")).is_empty());
    // Its own again: by `reset`, or by being given its own buttons in their own order.
    let r = s.run("view.toolbar", &json!({"module": "mail", "reset": true})).unwrap();
    assert_eq!(r["own"], true);
    let own: Vec<&str> = toolbar_items(Module::Notes).iter().filter(|i| i.default).map(|i| i.id).collect();
    s.run("view.toolbar", &json!({"module": "notes", "items": own})).unwrap();
    assert!(s.prefs.toolbars.is_empty(), "{:?}", s.prefs.toolbars);
    // Saved by hand with what isn't a module's, or no longer is: left out.
    let saved = vec!["mail.delete".to_string(), "no.such".to_string(), "mail.delete".to_string(), "task.complete".to_string()];
    assert_eq!(toolbar_shown(Module::Mail, Some(&saved)).iter().map(|i| i.id).collect::<Vec<_>>(), ["mail.delete"]);
    // Every module has its own buttons, its New first, each id once.
    for (m, code) in TOOLBAR_MODULES {
        let items = toolbar_items(m);
        assert!(items.first().is_some_and(|i| i.default && i.label.starts_with("New")), "{code}");
        for (n, i) in items.iter().enumerate() {
            assert!(!items.iter().skip(n + 1).any(|j| j.id == i.id), "{code}: {} twice", i.id);
        }
    }
}
