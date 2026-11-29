//! The ribbon's tabs in Calendar, People, Tasks and Notes.

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// Issue #142: in Calendar, People, Tasks and Notes, Send / Receive and View changed nothing, the
/// module's Home buttons always shown. Each tab now shows its own, as Outlook's: Home the
/// module's, Send / Receive the same as in Mail, View how the module shows what it holds, with
/// the folder pane.
#[test]
fn each_modules_tabs_show_their_own_buttons() {
    let (mut a, _) = app("module-ribbon");
    let ctx = egui::Context::default();
    // The words drawn on the ribbon (its buttons, under the tabs).
    let shown = |a: &mut MailApp, tab| {
        a.ui.tab = tab;
        for _ in 0..3 {
            frame(&ctx, a, vec![]);
        }
        let texts = drawn_text(&ctx, a, SIZE);
        let ribbon = a.ui.ribbon_rect.expect("the ribbon drawn");
        texts.into_iter().filter(|d| ribbon.contains(d.rect.center())).map(|d| d.text).collect::<Vec<String>>()
    };
    let is = |texts: &[String], what: &str| texts.iter().any(|t| t == what);
    for (module, home, view) in [
        ("calendar", "New event", "Month"),
        ("tasks", "New task", "Arrange by"),
        ("notes", "New note", "Arrange by"),
        ("people", "New contact", "Cards"),
    ] {
        a.run("view.module", json!({"name": module}));
        let h = shown(&mut a, crate::RibbonTab::Home);
        assert!(is(&h, home) && !is(&h, "Send / Receive all folders"), "{module} Home: {h:?}");
        let v = shown(&mut a, crate::RibbonTab::View);
        assert!(is(&v, view) && is(&v, "Folder pane") && !is(&v, home), "{module} View: {v:?}");
        let sr = shown(&mut a, crate::RibbonTab::SendReceive);
        assert!(is(&sr, "Send / Receive all folders") && is(&sr, "Update folder") && !is(&sr, home), "{module} Send / Receive: {sr:?}");
    }
}

/// Which way the chevron drawn inside `rect` points: less than 0 left, more than 0 right.
fn chevron_in(shapes: &[egui::epaint::ClippedShape], rect: egui::Rect) -> f32 {
    fn paths(shape: &egui::Shape, out: &mut Vec<Vec<egui::Pos2>>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| paths(s, out)),
            egui::Shape::Path(p) if p.points.len() == 3 => out.push(p.points.clone()),
            _ => {}
        }
    }
    let mut all = Vec::new();
    shapes.iter().for_each(|s| paths(&s.shape, &mut all));
    let inside = all.into_iter().find(|p| p.iter().all(|q| rect.expand(1.0).contains(*q)));
    let p = inside.unwrap_or_else(|| panic!("a chevron in {rect:?}"));
    p[1].x - (p[0].x + p[2].x) / 2.0
}

/// The calendar's arrows point the way they go: Previous (and Previous month, Previous free time)
/// to the left and Next to the right in English, the other way in Hebrew, where what came before
/// is at the right (they pointed left and right in every language).
#[test]
fn the_calendars_arrows_point_the_way_they_go() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = app(&format!("calendar-arrows-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.run("view.module", json!({"name": "calendar"}));
        for _ in 0..3 {
            let _ = sized_frame(&ctx, &mut a, SIZE, vec![]);
        }
        let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
        let nodes = named_in(&out);
        for (name, back) in [
            ("Previous", true),
            ("Next", false),
            ("Previous month", true),
            ("Next month", false),
            ("Previous free time", true),
            ("Next free time", false),
        ] {
            let rect = nodes.iter().find(|n| n.name() == Some(tl!(name))).and_then(|n| n.rect).unwrap_or_else(|| panic!("{lang}: {name}"));
            let right = chevron_in(&out.shapes, rect) > 0.0;
            assert_eq!(right, back == rtl, "{lang}: {name} points {}", if right { "right" } else { "left" });
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
