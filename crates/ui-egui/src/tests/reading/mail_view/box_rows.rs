//! Boxes side by side as the reading pane draws them: as wide as their words, where a browser
//! puts them, not stretched across the message.

use super::box_margins::{at, drawn};
use super::*;

/// How far apart two words are drawn, from the start of one to the start of the other.
fn apart(texts: &[Drawn], one: &str, other: &str) -> f32 {
    at(texts, other).rect.left() - at(texts, one).rect.left()
}

/// Two buttons 24 apart, each with 16 of room at its sides: the second's words start its words,
/// 16, 24 and 16 past the first's; centred, the same, the two of them in the middle. The second
/// stood half the message away, each button half of it wide.
#[test]
fn two_buttons_side_by_side_are_as_wide_as_their_words() {
    let button = |words: &str, more: &str| {
        format!(r#"<a href="https://x.example/" style="display:inline-block;background:#07c;color:#fff;padding:8px 16px;{more}">{words}</a>"#)
    };
    let pair = format!("{}{}", button("Accept", "margin-right:24px"), button("Decline", ""));
    for (name, style) in [("box-row-left", ""), ("box-row-centre", "text-align:center")] {
        let html = format!(r#"<p>Words before them</p><div style="{style}">{pair}</div>"#);
        let texts = drawn(name, &html);
        let (accept, decline) = (at(&texts, "Accept"), at(&texts, "Decline"));
        let want = accept.rect.width() + 16.0 + 24.0 + 16.0;
        assert!((apart(&texts, "Accept", "Decline") - want).abs() <= 2.0, "{name}: {} for {want}", apart(&texts, "Accept", "Decline"));
        assert!((accept.rect.top() - decline.rect.top()).abs() < 1.0, "{name}: on one line");
        let from_left = accept.rect.left() - at(&texts, "Words before them").rect.left();
        if style.is_empty() {
            assert!((from_left - 16.0).abs() <= 1.0, "at the left: {from_left}");
        } else {
            assert!(from_left > 100.0, "in the middle: {from_left}");
        }
    }
}

/// A flex row's boxes are as wide as their words, its `gap` between them; those that share the row
/// (`flex: 1`) still do.
#[test]
fn a_flex_rows_boxes_are_as_wide_as_their_words() {
    let row = |each: &str| {
        let boxed = |words: &str| format!(r#"<div style="background:#dde8ff;{each}">{words}</div>"#);
        format!(r#"<div style="display:flex;gap:12px">{}{}{}</div>"#, boxed("Ordered"), boxed("Packed"), boxed("Posted"))
    };
    let texts = drawn("box-row-flex", &row(""));
    for (one, other) in [("Ordered", "Packed"), ("Packed", "Posted")] {
        let want = at(&texts, one).rect.width() + 12.0;
        assert!((apart(&texts, one, other) - want).abs() <= 2.0, "{one}: {} for {want}", apart(&texts, one, other));
    }
    let texts = drawn("box-row-shares", &row("flex:1"));
    assert!(apart(&texts, "Ordered", "Packed") > 100.0, "shares of the row: {}", apart(&texts, "Ordered", "Packed"));
}
