//! Issue #412: a long conversation's list in the reading pane folds its middle.

use super::*;

/// Twenty replies: the first and the last three are listed, with the unread one and the one
/// open, and a row for each stretch between. One read stays where it was, the rows not moving
/// under the pointer; a click lists them all, and Show fewer folds them again.
#[test]
fn a_long_conversations_middle_is_folded() {
    let (mut a, _) = app("conversation-folded");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 900.0);
    a.run("view.conversations", json!({"on": true}));
    let mail: Vec<Summary> = (0..20u32)
        .map(|i| {
            let mut m = Summary {
                key: MessageKey { account: "sample".into(), folder: "Archive".into(), validity: 1, uid: i + 1 },
                message_id: format!("m{i}@studio.example"),
                subject: "Delivery dates".into(),
                date: NOW - 86_400 + i64::from(i) * 60,
                preview: format!("reply number {i}."),
                ..Default::default()
            };
            if i > 0 {
                m.in_reply_to = format!("m{}@studio.example", i - 1);
                m.references = vec!["m0@studio.example".into(), m.in_reply_to.clone()];
            }
            m.flags.seen = i != 8;
            m
        })
        .collect();
    let key = |i: usize| mail[i].key.to_id();
    let store = a.session.store.clone().unwrap();
    for m in &mail {
        store.write_body(&m.key, b"Subject: Delivery dates\r\n\r\nbody\r\n").unwrap();
    }
    archive_of(&mut a, mail.clone());
    a.run("list.open", json!({"key": key(19)}));
    // The list's rows in the reading pane: which replies, and how many are folded, top to bottom.
    let listed = |a: &mut MailApp| -> Vec<String> {
        for _ in 0..3 {
            let _ = drawn_text(&ctx, a, size);
        }
        let mut rows: Vec<(f32, String)> = drawn_text(&ctx, a, size)
            .into_iter()
            .filter(|d| d.rect.left() > 640.0)
            .filter_map(|d| {
                let n = d.text.strip_prefix("reply number ").and_then(|r| r.split('.').next()).map(str::to_string);
                Some((d.rect.top(), n.or_else(|| d.text.ends_with(" more").then(|| d.text.clone()))?))
            })
            .collect();
        rows.sort_by(|x, y| x.0.total_cmp(&y.0));
        rows.into_iter().map(|(_, t)| t).collect()
    };
    let press = |a: &mut MailApp, text: &str| {
        let at = drawn_text(&ctx, a, size).into_iter().find(|d| d.text == text).map(|d| d.rect.center()).expect("drawn");
        for pressed in [true, false] {
            let button = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let _ = sized_frame(&ctx, a, size, vec![egui::Event::PointerMoved(at), button]);
        }
    };
    let folded = ["0", "7 more", "8", "8 more", "17", "18", "19"];
    assert_eq!(listed(&mut a), folded);
    a.run("list.open", json!({"key": key(8)}));
    a.run("mail.markRead", json!({"keys": [key(8)]}));
    a.run("list.open", json!({"key": key(18)}));
    assert!(a.session.summary(&mail[8].key).is_some_and(|m| m.flags.seen), "read now");
    assert_eq!(listed(&mut a), folded, "read, and where it was");
    let caption = |a: &mut MailApp| drawn_text(&ctx, a, size).into_iter().find(|d| d.text == "20 messages in this conversation").map(|d| d.rect);
    let (at, first) = (caption(&mut a).expect("drawn"), row_of(&ctx, &mut a, size, "0"));
    press(&mut a, "7 more");
    assert_eq!(listed(&mut a), (0..20).map(|i| i.to_string()).collect::<Vec<_>>());
    assert_eq!(caption(&mut a), Some(at), "the caption stays where it was");
    assert_eq!(row_of(&ctx, &mut a, size, "0"), first, "and the first message");
    press(&mut a, "Show fewer");
    assert_eq!(listed(&mut a), folded);
}

/// Where reply `n`'s row is in the reading pane's list.
fn row_of(ctx: &egui::Context, a: &mut MailApp, size: egui::Vec2, n: &str) -> Option<f32> {
    let words = format!("reply number {n}.");
    drawn_text(ctx, a, size).into_iter().find(|d| d.rect.left() > 640.0 && d.text.starts_with(&words)).map(|d| d.rect.top())
}
