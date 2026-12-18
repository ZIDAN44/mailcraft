//! UI tests: selecting several messages from the keyboard and with the mouse (issue #26).

use egui::accesskit::Role;
use mailcraft_engine::Row;

use super::*;

/// The rows of the message list as a screen reader is told of them: what each says, and where.
fn list_rows(ctx: &egui::Context, a: &mut MailApp) -> Vec<(String, egui::Rect)> {
    let nodes = named(ctx, a, egui::vec2(1280.0, 800.0));
    let mut rows: Vec<(String, egui::Rect)> =
        nodes.into_iter().filter(|n| n.role == Role::ListItem).filter_map(|n| Some((n.label.unwrap_or_default(), n.rect?))).collect();
    rows.sort_by(|x, y| x.1.min.y.total_cmp(&y.1.min.y));
    rows
}

/// Whether some text drawn says `what` (a label, as a screen reader reads it).
fn says(ctx: &egui::Context, a: &mut MailApp, what: &str) -> bool {
    named(ctx, a, egui::vec2(1280.0, 800.0)).iter().filter_map(Named::name).any(|l| l.contains(what))
}

fn subjects(a: &MailApp) -> Vec<String> {
    let rows = a.session.row_keys();
    let mut sel: Vec<&MessageKey> = a.session.selection.iter().collect();
    sel.sort_by_key(|k| rows.iter().position(|r| r == *k));
    sel.iter().filter_map(|k| a.session.summary(k)).map(|m| m.subject.clone()).collect()
}

/// Shift+Down and Shift+Up select from the keyboard, and the reading pane says how many are
/// selected; Shift+End to the last; Page Down goes as many rows as the list shows; in a text
/// box Shift+Down selects text, not mail.
#[test]
fn shift_arrows_select_from_the_keyboard() {
    let (mut a, _) = app("shift-keys");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    let all: Vec<String> = a.session.row_keys().iter().filter_map(|k| a.session.summary(k)).map(|m| m.subject.clone()).collect();
    assert_eq!(subjects(&a), vec![all[0].clone()]);
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::SHIFT)]);
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::SHIFT)]);
    assert_eq!(subjects(&a), all[..3].to_vec());
    assert!(a.session.reading.is_none());
    assert!(says(&ctx, &mut a, "3 messages selected"), "the reading pane says how many");
    frame(&ctx, &mut a, vec![key(Key::ArrowUp, Modifiers::SHIFT)]);
    assert_eq!(subjects(&a), all[..2].to_vec());
    frame(&ctx, &mut a, vec![key(Key::End, Modifiers::SHIFT)]);
    assert_eq!(subjects(&a), all.clone());
    // Home alone: the first, by itself, read.
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    assert_eq!(subjects(&a), vec![all[0].clone()]);
    assert!(a.session.reading.is_some());
    // A page: the rows the list shows at once (more than one at this window's size).
    assert!(a.ui.list_page > 1, "{}", a.ui.list_page);
    frame(&ctx, &mut a, vec![key(Key::PageDown, Modifiers::NONE)]);
    let page = usize::try_from(a.ui.list_page).unwrap().min(all.len() - 1);
    assert_eq!(subjects(&a), vec![all[page].clone()]);
    // Typing in the search box: Shift+Down is the text's.
    a.ui.focus_search = true;
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let before = a.session.selection.clone();
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::SHIFT)]);
    assert_eq!(a.session.selection, before);
}

/// Shift+click selects from the row clicked first to the one Shift+clicked; right-clicking one
/// of them keeps them all selected, so the menu acts on all of them (opening the one clicked
/// selected it alone: Delete took just that one).
#[test]
fn shift_click_and_a_right_click_on_the_selection() {
    let (mut a, _) = app("shift-click-ui");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let rows = list_rows(&ctx, &mut a);
    assert!(rows.len() >= 4, "{rows:?}");
    let all: Vec<String> = a.session.row_keys().iter().filter_map(|k| a.session.summary(k)).map(|m| m.subject.clone()).collect();
    click_at(&ctx, &mut a, rows[0].1.center(), egui::PointerButton::Primary, Modifiers::NONE);
    assert_eq!(subjects(&a), vec![all[0].clone()]);
    click_at(&ctx, &mut a, rows[2].1.center(), egui::PointerButton::Primary, Modifiers::SHIFT);
    assert_eq!(subjects(&a), all[..3].to_vec());
    // A right-click on the middle one: all three stay selected.
    click_at(&ctx, &mut a, rows[1].1.center(), egui::PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(subjects(&a), all[..3].to_vec(), "the menu is for all of them");
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    // A right-click on one outside them: that one alone.
    click_at(&ctx, &mut a, rows[3].1.center(), egui::PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(subjects(&a), vec![all[3].clone()]);
}

/// The list's keys are Mail's: in Calendar the list isn't there, and End read its last message,
/// Delete and Backspace took the mail selected away unseen (found reviewing issue #26).
#[test]
fn list_keys_stay_in_mail() {
    let (mut a, _) = app("keys-in-calendar");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let first = a.session.row_keys()[0].clone();
    a.run("list.open", json!({"key": first.to_id()}));
    let n = a.session.list.len();
    a.run("view.calendar", json!({}));
    frame(&ctx, &mut a, vec![]);
    for k in [Key::End, Key::ArrowDown, Key::Delete, Key::Backspace] {
        frame(&ctx, &mut a, vec![key(k, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![key(k, Modifiers::SHIFT)]);
    }
    frame(&ctx, &mut a, vec![key(Key::A, Modifiers::COMMAND)]);
    assert!(a.ui.dialog.is_none());
    a.run("view.mail", json!({}));
    assert_eq!(a.session.list.len(), n, "nothing deleted or archived");
    assert_eq!(a.session.selection, vec![first.clone()]);
    assert_eq!(a.session.reading.as_ref().map(|r| r.key.clone()), Some(first));
    // Back in Mail they work.
    frame(&ctx, &mut a, vec![key(Key::End, Modifiers::NONE)]);
    assert_eq!(a.session.selection.last(), a.session.row_keys().last());
}

/// A right-click on one of several selected: Reply, Reply all, Forward and Quick print are for
/// one message, so they're off (they failed, or asked where to save a PDF of nothing).
#[test]
fn the_menu_of_several_has_no_reply() {
    let (mut a, _) = app("menu-several");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let rows = list_rows(&ctx, &mut a);
    click_at(&ctx, &mut a, rows[0].1.center(), egui::PointerButton::Primary, Modifiers::NONE);
    click_at(&ctx, &mut a, rows[2].1.center(), egui::PointerButton::Primary, Modifiers::SHIFT);
    click_at(&ctx, &mut a, rows[1].1.center(), egui::PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(a.session.selection.len(), 3);
    let nodes = named(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    for name in ["Quick print", "Forward", "Delete"] {
        let found: Vec<bool> = nodes.iter().filter(|n| n.label.as_deref() == Some(name)).map(|n| n.disabled).collect();
        assert!(!found.is_empty(), "the menu has {name}");
        if name == "Delete" {
            assert!(found.iter().any(|d| !d), "Delete is for all of them");
        } else {
            assert!(found.iter().all(|d| *d), "{name} is off: {found:?}");
        }
    }
}

/// A message's menu starts with a row of icons for what's done most (issue #439, as
/// Thunderbird's): Reply, Reply all, Forward, Archive and Delete, each named, and not again in
/// the list under them; one clicked does it.
#[test]
fn the_menu_starts_with_a_row_of_icons() {
    let (mut a, _) = app("menu-icons");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let rows = list_rows(&ctx, &mut a);
    click_at(&ctx, &mut a, rows[1].1.center(), egui::PointerButton::Secondary, Modifiers::NONE);
    // A menu just opened is measured in a frame, placed in the next.
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let nodes = named(&ctx, &mut a, size);
    let Some(open) = nodes.iter().find(|n| n.label.as_deref() == Some("Open in new window")).and_then(|n| n.rect) else {
        panic!("the menu is open: {nodes:?}")
    };
    // The icons (a menu's control's height, a little wider): in one row over the menu's first
    // item, in this order, each a button that can be pressed.
    let mut icons: Vec<(String, egui::Rect)> = nodes
        .iter()
        .filter_map(|n| Some((n.label.clone()?, n.rect?, n.disabled)))
        .filter(|(_, r, _)| {
            r.size() == egui::vec2(crate::sizes::CONTROL_H, crate::sizes::PANE_CONTROL_H)
                && r.bottom() <= open.top() + 1.0
                && r.left() >= open.left() - 1.0
                && r.right() <= open.right() + 1.0
        })
        .map(|(l, r, disabled)| {
            assert!(!disabled, "{l} can be pressed");
            (l, r)
        })
        .collect();
    icons.sort_by(|x, y| x.1.left().total_cmp(&y.1.left()));
    let names: Vec<&str> = icons.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(names, ["Reply", "Reply all", "Forward", "Archive", "Delete"]);
    assert!(icons.windows(2).all(|w| (w[0].1.center().y - w[1].1.center().y).abs() < 1.0 && w[0].1.right() <= w[1].1.left()), "{icons:?}");
    // Not again under them.
    let under: Vec<&str> = nodes
        .iter()
        .filter(|n| n.rect.is_some_and(|r| r.top() >= open.top() - 1.0 && r.left() >= open.left() - 1.0 && r.right() <= open.right() + 1.0))
        .filter_map(|n| n.label.as_deref())
        .collect();
    for name in names {
        assert!(!under.contains(&name), "{name} once: {under:?}");
    }
    // Delete, clicked: the message right-clicked goes to Deleted Items.
    let gone = a.session.selection.clone();
    assert_eq!(gone.len(), 1);
    click(&ctx, &mut a, icons[4].1.center());
    frame(&ctx, &mut a, vec![]);
    assert!(gone.iter().all(|k| a.session.row_index_of(k).is_none()), "deleted");
}

/// Down held: the presses queued in one frame (faster than frames were drawn) are one step of
/// as many rows, so one message is read and marked read; those passed over stay unread, as in
/// Outlook's list. More presses than rows stop at the last. J is Down too; Shift+Down after
/// them is a step of its own.
#[test]
fn queued_downs_read_only_the_message_landed_on() {
    let (mut a, _) = app("queued-downs");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    a.session.run("list.selectAll", &json!({})).unwrap();
    a.session.run("mail.markUnread", &json!({})).unwrap();
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let keys = a.session.row_keys();
    assert!(keys.len() >= 6, "{}", keys.len());
    let unread = |a: &MailApp, i: usize| a.session.summary(&keys[i]).is_some_and(|m| !m.flags.seen);
    let shown = a.session.messages_shown();
    let downs = |n: usize| {
        (0..n).map(|i| Event::Key { key: Key::ArrowDown, physical_key: None, pressed: true, repeat: i > 0, modifiers: Modifiers::NONE }).collect()
    };
    frame(&ctx, &mut a, downs(4));
    assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&keys[4]), "four rows on");
    assert_eq!(a.session.messages_shown(), shown + 1, "one message shown for four presses");
    assert!((1..4).all(|i| unread(&a, i)), "passed over: still unread");
    assert!(!unread(&a, 4), "the one landed on is read");
    // 20 presses, more than the list has rows: the last, and still one message shown.
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let shown = a.session.messages_shown();
    frame(&ctx, &mut a, downs(20));
    let last = keys.len() - 1;
    assert!(last < 20);
    assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&keys[last]));
    assert_eq!(a.session.messages_shown(), shown + 1, "one message shown for 20 presses");
    assert!((5..last).all(|i| unread(&a, i)), "passed over: still unread");
    // From the top, Down, J (a Down too) and Down: one step of 3; then Up, and Shift+Down twice
    // after it, a step of 2 from there.
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let shown = a.session.messages_shown();
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE), key(Key::J, Modifiers::NONE), key(Key::ArrowDown, Modifiers::NONE)]);
    assert_eq!(a.session.focus.as_ref(), Some(&keys[3]));
    assert_eq!(a.session.messages_shown(), shown + 1);
    frame(&ctx, &mut a, vec![key(Key::ArrowUp, Modifiers::NONE), key(Key::ArrowDown, Modifiers::SHIFT), key(Key::ArrowDown, Modifiers::SHIFT)]);
    assert_eq!(a.session.anchor.as_ref(), Some(&keys[2]));
    assert_eq!(a.session.focus.as_ref(), Some(&keys[4]));
    assert_eq!(a.session.selection.len(), 3);
}

/// The same on an Inbox longer than the presses (the sample's is shorter, so the test above stops
/// at its last row): 20 Downs in one frame read the 21st message, and only it.
#[test]
fn twenty_queued_downs_land_twenty_rows_on() {
    let store = scratch_store(Store::open(scratch("twenty-downs")).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let mut st = store.load_folder(sample::SAMPLE_ACCOUNT, "INBOX").unwrap();
    let first = st.messages.iter().map(|m| m.key.uid).max().unwrap_or(0) + 1;
    for uid in first..first + 30 {
        let key = MessageKey { account: sample::SAMPLE_ACCOUNT.into(), folder: "INBOX".into(), validity: st.validity, uid };
        store.write_body(&key, format!("From: a@x.example\r\nSubject: Message {uid}\r\n\r\nText.\r\n").as_bytes()).unwrap();
        let date = NOW - 86_400 * i64::from(uid);
        st.messages.push(Summary { key, subject: format!("Message {uid}"), date, ..Default::default() }.into());
    }
    store.save_folder(sample::SAMPLE_ACCOUNT, "INBOX", &st).unwrap();
    let mut a = MailApp::new(Session::open(Some(store), Clock::new(NOW, 0)), Box::new(NullBackend), Box::new(NullServices(NOW)));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let keys = a.session.row_keys();
    assert!(keys.len() > 21, "{}", keys.len());
    let shown = a.session.messages_shown();
    let downs =
        (0..20).map(|i| Event::Key { key: Key::ArrowDown, physical_key: None, pressed: true, repeat: i > 0, modifiers: Modifiers::NONE }).collect();
    frame(&ctx, &mut a, downs);
    assert_eq!(a.session.reading.as_ref().map(|r| &r.key), Some(&keys[20]), "20 rows on");
    assert_eq!(a.session.messages_shown(), shown + 1, "one message shown for 20 presses");
}

/// Every message of a long folder selected (Ctrl+A): drawing the window copies none of them. The
/// ribbon, the menus and the Delete check each copied the whole selection, every frame.
#[test]
fn a_long_selection_is_drawn_without_copies() {
    let (mut a, _) = app("select-all-long");
    let messages: Vec<Summary> = (1..=20_000u32)
        .rev()
        .map(|uid| Summary {
            key: MessageKey { account: "sample".into(), folder: "Archive".into(), validity: 1, uid },
            subject: format!("Message {uid}"),
            date: NOW - i64::from(20_000 - uid) * 60,
            ..Default::default()
        })
        .collect();
    archive_of(&mut a, messages);
    assert_eq!(a.session.list.len(), 20_000);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.run("list.selectAll", json!({}));
    assert_eq!(a.session.selection.len(), 20_000);
    let copies = a.session.summary_clones();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    // The context menu of the selection, and the Delete key's check.
    let rows = list_rows(&ctx, &mut a);
    click_at(&ctx, &mut a, rows[1].1.center(), egui::PointerButton::Secondary, Modifiers::NONE);
    frame(&ctx, &mut a, vec![]);
    assert!(!a.needs_delete_confirm(), "not in Deleted Items");
    assert_eq!(a.session.selection.len(), 20_000, "still all of them");
    assert_eq!(a.session.summary_clones(), copies, "no message copied to draw them");
}

/// Audit #466: a frame of the message list readies nothing for a row's right-click menu, which
/// only its open menu reads. Run in release: `cargo test --release -p mailcraft-ui-egui --lib
/// list_frames_measure -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn list_frames_measure() {
    let (mut a, _) = app("list-frames-measure");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 2000.0)));
    let list = |ctx: &egui::Context, a: &mut MailApp| {
        let mut out = ctx.run_ui(RawInput { screen_rect: screen, ..Default::default() }, |ui| {
            crate::panes::list::show(&a.session, &mut a.ui, ui, &mut Vec::new());
        });
        out.textures_delta.clear();
    };
    for _ in 0..50 {
        list(&ctx, &mut a);
    }
    const ROUNDS: u32 = 3000;
    let t = std::time::Instant::now();
    for _ in 0..ROUNDS {
        list(&ctx, &mut a);
    }
    let rows = a.session.rows().len();
    println!("MEASURE a frame of the message list, {rows} rows: {:.1} µs", t.elapsed().as_secs_f64() * 1e6 / f64::from(ROUNDS));
}

/// Issue #92: Enter opens the message selected in the list in a window of its own, as a
/// double-click does; a draft goes on being written. In a text box Enter is the box's.
#[test]
fn enter_opens_the_selected_message() {
    let (mut a, _) = app("enter-opens");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    let first = a.session.selection[0].clone();
    assert!(a.session.windows.is_empty());
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(a.session.windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>(), [first], "its own window");

    // Typed into the search box, Enter searches: nothing more opens.
    a.ui.focus_search = true;
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![Event::Text("x".into()), key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(a.session.windows.len(), 1);

    // A draft: Enter goes on writing it.
    a.run("search.clear", json!({}));
    a.run("mail.new", json!({}));
    a.run("compose.saveDraft", json!({}));
    a.run("compose.close", json!({}));
    assert_eq!(a.session.all_composes().count(), 0);
    a.run("folder.open", json!({"account": "sample", "folder": "Drafts"}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    assert!(!a.session.selection.is_empty(), "the draft is in Drafts");
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(a.session.all_composes().count(), 1, "the draft is being written");
}

/// Issue #189: a click on a heading of the list folds its mail away, the heading counting it; a
/// click again shows it. Its menu folds and shows every heading; what's folded is kept for the
/// next start.
#[test]
fn a_heading_clicked_folds_its_mail_away() {
    let (mut a, _) = app("fold-heading");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let heading = a.session.rows().iter().find_map(|r| if let Row::Header(h) = r { Some(h.to_string()) } else { None }).unwrap();
    let (rows, shown) = (a.session.rows().len(), list_rows(&ctx, &mut a).len());
    click_named(&ctx, &mut a, &heading);
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.heading_folded(0), "folded: {:?}", &a.session.rows()[..2]);
    let Some(Row::Folded { count, .. }) = a.session.rows().get(1).cloned() else { panic!("counted") };
    assert_eq!(list_rows(&ctx, &mut a).len(), shown - count, "its rows gone");
    assert!(says(&ctx, &mut a, &format!("{heading} ({count}), folded")), "the heading says how many it hides");
    // Kept for the next start.
    let saved = a.saved_state();
    let (mut b, _) = app("fold-heading-again");
    b.restore_state(&saved);
    assert!(b.session.heading_folded(0), "folded after a restart");
    // Clicked again: shown.
    click_named(&ctx, &mut a, &format!("{heading} ({count}), folded"));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.rows().len(), rows);
    // Its menu: every heading folded, then shown.
    let at = named(&ctx, &mut a, egui::vec2(1280.0, 800.0))
        .into_iter()
        .find(|n| n.label.as_deref() == Some(heading.as_str()))
        .and_then(|n| n.centre())
        .unwrap();
    click_at(&ctx, &mut a, at, egui::PointerButton::Secondary, Modifiers::NONE);
    click_named(&ctx, &mut a, "Collapse all groups");
    assert_eq!(list_rows(&ctx, &mut a).len(), 0, "every message folded away");
    assert!(a.session.rows().iter().all(|r| !matches!(r, Row::Message { .. })));
    // The list's arrangement menu shows them all again.
    click_named(&ctx, &mut a, "By Date");
    click_named(&ctx, &mut a, "Expand all groups");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.rows().len(), rows);
}

/// Issue #216: a row's own buttons (Mark read, Flag, Delete) act on that message alone; what's
/// selected and open stays as it was (the row was selected first, and the user's selection lost).
#[test]
fn a_rows_buttons_leave_the_selection_alone() {
    let (mut a, _) = app("row-buttons");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let (selected, open) = (a.session.selection.clone(), a.session.reading.as_ref().map(|r| r.key.clone()));
    assert!(open.is_some());
    let target = a.session.row_keys()[2].clone();
    let press = |a: &mut MailApp, label: &str| {
        let third = list_rows(&ctx, a)[2].1;
        frame(&ctx, a, vec![Event::PointerMoved(third.center())]);
        let nodes = named(&ctx, a, egui::vec2(1280.0, 800.0));
        let at = nodes.iter().filter(|n| n.label.as_deref() == Some(label)).filter_map(Named::centre).find(|c| third.contains(*c));
        click(&ctx, a, at.unwrap_or_else(|| panic!("no {label} on the third row")));
        frame(&ctx, a, vec![]);
    };
    let seen = a.session.summary(&target).unwrap().flags.seen;
    press(&mut a, if seen { "Mark unread" } else { "Mark read" });
    assert_eq!(a.session.summary(&target).unwrap().flags.seen, !seen, "that message marked");
    assert_eq!(a.session.selection, selected, "the selection stays");
    let flagged = a.session.summary(&target).unwrap().flags.flagged;
    press(&mut a, if flagged { "Unflag" } else { "Flag" });
    assert_eq!(a.session.summary(&target).unwrap().flags.flagged, !flagged, "that message flagged");
    assert_eq!(a.session.selection, selected);
    press(&mut a, "Delete");
    assert!(a.session.summary(&target).is_none(), "that message deleted");
    assert_eq!(a.session.selection, selected, "the selection stays");
    assert_eq!(a.session.reading.as_ref().map(|r| r.key.clone()), open, "so does the message open");
}

/// Mail by conversation, a conversation's older message open (picked in the reading pane's
/// conversation, or opened from elsewhere): its conversation's row is the selected one. No row
/// was, the conversation's row standing for its newest message.
#[test]
fn a_conversations_row_is_selected_while_one_of_its_messages_is_open() {
    let (mut a, _) = app("conversation-row-selected");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("view.conversations", json!({}));
    let thread = a.session.threads.iter().find(|t| t.messages.len() > 1).expect("the sample has a conversation").clone();
    let mut keys: Vec<_> = thread.messages.iter().filter_map(|&i| a.session.list.get(i)).map(|m| (m.when(), m.key.clone())).collect();
    keys.sort();
    let oldest = keys.first().map(|(_, k)| k.clone()).unwrap();
    a.run("list.open", json!({"key": oldest.to_id()}));
    for _ in 0..3 {
        let _ = named(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    }
    let rows: Vec<Named> =
        named(&ctx, &mut a, egui::vec2(1280.0, 800.0)).into_iter().filter(|n| n.role == Role::ListItem && n.rect.is_some()).collect();
    let selected: Vec<_> = rows.iter().filter(|n| n.selected).filter_map(Named::name).collect();
    let all: Vec<_> = rows.iter().map(|n| (n.name().unwrap_or("").chars().take(30).collect::<String>(), n.selected)).collect();
    assert_eq!(selected.len(), 1, "one row selected, the conversation's: {selected:?} {all:?}");
}

/// Issues #413 and #475: an unread message is told at a glance by a dot in the app colour at its
/// row's start, centred on its sender's line, and its sender and subject in Semibold; a read one
/// by neither. A dot is a shape, so it's told without its colour (colour blindness, a desktop's
/// high contrast) and in any font (one whose Semibold is near its Regular); the bar at a row's
/// start, which it was, is the selection's in the folder pane, and was hard to see. Its subject
/// and time aren't in the app colour (they made four marks, and the list loud).
#[test]
fn unread_is_a_dot_by_the_sender_and_semibold_not_colour() {
    let (mut a, _) = app("unread-marks");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let unread: Vec<_> = a.session.list.iter().filter(|m| !m.flags.seen).cloned().collect();
    let size = egui::vec2(1280.0, 800.0);
    let out = sized_frame(&ctx, &mut a, size, vec![]);
    let accent = a.ui.tokens.accent;
    let colour_of = |text: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == text => {
                let own = t.galley.job.sections.first().map(|x| x.format.color).filter(|c| *c != egui::Color32::PLACEHOLDER);
                Some(t.override_text_color.or(own).unwrap_or(t.fallback_color))
            }
            _ => None,
        })
    };
    let text_rects = |text: &str| -> Vec<egui::Rect> {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == text => Some(egui::Rect::from_min_size(t.pos, t.galley.size())),
                _ => None,
            })
            .collect()
    };
    // The unread rows drawn (the list's, not the reading pane's): their subject, and the sender
    // on the line above it.
    let shown: Vec<(&mailcraft_engine::model::SharedSummary, egui::Rect)> = unread
        .iter()
        .filter_map(|m| {
            let subject = *text_rects(&m.subject).iter().min_by(|a, b| a.left().total_cmp(&b.left()))?;
            let who = text_rects(m.from.display()).into_iter().find(|w| (subject.center().y - w.center().y - 20.0).abs() < 4.0)?;
            Some((m, who))
        })
        .collect();
    assert!(shown.len() >= 2, "the sample's unread mail in the list: {}", shown.len());
    // The list's gutter, before its avatars: the folder pane's dots, and an avatar in the app
    // colour, aren't these.
    let names_at = shown.iter().map(|(_, w)| w.left()).fold(f32::MAX, f32::min);
    let in_gutter = |x: f32| (names_at - 64.0..names_at - 40.0).contains(&x);
    let dots: Vec<egui::epaint::CircleShape> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == accent && in_gutter(c.center.x) => Some(*c),
            _ => None,
        })
        .collect();
    assert_eq!(dots.len(), shown.len(), "a dot for each unread row, none for the read: {dots:?}");
    for (m, who) in &shown {
        let dot = dots.iter().find(|d| (d.center.y - who.center().y).abs() <= 1.5).expect("a dot on its sender's line");
        assert!((7.0..=9.0).contains(&(dot.radius * 2.0)), "8 points across: {dot:?}");
        assert!(dot.center.x + dot.radius + 4.0 <= who.left() - 30.0, "before the avatar and the name: {dot:?} {who:?}");
        let subject = colour_of(&m.subject).expect("its subject drawn");
        assert_ne!(subject, accent, "the subject in the text's colour");
        let time = crate::i18n::date(&mailcraft_engine::model::dates::list_time(m.when(), &a.session.clock));
        assert_ne!(colour_of(&time), Some(accent), "the time quiet");
    }
    // No bar in the app colour in the list: that's the selected folder's.
    let bars: Vec<egui::Rect> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == accent && r.rect.width() <= 4.0 && in_gutter(r.rect.center().x) => Some(r.rect),
            _ => None,
        })
        .collect();
    assert!(bars.is_empty(), "no bar beside the dots: {bars:?}");
    // Its colour reads on the row, at rest, pointed at or selected, in either theme and with an
    // accent of the user's (WCAG's 3:1 for what isn't text).
    for dark in [false, true] {
        for chosen in [None, Some([0xFF, 0xD4, 0x00]), Some([0x8A, 0x2B, 0xE2])] {
            let t = crate::theme::Tokens::themed(dark, chosen, false);
            for ground in [t.surface, t.hover_row, t.accent_soft] {
                let c = crate::theme::contrast([t.accent.r(), t.accent.g(), t.accent.b()], [ground.r(), ground.g(), ground.b()]);
                assert!(c >= 3.0, "dark {dark}, accent {chosen:?}: {c:.2} on {ground:?}");
            }
        }
    }
}

/// The folder open is lit once in the folder pane: the Inbox, in Favorites and in its account,
/// was lit in both. Picked in Favorites, its favourite is the one lit; in its account, that.
#[test]
fn the_folder_open_is_lit_once() {
    let (mut a, _) = app("folder-lit-once");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let lit = |ctx: &egui::Context, a: &mut MailApp| {
        named(ctx, a, size).into_iter().filter(|n| n.role == Role::TreeItem && n.selected).filter_map(|n| n.rect).collect::<Vec<_>>()
    };
    let inboxes: Vec<egui::Rect> = named(&ctx, &mut a, size)
        .into_iter()
        .filter(|n| n.role == Role::TreeItem && n.name().is_some_and(|l| l.starts_with("Inbox")))
        .filter_map(|n| n.rect)
        .collect();
    assert_eq!(inboxes.len(), 2, "in Favorites and in its account");
    for at in inboxes {
        click(&ctx, &mut a, at.center());
        frame(&ctx, &mut a, vec![]);
        let now = lit(&ctx, &mut a);
        assert_eq!(now.len(), 1, "lit once: {now:?}");
        assert!((now[0].center().y - at.center().y).abs() < 1.0, "the one clicked");
    }
}

/// Issue #348: the user's own keys, from `keymap.json` beside the account list as the window
/// opens. J goes up instead of down, Ctrl+R taken away writes no reply, and G then I opens All
/// Inboxes; in the search box G and I are typed, not run. The entry it can't use is said.
#[test]
fn keys_of_ones_own_run_their_commands() {
    let dir = scratch("own-keys");
    std::fs::create_dir_all(&dir).unwrap();
    let file = r#"{"j": "list.prev", "ctrl+r": null, "g i": {"command": "folder.unified", "params": {"role": "inbox"}}, "q": "no.such"}"#;
    std::fs::write(dir.join("keymap.json"), file).unwrap();
    let store = scratch_store(Store::open(&dir).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let s = Session::open(Some(store), Clock::new(NOW, 0));
    let mut a = MailApp::new(s, Box::new(NullBackend), Box::new(NullServices(NOW)));
    assert!(a.session.notices.iter().any(|n| n.error && n.text.contains("keymap.json") && n.text.ends_with(": q")), "{:?}", a.session.notices);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE), key(Key::ArrowDown, Modifiers::NONE)]);
    let keys = a.session.row_keys();
    assert_eq!(a.session.focus.as_ref(), Some(&keys[2]));
    frame(&ctx, &mut a, vec![key(Key::J, Modifiers::NONE), key(Key::J, Modifiers::NONE)]);
    assert_eq!(a.session.focus.as_ref(), Some(&keys[0]), "J went up, twice");
    assert!(a.session.reading.is_some());
    frame(&ctx, &mut a, vec![key(Key::R, Modifiers::COMMAND)]);
    assert!(a.session.compose.is_none(), "Ctrl+R wrote a reply");
    // Typed in the search box: not run.
    frame(&ctx, &mut a, vec![key(Key::E, Modifiers::COMMAND)]);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.search_focused);
    for k in [Key::G, Key::I] {
        frame(&ctx, &mut a, vec![key(k, Modifiers::NONE)]);
    }
    assert!(!matches!(a.session.view, mailcraft_engine::View::Unified { .. }), "run from the search box");
    ctx.memory_mut(|m| m.stop_text_input());
    frame(&ctx, &mut a, vec![]);
    for k in [Key::G, Key::I] {
        frame(&ctx, &mut a, vec![key(k, Modifiers::NONE)]);
    }
    assert!(matches!(a.session.view, mailcraft_engine::View::Unified { .. }), "{:?}", a.session.view);
}

/// A key of one's own with Shift on punctuation: `Ctrl+Shift+/` is pressed as the system sends
/// it, the key typing `?` where `/` is (as SoundCraft found), and its command runs; Shift and
/// a key that names a shortcut as typed keeps that one.
#[test]
fn a_shifted_punctuation_key_of_ones_own_runs() {
    let dir = scratch("own-shifted-keys");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("keymap.json"), r#"{"ctrl+shift+/": "list.prev"}"#).unwrap();
    let store = scratch_store(Store::open(&dir).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let s = Session::open(Some(store), Clock::new(NOW, 0));
    let mut a = MailApp::new(s, Box::new(NullBackend), Box::new(NullServices(NOW)));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    let keys = a.session.row_keys();
    assert_eq!(a.session.focus.as_ref(), Some(&keys[1]));
    let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
    let typed = Event::Key { key: Key::Questionmark, physical_key: Some(Key::Slash), pressed: true, repeat: false, modifiers: shifted };
    frame(&ctx, &mut a, vec![typed]);
    assert_eq!(a.session.focus.as_ref(), Some(&keys[0]), "Ctrl+Shift+/ went up");
}

/// Left folds the group of the message the list's focus is on, as Outlook's does, and its heading
/// has the keyboard, for a screen reader to read; Right shows it again. The other way round in
/// Hebrew, whose headings' arrows point left.
#[test]
fn left_and_right_fold_the_group_from_the_keyboard() {
    for (lang, fold, show) in [("en", Key::ArrowLeft, Key::ArrowRight), ("he", Key::ArrowRight, Key::ArrowLeft)] {
        let (mut a, _) = app(&format!("fold-keys-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![]);
        frame(&ctx, &mut a, vec![key(fold, Modifiers::NONE)]);
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        assert!(a.session.heading_folded(0), "{lang}: folded");
        assert_eq!((a.session.on_heading(), a.session.selection.len()), (Some(0), 0), "{lang}");
        assert!(a.ui.row_keyboard.is_some() && ctx.memory(|m| m.focused()) == a.ui.row_keyboard, "{lang}: its heading has the keyboard");
        frame(&ctx, &mut a, vec![key(show, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![]);
        assert!(!a.session.heading_folded(0), "{lang}: shown");
        // On into the group, one message a press.
        frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![]);
        assert_eq!(a.session.focus.as_ref(), a.session.row_keys().first(), "{lang}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Found in review: Left with text of the message selected, or one of its attachments, folded the
/// message's group in the list and put the message away. It's the reading pane's there.
#[test]
fn left_in_the_reading_pane_leaves_the_list_alone() {
    let (mut a, _) = app("fold-keys-reading");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    for what in ["attachments", "text"] {
        a.ui.attachments_active = what == "attachments";
        a.ui.text_selection.keys = what == "text";
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f)
            }
        });
        frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
        assert!(!a.session.heading_folded(0) && a.session.reading.is_some(), "{what}");
    }
}

/// The window with `keys` in `keymap.json`, and the folder it's in.
fn with_keys(name: &str, keys: &str) -> (egui::Context, MailApp, std::path::PathBuf) {
    let dir = scratch(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("keymap.json"), keys).unwrap();
    let store = scratch_store(Store::open(&dir).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let a = MailApp::new(Session::open(Some(store), Clock::new(NOW, 0)), Box::new(NullBackend), Box::new(NullServices(NOW)));
    let ctx = egui::Context::default();
    (ctx, a, dir)
}

/// Issue #414: `keymap.json` changed while MailCraft is open is read again as its window comes
/// forward, with a dialog open too; one gone leaves MailCraft's own keys.
#[test]
fn a_changed_keymap_is_read_as_the_window_comes_forward() {
    let (ctx, mut a, dir) = with_keys("keys-again", r#"{"j": "list.prev"}"#);
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let keys = a.session.row_keys();
    std::fs::write(dir.join("keymap.json"), r#"{"j": "list.last"}"#).unwrap();
    a.ui.dialog = Some(Dialog::move_to());
    frame(&ctx, &mut a, vec![Event::WindowFocused(true)]);
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::J, Modifiers::NONE)]);
    assert_eq!(a.session.focus.as_ref(), keys.last());
    std::fs::write(dir.join("keymap.json"), "{").unwrap();
    frame(&ctx, &mut a, vec![Event::WindowFocused(true)]);
    assert!(a.session.notices.last().is_some_and(|n| n.error && n.text.contains("keymap.json")), "a slip is said");
    std::fs::remove_file(dir.join("keymap.json")).unwrap();
    frame(&ctx, &mut a, vec![Event::WindowFocused(true)]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::J, Modifiers::NONE)]);
    assert_eq!(a.session.focus.as_ref(), Some(&keys[1]), "J goes down again");
}

/// Issue #414: the list of keys has the user's own as the file has them, and leaves out the ones
/// of MailCraft's they take over, or take away.
#[test]
fn the_key_list_shows_the_keys_in_force() {
    let (ctx, mut a, _) = with_keys(
        "key-list",
        r#"{"j": "list.prev", "ctrl+r": null, "g s": {"command": "folder.unified", "params": {"role": "sent"}}, "q": "help.keys"}"#,
    );
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Q, Modifiers::NONE)]);
    let Some(Dialog::Keys(list)) = &a.ui.dialog else { panic!("no list") };
    let own: Vec<(&str, &str)> = list.own.iter().map(|(k, w)| (k.as_str(), w.as_str())).collect();
    assert_eq!(own, [("G S", r#"folder.unified {"role":"sent"}"#), ("J", "list.prev"), ("Q", "help.keys")]);
    let of = |what: &str| list.built_in.iter().find(|(_, w)| *w == what).map(|(k, _)| k.as_str());
    assert_eq!((of("Next message"), of("Reply")), (Some("Down"), None));
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(a.ui.dialog.is_none());
}

/// Issue #414: a key scrolls the message in the reading pane, down and back up, the list staying
/// where it is; and one goes to the next folder, only in Mail.
#[test]
fn keys_scroll_the_message_and_step_folders() {
    let down = r#"{"command": "reading.scrollDown", "params": {"page": true}}"#;
    let (ctx, mut a, _) = with_keys("scroll-keys", &format!(r#"{{"d": {down}, "u": "reading.scrollUp", "n": "folderPane.next"}}"#));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let (focus, reading) = (a.session.focus.clone(), a.session.reading.as_ref().map(|r| r.key.clone()));
    frame(&ctx, &mut a, vec![key(Key::D, Modifiers::NONE)]);
    assert!(a.session.reading_scroll.is_none(), "the pane took it");
    assert_eq!((&a.session.focus, a.session.reading.as_ref().map(|r| r.key.clone())), (&focus, reading));
    let view = a.session.view.clone();
    a.run("view.calendar", json!({}));
    frame(&ctx, &mut a, vec![key(Key::N, Modifiers::NONE)]);
    assert_eq!(a.session.view, view, "the folders aren't Calendar's");
    a.run("view.mail", json!({}));
    frame(&ctx, &mut a, vec![key(Key::N, Modifiers::NONE)]);
    assert_ne!(a.session.view, view);
}
