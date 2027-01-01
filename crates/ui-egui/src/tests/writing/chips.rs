//! UI tests: a recipient box's people, a chip each (issue #269): shown by name, taken out by
//! their ×, selected by clicks and arrows and taken out together, moved between To, Cc and Bcc
//! by their menu or a drag, put in another order by a drag, folded to a line with how many more;
//! the box's text, what's sent, the same people.

use crate::dialogs::Recipients;
use crate::reading::compose_chips::{ChipDone, DragRecipient, apply, apply_one};

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// A new message in the reading pane, `to` in its To box.
fn writing_to(name: &str, to: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": to}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

/// The texts drawn in the message's boxes (right of its labels; the list, left of them, has a
/// Zoe Park of its own).
fn in_boxes(ctx: &egui::Context, a: &mut MailApp) -> Vec<Drawn> {
    let drawn = drawn_text(ctx, a, SIZE);
    let left = drawn.iter().find(|d| d.text == "To").map_or(0.0, |d| d.rect.right());
    drawn.into_iter().filter(|d| d.rect.left() > left).collect()
}

fn to(a: &MailApp) -> String {
    a.session.compose.as_ref().map(|c| c.to.clone()).unwrap_or_default()
}

/// The chips selected in the box that has the keyboard.
fn selected_in(ctx: &egui::Context) -> Vec<usize> {
    let id = ctx.memory(|m| m.focused()).expect("a box has the keyboard");
    crate::reading::compose_chips::selected(ctx, id, 99).chips.into_iter().collect()
}

/// A click on the To box's chip with `label`, with `modifiers` held.
fn click_chip(ctx: &egui::Context, a: &mut MailApp, label: &str, modifiers: Modifiers) {
    let at = in_boxes(ctx, a).into_iter().find(|d| d.text == label).map(|d| d.rect.center()).expect("the chip");
    click_at(ctx, a, at, egui::PointerButton::Primary, modifiers);
}

/// A click in the To box's text, right of its chip `last`.
fn into_the_text(ctx: &egui::Context, a: &mut MailApp, last: &str) {
    let named = named(ctx, a, SIZE);
    let to_box = named.iter().find(|n| n.name() == Some("To")).and_then(Named::centre).expect("To");
    let chip = in_boxes(ctx, a).into_iter().find(|d| d.text == last).map(|d| d.rect).expect("the chip");
    click(ctx, a, egui::pos2(chip.right() + 30.0, to_box.y));
    // The frame a click draws: the text box's keys its own from then on (egui keeps the
    // arrows for a text box from the frame after it takes the keyboard).
    frame(ctx, a, vec![]);
}

/// A drag with the primary button from `from` to `to`, a frame at each step.
fn drag(ctx: &egui::Context, a: &mut MailApp, from: egui::Pos2, to: egui::Pos2) {
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(ctx, a, vec![Event::PointerMoved(from)]);
    frame(ctx, a, vec![press(from, true)]);
    for k in 1..=4 {
        frame(ctx, a, vec![Event::PointerMoved(from + (to - from) * (k as f32 / 4.0))]);
    }
    frame(ctx, a, vec![press(to, false)]);
    frame(ctx, a, vec![]);
}

/// Each person is a chip by their name (an address alone by itself); what's still being typed
/// is the text box's. The ×'s of the first takes it out, and the box's text keeps the rest.
#[test]
fn recipients_are_chips_and_a_chips_x_takes_it_out() {
    let (mut a, ctx) = writing_to("chips-shown", "Zoe Park <zoe@x.example>; ops@x.example; jo");
    let drawn = in_boxes(&ctx, &mut a);
    let at = |what: &str| drawn.iter().find(|d| d.text == what).map(|d| d.rect);
    let zoe = at("Zoe Park").expect("Zoe's chip, by her name");
    let ops = at("ops@x.example").expect("an address alone");
    assert!(ops.left() > zoe.right(), "side by side");
    assert!(at("Zoe Park <zoe@x.example>").is_none(), "not written out");
    let jo = at("jo").expect("what's typed");
    assert!(jo.left() > ops.right() && (jo.center().y - ops.center().y).abs() < 6.0, "after them, on their line: {jo:?} {ops:?}");
    // Zoe's × (the right end of her chip).
    let named = named(&ctx, &mut a, SIZE);
    let x = named.iter().find(|n| n.name() == Some("Remove: Zoe Park")).and_then(Named::centre).expect("her ×");
    click(&ctx, &mut a, x);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "ops@x.example; jo");
}

/// Backspace with nothing typed after the chips selects the last, and a second takes it out;
/// an address typed and ended with `;` becomes a chip, and a list pasted a person a line a chip
/// each.
#[test]
fn backspace_takes_the_last_chip_and_typing_makes_one() {
    let (mut a, ctx) = writing_to("chips-typing", "Zoe Park <zoe@x.example>; ");
    into_the_text(&ctx, &mut a, "Zoe Park");
    frame(&ctx, &mut a, vec![Event::Text("ann@x.example;".into())]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Zoe Park <zoe@x.example>; ann@x.example;");
    assert!(in_boxes(&ctx, &mut a).iter().any(|d| d.text == "ann@x.example"), "a chip now");
    frame(&ctx, &mut a, vec![key(Key::Backspace, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Zoe Park <zoe@x.example>; ann@x.example;", "selected, not gone");
    assert_eq!(selected_in(&ctx), [1]);
    frame(&ctx, &mut a, vec![key(Key::Backspace, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Zoe Park <zoe@x.example>; ");
    frame(&ctx, &mut a, vec![Event::Paste("bo@x.example\r\nCy Lee <cy@x.example>\n\ndi@x.example\n".into())]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Zoe Park <zoe@x.example>; bo@x.example; Cy Lee <cy@x.example>; di@x.example");
    let shown = in_boxes(&ctx, &mut a);
    assert!(["bo@x.example", "Cy Lee"].iter().all(|w| shown.iter().any(|d| d.text == *w)), "chips");
}

/// A chip dragged from To onto Cc moves there; the message's people are the same.
#[test]
fn a_chip_dragged_onto_cc_moves_there() {
    let (mut a, ctx) = writing_to("chips-drag", "Zoe Park <zoe@x.example>; ops@x.example; ");
    let from = in_boxes(&ctx, &mut a).into_iter().find(|d| d.text == "Zoe Park").map(|d| d.rect.center()).expect("her chip");
    let named = named(&ctx, &mut a, SIZE);
    let cc = named.iter().find(|n| n.name() == Some("Cc")).and_then(Named::centre).expect("Cc");
    drag(&ctx, &mut a, from, egui::pos2(from.x + 200.0, cc.y));
    let c = a.session.compose.clone().expect("the message");
    assert_eq!((c.to.as_str(), c.cc.as_str()), ("ops@x.example; ", "Zoe Park <zoe@x.example>; "));
}

/// Several chips selected (Ctrl+click adds one, Shift+click those between) go together:
/// Delete takes them all out.
#[test]
fn chips_selected_by_clicks_go_together() {
    let (mut a, ctx) = writing_to("chips-select", "a@x.example; b@x.example; c@x.example; d@x.example; ");
    click_chip(&ctx, &mut a, "a@x.example", Modifiers::NONE);
    click_chip(&ctx, &mut a, "c@x.example", Modifiers::COMMAND);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(selected_in(&ctx), [0, 2]);
    click_chip(&ctx, &mut a, "b@x.example", Modifiers::NONE);
    click_chip(&ctx, &mut a, "d@x.example", Modifiers::SHIFT);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(selected_in(&ctx), [1, 2, 3]);
    frame(&ctx, &mut a, vec![key(Key::Delete, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "a@x.example; ");
}

/// With nothing typed, ← selects the last chip and goes along them, Shift+← takes in more, →
/// past the last goes back to the text; Backspace takes those selected out; typing lets them go,
/// and Esc too (the text box gives up the keyboard, as egui's do). Short addresses, so the text
/// box is on the chips' line.
#[test]
fn the_arrows_go_along_the_chips() {
    let (mut a, ctx) = writing_to("chips-arrows", "a@x.io; b@x.io; c@x.io; ");
    into_the_text(&ctx, &mut a, "c@x.io");
    let to_box = ctx.memory(|m| m.focused()).expect("the To box has the keyboard");
    let sel = || -> Vec<usize> { crate::reading::compose_chips::selected(&ctx, to_box, 99).chips.into_iter().collect() };
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(sel(), [2]);
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(sel(), [1]);
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
    assert_eq!(sel(), [0, 1]);
    frame(&ctx, &mut a, vec![key(Key::ArrowRight, Modifiers::NONE)]);
    assert_eq!(sel(), [1]);
    frame(&ctx, &mut a, vec![key(Key::ArrowRight, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::ArrowRight, Modifiers::NONE)]);
    assert!(sel().is_empty(), "past the last: back to the text");
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
    frame(&ctx, &mut a, vec![key(Key::Backspace, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "a@x.io; ");
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(sel(), [0]);
    frame(&ctx, &mut a, vec![Event::Text("z".into())]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "a@x.io; z");
    assert!(sel().is_empty());
    // Esc: the keyboard gone, those selected go.
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
    assert_eq!(sel(), [0]);
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(sel().is_empty());
}

/// A chip dragged within its box goes where it's let go: here the first between the second and
/// the third; then none is selected.
#[test]
fn a_chip_dragged_within_its_box_changes_place() {
    let (mut a, ctx) = writing_to("chips-order", "a@x.io; b@x.io; c@x.io; ");
    let drawn = in_boxes(&ctx, &mut a);
    let rect = |w: &str| drawn.iter().find(|d| d.text == w).map(|d| d.rect).expect("a chip");
    let from = rect("a@x.io").center();
    drag(&ctx, &mut a, from, egui::pos2(rect("c@x.io").left() + 2.0, from.y));
    assert_eq!(to(&a), "b@x.io; a@x.io; c@x.io; ");
    // None stays selected: the one dragged was, by its place, now another's.
    into_the_text(&ctx, &mut a, "c@x.io");
    assert!(selected_in(&ctx).is_empty(), "{:?}", selected_in(&ctx));
}

/// A box not being written in, holding more people than fit on its line, shows those that fit
/// and how many more; a click on that shows them all, the box taking the keyboard. What's sent
/// is the same.
#[test]
fn a_long_box_is_one_line_with_how_many_more() {
    let people: String = (1..=30).map(|n| format!("Person Number {n} <p{n}@x.example>; ")).collect();
    let (mut a, ctx) = writing_to("chips-fold", &people);
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    frame(&ctx, &mut a, vec![]);
    let drawn = in_boxes(&ctx, &mut a);
    let chips = drawn.iter().filter(|d| d.text.starts_with("Person Number")).count();
    let more = drawn.iter().find(|d| d.text.starts_with('+')).expect("how many more");
    assert!(chips > 0 && chips < 30, "{chips} shown");
    assert_eq!(more.text, format!("+{} more", 30 - chips));
    click(&ctx, &mut a, more.rect.center());
    frame(&ctx, &mut a, vec![]);
    let drawn = in_boxes(&ctx, &mut a);
    assert_eq!(drawn.iter().filter(|d| d.text.starts_with("Person Number")).count(), 30, "all of them");
    assert!(!drawn.iter().any(|d| d.text.starts_with('+')));
    assert_eq!(to(&a), people, "what's sent the same");
}

/// What's done to a box's chips, on the message's boxes: taken out, moved (Bcc shown for those
/// moved there), put back to edit (what was being typed kept as a chip), dropped from another
/// box or within their own, several at once. Nothing else in the boxes changes.
#[test]
fn chips_done_on_the_boxes() {
    let mut c = mailcraft_engine::Compose { to: "Zoe <zoe@x.example>; ops@x.example; jo".into(), cc: "ann@x.example; ".into(), ..Default::default() };
    assert!(!apply(&mut c, Recipients::To, vec![ChipDone::Move(vec![1], Recipients::Bcc)]));
    assert_eq!((c.to.as_str(), c.bcc.as_str(), c.show_bcc), ("Zoe <zoe@x.example>; jo", "ops@x.example; ", true));
    assert!(apply(&mut c, Recipients::To, vec![ChipDone::Edit(0)]));
    assert_eq!(c.to, "jo; Zoe <zoe@x.example>");
    // From Cc onto Bcc, before its first.
    let dropped = DragRecipient { from: Recipients::Cc, entries: vec!["ann@x.example".into()] };
    apply(&mut c, Recipients::Bcc, vec![ChipDone::Dropped(dropped, 0)]);
    assert_eq!((c.cc.as_str(), c.bcc.as_str()), ("", "ann@x.example; ops@x.example; "));
    // Several in their own box, to another place: before the one that was there.
    c.to = "a@x.example; b@x.example; c@x.example; d@x.example; ".into();
    let within = |entries: &[&str], at| {
        ChipDone::Dropped(DragRecipient { from: Recipients::To, entries: entries.iter().map(|e| e.to_string()).collect() }, at)
    };
    apply(&mut c, Recipients::To, vec![within(&["c@x.example", "d@x.example"], 0)]);
    assert_eq!(c.to, "c@x.example; d@x.example; a@x.example; b@x.example; ");
    apply(&mut c, Recipients::To, vec![within(&["c@x.example"], 4)]);
    assert_eq!(c.to, "d@x.example; a@x.example; b@x.example; c@x.example; ");
    apply(&mut c, Recipients::To, vec![ChipDone::Move(vec![3, 0], Recipients::Cc)]);
    assert_eq!((c.to.as_str(), c.cc.as_str()), ("a@x.example; b@x.example; ", "d@x.example; c@x.example; "));
    apply(&mut c, Recipients::To, vec![ChipDone::Remove(vec![1, 0, 1])]);
    assert_eq!(c.to, "");
    // Out of range, onto its own box, or no longer there: nothing.
    c.to = "a@x.example; ".into();
    let before = c.clone();
    apply(&mut c, Recipients::To, vec![ChipDone::Remove(vec![9]), ChipDone::Move(vec![0], Recipients::To), ChipDone::Edit(5)]);
    apply(&mut c, Recipients::Cc, vec![ChipDone::Dropped(DragRecipient { from: Recipients::To, entries: vec!["gone@x.example".into()] }, 0)]);
    assert_eq!((c.to, c.cc, c.bcc), (before.to, before.cc, before.bcc));
}

/// Issue #321: a group's chip says it's one (its icon, and to a screen reader), and its menu's
/// Expand group puts its people in its place.
#[test]
fn a_groups_chip_is_expanded_from_its_menu() {
    let (mut a, ctx) = group_in_to("chips-group");
    let named = named(&ctx, &mut a, SIZE);
    let chip = named.iter().find(|n| n.name().is_some_and(|x| x.starts_with("Everyone"))).expect("the group's chip");
    assert_eq!(chip.name(), Some("Everyone, Group of 2 people"));
    assert!(named.iter().any(|n| n.name() == Some("zoe@x.example")), "a person's chip says nothing more");
    let at = chip.centre().expect("where it is");
    click_at(&ctx, &mut a, at, egui::PointerButton::Secondary, Modifiers::NONE);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Expand group");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Ana Lima <ana@contoso.example>; Ben Ode <ben@contoso.example>; zoe@x.example; ");
}

/// The comment on issue #321: a group's chip has a + at its start, left of its name, as
/// Outlook's, which expands it in one click; a person's chip has none.
#[test]
fn a_groups_chip_is_expanded_by_its_plus() {
    let (mut a, ctx) = group_in_to("chips-group-plus");
    let named = named(&ctx, &mut a, SIZE);
    let plus = named.iter().find(|n| n.name() == Some("Expand group: Everyone")).and_then(|n| n.rect).expect("the group's +");
    assert!(!named.iter().any(|n| n.name() == Some("Expand group: zoe@x.example")), "a person's chip has none");
    let name = in_boxes(&ctx, &mut a).into_iter().find(|d| d.text == "Everyone").map(|d| d.rect).expect("the group's name");
    assert!(plus.right() <= name.left() && (plus.center().y - name.center().y).abs() <= 2.0, "left of its name: {plus:?} {name:?}");
    click_at(&ctx, &mut a, plus.center(), egui::PointerButton::Primary, Modifiers::NONE);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Ana Lima <ana@contoso.example>; Ben Ode <ben@contoso.example>; zoe@x.example; ");
}

/// A new message from an Exchange account, Everyone (a group of two, as its server said) and a
/// person in To.
fn group_in_to(name: &str) -> (MailApp, egui::Context) {
    use mailcraft_engine::model::Event as NetEvent;
    use mailcraft_engine::model::pim::GroupMember;
    let (mut a, _) = app(name);
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let p = json!({"email": "riley@contoso.example", "password": "pw", "username": "CONTOSO\\riley", "ews": "mail.contoso.example"});
    let account = a.session.run("account.add", &p).unwrap()["account"].as_str().unwrap().to_string();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({"account": account}));
    a.run("compose.update", json!({"to": "Everyone <all@contoso.example>; zoe@x.example; "}));
    let people = |e: &str, n: &str| GroupMember { name: n.into(), email: e.into(), group: false, person: true };
    let groups = vec![
        ("all@contoso.example".to_string(), Some(vec![people("ana@contoso.example", "Ana Lima"), people("ben@contoso.example", "Ben Ode")])),
        ("zoe@x.example".to_string(), None),
    ];
    a.session.apply(NetEvent::GroupsExpanded { account, groups, error: None });
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

/// The event form open, its guests `guests`.
fn inviting(name: &str, guests: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.ui.dialog = Some(crate::Dialog::new_event(&a.session, Some(NOW + 3 * 86_400)));
    guests_of(&mut a).clone_from(&guests.to_string());
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

fn guests_of(a: &mut MailApp) -> &mut String {
    match a.ui.dialog.as_mut() {
        Some(crate::Dialog::Event(f)) => &mut f.guests,
        _ => panic!("not the event form"),
    }
}

/// Issue #314: a meeting's guests are chips, as To's are: each by name (an address alone by
/// itself), what's still typed after them; × takes one out; Backspace with nothing typed selects
/// the last and a second takes it out; one is put back to edit. More than fit on a line, the box
/// grows a line (it was one line of addresses apart by `;`, cut off). The form's guests are the
/// same people.
#[test]
fn a_meetings_guests_are_chips() {
    let (mut a, ctx) = inviting("guest-chips", "Zoe Park <zoe@studio.example>; ops@studio.example; ki");
    // What's drawn in the form's Invite row (right of its label; the list has a Zoe Park too).
    let drawn = drawn_text(&ctx, &mut a, SIZE);
    let label = drawn.iter().find(|d| d.text == "Invite").map(|d| d.rect).expect("the Invite row");
    let at = |what: &str| drawn.iter().find(|d| d.text == what && d.rect.left() > label.right() && d.rect.bottom() > label.top()).map(|d| d.rect);
    let zoe = at("Zoe Park").expect("Zoe's chip, by her name");
    let ops = at("ops@studio.example").expect("an address alone");
    assert!(ops.left() > zoe.right() && at("Zoe Park <zoe@studio.example>").is_none(), "side by side, not written out");
    // After them on their line, or on a line of its own under them where there's too little room.
    assert!(at("ki").is_some_and(|ki| ki.left() > ops.right() || ki.top() > ops.bottom()), "what's typed, after them");
    click_named(&ctx, &mut a, "Remove: Zoe Park");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(guests_of(&mut a).as_str(), "ops@studio.example; ki");

    // Backspace with nothing typed: the last selected, then taken out.
    guests_of(&mut a).clone_from(&"Zoe Park <zoe@studio.example>; ops@studio.example; ".to_string());
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Invite");
    frame(&ctx, &mut a, vec![key(Key::Backspace, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(guests_of(&mut a).as_str(), "Zoe Park <zoe@studio.example>; ops@studio.example; ", "selected, not gone");
    frame(&ctx, &mut a, vec![key(Key::Backspace, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(guests_of(&mut a).as_str(), "Zoe Park <zoe@studio.example>; ");

    // Put back to edit (a double-click, its menu's Edit): what was typed becomes a chip.
    let mut guests = "Zoe Park <zoe@studio.example>; ops@studio.example; ki".to_string();
    assert!(apply_one(&mut guests, vec![ChipDone::Edit(0)]));
    assert_eq!(guests, "ops@studio.example; ki; Zoe Park <zoe@studio.example>");
    assert!(!apply_one(&mut guests, vec![ChipDone::Remove(vec![1, 7]), ChipDone::Edit(9)]));
    assert_eq!(guests, "ops@studio.example; Zoe Park <zoe@studio.example>");

    // Many, typed in: the box grows a line at a time, each a chip.
    let many: Vec<String> = (1..=9).map(|n| format!("Guest Number {n} <guest{n}@studio.example>")).collect();
    guests_of(&mut a).clone_from(&format!("{}; ", many.join("; ")));
    frame(&ctx, &mut a, vec![]);
    let drawn = drawn_text(&ctx, &mut a, SIZE);
    let chips: Vec<egui::Rect> = (1..=9).filter_map(|n| drawn.iter().find(|d| d.text == format!("Guest Number {n}")).map(|d| d.rect)).collect();
    assert_eq!(chips.len(), 9, "each a chip, none folded away while typed in");
    assert!(chips.last().zip(chips.first()).is_some_and(|(l, f)| l.top() > f.bottom()), "on more than one line: {chips:?}");
}

/// Nothing is left being typed after the guests: the last is a chip as the others are.
fn all_chips(guests: &str) -> bool {
    let (list, at) = mailcraft_engine::model::addr::split_entries(guests);
    !list.is_empty() && guests.get(at..).is_some_and(|rest| rest.trim().is_empty())
}

/// Issue #378: a saved meeting opened again showed its last guest as text, `Name <address>` on a
/// line of its own, after the others' chips: the form was filled with no separator after the
/// last, so it read as still being typed. Every way the form is filled with people (a meeting
/// opened, the Schedule view's, Reply with meeting, the address book's OK) makes each a chip.
#[test]
fn a_reopened_meetings_last_guest_is_a_chip() {
    let (mut a, _) = app("guest-chips-reopened");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let made = a.session.run(
        "event.create",
        &json!({"summary": "Stand-up", "start": "2026-10-20T10:00", "end": "2026-10-20T10:30",
            "attendees": "Zoe Park <zoe@studio.example>, \"Lee, Ann\" <ann@x.example>, Kim Bo <kim@x.example>"}),
    );
    assert!(made.is_ok(), "{made:?}");
    let e = a.session.agenda(NOW, NOW + 60 * 86_400).into_iter().find(|i| i.summary == "Stand-up").expect("made");
    a.ui.dialog = Dialog::open_event(&a.session, &e.uid, e.occurrence);
    // Its form, past the view a meeting opens to (issue #429).
    if let Some(Dialog::Event(f)) = a.ui.dialog.as_mut() {
        f.reading = false;
    }
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(all_chips(guests_of(&mut a)), "{}", guests_of(&mut a));
    // Typed in, the box shows them all (not folded to a line with how many more).
    click_named(&ctx, &mut a, "Invite");
    frame(&ctx, &mut a, vec![]);
    let drawn = drawn_text(&ctx, &mut a, SIZE);
    let label = drawn.iter().find(|d| d.text == "Invite").map(|d| d.rect).expect("the Invite row");
    let at = |what: &str| drawn.iter().find(|d| d.text == what && d.rect.left() > label.right() && d.rect.bottom() > label.top()).map(|d| d.rect);
    assert!(
        at("Kim Bo").is_some() && at("Kim Bo <kim@x.example>").is_none(),
        "the last by name, not written out: {:?}",
        drawn.iter().filter(|d| d.text.contains("Kim") || d.text == "Invite").map(|d| (&d.text, d.rect)).collect::<Vec<_>>()
    );
    let named = named(&ctx, &mut a, SIZE);
    for who in ["Zoe Park", "Lee, Ann", "Kim Bo"] {
        assert!(named.iter().any(|n| n.name() == Some(&format!("Remove: {who}"))), "{who}: a chip with its ×");
    }
    // Saved again as it is: the same three guests.
    let params = match &a.ui.dialog {
        Some(Dialog::Event(f)) => f.params(),
        _ => panic!("not the event form"),
    };
    let sent = params["attendees"].as_str().unwrap_or_default();
    assert_eq!(mailcraft_engine::model::addr::parse_list(sent).map(|l| l.len()), Ok(3), "{sent}");

    // The address book's OK: what it had, each a chip.
    click_named(&ctx, &mut a, "Invite…");
    let Some(Dialog::SelectNames(names)) = a.ui.dialog.as_mut() else { panic!("{:?}", a.ui.dialog) };
    names.to = format!("{}; ana@soundlab.example", names.to);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "OK");
    frame(&ctx, &mut a, vec![]);
    assert!(all_chips(guests_of(&mut a)) && guests_of(&mut a).contains("ana@soundlab.example"), "{}", guests_of(&mut a));

    // The Schedule view's meeting, and Reply with meeting.
    let f = crate::pim_dialogs::EventForm::between(&a.session, (NOW, NOW + 3600), None, &["ana@soundlab.example".to_string()]);
    assert!(all_chips(&f.guests), "{}", f.guests);
    let k = a.session.list.first().map(|m| m.key.clone()).expect("a message");
    a.run("list.open", json!({"key": k.to_id()}));
    let parsed = a.session.reading.as_ref().and_then(|r| r.parsed.clone()).expect("read");
    let Dialog::Event(f) = Dialog::meeting_from(&a.session, &parsed) else { panic!("not the event form") };
    assert!(all_chips(&f.guests), "{}", f.guests);
}

/// The line under To runs under its whole field, chips and all, as Subject's does: from where
/// its first chip starts to where Subject's line ends (issue #379: it started after the chips).
#[test]
fn the_line_under_to_runs_under_its_chips() {
    let (mut a, ctx) = writing_to("chips-underline", "Zoe Park <zoe@studio.example>; ");
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    let texts = crate::tests::texts_in(&out.shapes);
    // The chip right of To's label (the list, left of it, has a Zoe Park of its own).
    let label = texts.iter().find(|d| d.text == "To").map(|d| d.rect).expect("To's label");
    let chip = texts.iter().find(|d| d.text == "Zoe Park" && d.rect.left() > label.right()).map(|d| d.rect).expect("the chip");
    let subject = texts.iter().find(|d| d.text == "Add a subject").map(|d| d.rect).expect("Subject's box");
    let lines: Vec<(f32, f32, f32)> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { points: [p, q], .. } if (p.y - q.y).abs() < 0.5 => Some((p.y, p.x.min(q.x), p.x.max(q.x))),
            _ => None,
        })
        .collect();
    let under = |r: egui::Rect| {
        lines.iter().copied().filter(|(y, ..)| *y > r.bottom() && *y < r.bottom() + 12.0).max_by(|a, b| (a.2 - a.1).total_cmp(&(b.2 - b.1)))
    };
    let to_line = under(chip).expect("a line under the To row");
    let subject_line = under(subject).expect("a line under Subject");
    assert!(to_line.1 <= chip.left() && to_line.2 >= chip.right(), "under the chip {chip:?}: {to_line:?}");
    assert!((to_line.2 - subject_line.2).abs() <= 1.0, "ends where Subject's does: {to_line:?} {subject_line:?}");
}

/// Issue #540: an address typed in full is a chip at Enter (the box keeps the keyboard, for the
/// next one), at Tab (which goes on to the next box, as before) and when the box is left with the
/// mouse, as Outlook's; it stayed text after the chips. Something that isn't an address stays as
/// it was typed.
#[test]
fn an_address_typed_is_a_chip_at_enter_tab_or_on_leaving_its_box() {
    let (mut a, ctx) = writing_to("settled", "Zoe Park <zoe@studio.example>; ");
    into_the_text(&ctx, &mut a, "Zoe Park");
    frame(&ctx, &mut a, vec![Event::Text("ann@field.example".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Zoe Park <zoe@studio.example>; ann@field.example; ", "at Enter");
    // Still in To: the next is typed straight on.
    frame(&ctx, &mut a, vec![Event::Text("lee@field.example".into())]);
    frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(to(&a), "Zoe Park <zoe@studio.example>; ann@field.example; lee@field.example; ", "at Tab");
    // Tab went on: what's typed now is in another box.
    frame(&ctx, &mut a, vec![Event::Text("kim@field.example".into())]);
    frame(&ctx, &mut a, vec![]);
    assert!(!to(&a).contains("kim"), "Tab moved on: {}", to(&a));
    let (mut a, ctx) = writing_to("settled-mouse", "Zoe Park <zoe@studio.example>; ");
    into_the_text(&ctx, &mut a, "Zoe Park");
    frame(&ctx, &mut a, vec![Event::Text("max@field.example".into())]);
    let subject = named(&ctx, &mut a, SIZE).iter().find(|n| n.name() == Some("Subject")).and_then(Named::centre).expect("Subject");
    click(&ctx, &mut a, subject);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(to(&a), "Zoe Park <zoe@studio.example>; max@field.example; ", "left with the mouse");
    // An ending of any length is one (issue #616).
    let (mut a, ctx) = writing_to("settled-ending", "Zoe Park <zoe@studio.example>; ");
    into_the_text(&ctx, &mut a, "Zoe Park");
    frame(&ctx, &mut a, vec![Event::Text("ann@north.agency".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(to(&a), "Zoe Park <zoe@studio.example>; ann@north.agency; ");
    let (mut a, ctx) = writing_to("not-settled", "Zoe Park <zoe@studio.example>; ");
    into_the_text(&ctx, &mut a, "Zoe Park");
    frame(&ctx, &mut a, vec![Event::Text("nobody here".into())]);
    frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(to(&a), "Zoe Park <zoe@studio.example>; nobody here", "not an address, as typed");
}

/// Issue #540: the same in a meeting's Invite box.
#[test]
fn a_guest_typed_is_a_chip_at_enter_and_tab() {
    let (mut a, ctx) = inviting("guest-settled", "");
    click_named(&ctx, &mut a, "Invite");
    frame(&ctx, &mut a, vec![Event::Text("ann@field.example".into())]);
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![Event::Text("lee@field.example".into())]);
    assert_eq!(guests_of(&mut a).as_str(), "ann@field.example; lee@field.example");
    frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(guests_of(&mut a).as_str(), "ann@field.example; lee@field.example; ");
}

/// Issue #539: Ctrl+A in a box of chips selects them all, Ctrl+C copies them as they're written,
/// and pasted into another box they're chips again; Ctrl+X takes them out too.
#[test]
fn chips_copied_are_pasted_as_chips() {
    let (mut a, ctx) = writing_to("chips-copy", "Zoe Park <zoe@studio.example>, sam@studio.example, ");
    into_the_text(&ctx, &mut a, "sam@studio.example");
    let select_all = Event::Key { key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
    frame(&ctx, &mut a, vec![select_all.clone()]);
    assert_eq!(selected_in(&ctx), [0, 1]);
    let copied = |out: egui::FullOutput| {
        out.platform_output.commands.into_iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t),
            _ => None,
        })
    };
    let text = copied(sized_frame(&ctx, &mut a, SIZE, vec![Event::Copy])).expect("copied");
    assert_eq!(text, "Zoe Park <zoe@studio.example>; sam@studio.example; ");
    assert_eq!(selected_in(&ctx), [0, 1], "still there");
    let cut = copied(sized_frame(&ctx, &mut a, SIZE, vec![Event::Cut])).expect("cut");
    assert_eq!((cut, to(&a).trim()), (text.clone(), ""));
    // Into a meeting's guests.
    let (mut a, ctx) = inviting("chips-paste", "");
    let id = named(&ctx, &mut a, SIZE).into_iter().find(|n| n.name() == Some("Invite")).and_then(|n| n.centre()).expect("the box");
    click(&ctx, &mut a, id);
    frame(&ctx, &mut a, vec![Event::Paste(text)]);
    frame(&ctx, &mut a, vec![]);
    assert!(all_chips(guests_of(&mut a)), "{}", guests_of(&mut a));
    assert!(guests_of(&mut a).contains("Zoe Park <zoe@studio.example>"));
}

/// What's wrong with a box's addresses is said right under the box, from where its first chip is.
#[test]
fn a_wrong_address_is_said_under_its_box() {
    let (mut a, ctx) = writing_to("under-box", "nobody here");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let drawn = drawn_text(&ctx, &mut a, SIZE);
    let left = |what: &str| drawn.iter().find(|d| d.text == what).unwrap_or_else(|| panic!("{what}")).rect.left();
    assert!(
        (left("Not an email address: nobody here") - left("nobody here")).abs() < 1.0,
        "{} and {}",
        left("Not an email address: nobody here"),
        left("nobody here")
    );
}
