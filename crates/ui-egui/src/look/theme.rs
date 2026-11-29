//! Design tokens (light and dark) and the egui style.

use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};

/// MailCraft's app colour: a deep teal, distinct from the other Craft apps.
pub const APP_COLOR: Color32 = Color32::from_rgb(0x0E, 0x7C, 0x86);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    /// Window background (behind the panes).
    pub bg: Color32,
    /// Panes: message list, reading pane.
    pub surface: Color32,
    /// The folder pane and toolbar.
    pub chrome: Color32,
    pub border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    /// Text on an accent fill.
    pub on_accent: Color32,
    /// Selection background.
    pub accent_soft: Color32,
    /// Buttons under the pointer.
    pub hover: Color32,
    /// Rows under the pointer (folders, messages, people, attachment chips): a tint of the app
    /// colour, lighter than the selection.
    pub hover_row: Color32,
    pub danger: Color32,
    pub flag: Color32,
    pub ok: Color32,
    pub warn: Color32,
    /// The top bar (search, sync, settings) and what's drawn on it (issue #8): a deep shade of
    /// the accent colour with white, or the chrome's colours when it's plain.
    pub bar: Color32,
    pub on_bar: Color32,
}

/// The light theme's, which the window starts with.
impl Default for Tokens {
    fn default() -> Tokens {
        Tokens::light()
    }
}

impl Tokens {
    /// The tokens the window was last drawn with ([`apply`]), for what's drawn without them in
    /// hand; the light or dark theme's own before that.
    pub fn of(ui: &egui::Ui) -> Tokens {
        let kept: Option<Tokens> = ui.data(|d| d.get_temp(tokens_id()));
        kept.unwrap_or_else(|| if ui.visuals().dark_mode { Tokens::dark() } else { Tokens::light() })
    }

    pub fn light() -> Tokens {
        Tokens {
            dark: false,
            bg: Color32::from_rgb(0xF3, 0xF4, 0xF6),
            surface: Color32::WHITE,
            chrome: Color32::from_rgb(0xF7, 0xF8, 0xFA),
            border: Color32::from_rgb(0xD5, 0xD9, 0xDF),
            text: Color32::from_rgb(0x1F, 0x23, 0x28),
            dim: Color32::from_rgb(0x5B, 0x63, 0x6E),
            faint: Color32::from_rgb(0x84, 0x8B, 0x95),
            accent: APP_COLOR,
            on_accent: Color32::WHITE,
            accent_soft: Color32::from_rgb(0xD2, 0xEB, 0xEE),
            hover: Color32::from_rgb(0xE8, 0xEB, 0xEE),
            hover_row: Color32::from_rgb(0xE8, 0xF5, 0xF6),
            danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
            flag: Color32::from_rgb(0xC5, 0x3B, 0x2F),
            ok: Color32::from_rgb(0x1E, 0x8E, 0x3E),
            warn: Color32::from_rgb(0xB2, 0x6B, 0x00),
            bar: APP_COLOR,
            on_bar: Color32::WHITE,
        }
    }

    pub fn dark() -> Tokens {
        Tokens {
            dark: true,
            // Panes, chrome and the lines between them told apart (issue #8): the panes a step
            // lighter than the folder pane and ribbon, the borders plain to see.
            bg: Color32::from_rgb(0x12, 0x13, 0x16),
            surface: Color32::from_rgb(0x25, 0x28, 0x2C),
            chrome: Color32::from_rgb(0x19, 0x1A, 0x1D),
            border: Color32::from_rgb(0x4A, 0x4F, 0x57),
            text: Color32::from_rgb(0xE8, 0xEA, 0xED),
            dim: Color32::from_rgb(0xA9, 0xAF, 0xB7),
            faint: Color32::from_rgb(0x7C, 0x83, 0x8C),
            accent: Color32::from_rgb(0x3F, 0xB8, 0xC4),
            on_accent: Color32::from_rgb(0x0B, 0x1E, 0x21),
            accent_soft: Color32::from_rgb(0x1D, 0x3B, 0x40),
            hover: Color32::from_rgb(0x36, 0x3A, 0x41),
            hover_row: Color32::from_rgb(0x27, 0x33, 0x36),
            danger: Color32::from_rgb(0xF0, 0x6A, 0x5C),
            flag: Color32::from_rgb(0xF0, 0x6A, 0x5C),
            ok: Color32::from_rgb(0x5C, 0xC9, 0x7B),
            warn: Color32::from_rgb(0xE8, 0xA8, 0x3C),
            // The light accent with white on it read 2.3:1 (issue #8): a deep teal instead.
            bar: Color32::from_rgb(0x0B, 0x5F, 0x67),
            on_bar: Color32::WHITE,
        }
    }

    pub fn for_dark(dark: bool) -> Tokens {
        if dark { Tokens::dark() } else { Tokens::light() }
    }

    /// The tokens for a theme with an accent colour of the user's (issue #8: `None` for
    /// MailCraft's teal) and the top bar coloured or plain. Any colour is made to read: the
    /// accent is darkened (light) or lightened (dark) until text in it reads on the panes, and
    /// the selection and hover tints are made from it light enough for text on them.
    pub fn themed(dark: bool, accent: Option<[u8; 3]>, plain_bar: bool) -> Tokens {
        let mut t = Tokens::for_dark(dark);
        if let Some(base) = accent {
            let panes = [rgb(t.surface), rgb(t.chrome), rgb(t.bg)];
            let towards = if dark { [255, 255, 255] } else { [0, 0, 0] };
            let mut a = base;
            for _ in 0..40 {
                if panes.iter().all(|p| contrast(a, *p) >= 4.6) {
                    break;
                }
                a = mix(a, towards, 0.06);
            }
            t.accent = color(a);
            // White on it, or a dark shade of it where white doesn't read (a light accent).
            let dark_text = mix(a, [0, 0, 0], 0.86);
            t.on_accent = if contrast([255, 255, 255], a) >= 4.5 { Color32::WHITE } else { color(dark_text) };
            if contrast(rgb(t.on_accent), a) < 4.5 {
                t.on_accent = if contrast([0, 0, 0], a) > contrast([255, 255, 255], a) { Color32::BLACK } else { Color32::WHITE };
            }
            // The tints: as much of the accent as still leaves text, dim text and the accent
            // itself reading on them.
            let surface = rgb(t.surface);
            let tint = |start: f32, step: f32| {
                let mut share = start;
                loop {
                    let c = mix(surface, a, share);
                    let ok = contrast(rgb(t.text), c) >= 7.2 && contrast(rgb(t.dim), c) >= 4.6 && contrast(a, c) >= 3.1;
                    if ok || share <= 0.02 {
                        return color(c);
                    }
                    share -= step;
                }
            };
            t.accent_soft = tint(if dark { 0.24 } else { 0.18 }, 0.02);
            t.hover_row = tint(if dark { 0.10 } else { 0.08 }, 0.01);
            // The bar: the accent made deep enough for white.
            let mut b = base;
            for _ in 0..40 {
                if contrast([255, 255, 255], b) >= 5.0 {
                    break;
                }
                b = mix(b, [0, 0, 0], 0.06);
            }
            if dark {
                b = mix(b, [0, 0, 0], 0.2);
            }
            t.bar = color(b);
        }
        if plain_bar {
            t.bar = t.chrome;
            t.on_bar = t.text;
        }
        t
    }
}

/// `a` moved `share` (0…1) of the way to `b`.
fn mix(a: [u8; 3], b: [u8; 3], share: f32) -> [u8; 3] {
    let s = share.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * s).round().clamp(0.0, 255.0) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

fn color(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Avatar colours, picked by a hash of the address so a sender always gets the same one.
pub fn avatar_color(key: &str, dark: bool) -> Color32 {
    const LIGHT: [Color32; 10] = [
        Color32::from_rgb(0x0E, 0x7C, 0x86),
        Color32::from_rgb(0x8E, 0x44, 0xAD),
        Color32::from_rgb(0xC0, 0x56, 0x2B),
        Color32::from_rgb(0x2E, 0x7D, 0x32),
        Color32::from_rgb(0x34, 0x5E, 0xC9),
        Color32::from_rgb(0xAD, 0x1F, 0x5C),
        Color32::from_rgb(0x6D, 0x6A, 0x12),
        Color32::from_rgb(0x00, 0x7A, 0x5E),
        Color32::from_rgb(0x7B, 0x4F, 0x2C),
        Color32::from_rgb(0x52, 0x5C, 0xB8),
    ];
    let mut h: u32 = 2_166_136_261;
    for b in key.to_lowercase().bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    let c = LIGHT.get((h % 10) as usize).copied().unwrap_or(APP_COLOR);
    if dark { c.gamma_multiply(1.25) } else { c }
}

/// Account marker colours (the account's `color` index).
pub fn account_color(i: u8) -> Color32 {
    const C: [Color32; 8] = [
        Color32::from_rgb(0x0E, 0x7C, 0x86),
        Color32::from_rgb(0xC0, 0x56, 0x2B),
        Color32::from_rgb(0x8E, 0x44, 0xAD),
        Color32::from_rgb(0x2E, 0x7D, 0x32),
        Color32::from_rgb(0x34, 0x5E, 0xC9),
        Color32::from_rgb(0xAD, 0x1F, 0x5C),
        Color32::from_rgb(0x6D, 0x6A, 0x12),
        Color32::from_rgb(0x52, 0x5C, 0xB8),
    ];
    C.get(usize::from(i) % C.len()).copied().unwrap_or(APP_COLOR)
}

/// Category colours (the category's `color` index).
pub fn category_color(i: u8, dark: bool) -> Color32 {
    const C: [Color32; 8] = [
        Color32::from_rgb(0xD1, 0x34, 0x38),
        Color32::from_rgb(0xE0, 0x7A, 0x1F),
        Color32::from_rgb(0x2E, 0x8B, 0x57),
        Color32::from_rgb(0x2F, 0x6D, 0xD4),
        Color32::from_rgb(0x8A, 0x4F, 0xC7),
        Color32::from_rgb(0xC9, 0xA2, 0x00),
        Color32::from_rgb(0x1C, 0x95, 0x9F),
        Color32::from_rgb(0xB0, 0x4A, 0x8C),
    ];
    let c = C.get(usize::from(i) % C.len()).copied().unwrap_or(APP_COLOR);
    if dark { c.gamma_multiply(1.15) } else { c }
}

fn tokens_id() -> egui::Id {
    egui::Id::unique("theme-tokens")
}

/// Apply the tokens to egui's style.
pub fn apply(ctx: &egui::Context, t: &Tokens) {
    ctx.data_mut(|d| d.insert_temp(tokens_id(), *t));
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.surface;
    v.window_fill = t.surface;
    // Text boxes: a touch darker than the pane, so fields read as fields.
    v.extreme_bg_color = if t.dark { Color32::from_rgb(0x1A, 0x1C, 0x1F) } else { Color32::WHITE };
    v.faint_bg_color = t.chrome;
    // Windows, menus and lists that open over the window: a firm edge and a soft shadow, so
    // they stand off what's under them (issue #8).
    v.window_stroke = Stroke::new(1.0, if t.dark { Color32::from_rgb(0x5A, 0x60, 0x69) } else { Color32::from_rgb(0xBF, 0xC5, 0xCD) });
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 110 } else { 38 }) };
    v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.dark { 120 } else { 45 }) };
    v.selection.bg_fill = t.accent.gamma_multiply(if t.dark { 0.55 } else { 0.35 });
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.hyperlink_color = t.accent;
    // Text in the theme's colour through each widget state, not forced on all of it: forced, it
    // took links' colour too, and a link read as plain text ("Subscribe to a calendar…").
    v.override_text_color = None;
    // Two corners: a control's, and a surface's (a window, a menu).
    let r = CornerRadius::same(crate::sizes::CONTROL_RADIUS);
    v.window_corner_radius = CornerRadius::same(crate::sizes::SURFACE_RADIUS);
    v.menu_corner_radius = CornerRadius::same(crate::sizes::SURFACE_RADIUS);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = if t.dark { Color32::from_rgb(0x2C, 0x2F, 0x34) } else { Color32::from_rgb(0xF1, 0xF3, 0xF5) };
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    // A hairline so text boxes and drop-downs read as fields on any background.
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, if t.dark { Color32::from_rgb(0x55, 0x5A, 0x63) } else { Color32::from_rgb(0xC6, 0xCC, 0xD3) });
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.active.weak_bg_fill = t.accent_soft;
    v.widgets.active.bg_fill = t.accent_soft;
    v.widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.open.weak_bg_fill = t.accent_soft;
    v.widgets.open.fg_stroke = Stroke::new(1.0, t.text);
    // Text: each letter drawn at a whole pixel, not at a quarter of one (egui's subpixel binning,
    // "somewhat blurrier" in its own words): with it, a variable font's Semibold came out as its
    // Regular, so an unread sender looked like a read one (Segoe UI Variable, compared on screen).
    // On the light theme the letters a shade fuller (gamma 0.85), as native text is next to
    // egui's own (Windows' ClearType contrast); the dark theme's own curve already is.
    v.text_options.subpixel_binning = false;
    if !t.dark {
        v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(TEXT_GAMMA);
    }
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        // The panes' and menus' controls (a dialog's are taller: [`crate::sizes::CONTROL_H`]).
        s.spacing.interact_size.y = crate::sizes::PANE_CONTROL_H;
        s.spacing.menu_margin = egui::Margin::same(6);
        // Scrolling stops at the first and last line, as in Outlook: no stretching past them. On a
        // Mac a mouse that scrolls smoothly counts as a trackpad, and what it pulled past the top
        // or end of a pane stayed there, a third of the pane blank, while the pointer rested (#150).
        s.spacing.scroll.kinetic.rubber_band = false;
        // A list or a pane with more to scroll to shows a thin bar at its edge while the pointer is
        // elsewhere too (egui's showed nothing until the pointer came over it, so nothing said there
        // was more); it widens under the pointer, as before. Its line has room of its own beside
        // what scrolls, so it isn't drawn over what's at the edge (a folder's unread count).
        // Quieter while the pointer is away (always at full strength, it was the darkest line on
        // screen), still there to say there's more.
        s.spacing.scroll.dormant_handle_opacity = s.spacing.scroll.active_handle_opacity * 0.4;
        s.spacing.scroll.floating_allocated_width = BAR_ROOM;
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
    });
}

/// How full the light theme's letters are drawn ([`apply`]): coverage to this power.
pub(crate) const TEXT_GAMMA: f32 = 0.85;

/// The room a scroll area keeps beside what it scrolls for its bar's thin line, when it has more
/// to scroll to.
pub(crate) const BAR_ROOM: f32 = 6.0;

/// Quiet text on the ribbon that's still read as text (WCAG's 4.5:1 on the panes and the ribbon):
/// the label of a command that can't be used now (no message selected), told apart from one that
/// can, and the classic ribbon's group captions. The faint grey they had was 3.2:1 on the light
/// ribbon, and a tester read it as faint and shaky (issue #45). A disabled command's icon stays
/// faint, as an icon needs less.
pub fn quiet_text(t: &Tokens) -> Color32 {
    if t.dark { Color32::from_rgb(0x8F, 0x96, 0x9F) } else { Color32::from_rgb(0x6B, 0x72, 0x7C) }
}

/// WCAG relative luminance of an sRGB colour.
fn luminance(c: [u8; 3]) -> f32 {
    let ch = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// Whether a colour is a grey (white and black among them): its channels close together. A pale
/// tint's are apart however light it is (issue #227: measured against its lightest channel, pale
/// pink and green scored as grey as #f4f4f4).
fn greyish(c: [u8; 3]) -> bool {
    let (hi, lo) = (c.iter().max().copied().unwrap_or(0), c.iter().min().copied().unwrap_or(0));
    hi - lo < 12
}

/// The colours to draw a message's text with: the sender's text colour and highlight when they
/// read well on this theme, else adjusted. Grey or white boxes behind text are dropped in dark
/// mode (the page is dark), real highlights kept with dark or light text as fits.
pub fn mail_colors(fg: Option<[u8; 3]>, bg: Option<[u8; 3]>, t: &Tokens, default: Color32) -> (Color32, Option<Color32>) {
    mail_colors_on(fg, bg, rgb(t.surface), t, default)
}

/// The page colour messages are drawn on.
pub fn surface_rgb(t: &Tokens) -> [u8; 3] {
    rgb(t.surface)
}

/// A box's colour (a highlight, a table cell's background) on `page`, when it's kept: one too
/// close to the page to see goes (a report's light grey stripes, #f0f0f0 on white, stay), and grey
/// or white ones go in dark mode (the page is dark).
pub fn box_color(bg: Option<[u8; 3]>, page: [u8; 3], t: &Tokens) -> Option<[u8; 3]> {
    // Kept when it can be told from the page: a pale tint (a newsletter's light yellow blocks on
    // its light grey, issue #41) reads as a box though its contrast with the page is slight.
    let apart = |b: [u8; 3]| b.iter().zip(page).map(|(x, y)| x.abs_diff(y)).max().unwrap_or(0) >= 12;
    bg.filter(|b| (contrast(*b, page) > 1.06 || apart(*b)) && !(t.dark && luminance(*b) > 0.35 && greyish(*b)))
}

/// [`mail_colors`] for text on `page` (a coloured table cell's background).
pub fn mail_colors_on(fg: Option<[u8; 3]>, bg: Option<[u8; 3]>, page: [u8; 3], t: &Tokens, default: Color32) -> (Color32, Option<Color32>) {
    let bg = box_color(bg, page, t);
    let under = bg.unwrap_or(page);
    let fg = match fg {
        Some(c) if contrast(c, under) >= 3.0 => Some(c),
        // Too close to what's under it: a lighter or darker version of the same hue, if that reads.
        Some(c) => {
            let towards = if luminance(under) < 0.3 { 255.0 } else { 0.0 };
            let mix = |v: u8| (f32::from(v) * 0.45 + towards * 0.55) as u8;
            let m = [mix(c[0]), mix(c[1]), mix(c[2])];
            (contrast(m, under) >= 3.0).then_some(m)
        }
        None => None,
    };
    let text = match (fg, bg) {
        (Some(c), _) => Color32::from_rgb(c[0], c[1], c[2]),
        // A highlight without its own text colour: black or white, whichever reads.
        (None, Some(b)) => {
            if contrast([0, 0, 0], b) >= contrast([255, 255, 255], b) {
                Color32::BLACK
            } else {
                Color32::WHITE
            }
        }
        (None, None) => default,
    };
    (text, bg.map(|b| Color32::from_rgb(b[0], b[1], b[2])))
}

/// Use an installed system UI font when the app found one (never bundled: see AGENTS.md).
pub fn install_fonts(ctx: &egui::Context, font: &UiFont) {
    install_fonts_with(ctx, font, Vec::new(), None);
}

/// The interface's font, from the computer: its Regular, Semibold and Bold faces, or one variable
/// font drawn at each of those weights. Semibold is the interface's emphasis (an unread sender, a
/// heading, a selected tab), as Windows' and Apple's guidelines have it; Bold is for what a message
/// or its writer makes bold. Without a Semibold face, emphasis is drawn in Bold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiFont {
    pub regular: Option<Vec<u8>>,
    pub semibold: Option<Vec<u8>>,
    pub bold: Option<Vec<u8>>,
    /// `regular` is a variable font, drawn for each face at these weights (its `wght` axis):
    /// Regular, Semibold and Bold. `semibold` is then unused, and `bold` is a static Bold face for
    /// what draws with the font without its weights (pictures of PDF pages).
    pub weights: Option<[f32; 3]>,
    /// The optical size its letters are drawn for (`opsz`), where the font has the axis and its
    /// default is meant for larger text than the interface's.
    pub opsz: Option<f32>,
}

impl UiFont {
    /// A Regular and a Bold face, as files are (a Semibold drawn as Bold).
    pub fn faces(regular: Option<Vec<u8>>, bold: Option<Vec<u8>>) -> UiFont {
        UiFont { regular, bold, ..UiFont::default() }
    }

    /// The Regular and Bold faces' bytes (pictures drawn with text use them; they don't vary a
    /// font's weight).
    pub fn pair(&self) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        (self.regular.clone(), self.bold.clone())
    }
}

/// [`install_fonts`] with fallbacks, used after the others: for Chinese, Japanese and Korean
/// (font files and their index in a collection, first preferred), and for Arabic and Hebrew
/// when the main font hasn't them.
pub fn install_fonts_with(ctx: &egui::Context, font: &UiFont, cjk: Vec<(Vec<u8>, u32)>, rtl: Option<Vec<u8>>) {
    crate::bidi::set_coverage(font.regular.as_deref());
    let fonts = font_definitions(font, cjk, rtl);
    crate::mail_fonts::follow(&fonts);
    ctx.set_fonts(fonts);
}

/// The fonts [`install_fonts_with`] installs.
fn font_definitions(font: &UiFont, cjk: Vec<(Vec<u8>, u32)>, rtl: Option<Vec<u8>>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    if let Some(bytes) = rtl {
        fonts.font_data.insert("rtl".into(), Arc::new(FontData::from_owned(bytes)));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(f) = fonts.families.get_mut(&family) {
                f.push("rtl".into());
            }
        }
    }
    for (i, (bytes, index)) in cjk.into_iter().enumerate() {
        let mut data = FontData::from_owned(bytes);
        data.index = index;
        data.tweak.set_baseline_fallback(true);
        let name = format!("cjk-{i}");
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(f) = fonts.families.get_mut(&family) {
                f.push(name.clone());
            }
        }
    }
    add_craft_fallbacks(&mut fonts);
    // A variable font's three faces share its bytes, each at its weight.
    let regular = font.regular.clone().map(FontData::from_owned);
    let at = |data: &FontData, weight: f32| {
        let mut d = data.clone();
        d.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
        if let Some(size) = font.opsz {
            d.tweak.coords.push(b"opsz", size);
        }
        d
    };
    let (regular, semibold, bold) = match (regular, font.weights) {
        (Some(r), Some([w_regular, w_semibold, w_bold])) => (Some(at(&r, w_regular)), Some(at(&r, w_semibold)), Some(at(&r, w_bold))),
        (r, _) => (r, font.semibold.clone().map(FontData::from_owned), font.bold.clone().map(FontData::from_owned)),
    };
    if let Some(data) = regular {
        fonts.font_data.insert("system".into(), Arc::new(data));
        if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
            f.insert(0, "system".into());
        }
    }
    let proportional = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let has_bold = bold.is_some();
    if let Some(data) = bold {
        fonts.font_data.insert("system-bold".into(), Arc::new(data));
    }
    if let Some(data) = semibold {
        fonts.font_data.insert("system-semibold".into(), Arc::new(data));
    }
    let family = |first: &[&str]| first.iter().map(|s| s.to_string()).chain(proportional.iter().cloned()).collect::<Vec<_>>();
    let bold_first: &[&str] = if has_bold { &["system-bold"] } else { &[] };
    let semibold_first: &[&str] = if fonts.font_data.contains_key("system-semibold") { &["system-semibold"] } else { bold_first };
    let (bold_list, semibold_list) = (family(bold_first), family(semibold_first));
    fonts.families.insert(FontFamily::Name("bold".into()), bold_list);
    fonts.families.insert(FontFamily::Name("semibold".into()), semibold_list);
    fonts
}

/// Scripts whose fallback fonts sit on the line the main font's letters sit on: Chinese, Japanese
/// and Korean. A fallback is otherwise centred on the line, which put a subject or a name mixing
/// them with Latin letters and digits on two heights (GridCraft found this). Symbols and emoji
/// stay centred.
const ON_THE_BASELINE: [&str; 10] = ["Hani", "Hans", "Hant", "Jpan", "Hira", "Kana", "Hrkt", "Hang", "Kore", "Bopo"];

/// Last of all, the fonts built in from craft-fonts (none unless built with them).
pub(crate) fn add_craft_fallbacks(fonts: &mut FontDefinitions) {
    for (i, f) in crate::craft_fonts::fallbacks().enumerate() {
        let name = format!("craft-{i}");
        let mut data = FontData::from_static(f.bytes);
        data.tweak.set_baseline_fallback(f.scripts.iter().any(|s| ON_THE_BASELINE.contains(s)));
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                list.push(name.clone());
            }
        }
    }
}

/// The fonts the window falls back to for what the system's doesn't have (egui's emoji and
/// symbols, then the Craft apps' scripts), for a PDF to draw them too (issue #291): what's built
/// in, in the window's order.
pub fn print_fallbacks() -> Vec<Arc<dyn AsRef<[u8]> + Send + Sync>> {
    let defaults = FontDefinitions::default();
    let mut list: Vec<Arc<dyn AsRef<[u8]> + Send + Sync>> = defaults
        .families
        .get(&FontFamily::Proportional)
        .into_iter()
        .flatten()
        .filter_map(|name| defaults.font_data.get(name))
        .map(|d| d.font.clone())
        .collect();
    list.extend(crate::craft_fonts::fallbacks().map(|f| Arc::new(f.bytes) as Arc<dyn AsRef<[u8]> + Send + Sync>));
    list
}

/// Bold: what a message or its writer makes bold.
pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("bold".into()))
}

/// The interface's emphasis: an unread message, a heading, a name ([`UiFont`]).
pub fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn regular(size: f32) -> egui::FontId {
    egui::FontId::proportional(size)
}

/// Solid scroll bars in `ui`, taking room of their own beside what scrolls, which still stops at
/// its first and last line. egui's own solid style stretches past them again, and on a Mac what it
/// pulled past the end of a dialog's list stayed there, blank, while the pointer rested (#338, as
/// the panes did before #150).
pub fn solid_scroll_bars(ui: &mut egui::Ui) {
    let kinetic = ui.spacing().scroll.kinetic;
    ui.spacing_mut().scroll = egui::style::ScrollStyle { kinetic, ..egui::style::ScrollStyle::solid() };
}

#[cfg(test)]
mod tests {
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
        assert_eq!(
            (weight(&fonts, "system"), weight(&fonts, "system-semibold"), weight(&fonts, "system-bold")),
            (Some(400.0), Some(600.0), Some(700.0))
        );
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

    /// A scroll area with more than it shows draws its bar's handle while the pointer is away
    /// from it: something says there's more.
    #[test]
    fn a_scroll_bar_shows_with_the_pointer_elsewhere() {
        let ctx = egui::Context::default();
        apply(&ctx, &Tokens::light());
        let handles = |ctx: &egui::Context| {
            let input =
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))), ..Default::default() };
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
        let fonts = font_definitions(&UiFont::default(), vec![(vec![0], 0), (vec![0], 2)], Some(vec![0]));
        let align = |name: &str| fonts.font_data.get(name).map(|d| d.tweak.fallback_align);
        assert_eq!((align("cjk-0"), align("cjk-1")), (Some(Baseline), Some(Baseline)));
        assert_eq!(align("rtl"), Some(Center));
        for (i, f) in crate::craft_fonts::fallbacks().enumerate() {
            let cjk = f.scripts.iter().any(|s| ["Jpan", "Hans", "Hang", "Kore"].contains(s));
            assert_eq!(align(&format!("craft-{i}")), Some(if cjk { Baseline } else { Center }), "{}", f.family);
        }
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
    /// blue badge did; grey and white boxes still go.
    #[test]
    fn a_pale_tint_stays_on_the_dark_page() {
        let t = Tokens::dark();
        let page = surface_rgb(&t);
        for tint in [[0xff, 0xe6, 0xe6], [0xd6, 0xfb, 0xdc], [0xaa, 0xd5, 0xff], [0xff, 0xf8, 0xcc]] {
            assert_eq!(box_color(Some(tint), page, &t), Some(tint), "{tint:x?}");
        }
        for grey in [[0xff, 0xff, 0xff], [0xf4, 0xf4, 0xf4], [0xf2, 0xf2, 0xf2], [0xe8, 0xe8, 0xe8], [0xf7, 0xf7, 0xf5], [0xfa, 0xfa, 0xff]] {
            assert_eq!(box_color(Some(grey), page, &t), None, "{grey:x?}");
        }
        // The text on a tint kept: dark, to read on it.
        let (text, bg) = mail_colors(None, Some([0xff, 0xe6, 0xe6]), &t, Color32::WHITE);
        assert_eq!((text, bg), (Color32::BLACK, Some(Color32::from_rgb(0xff, 0xe6, 0xe6))));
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
}
