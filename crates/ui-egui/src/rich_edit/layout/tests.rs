use std::collections::HashMap;

use super::*;

/// Found looking at a reply: a centred or right-aligned paragraph that wrapped was at the left as
/// it was written, though it was sent where it belongs.
#[test]
fn each_row_of_an_aligned_paragraph_is_moved() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let t = Tokens::light();
    let latin = "Several words of a paragraph which need more than one row of a narrow window to be written in";
    let hebrew = "שלום לכולם, הפגישה השבועית תתקיים ביום חמישי בשעה עשר בחדר הישיבות בקומה השנייה";
    for (text, rtl) in [(latin, false), (hebrew, true)] {
        let body = format!("Before\n{text}\nAfter");
        for (align, at) in [(Align::Left, if rtl { 1.0 } else { 0.0 }), (Align::Center, 0.5), (Align::Right, 1.0)] {
            let mut st = Styles::plain(&body);
            st.relayout(&body, 8..8, |p| p.align = align);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let lay = Lay { st: &st, plain: false, t: &t, wrap: 210.0, own: &HashMap::new(), cards: &[], font: None, size: rich::DEFAULT_SIZE };
                let g = layout(ui, &body, lay);
                let (_, rows) = g.rows.split_first().unwrap();
                let (after, rows) = rows.split_last().unwrap();
                assert!(rows.len() > 2 && after.pos.x == 0.0, "{text}");
                // (Found looking at it: the text box cut off the ends of the rows moved.)
                assert!(align == Align::Left || g.rect.right() >= 210.0, "{:?}", g.rect);
                for row in rows {
                    let seen = row.glyphs.iter().filter(|g| !g.chr.is_whitespace());
                    let (l, r) = seen.fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(row.pos.x + g.pos.x), r.max(row.pos.x + g.max_x())));
                    let room = 210.0 - (r - l);
                    assert!((l - room * at).abs() < 5.0, "{l} of {room}, {align:?}: {text}");
                }
            });
            out.textures_delta.clear();
        }
    }
}
