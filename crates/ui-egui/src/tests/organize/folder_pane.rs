//! UI tests: the folder pane over a big tree of folders (what it draws collapsed and open, a
//! folder's menu, and what a frame costs).

use super::*;
use mailcraft_engine::model::FolderRole;

/// `parents` folders `Projects/p{n}` under `Projects`, each with `children` folders `c{m}` in it,
/// put in the sample account.
fn big_tree(a: &mut MailApp, parents: usize, children: usize) {
    let Some(base) = a.session.accounts[0].folders.iter().find(|f| f.path == "Projects").cloned() else {
        panic!("the sample's Projects");
    };
    for n in 0..parents {
        let parent = mailcraft_engine::model::Folder { path: format!("Projects/p{n}"), delimiter: Some('/'), ..base.clone() };
        a.session.accounts[0].folders.push(parent);
        for m in 0..children {
            let child = mailcraft_engine::model::Folder { path: format!("Projects/p{n}/c{m}"), delimiter: Some('/'), ..base.clone() };
            a.session.accounts[0].folders.push(child);
        }
    }
}

/// The folder pane alone, 220 by `height` points: each text drawn that can be seen (not wholly
/// outside its clip), and where.
fn pane(ctx: &egui::Context, a: &mut MailApp, height: f32, events: Vec<Event>) -> Vec<(String, egui::Pos2)> {
    let t = crate::theme::Tokens::light();
    let mut acts = Vec::new();
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(220.0, height))), events, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        ui.allocate_ui(egui::vec2(220.0, height), |ui| crate::nav::show(&a.session, &t, ui, false, &mut acts));
    });
    out.textures_delta.clear();
    for act in acts {
        a.act(act);
    }
    texts_in(&out.shapes).into_iter().filter(Drawn::seen).map(|d| (d.text, d.rect.min)).collect()
}

/// A collapsed folder hides what's inside it, and the account collapsed hides every folder; a
/// folder's menu says whether it's in Favorites, and Show in Favorites puts it there.
#[test]
fn the_folder_tree_collapses_and_its_menu_knows_favorites() {
    let (mut a, _) = app("folder-tree");
    let ctx = egui::Context::default();
    big_tree(&mut a, 3, 2);
    let names = |texts: &[(String, egui::Pos2)]| {
        texts.iter().map(|(t, _)| t.clone()).filter(|t| t.starts_with('p') || t.starts_with('c')).collect::<Vec<_>>()
    };
    let open = pane(&ctx, &mut a, 2000.0, vec![]);
    assert_eq!(names(&open), ["p0", "c0", "c1", "p1", "c0", "c1", "p2", "c0", "c1"]);
    // p1 collapsed: its folders go, the others stay.
    a.run("view.collapse", json!({"key": "folder:sample/Projects/p1"}));
    assert_eq!(names(&pane(&ctx, &mut a, 2000.0, vec![])), ["p0", "c0", "c1", "p1", "p2", "c0", "c1"]);
    // Projects collapsed: everything in it goes.
    a.run("view.collapse", json!({"key": "folder:sample/Projects"}));
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    assert!(names(&texts).is_empty(), "{texts:?}");
    assert!(texts.iter().any(|(t, _)| t == "Projects"));
    a.run("view.collapse", json!({"key": "folder:sample/Projects"}));
    // The account collapsed: no folder under it (Favorites keeps its own).
    a.run("view.collapse", json!({"key": "account:sample"}));
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    let under: Vec<&String> =
        texts.iter().map(|(t, _)| t).skip_while(|t| !t.starts_with("riley@")).skip(1).take_while(|t| *t != "Search Folders").collect();
    assert!(under.is_empty(), "{texts:?}");
    a.run("view.collapse", json!({"key": "account:sample"}));
    // A folder's menu: Show in Favorites for one that isn't, which puts it there; Remove from
    // Favorites for one that is.
    let at = |texts: &[(String, egui::Pos2)], name: &str| texts.iter().filter(|(t, _)| t == name).map(|(_, p)| *p + egui::vec2(4.0, 6.0)).next_back();
    for (folder, said) in [("p0", "Show in Favorites"), ("p0", "Remove from Favorites")] {
        let texts = pane(&ctx, &mut a, 2000.0, vec![]);
        let Some(p) = at(&texts, folder) else { panic!("{folder} drawn: {texts:?}") };
        let button = |pressed| Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(p)]);
        pane(&ctx, &mut a, 2000.0, vec![button(true)]);
        pane(&ctx, &mut a, 2000.0, vec![button(false)]);
        let menu = pane(&ctx, &mut a, 2000.0, vec![]);
        let Some(item) = at(&menu, said) else { panic!("{said} in the menu: {menu:?}") };
        let click = |pressed| Event::PointerButton { pos: item, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(item)]);
        pane(&ctx, &mut a, 2000.0, vec![click(true)]);
        pane(&ctx, &mut a, 2000.0, vec![click(false)]);
        let favorite = a.session.favorites().iter().any(|r| r.folder == "Projects/p0");
        assert_eq!(favorite, said == "Show in Favorites", "after {said}");
    }
}

/// Issue #622: a collapsed folder counts the unread mail in the folders it hides, however deep,
/// beside its own; open, each folder says its own. New mail in a hidden folder went unseen. Not
/// counted: junk, folders in Deleted Items, and Gmail's own beside its labels.
#[test]
fn a_collapsed_folder_counts_the_unread_mail_it_hides() {
    let (mut a, _) = app("folder-hidden-unread");
    let ctx = egui::Context::default();
    big_tree(&mut a, 2, 2);
    let base = a.session.accounts[0].folders.iter().find(|f| f.path == "Projects").cloned().unwrap();
    for (path, role) in [
        ("Trash/Old", FolderRole::Other),
        ("Projects/Spam", FolderRole::Junk),
        ("[Gmail]", FolderRole::Other),
        ("[Gmail]/Starred", FolderRole::Other),
    ] {
        a.session.accounts[0].folders.push(mailcraft_engine::model::Folder { path: path.into(), role, delimiter: Some('/'), ..base.clone() });
    }
    for f in &mut a.session.accounts[0].folders {
        f.unread = match f.path.as_str() {
            "Projects" => 1,
            "Projects/p0/c0" => 2,
            "Projects/p0/c1" => 4,
            "Projects/p1" => 8,
            "Trash/Old" | "Projects/Spam" | "[Gmail]/Starred" => 100,
            _ => 0,
        };
    }
    // The number drawn on the row of a folder (its last: Favorites is above the tree).
    let count = |texts: &[(String, egui::Pos2)], name: &str| {
        let y = texts.iter().rfind(|(t, _)| t == name).map(|(_, p)| p.y).unwrap_or_else(|| panic!("{name} drawn: {texts:?}"));
        texts.iter().find(|(t, p)| (p.y - y).abs() < 6.0 && t.parse::<u32>().is_ok()).map(|(t, _)| t.clone())
    };
    let open = pane(&ctx, &mut a, 2000.0, vec![]);
    assert_eq!((count(&open, "Projects"), count(&open, "p0"), count(&open, "p1")), (Some("1".into()), None, Some("8".into())));
    for path in ["Projects/p0", "Trash", "[Gmail]"] {
        a.run("view.collapse", json!({"key": format!("folder:sample/{path}")}));
    }
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    assert_eq!((count(&texts, "Projects"), count(&texts, "p0")), (Some("1".into()), Some("6".into())), "{texts:?}");
    assert_eq!((count(&texts, "Deleted Items"), count(&texts, "[Gmail]")), (None, None), "{texts:?}");
    // The one above collapsed too: all of it, each once.
    a.run("view.collapse", json!({"key": "folder:sample/Projects"}));
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    assert_eq!(count(&texts, "Projects"), Some("15".into()), "{texts:?}");
    // Pointed at: its own items, and what's inside apart.
    let at = texts.iter().rfind(|(t, _)| t == "Projects").map(|(_, p)| *p + egui::vec2(4.0, 6.0)).unwrap();
    pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(at)]);
    let mut said = Vec::new();
    for _ in 0..90 {
        said = pane(&ctx, &mut a, 2000.0, vec![]);
    }
    assert!(said.iter().any(|(t, _)| t.contains("Unread in the folders inside it: 14")), "{said:?}");
}

/// A folder's row stays lit while its right-click menu is open and the pointer is over the menu:
/// nothing said what the menu was for (issue #408).
#[test]
fn the_row_a_menu_is_for_stays_lit() {
    let (mut a, _) = app("folder-menu-lit");
    let ctx = egui::Context::default();
    let t = crate::theme::Tokens::light();
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    let find = |texts: &[(String, egui::Pos2)], name: &str| {
        texts.iter().rfind(|(t, _)| t == name).map(|(_, p)| *p + egui::vec2(4.0, 6.0)).unwrap_or_else(|| panic!("{name} drawn: {texts:?}"))
    };
    let lit = |a: &mut MailApp, at: egui::Pos2| {
        let mut acts = Vec::new();
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(220.0, 2000.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            ui.allocate_ui(egui::vec2(220.0, 2000.0), |ui| crate::nav::show(&a.session, &t, ui, false, &mut acts));
        });
        out.textures_delta.clear();
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(at) && r.fill == t.hover_row))
    };
    let row = find(&texts, "Projects");
    let right = |pressed| Event::PointerButton { pos: row, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    for e in [Event::PointerMoved(row), right(true), right(false)] {
        pane(&ctx, &mut a, 2000.0, vec![e]);
    }
    let menu = pane(&ctx, &mut a, 2000.0, vec![]);
    let item = find(&menu, "Properties…");
    pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(item)]);
    for _ in 0..30 {
        pane(&ctx, &mut a, 2000.0, vec![]);
    }
    assert!(lit(&mut a, row), "while its menu is open");
    pane(&ctx, &mut a, 2000.0, vec![key(Key::Escape, Modifiers::NONE)]);
    for _ in 0..30 {
        pane(&ctx, &mut a, 2000.0, vec![]);
    }
    assert!(!lit(&mut a, row), "not once it's closed");
}

/// Issue #203: a folder's menu turns off marking its mail read in the reading pane, its
/// subfolders' too; in a subfolder of one that's off it's greyed (the folder above's to change),
/// and it's turned on again where it was turned off.
#[test]
fn a_folders_menu_leaves_its_mail_unread() {
    let (mut a, _) = app("folder-menu-unread");
    let ctx = egui::Context::default();
    let label = "Mark as read in the reading pane";
    let at = |texts: &[(String, egui::Pos2)], name: &str| texts.iter().filter(|(t, _)| t == name).map(|(_, p)| *p + egui::vec2(4.0, 6.0)).next_back();
    let choose = |ctx: &egui::Context, a: &mut MailApp, folder: &str| {
        let texts = pane(ctx, a, 2000.0, vec![]);
        let Some(p) = at(&texts, folder) else { panic!("{folder} drawn: {texts:?}") };
        let right = |pressed| Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        pane(ctx, a, 2000.0, vec![Event::PointerMoved(p)]);
        pane(ctx, a, 2000.0, vec![right(true)]);
        pane(ctx, a, 2000.0, vec![right(false)]);
        let menu = pane(ctx, a, 2000.0, vec![]);
        let Some(item) = at(&menu, label) else { panic!("{label} in the menu: {menu:?}") };
        let click = |pressed| Event::PointerButton { pos: item, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        pane(ctx, a, 2000.0, vec![Event::PointerMoved(item)]);
        pane(ctx, a, 2000.0, vec![click(true)]);
        pane(ctx, a, 2000.0, vec![click(false)]);
        pane(ctx, a, 2000.0, vec![key(Key::Escape, Modifiers::NONE)]);
    };
    let off = |a: &MailApp| a.session.prefs.unread_folders.iter().map(|f| f.folder.clone()).collect::<Vec<_>>();
    choose(&ctx, &mut a, "Projects");
    assert_eq!(off(&a), ["Projects"]);
    assert!(a.session.unread_folder_of("sample", "Projects/Short film").is_some(), "its subfolder's too");
    choose(&ctx, &mut a, "Short film");
    assert_eq!(off(&a), ["Projects"], "greyed in the subfolder");
    choose(&ctx, &mut a, "Projects");
    assert!(off(&a).is_empty(), "on again");
}

/// Issue #527: a folder's Properties choose what its row counts: Save with all its messages
/// picked, and the row says how many it holds, in brackets as Drafts' does.
#[test]
fn a_folders_properties_choose_what_its_row_counts() {
    let (mut a, _) = app("folder-count");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let inbox = a.session.folder("sample", "INBOX").cloned().expect("the Inbox");
    let row = |ctx: &egui::Context, a: &mut MailApp| {
        named(ctx, a, egui::vec2(1280.0, 800.0))
            .iter()
            .any(|n| n.name() == Some(tf!("{label}, Items: {n}", label = "Inbox", n = inbox.total).as_str()))
    };
    assert!(!row(&ctx, &mut a), "the unread at first");
    a.act(crate::Action::Dialog(Dialog::folder_properties(&a.session, &inbox)));
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Show the number of all messages");
    click_named(&ctx, &mut a, "Save");
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.ui.dialog.is_none(), "saved");
    assert!(row(&ctx, &mut a), "all its mail");
}

/// What the folder pane costs a frame with 3,300 folders (300 with ten in each) and ten of them
/// in Favorites: every folder open, every one of the 300 collapsed, and the account collapsed;
/// and a fingerprint of what it draws (the same before and after a change that only makes it
/// faster). Run in release under the machine's lock:
/// `cargo test --release -p mailcraft-ui-egui --lib measure_folder_pane -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_folder_pane() {
    use std::hash::{Hash, Hasher};
    let (mut a, _) = app("measure-folder-pane");
    let ctx = egui::Context::default();
    big_tree(&mut a, 300, 10);
    for n in 0..10 {
        a.run("folder.favorite", json!({"account": "sample", "folder": format!("Projects/p{}/c0", n * 30), "on": true}));
    }
    let timed = |a: &mut MailApp| {
        let t = std::time::Instant::now();
        for _ in 0..50 {
            let _ = pane(&ctx, a, 900.0, vec![]);
        }
        t.elapsed().as_secs_f64() * 1000.0 / 50.0
    };
    for case in ["every folder open", "the 300 collapsed", "the account collapsed"] {
        match case {
            "the 300 collapsed" => {
                for n in 0..300 {
                    a.run("view.collapse", json!({"key": format!("folder:sample/Projects/p{n}")}));
                }
            }
            "the account collapsed" => a.run("view.collapse", json!({"key": "account:sample"})),
            _ => {}
        }
        let drawn = pane(&ctx, &mut a, 900.0, vec![]);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (t, p) in &drawn {
            (t, p.x.to_bits(), p.y.to_bits()).hash(&mut h);
        }
        let each = timed(&mut a);
        println!("MEASURE folder pane, 3300 folders, {case}: {each:.3} ms a frame; drawn {} texts, {:016x}", drawn.len(), h.finish());
    }
}

/// Scrolled up past the top of the folder pane with a Mac's trackpad, or a mouse that scrolls
/// smoothly as one does, the pointer left resting on the pane: the folders stay at its top. They
/// were pulled a third of the pane down, and stayed there with blank space above them (#150).
#[test]
fn scrolling_past_the_top_of_a_pane_leaves_no_room_above() {
    let (mut a, _) = app("overscroll");
    // More folders than the pane holds, so that it scrolls.
    big_tree(&mut a, 60, 0);
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let inbox = |texts: Vec<Drawn>| texts.into_iter().find(|d| d.text == "Inbox" && d.rect.min.x < 300.0).map(|d| d.rect.min);
    let _ = drawn_with(&ctx, &mut a, size, vec![]);
    let top = inbox(drawn_with(&ctx, &mut a, size, vec![])).expect("the Inbox in the folder pane");
    let over = top + egui::vec2(10.0, 5.0);
    // Where it is with the pointer on it, before any scrolling.
    for _ in 0..3 {
        let _ = drawn_with(&ctx, &mut a, size, vec![Event::PointerMoved(over)]);
    }
    let top = inbox(drawn_with(&ctx, &mut a, size, vec![Event::PointerMoved(over)])).expect("the Inbox, pointed at");
    let wheel = |phase| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 60.0),
        modifiers: Modifiers::NONE,
        phase,
        source: egui::MouseWheelSource::Trackpad,
    };
    let _ = drawn_with(&ctx, &mut a, size, vec![Event::PointerMoved(over), wheel(egui::TouchPhase::Start)]);
    for _ in 0..40 {
        let _ = drawn_with(&ctx, &mut a, size, vec![Event::PointerMoved(over), wheel(egui::TouchPhase::Move)]);
    }
    for _ in 0..30 {
        let _ = drawn_with(&ctx, &mut a, size, vec![Event::PointerMoved(over)]);
    }
    let after = inbox(drawn_with(&ctx, &mut a, size, vec![])).expect("the Inbox still drawn");
    assert!((after.y - top.y).abs() < 1.0, "pulled from {top:?} to {after:?}");
}

/// Issue #181: a folder dragged onto another goes inside it. The drop asked first for dragged
/// mail, which took the dragged folder away as the wrong kind, and nothing happened.
#[test]
fn a_folder_dropped_on_a_folder_goes_inside_it() {
    let (mut a, _) = app("folder-drop");
    let ctx = egui::Context::default();
    a.run("folder.create", json!({"account": "sample", "name": "Clients"}));
    let at = |texts: &[(String, egui::Pos2)], name: &str| texts.iter().filter(|(t, _)| t == name).map(|(_, p)| *p + egui::vec2(4.0, 6.0)).next_back();
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    let (Some(from), Some(to)) = (at(&texts, "Clients"), at(&texts, "Projects")) else { panic!("Clients and Projects drawn: {texts:?}") };
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(from)]);
    pane(&ctx, &mut a, 2000.0, vec![press(from, true)]);
    for k in 1..=4 {
        pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 4.0))]);
    }
    pane(&ctx, &mut a, 2000.0, vec![press(to, false)]);
    pane(&ctx, &mut a, 2000.0, vec![]);
    let paths: Vec<String> = a.session.accounts[0].folders.iter().map(|f| f.path.clone()).collect();
    assert!(paths.iter().any(|p| p == "Projects/Clients"), "moved into Projects: {paths:?}");
    assert!(!paths.iter().any(|p| p == "Clients"));
}

/// Issue #188: Minimize sits at the end of the folder pane's first row (the Favorites heading,
/// or with Favorites hidden the first account), so the folders start right under the ribbon. It
/// had a row of its own, an empty strip above the first account; and the account's name keeps
/// clear of it.
#[test]
fn minimize_sits_on_the_first_row() {
    let (mut a, _) = app("pane-corner");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    let find = |all: &[Named], label: &str| all.iter().find(|n| n.label.as_deref() == Some(label)).and_then(|n| n.rect);
    for favorites in [true, false] {
        a.session.prefs.show_favorites = favorites;
        frame(&ctx, &mut a, vec![]);
        frame(&ctx, &mut a, vec![]);
        let all = named(&ctx, &mut a, size);
        let minimize = find(&all, "Minimize the folder pane").expect("Minimize drawn");
        let first = if favorites { "Favorites" } else { "riley@studio.example (sample)" };
        let row = find(&all, first).unwrap_or_else(|| panic!("{first} drawn"));
        assert!(row.y_range().contains(minimize.center().y), "{first} {row:?}, Minimize {minimize:?}");
        assert!(minimize.right() <= row.right() + 1.0 && minimize.left() > row.center().x, "at its end: {row:?} {minimize:?}");
        // Nothing above it but the ribbon's bar under the window's top.
        assert!(row.top() < 135.0, "{first} starts at {}", row.top());
    }
    click_named(&ctx, &mut a, "Minimize the folder pane");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.prefs.folder_pane_minimized);
}

/// Issue #184: the folder pane's density (View › Folder density) sets its rows' height, text
/// size and indent: Compact fits about one and a half times the folders Spacious does in the
/// same height, a level indented less. There was no setting.
#[test]
fn the_folder_density_fits_more_folders() {
    let (mut a, _) = app("folder-density");
    let ctx = egui::Context::default();
    big_tree(&mut a, 10, 4);
    let mut seen = Vec::new();
    for value in ["spacious", "medium", "compact"] {
        a.run("view.folderDensity", json!({"value": value}));
        let texts = pane(&ctx, &mut a, 600.0, vec![]);
        let folders = texts.iter().filter(|(t, _)| (t.starts_with('p') || t.starts_with('c')) && t.len() <= 3).count();
        let x = |name: &str| texts.iter().find(|(t, _)| t == name).map(|(_, p)| p.x).unwrap_or_else(|| panic!("{name} drawn: {texts:?}"));
        seen.push((folders, x("c0") - x("p0")));
    }
    let [(spacious, indent_s), (medium, _), (compact, indent_c)] = seen[..] else { panic!("{seen:?}") };
    assert!(spacious < medium && medium < compact, "{seen:?}");
    assert!(compact as f32 >= spacious as f32 * 1.35, "{seen:?}");
    assert!(indent_c < indent_s, "less indent a level: {seen:?}");
    assert!(a.session.run("view.folderDensity", &json!({"value": "tiny"})).is_err());
    assert_eq!(a.session.prefs.folder_density, mailcraft_engine::FolderDensity::Compact, "left as it was");
}

/// Issue #183: a folder dragged to another's top edge goes before it, in the folder pane's own
/// order; the menu's Move down moves it back after; the account's Sort folders A to Z undoes it.
/// The pane kept folders A to Z, whatever was done.
#[test]
fn a_folder_dropped_at_an_edge_goes_beside_it() {
    let (mut a, _) = app("folder-order-drag");
    let ctx = egui::Context::default();
    a.run("folder.create", json!({"account": "sample", "name": "Clients"}));
    a.run("folder.create", json!({"account": "sample", "name": "Zeta"}));
    let order = |ctx: &egui::Context, a: &mut MailApp| -> Vec<String> {
        pane(ctx, a, 2000.0, vec![]).into_iter().map(|(t, _)| t).filter(|t| ["Clients", "Projects", "Zeta"].contains(&t.as_str())).collect()
    };
    assert_eq!(order(&ctx, &mut a), ["Clients", "Projects", "Zeta"]);
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    let at = |name: &str| texts.iter().filter(|(t, _)| t == name).map(|(_, p)| *p).next_back().unwrap_or_else(|| panic!("{name} drawn"));
    // From Zeta's middle to the top edge of Clients' row (its text's top is 8 above the middle).
    let (from, to) = (at("Zeta") + egui::vec2(4.0, 6.0), at("Clients") + egui::vec2(4.0, -4.0));
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(from)]);
    pane(&ctx, &mut a, 2000.0, vec![press(from, true)]);
    for k in 1..=4 {
        pane(&ctx, &mut a, 2000.0, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 4.0))]);
    }
    pane(&ctx, &mut a, 2000.0, vec![press(to, false)]);
    assert_eq!(order(&ctx, &mut a), ["Zeta", "Clients", "Projects"], "before Clients, not inside it");
    assert!(a.session.folder("sample", "Zeta").is_some());
    a.run("folder.moveDown", json!({"account": "sample", "folder": "Zeta"}));
    assert_eq!(order(&ctx, &mut a), ["Clients", "Zeta", "Projects"]);
    a.run("folder.sortAZ", json!({"account": "sample"}));
    assert_eq!(order(&ctx, &mut a), ["Clients", "Projects", "Zeta"]);
}

/// Audit D12: Delete All in a folder other than Deleted Items, and a folder deleted into Deleted
/// Items, are done at once, as a message deleted is, and said in the corner with **Undo**, which
/// puts it back. They asked first, though either could be undone.
#[test]
fn deleting_into_deleted_items_asks_nothing_and_offers_undo() {
    let (mut a, _) = app("folder-menu-undo");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    // The corner's notice at once, not fading in over a clock that doesn't move here.
    a.session.prefs.animations = false;
    let at = |texts: &[(String, egui::Pos2)], name: &str| texts.iter().filter(|(t, _)| t == name).map(|(_, p)| *p + egui::vec2(4.0, 6.0)).next_back();
    let choose = |ctx: &egui::Context, a: &mut MailApp, folder: &str, label: &str| {
        let texts = pane(ctx, a, 2000.0, vec![]);
        let Some(p) = at(&texts, folder) else { panic!("{folder} drawn: {texts:?}") };
        let right = |pressed| Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        pane(ctx, a, 2000.0, vec![Event::PointerMoved(p)]);
        pane(ctx, a, 2000.0, vec![right(true)]);
        pane(ctx, a, 2000.0, vec![right(false)]);
        let menu = pane(ctx, a, 2000.0, vec![]);
        let Some(item) = at(&menu, label) else { panic!("{label} in the menu: {menu:?}") };
        let click = |pressed| Event::PointerButton { pos: item, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        pane(ctx, a, 2000.0, vec![Event::PointerMoved(item)]);
        pane(ctx, a, 2000.0, vec![click(true)]);
        pane(ctx, a, 2000.0, vec![click(false)]);
    };
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let inbox = |a: &MailApp| a.session.store.as_ref().unwrap().load_folder("sample", "INBOX").unwrap().messages.len();
    let n = inbox(&a);
    assert!(n > 1);

    choose(&ctx, &mut a, "Inbox", "Delete all");
    assert!(a.ui.dialog.is_none(), "asked: {:?}", a.ui.dialog);
    assert_eq!(inbox(&a), 0);
    for _ in 0..4 {
        let _ = drawn_strings(&ctx, &mut a, size);
    }
    let said = drawn_strings(&ctx, &mut a, size);
    assert!(has(&said, &format!("{n} messages moved to Deleted Items")), "{said:?}");
    click_named(&ctx, &mut a, "Undo");
    assert_eq!(inbox(&a), n, "back");

    choose(&ctx, &mut a, "Projects", "Delete folder");
    assert!(a.ui.dialog.is_none(), "asked: {:?}", a.ui.dialog);
    assert!(a.session.folder("sample", "Projects").is_none());
    for _ in 0..4 {
        let _ = drawn_strings(&ctx, &mut a, size);
    }
    let said = drawn_strings(&ctx, &mut a, size);
    assert!(has(&said, "“Projects” moved to Deleted Items"), "{said:?}");
    click_named(&ctx, &mut a, "Undo");
    assert!(a.session.folder("sample", "Projects").is_some(), "back");
    // Once undone, the corner offers no Undo.
    let left = named(&ctx, &mut a, size);
    assert!(!left.iter().any(|n| n.label.as_deref() == Some("Undo")), "Undo left after undoing");
}

/// The corner's **Undo** undoes what it says and nothing newer: once another change is made, it
/// goes, even with the list of changes to undo full (its length the same after).
#[test]
fn the_corners_undo_goes_once_something_newer_is_done() {
    let (mut a, _) = app("folder-undo-newer");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let first = a.session.list[0].key.to_id();
    a.run("list.select", json!({"key": first}));
    // Undo's list full.
    for _ in 0..25 {
        a.run("mail.toggleRead", json!({}));
    }
    let full = a.session.undo.len();
    a.run("folder.empty", json!({"account": "sample", "folder": "INBOX"}));
    assert_eq!(a.session.undo.len(), full, "full: the oldest went");
    let undo_shown = |ctx: &egui::Context, a: &mut MailApp| {
        for _ in 0..4 {
            let _ = drawn_strings(ctx, a, size);
        }
        named(ctx, a, size).iter().any(|n| n.label.as_deref() == Some("Undo"))
    };
    assert!(undo_shown(&ctx, &mut a));
    a.run("folder.open", json!({"account": "sample", "folder": "Trash"}));
    let moved = a.session.list[0].key.to_id();
    a.run("list.select", json!({"key": moved}));
    a.run("mail.toggleRead", json!({}));
    assert!(!undo_shown(&ctx, &mut a), "Undo would undo the newer change");
}

/// A shared mailbox's folder goes to *its* Deleted Items, undoes; without one, deleting it
/// goes for good, which [`crate::dialogs::folder_goes_for_good`] must say the menu asks for
/// (not a permanent delete without a word).
#[test]
fn a_shared_mailboxs_folder_is_deleted_in_its_mailbox() {
    let (mut a, _) = app("folder-shared-delete");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    let shared = |p: &str, role| mailcraft_engine::model::Folder {
        account: "sample".into(),
        path: p.into(),
        delimiter: Some('/'),
        mailbox: Some("sales@contoso.example".into()),
        mailbox_role: role,
        selectable: true,
        ..Default::default()
    };
    // The listing the server keeps: a folder change is applied to it too, and the session's copy
    // is read back from it after the change.
    let own = |p: &str, role| mailcraft_engine::model::Folder {
        account: "sample".into(),
        path: p.into(),
        delimiter: Some('/'),
        role,
        selectable: true,
        ..Default::default()
    };
    let folders = vec![
        own("INBOX", mailcraft_engine::model::FolderRole::Inbox),
        own("Trash", mailcraft_engine::model::FolderRole::Trash),
        shared("sales@contoso.example", mailcraft_engine::model::FolderRole::Other),
        shared("sales@contoso.example/Deleted Items", mailcraft_engine::model::FolderRole::Trash),
        shared("sales@contoso.example/Planning", mailcraft_engine::model::FolderRole::Other),
    ];
    a.session.store.as_ref().unwrap().save_folders("sample", &folders).unwrap();
    a.session.apply(MailEvent::Folders { account: "sample".into(), folders });
    // Its menu says Delete folder, and deleting files it in that mailbox's Deleted Items.
    let texts = pane(&ctx, &mut a, 2000.0, vec![]);
    assert!(texts.iter().any(|(t, _)| t == "sales@contoso.example"), "{texts:?}");
    a.run("folder.delete", json!({"account": "sample", "folder": "sales@contoso.example/Planning"}));
    let after = a.session.accounts[0].folders.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
    assert!(a.session.folder("sample", "sales@contoso.example/Deleted Items/Planning").is_some(), "{after:?}");
    assert!(a.session.folder("sample", "sales@contoso.example/Planning").is_none());
    // One whose mailbox has no Deleted Items listed goes for good, so the menu asks first: the
    // folder stays while the dialog is up, and goes once it's confirmed.
    a.session.accounts[0].folders.retain(|f| f.path != "sales@contoso.example/Deleted Items");
    let folders = a.session.accounts[0].folders.clone();
    a.session.store.as_ref().unwrap().save_folders("sample", &folders).unwrap();
    a.session.apply(MailEvent::Folders { account: "sample".into(), folders });
    a.run("folder.create", json!({"account": "sample", "name": "Notes", "parent": "sales@contoso.example"}));
    assert!(a.session.folder("sample", "sales@contoso.example/Notes").is_some(), "made before deleting it");
    let goes_for_good =
        crate::dialogs::folder_goes_for_good(&a.session, &shared("sales@contoso.example/Notes", mailcraft_engine::model::FolderRole::Other));
    assert!(goes_for_good, "asked when its mailbox has no Deleted Items");
    a.run("folder.delete", json!({"account": "sample", "folder": "sales@contoso.example/Notes"}));
    assert!(a.session.folder("sample", "sales@contoso.example/Notes").is_none(), "deleted for good once confirmed");
}

/// In the calendar, People and Tasks, Minimize is at the folder pane's end, as in Mail: at its
/// left in Arabic and Hebrew, where the pane meets the rest of the window. It stayed at the
/// right, the pane's outer edge there.
#[test]
fn minimize_is_at_the_panes_end_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = app(&format!("pane-minimize-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let size = egui::vec2(1280.0, 800.0);
        for module in ["calendar", "people", "tasks"] {
            a.run("view.module", json!({"name": module}));
            for _ in 0..3 {
                frame(&ctx, &mut a, vec![]);
            }
            let all = named(&ctx, &mut a, size);
            let minimize =
                all.iter().find(|n| n.label.as_deref() == Some(tl!("Minimize the folder pane"))).and_then(|n| n.rect).expect("Minimize drawn");
            // The pane: at the window's left, or its right in Hebrew; Minimize at its other edge.
            let w = a.ui.pane_sizes.folders.unwrap_or(260.0);
            let edge = if rtl { size.x - w } else { w };
            assert!((minimize.center().x - edge).abs() < 40.0, "{lang} {module}: Minimize by the pane's end {edge}: {minimize:?}");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Mail held over a collapsed folder opens it after a second, so it can be dropped into a folder
/// inside (issue #437, as Outlook does): the folder had to be opened before the drag. Passing over
/// it doesn't, and one already open stays as it is.
#[test]
fn a_collapsed_folder_opens_when_mail_is_held_over_it() {
    let (mut a, _) = app("folder-opens-held");
    let ctx = egui::Context::default();
    big_tree(&mut a, 2, 1);
    a.run("view.collapse", json!({"key": "folder:sample/Projects/p0"}));
    a.run("view.collapse", json!({"key": "folder:sample/Projects/p1"}));
    let t = crate::theme::Tokens::light();
    let at_time = |a: &mut MailApp, time: f64, events: Vec<Event>| {
        let mut acts = Vec::new();
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(220.0, 2000.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.allocate_ui(egui::vec2(220.0, 2000.0), |ui| crate::nav::show(&a.session, &t, ui, false, &mut acts));
        });
        out.textures_delta.clear();
        for act in acts {
            a.act(act);
        }
        texts_in(&out.shapes).into_iter().filter(Drawn::seen).map(|d| (d.text, d.rect.min + egui::vec2(4.0, 6.0))).collect::<Vec<_>>()
    };
    let texts = at_time(&mut a, 0.0, vec![]);
    let row = |texts: &[(String, egui::Pos2)], name: &str| {
        texts.iter().rfind(|(t, _)| t == name).map(|(_, p)| *p).unwrap_or_else(|| panic!("{name}: {texts:?}"))
    };
    let (p0, p1) = (row(&texts, "p0"), row(&texts, "p1"));
    let collapsed = |a: &MailApp, path: &str| a.session.prefs.collapsed.contains(&format!("folder:sample/{path}"));
    egui::DragAndDrop::set_payload(&ctx, crate::list::DragKeys);
    // Over p0 for half a second, then over p1 for a second and more.
    at_time(&mut a, 0.1, vec![Event::PointerMoved(p0)]);
    at_time(&mut a, 0.6, vec![]);
    at_time(&mut a, 0.7, vec![Event::PointerMoved(p1)]);
    at_time(&mut a, 1.2, vec![]);
    assert!(collapsed(&a, "Projects/p1"), "not yet");
    at_time(&mut a, 1.8, vec![]);
    assert!(!collapsed(&a, "Projects/p1"), "held a second: open");
    assert!(collapsed(&a, "Projects/p0"), "passed over: as it was");
    // Open now: held over it longer, it stays open.
    at_time(&mut a, 3.0, vec![]);
    assert!(!collapsed(&a, "Projects/p1"));
    egui::DragAndDrop::clear_payload(&ctx);
    // With nothing dragged, the pointer resting on a folder opens nothing.
    at_time(&mut a, 3.1, vec![Event::PointerMoved(p0)]);
    at_time(&mut a, 5.0, vec![]);
    assert!(collapsed(&a, "Projects/p0"));
}

/// #545: mail held at the folder pane's top or bottom scrolls it, faster nearer the edge, to its
/// end and no farther; elsewhere in the pane, beside it, or with nothing dragged it stays.
#[test]
fn mail_dragged_to_the_panes_edge_scrolls_it() {
    let (mut a, _) = app("folder-pane-edges");
    let ctx = egui::Context::default();
    big_tree(&mut a, 60, 0);
    let seen = |a: &mut MailApp, events: Vec<Event>| pane(&ctx, a, 400.0, events);
    // How far a frame moved a folder drawn before and after it.
    let moved = |before: &[(String, egui::Pos2)], after: &[(String, egui::Pos2)]| {
        let of = |n: &str| after.iter().find(|(t, _)| t == n).map(|(_, p)| p.y);
        before
            .iter()
            .filter(|(t, _)| t.starts_with('p') || t == "Projects" || t == "Short film")
            .find_map(|(t, p)| of(t).map(|y| y - p.y))
            .unwrap_or_else(|| panic!("{before:?} {after:?}"))
    };
    let held = |a: &mut MailApp, at: egui::Pos2| {
        seen(a, vec![Event::PointerMoved(at)]);
        let before = seen(a, vec![]);
        moved(&before, &seen(a, vec![]))
    };
    let bottom = egui::pos2(100.0, 396.0);
    seen(&mut a, vec![]);
    assert_eq!(held(&mut a, bottom), 0.0, "nothing dragged");
    egui::DragAndDrop::set_payload(&ctx, crate::list::DragKeys);
    assert_eq!(held(&mut a, egui::pos2(100.0, 200.0)), 0.0, "in the middle");
    assert_eq!(held(&mut a, egui::pos2(300.0, 396.0)), 0.0, "beside the pane");
    let (near, nearer) = (held(&mut a, egui::pos2(100.0, 380.0)), held(&mut a, bottom));
    assert!(near < 0.0 && nearer < near, "down, faster nearer the edge: {near} {nearer}");
    assert!(held(&mut a, egui::pos2(100.0, 450.0)) < 0.0, "over the buttons under it");
    assert_eq!(held(&mut a, egui::pos2(100.0, 500.0)), 0.0, "far from it");
    seen(&mut a, vec![Event::PointerMoved(bottom)]);
    // To the last folder, and there it stays.
    for _ in 0..400 {
        seen(&mut a, vec![]);
    }
    let end = seen(&mut a, vec![]);
    assert!(end.iter().any(|(t, _)| t == "p59"), "{end:?}");
    assert_eq!(moved(&end, &seen(&mut a, vec![])), 0.0);
    assert!(held(&mut a, egui::pos2(100.0, 4.0)) > 0.0, "and up again");
    for _ in 0..400 {
        seen(&mut a, vec![]);
    }
    let top = seen(&mut a, vec![]);
    assert!(top.iter().any(|(t, _)| t == "Favorites"), "{top:?}");
}
