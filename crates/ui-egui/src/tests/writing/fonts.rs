//! A font of the computer's to write in (issue #166): the font box offers what's installed, the
//! text picked is in that font, drawn in it in the editor and sent with it.

use std::sync::Arc;

use egui::accesskit::Role;

use super::*;
use crate::mail_fonts::FontSource;
use mailcraft_engine::mime::rich::{DEFAULT_SIZE, Style};

/// A computer with one font, "Testface" (egui's own sans, under another name).
struct OneFont;

impl FontSource for OneFont {
    fn families(&self) -> Arc<[String]> {
        Arc::from(vec!["Testface".to_string()])
    }

    fn face(&self, family: &str, _bold: bool) -> Option<(Arc<[u8]>, u32)> {
        let defs = egui::FontDefinitions::default();
        let data = defs.font_data.values().next()?;
        let bytes: &[u8] = data.font.as_ref().as_ref();
        family.eq_ignore_ascii_case("Testface").then(|| (Arc::<[u8]>::from(bytes), data.index))
    }
}

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// A message being written in the window, its text "Hello" selected, the computer's fonts offered
/// as `source` has them.
fn writing(name: &str, source: Option<Arc<dyn FontSource>>) -> (MailApp, egui::Context, egui::Id) {
    let (mut a, _) = app(name);
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    if let Some(source) = source {
        crate::mail_fonts::install(&ctx, source);
    }
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"}));
    frame(&ctx, &mut a, vec![]);
    let id = crate::rich_edit::body_id(a.session.compose.as_ref().expect("a message is written"));
    ctx.memory_mut(|m| m.request_focus(id));
    frame(&ctx, &mut a, vec![]);
    let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(5))));
    state.store(&ctx, id);
    frame(&ctx, &mut a, vec![]);
    (a, ctx, id)
}

/// The font box's node, and what it shows.
fn font_box(ctx: &egui::Context, a: &mut MailApp) -> Option<(egui::accesskit::NodeId, String)> {
    let out = sized_frame(ctx, a, SIZE, vec![]);
    let nodes = out.platform_output.accesskit_update.expect("AccessKit is on").nodes;
    nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.label() == Some("Font"))
        .map(|(id, n)| (id, n.value().unwrap_or_default().to_string()))
}

/// The font box offers the computer's fonts; one picked is the selected text's, drawn in it and
/// sent with it; the message's own font is picked back the same way.
#[test]
fn a_font_of_the_computers_is_picked_drawn_and_sent() {
    let (mut a, ctx, _) = writing("fonts-pick", Some(Arc::new(OneFont)));
    let (combo, shown) = font_box(&ctx, &mut a).expect("the font box, with the computer's fonts offered");
    assert_eq!(shown, "Default font");
    // Down picks the first of the computer's fonts, as a drop-down's arrows do.
    sized_frame(&ctx, &mut a, SIZE, vec![focus(combo)]);
    sized_frame(&ctx, &mut a, SIZE, vec![]);
    sized_frame(&ctx, &mut a, SIZE, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    sized_frame(&ctx, &mut a, SIZE, vec![]);
    let c = a.session.compose.clone().expect("still written");
    assert_eq!(c.styles.style(0).font.as_deref(), Some("Testface"), "the selection is in the font picked");
    assert_eq!(font_box(&ctx, &mut a).map(|(_, s)| s).as_deref(), Some("Testface"), "and the box shows it");
    // Drawn in it: the text's run asks for that font's family, which the computer's font fills.
    let style = c.styles.style(0);
    let family = crate::mail_fonts::family("Testface", style.bold).expect("offered here");
    let fmt = crate::rich_edit::text_format(&style, None, DEFAULT_SIZE, &a.ui.tokens);
    assert_eq!(fmt.font_id.family, family);
    let drawn: Vec<String> = drawn_strings(&ctx, &mut a, SIZE);
    assert!(drawn.iter().any(|t| t.contains("Hello")), "the text is drawn, not left blank: {drawn:?}");
    // Sent with it.
    let (_, html, _) = c.bodies();
    assert!(html.is_some_and(|h| h.contains("font-family") && h.contains("Testface")), "sent in it");
    // Back to the message's own font, with Up.
    sized_frame(&ctx, &mut a, SIZE, vec![key(Key::ArrowUp, Modifiers::NONE)]);
    sized_frame(&ctx, &mut a, SIZE, vec![]);
    assert_eq!(a.session.compose.as_ref().and_then(|c| c.styles.style(0).font.clone()), None);
}

/// Without the computer's fonts (the browser), there's no font box, and text in a font from
/// elsewhere (pasted from Outlook) is drawn in the editor's own, never in a family nothing fills
/// (which would draw nothing). A font the computer hasn't is drawn the same way.
#[test]
fn without_the_computers_fonts_text_in_one_is_drawn_in_the_editors() {
    let (mut a, ctx, _) = writing("fonts-none", None);
    assert!(font_box(&ctx, &mut a).is_none(), "no font box");
    let style = mailcraft_engine::mime::rich::Style { font: Some("Tahoma".into()), ..Default::default() };
    assert_eq!(crate::rich_edit::text_format(&style, None, DEFAULT_SIZE, &a.ui.tokens).font_id.family, egui::FontFamily::Proportional);
    let (mut b, ctx_b, _) = writing("fonts-not-here", Some(Arc::new(OneFont)));
    assert!(font_box(&ctx_b, &mut b).is_some());
    assert_eq!(
        crate::rich_edit::text_format(&style, None, DEFAULT_SIZE, &b.ui.tokens).font_id.family,
        egui::FontFamily::Proportional,
        "Tahoma isn't on this computer"
    );
}

/// A screen reader's "focus this" for `id`.
fn focus(id: egui::accesskit::NodeId) -> Event {
    Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target_node: id,
        target_tree: egui::accesskit::TreeId::ROOT,
        data: None,
    })
}

/// File › Options › Mail's "Font for new messages" (issue #166) sets the font a new message is
/// written in: the font box shows it, and the editor draws the message's text in it.
#[test]
fn the_font_for_new_messages_is_set_in_options_and_written_in() {
    let (mut a, _) = app("fonts-new-messages");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    crate::mail_fonts::install(&ctx, Arc::new(OneFont));
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let tall = egui::vec2(1280.0, 2400.0);
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, tall, vec![]);
    }
    let out = sized_frame(&ctx, &mut a, tall, vec![]);
    let nodes = out.platform_output.accesskit_update.expect("AccessKit is on").nodes;
    let row = nodes
        .iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.label() == Some("Font for new messages"))
        .map(|(id, n)| (*id, n.value().unwrap_or_default().to_string()))
        .expect("the row, with the computer's fonts offered");
    assert_eq!(row.1, "Default font");
    // Down picks the computer's first font.
    sized_frame(&ctx, &mut a, tall, vec![focus(row.0)]);
    sized_frame(&ctx, &mut a, tall, vec![]);
    sized_frame(&ctx, &mut a, tall, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    sized_frame(&ctx, &mut a, tall, vec![]);
    assert_eq!(a.session.prefs.compose_font.as_deref(), Some("Testface"));
    a.ui.backstage = None;
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"}));
    frame(&ctx, &mut a, vec![]);
    let c = a.session.compose.clone().expect("a message is written");
    assert_eq!(c.font.as_deref(), Some("Testface"));
    assert_eq!(font_box(&ctx, &mut a).map(|(_, s)| s).as_deref(), Some("Testface"), "the font box shows the message's font");
    let plain = mailcraft_engine::mime::rich::Style::default();
    let family = crate::mail_fonts::family("Testface", false).expect("offered here");
    assert_eq!(crate::rich_edit::text_format(&plain, c.font.as_deref(), DEFAULT_SIZE, &a.ui.tokens).font_id.family, family, "drawn in it");
}

/// The value of the combo box named `name` this frame, and its node.
fn combo(ctx: &egui::Context, a: &mut MailApp, size: egui::Vec2, name: &str) -> Option<(egui::accesskit::NodeId, String)> {
    let out = sized_frame(ctx, a, size, vec![]);
    let nodes = out.platform_output.accesskit_update.expect("AccessKit is on").nodes;
    nodes
        .into_iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.label() == Some(name))
        .map(|(id, n)| (id, n.value().unwrap_or_default().to_string()))
}

/// File › Options › Mail's "Font size for new messages" (issue #267) sets the size a new message
/// is written in: its size box shows it, the editor draws its text in it, a size set on text
/// keeps its own, and its own size set again is none of the text's.
#[test]
fn the_size_for_new_messages_is_set_in_options_and_written_in() {
    let (mut a, _) = app("sizes-new-messages");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let tall = egui::vec2(1280.0, 2400.0);
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, tall, vec![]);
    }
    let row = combo(&ctx, &mut a, tall, "Font size for new messages").expect("the row");
    assert_eq!(row.1, "11", "MailCraft's own");
    // Down picks the next size; again, the one after.
    sized_frame(&ctx, &mut a, tall, vec![focus(row.0)]);
    sized_frame(&ctx, &mut a, tall, vec![]);
    for _ in 0..2 {
        sized_frame(&ctx, &mut a, tall, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        sized_frame(&ctx, &mut a, tall, vec![]);
    }
    assert_eq!(a.session.prefs.compose_size, Some(14));
    assert_eq!(combo(&ctx, &mut a, tall, "Font size for new messages").map(|r| r.1).as_deref(), Some("14"));

    a.ui.backstage = None;
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello there"}));
    frame(&ctx, &mut a, vec![]);
    let c = a.session.compose.clone().expect("a message is written");
    assert_eq!(c.size, Some(14));
    assert_eq!(combo(&ctx, &mut a, SIZE, "Font size").map(|r| r.1).as_deref(), Some("14"), "the size box shows the message's size");
    let plain = Style::default();
    let px = |s: &Style, size: u8| crate::rich_edit::text_format(s, None, size, &a.ui.tokens).font_id.size;
    assert_eq!(px(&plain, c.base_size()), px(&Style { size: Some(14), ..Style::default() }, DEFAULT_SIZE), "drawn in it");
    // A size set on text keeps its own: 11 is a size of its own in a 14-point message, and
    // 14 is none.
    let mut ed = crate::rich_edit::Editor::new(c.id);
    let mut c = c;
    ed.sel = 0..5;
    crate::rich_edit::apply(&mut ed, &mut c, crate::rich_edit::Op::Size(11));
    assert_eq!(c.styles.style(0).size, Some(11));
    let html = c.bodies().1.unwrap_or_default();
    assert!(html.contains("font-size: 14pt") && html.contains("<span style=\"font-size:11pt\">Hello</span>"), "{html}");
    crate::rich_edit::apply(&mut ed, &mut c, crate::rich_edit::Op::Size(14));
    assert_eq!(c.styles.style(0).size, None);
    // Bigger and smaller step from the message's own size.
    crate::rich_edit::apply(&mut ed, &mut c, crate::rich_edit::Op::Grow);
    assert_eq!(c.styles.style(0).size, Some(16));
}

/// The signature editor shows its text with no font of its own in the font for new messages
/// (issue #267), as the signature goes in them; its size stays MailCraft's own.
#[test]
fn the_signature_editor_shows_the_font_for_new_messages() {
    let (mut a, _) = app("sizes-signature");
    a.session.prefs.compose_font = Some("Testface".into());
    a.session.prefs.compose_size = Some(14);
    let form = crate::dialogs::SignatureForm::new(&a.session, "sample", false);
    assert_eq!((form.compose.font.as_deref(), form.compose.size), (Some("Testface"), None));
}

/// Issue #323: a message written in a font (the one for new messages here) is read in it, in
/// Drafts and Sent as at whoever it went to: the reader drew it in MailCraft's own. A font this
/// computer hasn't is drawn in the reader's own, never in a family nothing fills; code keeps its
/// monospace.
#[test]
fn a_message_written_in_a_font_is_read_in_it() {
    let (mut a, ctx, _) = writing("fonts-read", Some(Arc::new(OneFont)));
    a.session.compose.as_mut().expect("written").font = Some("Testface".into());
    let (_, html, _) = a.session.compose.clone().expect("written").bodies();
    let raw = format!("From: riley@studio.example\r\nSubject: Plan\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{}", html.expect("sent as HTML"));
    let read = mailcraft_engine::mime::parse(raw.as_bytes()).expect("it parses");
    let family = crate::mail_fonts::family("Testface", false).expect("offered here");
    let spans: Vec<_> = read.rich.iter().flatten().filter(|s| !s.text.trim().is_empty()).collect();
    assert!(!spans.is_empty());
    for sp in spans {
        assert_eq!(crate::reading::body::span_font(sp).family, family, "{sp:?}");
    }
    let tahoma = mailcraft_engine::mime::Span { text: "x".into(), font: Some("Tahoma".into()), ..Default::default() };
    assert_eq!(crate::reading::body::span_font(&tahoma).family, egui::FontFamily::Proportional, "not on this computer");
    let code = mailcraft_engine::mime::Span { code: true, font: Some("Testface".into()), ..tahoma };
    assert_eq!(crate::reading::body::span_font(&code).family, egui::FontFamily::Monospace);
    frame(&ctx, &mut a, vec![]);
}

/// In Arabic and Hebrew the formatting bar's font and size start it from the right, as the rest
/// of the bar does: they went rightward from the bar's right end, past it, out of sight.
#[test]
fn the_font_and_size_start_the_bar_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, ctx, _) = writing(&format!("fonts-rtl-{lang}"), Some(Arc::new(OneFont)));
        a.ui.language = lang.into();
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let all = named(&ctx, &mut a, SIZE);
        let at = |label: &str| {
            all.iter()
                .filter(|n| n.role == Role::ComboBox && n.label.as_deref() == Some(tl!(label)))
                .find_map(|n| n.rect)
                .unwrap_or_else(|| panic!("{lang}: {label}"))
        };
        let (font, size) = (at("Font"), at("Font size"));
        assert_eq!(font.center().x > size.center().x, rtl, "{lang}: the font first from the start: {font:?} {size:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// However wide the message is, its ribbon is one row with the font box in it: in a window a
/// little wider than what puts what's used less in More, its last buttons went on a second one
/// (more of them with the Table button, issue #603).
#[test]
fn the_ribbon_is_one_row_at_any_width() {
    let (mut a, ctx, _) = writing("fonts-ribbon", Some(Arc::new(OneFont)));
    for code in ["en", "de"] {
        crate::i18n::set_current(crate::i18n::Lang::from_pref(code));
        a.ui.language = code.into();
        let words = [crate::i18n::t("Undo"), crate::i18n::t("More actions")];
        for width in (1300..2100).step_by(10) {
            let size = egui::vec2(width as f32, 900.0);
            for _ in 0..3 {
                sized_frame(&ctx, &mut a, size, vec![]);
            }
            let all = named(&ctx, &mut a, size);
            let area = a.ui.compose_area.map(|(_, r)| r).expect("the message's place");
            let [undo, more] = words.map(|label| {
                let named = all.iter().filter(|n| n.label.as_deref().is_some_and(|l| l.starts_with(label)));
                named.filter_map(|n| n.rect).find(|r| area.contains(r.center()) && r.top() < area.top() + 90.0).expect(label)
            });
            assert!((undo.center().y - more.center().y).abs() < 8.0, "{code}, {} wide: {undo:?} {more:?}", area.width());
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
