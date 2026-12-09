//! An event's window as a meeting someone else organised reads in it (#426, #427, #428): its
//! buttons apart however long their words, the notes' scroll bar at their box's edge, and Edit
//! notes as tall as the buttons beside it.

use super::*;

/// An occurrence of someone else's weekly meeting, its notes to read (short lines, more of them
/// than the box holds), in `lang`.
fn meeting(test: &str, lang: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(&format!("event-window-{test}-{lang}"));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    frame(&ctx, &mut a, vec![]);
    let mut d = Dialog::new_event(&a.session, None);
    if let Dialog::Event(f) = &mut d {
        f.summary = "Weekly review".into();
        f.uid = Some("weekly-review@x".into());
        f.recurring = true;
        f.occurrence = Some(1_795_000_000);
        f.can_forward = true;
        f.can_delegate = true;
        f.reading_notes = true;
        f.description = (1..=40).map(|i| format!("Point {i}")).collect::<Vec<_>>().join("\n");
    }
    a.ui.dialog = Some(d);
    a.ui.language = lang.into();
    crate::i18n::set_current(crate::i18n::Lang::all().find(|l| l.code() == lang).unwrap_or(crate::i18n::Lang::EN));
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

fn button(named: &[Named], label: &str) -> egui::Rect {
    let label = tl!(label);
    named
        .iter()
        .filter(|n| n.role == egui::accesskit::Role::Button && n.name() == Some(&*label))
        .find_map(|n| n.rect)
        .unwrap_or_else(|| panic!("{label}: {:?}", named.iter().filter_map(|n| n.name()).collect::<Vec<_>>()))
}

/// What a window of its own `size` with the form in it tells a screen reader, as it settles
/// (`items.rs` draws it so).
fn in_its_window(a: &mut MailApp, size: egui::Vec2) -> Vec<Named> {
    let Some(mut d) = a.ui.dialog.take() else { panic!("no form") };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut out = None;
    for _ in 0..5 {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
        let mut full = ctx.run_ui(input, |ui| {
            let t = a.ui.tokens;
            let mut acts = Vec::new();
            let margin = egui::Margin::same(crate::sizes::GAP_L as i8);
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(margin))
                .show(ui, |ui| crate::dialogs::show_in_window(ui, &mut d, &a.session, &mut a.ui.pictures, &t, &mut acts));
        });
        full.textures_delta.clear();
        out = Some(full);
    }
    named_in(&out.expect("drawn"))
}

/// #426: in Russian a series' five buttons are wider than a narrow window: Cancel and Save were
/// drawn over Delete the series. They go on two lines instead, none over another, all in the
/// window.
#[test]
fn a_forms_buttons_never_overlap_however_long_their_words() {
    for (lang, width) in [("ru", 620.0), ("ru", 1280.0), ("en", 620.0), ("de", 620.0)] {
        let (mut a, _) = meeting(&format!("buttons-{width}"), lang);
        let named = in_its_window(&mut a, egui::vec2(width, 900.0));
        let labels = ["Print", "Delete this occurrence", "Delete the series", "Cancel", "Save"];
        let rects: Vec<egui::Rect> = labels.iter().map(|l| button(&named, l)).collect();
        crate::i18n::set_current(crate::i18n::Lang::EN);
        for (i, r) in rects.iter().enumerate() {
            assert!(r.left() >= -0.5 && r.right() <= width + 0.5, "{lang} {width}: {} out of the window: {r:?}", labels[i]);
            for (j, o) in rects.iter().enumerate().skip(i + 1) {
                assert!(!r.shrink(1.0).intersects(o.shrink(1.0)), "{lang} {width}: {} over {}: {r:?} {o:?}", labels[i], labels[j]);
            }
        }
    }
}

/// #428: Edit notes is a button as tall as Forward meeting… and Delegate… under it (it was a
/// small one, half their height).
#[test]
fn edit_notes_is_as_tall_as_the_buttons_beside_it() {
    let (mut a, ctx) = meeting("edit-notes", "en");
    let named = named(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    let edit = button(&named, "Edit notes");
    let forward = button(&named, "Forward meeting…");
    assert!((edit.height() - forward.height()).abs() < 1.0, "{edit:?} {forward:?}");
}

/// #427: the notes' scroll bar is at their box's right edge (shrunk to the longest line, it was
/// drawn a short way into the box, over where text could go).
#[test]
fn the_notes_scroll_bar_is_at_their_boxs_edge() {
    let (mut a, ctx) = meeting("scroll-bar", "en");
    let out = sized_frame(&ctx, &mut a, egui::vec2(1280.0, 900.0), vec![]);
    let texts = texts_in(&out.shapes);
    let first = texts.iter().find(|d| d.text == "Point 1").map(|d| d.rect).expect("the notes drawn");
    let rects: Vec<egui::epaint::RectShape> =
        out.shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { Some(r.clone()) } else { None }).collect();
    // The notes' box: the framed rectangle around their first line.
    let boxed = rects
        .iter()
        .filter(|r| r.stroke.width > 0.0 && r.rect.contains(first.center()) && r.rect.height() < 400.0)
        .map(|r| r.rect)
        .min_by(|x, y| x.area().total_cmp(&y.area()))
        .expect("the notes' box");
    // Its scroll bar: a narrow, tall bar inside it.
    let bar = rects
        .iter()
        .map(|r| r.rect)
        .filter(|r| boxed.contains_rect(*r) && r.width() < 16.0 && r.height() > 30.0)
        .max_by(|x, y| x.right().total_cmp(&y.right()))
        .expect("a scroll bar in the box");
    assert!(boxed.right() - bar.right() < 6.0, "the bar at the box's edge: {bar:?} in {boxed:?}");
}
