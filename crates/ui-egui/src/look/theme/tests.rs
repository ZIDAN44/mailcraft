use super::*;

/// Every place with solid scroll bars gets them through [`solid_scroll_bars`], which keeps
/// MailCraft's scrolling: egui's own style turned the stretch past the ends back on (#338).
#[test]
fn solid_scroll_bars_keep_the_scrolling() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if p.is_dir() && name != "tests" {
                walk(&p, out);
            } else if name.ends_with(".rs") && name != "tests.rs" && name != "theme.rs" {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    assert!(files.len() > 100, "the window's code found: {}", files.len());
    let mut set = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for (i, line) in text.lines().enumerate() {
            if line.contains(".scroll = ") && line.contains("ScrollStyle::") {
                set.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(set.is_empty(), "scroll styles set without theme::solid_scroll_bars:\n{}", set.join("\n"));
}

/// Text is drawn at whole pixels (a variable font's Semibold showed as its Regular when binned),
/// a shade fuller on the light theme.
#[test]
fn text_is_drawn_at_whole_pixels_and_full_on_light() {
    let ctx = egui::Context::default();
    apply(&ctx, &Tokens::light());
    let light = ctx.global_style().visuals.text_options;
    assert!(!light.subpixel_binning);
    assert_eq!(light.color_transfer_function, egui::epaint::FontColorTransferFunction::Gamma(TEXT_GAMMA));
    apply(&ctx, &Tokens::dark());
    let dark = ctx.global_style().visuals.text_options;
    assert!(!dark.subpixel_binning);
    assert_eq!(dark.color_transfer_function, egui::epaint::FontColorTransferFunction::DARK_MODE_DEFAULT);
}

/// A variable UI font's three faces share its file, each at its weight; static faces each have
/// their own; with no Semibold face, the interface's emphasis is drawn in Bold.
#[test]
fn the_interface_has_a_semibold() {
    let weight = |fonts: &FontDefinitions, name: &str| fonts.font_data.get(name).and_then(|d| d.tweak.coords.as_ref().first().map(|c| c.1));
    let first = |fonts: &FontDefinitions, family: &str| fonts.families.get(&FontFamily::Name(family.into())).and_then(|f| f.first().cloned());
    let variable = UiFont { regular: Some(vec![1]), weights: Some([400.0, 600.0, 700.0]), ..UiFont::default() };
    let fonts = font_definitions(&variable, Vec::new(), None);
    assert_eq!((weight(&fonts, "system"), weight(&fonts, "system-semibold"), weight(&fonts, "system-bold")), (Some(400.0), Some(600.0), Some(700.0)));
    assert_eq!(first(&fonts, "semibold").as_deref(), Some("system-semibold"));
    assert_eq!(first(&fonts, "bold").as_deref(), Some("system-bold"));
    let faces = UiFont { regular: Some(vec![1]), semibold: Some(vec![2]), bold: Some(vec![3]), ..UiFont::default() };
    let fonts = font_definitions(&faces, Vec::new(), None);
    assert_eq!(weight(&fonts, "system-semibold"), None, "a static face isn't varied");
    assert_eq!(first(&fonts, "semibold").as_deref(), Some("system-semibold"));
    let no_semibold = UiFont::faces(Some(vec![1]), Some(vec![3]));
    let fonts = font_definitions(&no_semibold, Vec::new(), None);
    assert_eq!(first(&fonts, "semibold").as_deref(), Some("system-bold"), "Bold stands in");
    assert_eq!(no_semibold.pair(), (Some(vec![1]), Some(vec![3])));
    let with_static_bold = UiFont { bold: Some(vec![9]), ..variable.clone() };
    assert_eq!(with_static_bold.pair(), (Some(vec![1]), Some(vec![9])), "pictures get the static Bold");
    assert_eq!(weight(&font_definitions(&with_static_bold, Vec::new(), None), "system-bold"), Some(700.0), "the window draws the variable one");
}

/// Arabic and Hebrew from a font of their own (the interface's hasn't them, as Windows 11's
/// Segoe UI Variable hasn't) are drawn from its Bold in the Semibold and Bold families, before
/// its Regular: they were drawn Regular among the bold Latin letters (a heading, an unread row,
/// a reply's labels). Latin letters keep the interface's faces, and plain text the Regular.
#[test]
fn arabic_and_hebrew_have_a_bold() {
    let variable = UiFont { regular: Some(vec![1]), weights: Some([400.0, 600.0, 700.0]), ..UiFont::default() };
    let rtl = RtlFont { regular: vec![5], bold: Some(vec![6]) };
    let fonts = font_definitions(&variable, Vec::new(), Some(rtl));
    let list = |family: FontFamily| fonts.families.get(&family).cloned().unwrap_or_default();
    let at = |list: &[String], name: &str| list.iter().position(|n| n == name);
    for (family, first) in [("bold", "system-bold"), ("semibold", "system-semibold")] {
        let l = list(FontFamily::Name(family.into()));
        assert_eq!(l.first().map(String::as_str), Some(first), "{l:?}");
        assert!(at(&l, "rtl-bold").is_some_and(|b| at(&l, "rtl").is_some_and(|r| b + 1 == r)), "{family}: {l:?}");
    }
    assert_eq!(at(&list(FontFamily::Proportional), "rtl-bold"), None, "plain text is Regular");
    assert_eq!(fonts.font_data.get("rtl-bold").map(|d| (*d.font).as_ref().to_vec()), Some(vec![6]));
    // A font with no Bold: as before, its Regular.
    let fonts = font_definitions(&variable, Vec::new(), Some(RtlFont { regular: vec![5], bold: None }));
    assert!(!fonts.font_data.contains_key("rtl-bold") && fonts.families.values().all(|l| !l.iter().any(|n| n == "rtl-bold")));
}

/// A scroll area with more than it shows draws its bar's handle while the pointer is away
/// from it: something says there's more.
#[test]
fn a_scroll_bar_shows_with_the_pointer_elsewhere() {
    let ctx = egui::Context::default();
    apply(&ctx, &Tokens::light());
    let handles = |ctx: &egui::Context| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).max_height(200.0).show(ui, |ui| {
                for i in 0..40 {
                    ui.label(format!("row {i}"));
                }
            });
        });
        out.textures_delta.clear();
        // Filled shapes along the area's right edge, not transparent: the handle.
        out.shapes
            .iter()
            .filter(|c| match &c.shape {
                egui::Shape::Rect(r) => r.rect.min.x > 380.0 && r.fill.a() > 0,
                _ => false,
            })
            .count()
    };
    // A few passes: egui eases the bar in.
    let mut shown = 0;
    for _ in 0..30 {
        shown = handles(&ctx);
    }
    assert!(shown > 0, "no scroll bar drawn");
}

/// Audit S7: at rest the bar is quieter than under the pointer (at full strength always, it
/// was the darkest line on screen).
#[test]
fn a_scroll_bar_at_rest_is_quiet() {
    let ctx = egui::Context::default();
    apply(&ctx, &Tokens::light());
    let scroll = ctx.global_style().spacing.scroll;
    assert!(scroll.dormant_handle_opacity > 0.0 && scroll.dormant_handle_opacity < scroll.active_handle_opacity * 0.5, "{scroll:?}");
}

/// Chinese, Japanese and Korean fallbacks sit on the main font's line; the others (Arabic and
/// Hebrew, symbols) stay centred on it.
#[test]
fn chinese_japanese_and_korean_sit_on_the_line() {
    use egui::epaint::text::FallbackAlign::{Baseline, Center};
    let fonts = font_definitions(&UiFont::default(), vec![(vec![0], 0), (vec![0], 2)], Some(RtlFont { regular: vec![0], bold: None }));
    let align = |name: &str| fonts.font_data.get(name).map(|d| d.tweak.fallback_align);
    assert_eq!((align("cjk-0"), align("cjk-1")), (Some(Baseline), Some(Baseline)));
    assert_eq!(align("rtl"), Some(Center));
    for (i, f) in crate::craft_fonts::fallbacks().enumerate() {
        let cjk = f.scripts.iter().any(|s| ["Jpan", "Hans", "Hang", "Kore"].contains(s));
        assert_eq!(align(&format!("craft-{i}")), Some(if cjk { Baseline } else { Center }), "{}", f.family);
    }
}

/// Issue #423: the computer's colour emoji font is drawn ahead of egui's black-and-white emoji,
/// in every family that has those (the emphasis ones too), and after the interface's own font, so
/// what that has stays its own.
#[test]
fn colour_emoji_come_before_egui_s_own() {
    let regular = Some(vec![0]);
    let mut fonts = font_definitions(&UiFont { regular, ..UiFont::default() }, Vec::new(), None);
    emoji_first(&mut fonts, FontData::from_owned(vec![1]));
    assert!(fonts.font_data.contains_key(EMOJI));
    let mut with = 0;
    for (family, list) in &fonts.families {
        let at = |name: &str| list.iter().position(|n| n == name);
        let Some(mono) = at("NotoEmoji-Regular") else { continue };
        with += 1;
        let colour = at(EMOJI).unwrap_or_else(|| panic!("{family:?}: {list:?}"));
        assert_eq!(colour + 1, mono, "{family:?}: right before egui's: {list:?}");
        if let Some(main) = at("system") {
            assert!(main < colour, "{family:?}: after the interface's font: {list:?}");
        }
        assert_eq!(list.iter().filter(|n| *n == EMOJI).count(), 1, "{family:?}");
    }
    assert!(with >= 4, "proportional, monospace, semibold and bold: {with}");
}

/// Issue #41: a pale tint on a pale page is still a box (a newsletter's light yellow blocks
/// on light grey, as Outlook shows them); the page's own colour, or one a shade off it, isn't.
#[test]
fn a_pale_tint_is_a_box() {
    let t = Tokens::light();
    let grey = [0xf2, 0xf2, 0xf2];
    assert_eq!(box_color(Some([0xff, 0xf8, 0xcc]), grey, &t), Some([0xff, 0xf8, 0xcc]));
    assert_eq!(box_color(Some([0xcc, 0xe8, 0xff]), grey, &t), Some([0xcc, 0xe8, 0xff]));
    assert_eq!(box_color(Some(grey), grey, &t), None);
    assert_eq!(box_color(Some([0xf4, 0xf4, 0xf4]), grey, &t), None);
    assert_eq!(box_color(Some([0xff, 0xff, 0xff]), [0xff, 0xff, 0xff], &t), None);
}

/// Issue #227: on the dark page a pale tint behind text stays (Jira's pink and green change
/// marks were dropped with the grey boxes, the old and new values read as one), as a light
/// blue badge did, each a dark shade of its own hue (#419: kept pale, they glared); grey and white
/// ones behind words still go.
#[test]
fn a_pale_tint_stays_on_the_dark_page() {
    let t = Tokens::dark();
    let page = surface_rgb(&t);
    let tints = [[0xff, 0xe6, 0xe6], [0xd6, 0xfb, 0xdc], [0xaa, 0xd5, 0xff], [0xff, 0xf8, 0xcc], [0xea, 0xf2, 0xfa]];
    let mut shades: Vec<[u8; 3]> = Vec::new();
    for tint in tints {
        let shade = box_color(Some(tint), page, &t).unwrap_or_else(|| panic!("{tint:x?} stays"));
        assert_eq!(highlight_color(Some(tint), page, &t), Some(shade));
        assert!(luminance(shade) < 0.1, "dark: {tint:x?} is {shade:x?}");
        let order = |c: [u8; 3]| (c[0].cmp(&c[1]), c[1].cmp(&c[2]), c[0].cmp(&c[2]));
        assert_eq!(order(shade), order(tint), "its own hue: {tint:x?} is {shade:x?}");
        assert!(shades.iter().all(|s| s.iter().zip(shade).any(|(a, b)| a.abs_diff(b) >= 10)), "told from the others: {shades:x?} {shade:x?}");
        assert!(contrast(rgb(t.text), shade) >= 6.0 && told_apart(shade, page), "{shade:x?}");
        assert_eq!(box_color(Some(tint), shade, &t), None, "a cell in a table of its colour");
        shades.push(shade);
    }
    // A colour meant to be seen stays as it is: a brand's band, a button, a yellow highlight.
    for strong in [[0x2e, 0x75, 0xb6], [0xff, 0x99, 0x00], [0xff, 0xff, 0x00], [0xff, 0xe2, 0x5c], [0x1a, 0x1a, 0x40]] {
        assert_eq!(box_color(Some(strong), page, &t), Some(strong), "{strong:x?}");
    }
    for grey in [[0xff, 0xff, 0xff], [0xf4, 0xf4, 0xf4], [0xf2, 0xf2, 0xf2], [0xe8, 0xe8, 0xe8], [0xf7, 0xf7, 0xf5], [0xfa, 0xfa, 0xff]] {
        assert_eq!(highlight_color(Some(grey), page, &t), None, "{grey:x?}");
    }
    // The text on a tint kept: light, to read on it.
    let (text, bg) = mail_colors(None, Some([0xff, 0xe6, 0xe6]), &t, Color32::WHITE);
    assert_eq!((text, bg), (Color32::WHITE, Some(color(shades[0]))));
}

/// Issue #419: a message's grey and white boxes in the dark theme. White is the pane's colour (not
/// drawn on it, drawn as a card on a tinted page), a grey a little lighter than the pane.
#[test]
fn grey_and_white_boxes_are_the_dark_pages() {
    let t = Tokens::dark();
    let page = surface_rgb(&t);
    let white = [0xff, 0xff, 0xff];
    assert_eq!(box_color(Some(white), page, &t), None);
    let band = box_color(Some([0xea, 0xf2, 0xfa]), page, &t).unwrap();
    assert_eq!(box_color(Some(white), band, &t), Some(page), "a card on a tinted page");
    let mut last = luminance(page);
    for grey in [[0xee, 0xee, 0xee], [0xdd, 0xdd, 0xdd], [0xbb, 0xbb, 0xbb]] {
        let b = box_color(Some(grey), page, &t).unwrap_or_else(|| panic!("{grey:x?} shows"));
        assert!(luminance(b) > last && contrast(rgb(t.text), b) >= 4.5, "{grey:x?} is {b:x?}");
        last = luminance(b);
    }
}

/// Issue #419: whatever box a message's text is in, and whatever colour either has, the text
/// reads, light theme and dark: every pairing of two channels' worth of colours, nested one box in
/// another. (A test of the pairs thought of had let white text on pale blue by.)
#[test]
fn a_messages_text_reads_in_every_box() {
    let steps = [0u8, 0x33, 0x66, 0x99, 0xcc, 0xea, 0xff];
    let mut all: Vec<[u8; 3]> = Vec::new();
    for r in steps {
        for g in steps {
            all.extend(steps.map(|b| [r, g, b]));
        }
    }
    for t in [Tokens::dark(), Tokens::light()] {
        let pane = surface_rgb(&t);
        for outer in [None, Some([0xea, 0xf2, 0xfa]), Some([0xf4, 0xf4, 0xf4]), Some([0x2e, 0x75, 0xb6]), Some([0xff, 0xff, 0xff])] {
            let around = box_color(outer, pane, &t).unwrap_or(pane);
            for cell in &all {
                let on = box_color(Some(*cell), around, &t).unwrap_or(around);
                for fg in
                    [None, Some([0, 0, 0]), Some([0x33, 0x33, 0x33]), Some([0x80, 0x80, 0x80]), Some([0xff, 0xff, 0xff]), Some([0x00, 0x40, 0x85])]
                {
                    let (text, _) = mail_colors_on(fg, None, on, &t, t.text);
                    assert!(contrast(rgb(text), on) >= 3.0, "dark {}: {fg:x?} in {cell:x?} in {outer:x?}: {text:?} on {on:x?}", t.dark);
                }
            }
        }
    }
}

/// Issue #419: text with no colour of its own reads on the coloured cell it's in: on a form's pale
/// blue bands the dark theme's white text was all but unseen. On the page itself it's the theme's.
#[test]
fn text_with_no_colour_reads_on_a_coloured_cell() {
    for t in [Tokens::dark(), Tokens::light()] {
        for cell in [[0xea, 0xf2, 0xfa], [0xff, 0xf8, 0xcc], [0x2e, 0x75, 0xb6], [0x1a, 0x1a, 0x40], [0x80, 0x80, 0x40]] {
            let (text, _) = mail_colors_on(None, None, cell, &t, t.text);
            assert!(contrast(rgb(text), cell) >= 3.0, "dark {}: {text:?} on {cell:x?}", t.dark);
        }
        assert_eq!(mail_colors_on(None, None, surface_rgb(&t), &t, t.text).0, t.text);
    }
}

/// Every theme a user can pick (issue #8): light and dark, MailCraft's teal, each named
/// accent and colours chosen freely (the hardest: white, black, yellow, pure green, grey),
/// with the top bar coloured and plain.
fn every_theme() -> Vec<(String, Tokens)> {
    let mut accents: Vec<(String, Option<[u8; 3]>)> = vec![("teal".into(), None)];
    accents.extend(mailcraft_engine::ACCENTS.iter().map(|(n, _)| (n.to_string(), mailcraft_engine::accent_rgb(n))));
    for hex in ["#ffffff", "#000000", "#ffff00", "#00ff00", "#808080", "#ff00ff", "#0000ff", "#7fffd4"] {
        accents.push((hex.into(), mailcraft_engine::accent_rgb(hex)));
    }
    let mut out = Vec::new();
    for dark in [false, true] {
        for (name, a) in &accents {
            for plain in [false, true] {
                let which = format!("{} {name}{}", if dark { "dark" } else { "light" }, if plain { " plain bar" } else { "" });
                out.push((which, Tokens::themed(dark, *a, plain)));
            }
        }
    }
    out
}

/// MailCraft's own teal is the theme it always had, and its dark top bar is now deep enough
/// for white on it.
#[test]
fn the_default_accent_is_the_theme_as_it_was() {
    for dark in [false, true] {
        let (t, was) = (Tokens::themed(dark, None, false), Tokens::for_dark(dark));
        assert_eq!(t, was);
        assert!(contrast(rgb(t.on_bar), rgb(t.bar)) >= 4.5, "{dark}: {}", contrast(rgb(t.on_bar), rgb(t.bar)));
    }
}

/// Issue #8: the panes, the chrome around them and the lines between them told apart, in both
/// themes, and text that reads on every pane (WCAG: 4.5 for text, 3 for the faintest notes).
#[test]
fn panes_borders_and_text_stand_apart() {
    for (which, t) in every_theme() {
        let c = |a: Color32, b: Color32| contrast(rgb(a), rgb(b));
        assert!(c(t.border, t.surface) >= 1.4, "{which}: border on a pane {}", c(t.border, t.surface));
        assert!(c(t.border, t.chrome) >= 1.3, "{which}: border on the chrome {}", c(t.border, t.chrome));
        if t.dark {
            assert!(c(t.surface, t.chrome) >= 1.15, "dark: a pane against the folder pane {}", c(t.surface, t.chrome));
        }
        for under in [t.surface, t.chrome, t.bg] {
            assert!(c(t.text, under) >= 7.0, "{which}: text {}", c(t.text, under));
            assert!(c(t.dim, under) >= 4.5, "{which}: dim text {}", c(t.dim, under));
            assert!(c(t.faint, under) >= 3.0, "{which}: faint text {}", c(t.faint, under));
        }
        // Issue #45: the label the ribbon's buttons give a command that can't be used now
        // reads on the ribbon and the panes, and is still told apart from one that can; the
        // classic ribbon's group captions read too.
        let (on, off) = (crate::widgets::command_label(&t, true), crate::widgets::command_label(&t, false));
        for under in [t.surface, t.chrome] {
            assert!(c(off, under) >= 4.5, "{which}: a disabled label {}", c(off, under));
            assert!(c(on, under) >= 2.0 * c(off, under), "{which}: as strong as an enabled one");
            let caption = crate::widgets::group_caption(&t);
            assert!(c(caption, under) >= 4.5, "{which}: a group's caption {}", c(caption, under));
        }
    }
}

/// The app colour and the status colours where they're drawn (gridcraft's contrast test
/// taught this: its dark danger red and a selected heading fell short). Text on the New
/// mail button and in links, unread times and selected rows reads (4.5); icons, flags and
/// marks stand out (3).
#[test]
fn accent_and_status_colours_stand_out() {
    for (which, t) in every_theme() {
        let c = |a: Color32, b: Color32| contrast(rgb(a), rgb(b));
        let mut short = Vec::new();
        let mut need = |what: &str, a: Color32, b: Color32, min: f32| {
            if c(a, b) < min {
                short.push(format!("{what} {:.2} < {min}", c(a, b)));
            }
        };
        need("on_accent on accent", t.on_accent, t.accent, 4.5);
        need("on_bar on bar", t.on_bar, t.bar, 4.5);
        for (name, under) in [("surface", t.surface), ("chrome", t.chrome), ("bg", t.bg)] {
            // Text in the app colour is drawn on the panes, not on the window behind them.
            if name != "bg" {
                need(&format!("accent text on {name}"), t.accent, under, 4.5);
            }
            for (s, col) in [("danger", t.danger), ("flag", t.flag), ("ok", t.ok), ("warn", t.warn)] {
                need(&format!("{s} on {name}"), col, under, 3.0);
            }
        }
        for (name, under) in [("accent_soft", t.accent_soft), ("hover", t.hover), ("hover_row", t.hover_row)] {
            need(&format!("text on {name}"), t.text, under, 7.0);
            need(&format!("dim on {name}"), t.dim, under, 4.5);
            need(&format!("accent on {name}"), t.accent, under, 3.0);
        }
        assert!(short.is_empty(), "{which}: {}", short.join("; "));
    }
}

/// Issue #337: a calendar's colour from its server can be any, a pale yellow on the light pane
/// or a navy on the dark one, and was to be drawn as it came. It stands out from the pane (3:1)
/// in both themes, a colour that does already kept as it is; the tick in its box reads on it.
#[test]
fn a_servers_calendar_colour_stands_out_in_both_themes() {
    let said = [[0xFF, 0xFF, 0x00], [0xFF, 0xFF, 0xFF], [0, 0, 0], [0x00, 0x00, 0x40], [0xFF, 0x29, 0x68], [0x00, 0x82, 0xC9], [0x25, 0x28, 0x2C]];
    for dark in [false, true] {
        let t = Tokens::for_dark(dark);
        for c in said {
            let shown = rgb(standing_out(color(c), t.surface));
            assert!(contrast(shown, rgb(t.surface)) >= 3.0, "{dark} {c:?}: {shown:?}");
            let ink = rgb(ink_on(color(shown)));
            assert!(contrast(ink, shown) >= 3.0, "{dark} {c:?}: {ink:?} on {shown:?}");
        }
    }
    // Nextcloud's blue stands out on the light pane as it is.
    assert_eq!(rgb(standing_out(color([0x00, 0x82, 0xC9]), Tokens::for_dark(false).surface)), [0x00, 0x82, 0xC9]);
}
