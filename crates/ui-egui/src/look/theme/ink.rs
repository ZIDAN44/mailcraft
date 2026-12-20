//! Light text drawn as full as dark text is (issue #512). egui turns a glyph's coverage into ink
//! with one curve for all of a frame's text, and the light theme's is made for dark letters on a
//! light page ([`super::TEXT_GAMMA`]). White letters on the title bar and on accent buttons came
//! out thin and grey with it: a Chinese character's many fine strokes looked broken (Microsoft
//! YaHei, next to Windows' own drawing of it). Each light text of the light theme is drawn twice
//! where it is, which takes its coverage `a` to `2a - a²`: the curve egui gives white letters on a
//! dark page, the dark theme's. The dark theme's text is left as it is.

use egui::epaint::{ClippedShape, Shape, TextShape};
use egui::{Color32, Context, FullOutput};

/// The plugin that draws the light theme's light text fuller, once added to a window's context
/// ([`draw_light_text_fuller`]).
struct LightTextFuller;

impl egui::Plugin for LightTextFuller {
    fn debug_name(&self) -> &'static str {
        "light text fuller"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if ctx.global_style().visuals.dark_mode {
            return;
        }
        for clipped in &mut output.shapes {
            fuller(clipped);
        }
    }
}

/// Draw the light theme's light text as full as its dark text, in the window `ctx` draws. The apps
/// add it; the interface's tests don't, so what they read of a frame's texts is each text once.
pub fn draw_light_text_fuller(ctx: &Context) {
    ctx.add_plugin(LightTextFuller);
}

fn fuller(clipped: &mut ClippedShape) {
    fn walk(shape: &mut Shape) {
        match shape {
            Shape::Vec(shapes) => shapes.iter_mut().for_each(walk),
            Shape::Text(t) if light(t) => {
                let again = Shape::Text(t.clone());
                *shape = Shape::Vec(vec![std::mem::replace(shape, Shape::Noop), again]);
            }
            _ => {}
        }
    }
    walk(&mut clipped.shape);
}

/// Whether all of `t` is light, opaque text: no part faded or see-through, which drawn twice would
/// be less so, and no colour glyph (an emoji), whose edges would be.
fn light(t: &TextShape) -> bool {
    if t.opacity_factor < 1.0 || t.galley.rows.iter().any(|r| r.row.glyphs.iter().any(|g| g.is_color)) {
        return false;
    }
    let ink = |c: Color32| if c == Color32::PLACEHOLDER { t.fallback_color } else { c };
    match t.override_text_color {
        Some(c) => is_light(c),
        None => {
            let mut colours = t.galley.job.sections.iter().filter(|s| !s.byte_range.is_empty()).map(|s| ink(s.format.color)).peekable();
            colours.peek().is_some() && colours.all(is_light)
        }
    }
}

/// Lighter than the middle of the way from black to white, and opaque.
fn is_light(c: Color32) -> bool {
    c.a() == 255 && super::luminance([c.r(), c.g(), c.b()]) > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text shapes a frame draws, each with how many times it's drawn.
    fn drawn(out: &FullOutput) -> Vec<(String, usize)> {
        fn walk(shape: &Shape, out: &mut Vec<(String, usize)>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Text(t) => match out.iter_mut().find(|(text, _)| *text == t.galley.job.text) {
                    Some((_, n)) => *n += 1,
                    None => out.push((t.galley.job.text.clone(), 1)),
                },
                _ => {}
            }
        }
        let mut found = Vec::new();
        out.shapes.iter().for_each(|s| walk(&s.shape, &mut found));
        found
    }

    fn frame(ctx: &Context) -> FullOutput {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label(egui::RichText::new("视图 white").color(Color32::WHITE));
            ui.label(egui::RichText::new("dark").color(Color32::from_rgb(0x24, 0x24, 0x24)));
            ui.label(egui::RichText::new("faded").color(Color32::WHITE.gamma_multiply(0.5)));
            ui.label(egui::RichText::new("pale accent").color(Color32::from_rgb(0xC8, 0xE6, 0xEA)));
            ui.label(egui::RichText::new("teal").color(Color32::from_rgb(0x0F, 0x6C, 0x7A)));
        });
        out.textures_delta.clear();
        out
    }

    /// Issue #512: in the light theme, white letters (the title bar's tabs, a main button's
    /// words) are drawn twice, so they're as full as dark ones; dark, coloured and faded text
    /// once, as before. The dark theme's text is all drawn once: its curve is already for light
    /// letters.
    #[test]
    fn the_light_themes_light_text_is_drawn_fuller() {
        let ctx = Context::default();
        ctx.set_visuals(egui::Visuals::light());
        draw_light_text_fuller(&ctx);
        let found = drawn(&frame(&ctx));
        let times = |text: &str| found.iter().find(|(t, _)| t == text).map_or(0, |(_, n)| *n);
        assert_eq!(times("视图 white"), 2, "{found:?}");
        assert_eq!(times("pale accent"), 2);
        assert_eq!((times("dark"), times("faded"), times("teal")), (1, 1, 1));
        ctx.set_visuals(egui::Visuals::dark());
        let found = drawn(&frame(&ctx));
        assert!(found.iter().all(|(_, n)| *n == 1), "{found:?}");
    }

    /// Text with an emoji in it, drawn in its own colours, is drawn once: its edges would darken.
    #[test]
    fn text_with_a_colour_glyph_is_drawn_once() {
        let t = TextShape::new(egui::Pos2::ZERO, std::sync::Arc::new(galley_with_colour_glyph()), Color32::WHITE);
        assert!(!light(&t));
    }

    fn galley_with_colour_glyph() -> egui::Galley {
        let ctx = Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let g = ctx.fonts_mut(|f| f.layout_no_wrap("a".into(), egui::FontId::proportional(14.0), Color32::WHITE));
        let mut g = (*g).clone();
        if let Some(glyph) = g.rows.first_mut().and_then(|r| std::sync::Arc::make_mut(&mut r.row).glyphs.first_mut()) {
            glyph.is_color = true;
        }
        g
    }
}
