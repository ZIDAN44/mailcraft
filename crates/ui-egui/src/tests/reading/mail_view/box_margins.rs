//! A box's side margins as the reading pane draws them (#445): room outside its line, what's
//! next to it standing that far off, a box set a share of its room wide taking that share of the
//! whole room, and boxes inside boxes drawn to the deepest.

use super::*;

/// `html` as the first message's, opened in the reading pane; the texts drawn.
pub(super) fn drawn(name: &str, html: &str) -> Vec<Drawn> {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let key = a.session.list.first().map(|m| m.key.clone()).unwrap();
    a.session.open_message(&key);
    let raw = format!("From: Sam <sam@studio.example>\r\nSubject: Box\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n");
    a.session.apply(MailEvent::Body { key, raw: raw.into_bytes() });
    for _ in 0..30 {
        frame(&ctx, &mut a, vec![]);
    }
    drawn_text(&ctx, &mut a, SIZE)
}

pub(super) fn at<'a>(texts: &'a [Drawn], what: &str) -> &'a Drawn {
    texts.iter().find(|d| d.text == what).unwrap_or_else(|| panic!("{what:?} not drawn"))
}

/// The issue's signature: phone numbers in a column with a line on its right, 20 px of room
/// inside the line and 20 outside it; the logo's text beside it starts past both, where it stood
/// against the line.
#[test]
fn whats_beside_a_box_stands_off_by_its_margin() {
    let texts = drawn(
        "box-margin-beside",
        r#"<table cellpadding="0" cellspacing="0"><tr><td><div style="white-space: nowrap; border-right: 2px solid gray; margin-right: 20px; padding-right: 20px">Phone 0100</div></td><td>Logo here</td></tr></table>"#,
    );
    let (phone, logo) = (at(&texts, "Phone 0100"), at(&texts, "Logo here"));
    let gap = logo.ink.left() - phone.ink.right();
    assert!(gap >= 40.0, "room inside the line, the line and room outside it: {gap}");
}

/// A box half its room wide keeps half the whole room, its margin outside that, as a browser
/// draws it: the words halfway across it are where they are in one without the margin. It took
/// half of what the margin left, 20 pixels narrower.
#[test]
fn a_share_of_the_room_is_of_the_whole_room() {
    let boxed = |more: &str| {
        format!(
            r#"<div style="width: 50%; border: 1px solid #444{more}"><table width="100%" cellpadding="0" cellspacing="0"><tr><td width="50%">Start</td><td width="50%">Same words</td></tr></table></div>"#
        )
    };
    let html = format!(r#"<table width="100%"><tr><td>{}{}</td><td>Side</td></tr></table>"#, boxed("; margin-right: 40px"), boxed(""));
    let texts = drawn("box-margin-share", &html);
    let mut same: Vec<&Drawn> = texts.iter().filter(|d| d.text == "Same words").collect();
    same.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    let [with, without] = same.as_slice() else { panic!("both boxes' words: {same:?}") };
    assert!((with.ink.left() - without.ink.left()).abs() < 1.0, "{} and {}", with.ink.left(), without.ink.left());
}

/// Eight boxes, each with a line and a margin, one inside another in a table's cell: the
/// deepest's words are drawn. A box kept its margin as a table around it, two tables deep for
/// each, past the depth the reading pane draws, and its words were left out.
#[test]
fn boxes_inside_boxes_are_drawn_to_the_deepest() {
    let open = r#"<div style="border: 1px solid #444; margin-right: 1px">"#.repeat(8);
    let close = "</div>".repeat(8);
    let html = format!(r#"<table><tr><td>Beside</td><td>{open}Deepest words{close}</td></tr></table>"#);
    let texts = drawn("box-margin-deep", &html);
    at(&texts, "Deepest words");
}

/// Boxes in a line (`display: flex`): the one with a line and a margin is as wide as it says, and
/// what's next to it stands off by the margin.
#[test]
fn a_box_in_a_line_keeps_its_width_and_its_margin() {
    let texts = drawn(
        "box-margin-flex",
        r#"<div style="display: flex"><div style="width: 120px; border: 1px solid #444; margin-right: 30px">Phone</div><div>Logo here</div></div>"#,
    );
    let (phone, logo) = (at(&texts, "Phone"), at(&texts, "Logo here"));
    let gap = logo.ink.left() - phone.ink.left();
    assert!(gap >= 150.0 - 1.0, "120 wide and 30 beside: {gap}");
}
