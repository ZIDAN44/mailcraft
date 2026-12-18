//! A dialog's text boxes that take more than a box: a password's, which can be shown, and one
//! with a button after it (Browse…).

use super::*;

/// A password's box, the row's width, with a button at its end that shows what's typed and hides
/// it again (they were dots alone, a mistyped one found only when the server refused it).
pub(crate) fn password_field(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let h = ui.spacing().interact_size.y;
    let gap = ui.spacing().item_spacing.x;
    let id = ui.next_auto_id().with("password-shown");
    let mut shown = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let t = Tokens::of(ui);
    let inner = ui.horizontal(|ui| {
        let w = (ui.available_width() - h - gap).max(80.0);
        let r = ui.add_sized([w, h], line_edit(text).password(!shown).hint_text(hint));
        let (icon, tip) = if shown { (Icon::EyeOff, tl!("Hide the password")) } else { (Icon::Eye, tl!("Show the password")) };
        let (rect, b) = ui.allocate_exact_size(vec2(h, h), Sense::click());
        named(ui, &b, tip, true, Some(shown));
        if b.hovered() {
            ui.painter().rect_filled(rect, crate::sizes::CONTROL_RADIUS, t.hover);
        }
        icons::paint(ui.painter(), egui::Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon, t.dim);
        if b.on_hover_text(tip).clicked() {
            shown = !shown;
        }
        r
    });
    ui.data_mut(|d| d.insert_temp(id, shown));
    inner.inner
}

/// A one-line text box, its words in its middle top to bottom. egui's own put them at the top,
/// so a box taller than its line (a dialog's 32 points) had its spare height all under them.
/// Its words start where the interface's text does ([`box_align`]). Every one-line box is made
/// here (`tests::one_line_boxes_are_made_here`).
pub(crate) fn line_edit(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).align(box_align(egui::Align::Center))
}

/// A text box of several lines for something typed into a form (an automatic reply, a form's
/// notes), its words from where the interface's text starts ([`box_align`]). A message being
/// written keeps its own paragraphs' directions (`rich_edit`); text shown to be read, the
/// direction it's written in.
pub(crate) fn text_area(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::multiline(text).align(box_align(egui::Align::Min))
}

/// Where a text box's words go across it: from where the interface's text starts, the left, or
/// the right in Arabic and Hebrew, as Windows', the Mac's and GNOME's own boxes do: its hint, the
/// caret of an empty box, and what's typed, in whatever script (an address typed in Latin
/// letters too). Each paragraph still reads in its own direction (egui orders it).
fn box_align(vertical: egui::Align) -> egui::Align2 {
    let across = if crate::i18n::current().rtl() { egui::Align::Max } else { egui::Align::Min };
    egui::Align2([across, vertical])
}

/// A checkbox whose words wrap: the box beside their first line (egui's centred it on all of
/// them, two lines of German put it between them), a click on the words ticking it too.
pub(crate) fn checkbox_wrapped(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    checkbox_with(ui, on, text, egui::Label::wrap)
}

/// [`checkbox_wrapped`] for a row of a list, its words cut short on their one line.
pub(crate) fn checkbox_truncated(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    checkbox_with(ui, on, text, egui::Label::truncate)
}

fn checkbox_with(ui: &mut Ui, on: &mut bool, text: &str, fit: fn(egui::Label) -> egui::Label) -> Response {
    ui.horizontal_top(|ui| {
        // The box as tall as the words' first line, so it's in that line's middle: a dialog's
        // controls are 32 points, and in their middle it sat lower than the line.
        ui.spacing_mut().interact_size.y = ui.text_style_height(&egui::TextStyle::Body);
        let mut r = ui.checkbox(on, "");
        let words = ui.add(fit(egui::Label::new(text)).sense(Sense::click()));
        if words.clicked() {
            *on = !*on;
            r.mark_changed();
        }
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, text));
        r | words
    })
    .inner
}

/// A list's last row: a box and Add, Add on while what's typed is `ok`, and `why` it isn't under
/// the box once something is typed. True when it's to be added (Add, or Enter in the box).
pub(crate) fn add_row(ui: &mut Ui, text: &mut String, hint: &str, ok: bool, why: &str) -> bool {
    let t = Tokens::of(ui);
    ui.add_space(8.0);
    let mut add = false;
    ui.horizontal(|ui| {
        let r = ui.add(line_edit(text).hint_text(hint).desired_width((ui.available_width() - 90.0).clamp(160.0, 360.0)));
        add |= ok && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        add |= ui.add_enabled(ok, egui::Button::new(tl!("Add"))).clicked();
    });
    if !text.trim().is_empty() && !ok {
        crate::dialogs::field_error(ui, &t, why);
    }
    ui.add_space(4.0);
    add
}

/// How wide a button with `label` is: its words in the body text a button is drawn in (14
/// points: `TextStyle::Button`, 13.5, isn't what its words are drawn in) and the padding either
/// side as `ui` gives it (a dialog's is wider than a pane's), at least a control's width. A row
/// laid out for less ran past its edge by what the button took more: a meeting's Invite… row by
/// 4 points, its words and 10 points a side where a dialog's buttons have 12.
pub(crate) fn button_width(ui: &Ui, label: &str) -> f32 {
    let label_w = ui.painter().layout_no_wrap(label.to_string(), crate::theme::regular(crate::sizes::BODY), Color32::PLACEHOLDER).size().x;
    (label_w + 2.0 * ui.spacing().button_padding.x).max(ui.spacing().interact_size.x)
}

/// A text box filling its row but for a button after it (Browse…), the row ending where the
/// fields above it do (the box was the room less 100 or 112 points, the row ragged): true when
/// the button is clicked.
pub(crate) fn field_and_button(ui: &mut Ui, text: &mut String, hint: &str, button: &str) -> bool {
    let gap = ui.spacing().item_spacing.x;
    let button_w = button_width(ui, button);
    let h = ui.spacing().interact_size.y;
    let mut clicked = false;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - button_w - gap).max(80.0);
        ui.add_sized([w, h], line_edit(text).hint_text(hint));
        clicked = ui.add(egui::Button::new(button).min_size(vec2(button_w, h))).clicked();
    });
    clicked
}

#[cfg(test)]
mod tests {
    /// Every one-line text box is a [`super::line_edit`], so its words sit in its middle: egui's
    /// own put them at its top.
    #[test]
    fn one_line_boxes_are_made_here() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if p.is_dir() && name != "tests" {
                    walk(&p, out);
                } else if name.ends_with(".rs") && name != "tests.rs" && name != "form_fields.rs" {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        assert!(files.len() > 100, "the window's code found: {}", files.len());
        let mut bare = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for (i, line) in text.lines().enumerate() {
                if line.contains("TextEdit::singleline(") || line.contains("text_edit_singleline(") {
                    bare.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(bare.is_empty(), "one-line boxes not made with widgets::line_edit:\n{}", bare.join("\n"));
    }

    /// A box's words start where the interface's text does, from the right in Arabic and Hebrew
    /// (they were at the left whatever the language): one set to the left again (as the form
    /// fields and the people boxes were) is a box that reads the wrong way there. A text box of
    /// several lines is a [`super::text_area`] but for a message being written, the HTML code of
    /// a signature, and text shown to be read.
    #[test]
    fn boxes_start_where_the_text_does() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if p.is_dir() && name != "tests" {
                    walk(&p, out);
                } else if name.ends_with(".rs") && name != "tests.rs" && name != "form_fields.rs" {
                    out.push(p);
                }
            }
        }
        // A message being written; a signature's HTML code; a file, an attachment and a part of
        // a message shown to be read; a test of word selection.
        const OWN: [(&str, &str); 6] = [
            ("rich_edit.rs", "TextEdit::multiline(&mut text)"),
            ("signatures.rs", "TextEdit::multiline(code)"),
            ("other.rs", "TextEdit::multiline(&mut shown)"),
            ("attachments.rs", "TextEdit::multiline(&mut text)"),
            ("body.rs", "TextEdit::multiline(&mut text)"),
            ("word_select.rs", "TextEdit::multiline(text)"),
        ];
        let mut files = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let mut found = Vec::new();
        for f in files {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for (i, line) in text.lines().enumerate() {
                let left = [".align(egui::Align2::LEFT_CENTER)", ".align(egui::Align2::LEFT_TOP)"].iter().any(|a| {
                    line.find(a).is_some_and(|at| line.get(..at).and_then(|b| b.chars().last()).is_none_or(|c| c == ')' || c.is_whitespace()))
                });
                let area = line.contains("TextEdit::multiline(") && !OWN.iter().any(|(file, own)| name == *file && line.contains(own));
                if left || area {
                    found.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(found.is_empty(), "boxes whose words don't start where the interface's text does:\n{}", found.join("\n"));
    }

    /// The words of a box, its hint and what's typed: at its left in English, at its right in
    /// Hebrew, an address typed in Latin letters too; one line or several.
    #[test]
    fn a_boxs_words_start_where_the_interfaces_text_does() {
        for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
            crate::i18n::set_current(crate::i18n::Lang::from_code(lang).unwrap_or(crate::i18n::Lang::EN));
            for (typed, area) in [("", false), ("riley@studio.example", false), ("שלום", false), ("", true), ("Back on Monday", true)] {
                let ctx = egui::Context::default();
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 300.0));
                let (mut boxed, mut texts) = (egui::Rect::NOTHING, Vec::new());
                for _ in 0..3 {
                    let mut text = typed.to_string();
                    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                        let edit = if area { super::text_area(&mut text) } else { super::line_edit(&mut text) };
                        boxed = ui.add(edit.hint_text("Words of the hint").desired_width(400.0)).rect;
                    });
                    texts = crate::tests::texts_in(&out.shapes);
                    out.textures_delta.clear();
                }
                let shown = if typed.is_empty() { "Words of the hint" } else { typed };
                let ink = texts.iter().find(|d| d.text == shown).map(|d| d.ink).unwrap_or_else(|| panic!("{lang}: {shown:?} drawn"));
                let (from_left, from_right) = (ink.min.x - boxed.min.x, boxed.max.x - ink.max.x);
                assert_eq!(from_right < from_left, rtl, "{lang}: {shown:?} from the start: {ink:?} in {boxed:?}");
                assert!(from_left.min(from_right) < 12.0, "{lang}: {shown:?} at the box's edge: {ink:?} in {boxed:?}");
            }
        }
        crate::i18n::set_current(crate::i18n::Lang::EN);
    }
}
