//! The message editor's ribbon: formatting, colours, links, pictures, signature, date and time, word count.

use super::*;
use crate::menus::Choices as _;

/// A ribbon button: an icon or a letter, lit when its format is on.
pub(super) fn fmt_button(ui: &mut Ui, t: &Tokens, face: Face<'_>, on: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, ROW_H), Sense::click());
    let rect = rect.shrink2(vec2(0.0, (ROW_H - 28.0) / 2.0));
    crate::widgets::named(ui, &resp, tl!(tip), ui.is_enabled(), Some(on));
    if on || resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, if on { t.accent_soft } else { t.hover });
    }
    match face {
        Face::Icon(ic) => icons::paint(ui.painter(), icons::centered(rect, 16.0), ic, t.text),
        Face::Letter(s, f) => {
            let galley = ui.painter().layout_job(LayoutJob::single_section(s.to_string(), f));
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, t.text);
        }
    }
    resp.on_hover_text(tl!(tip))
}

/// Undo and Redo (issue #574): first on the ribbon, as in Outlook; grey with nothing to undo.
fn step_buttons(ui: &mut Ui, t: &Tokens, ed: &mut Editor, sending: bool) {
    let steps = [(Icon::Undo, "Undo (Ctrl+Z)", false), (Icon::Redo, "Redo (Ctrl+Y)", true)];
    for ((icon, tip, redo), can) in steps.into_iter().zip(ed.can_step) {
        let r = ui.add_enabled_ui(can && !sending, |ui| fmt_button(ui, t, Face::Icon(icon), false, tip)).inner;
        if r.clicked() {
            ed.asked = Some(redo);
        }
    }
    sep(ui, t);
}

/// The line between two groups of buttons, as tall as a button (egui's own takes the height
/// the row has left).
fn sep(ui: &mut Ui, t: &Tokens) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, ROW_H), Sense::hover());
    ui.painter().vline(r.center().x, r.shrink2(vec2(0.0, 5.0)).y_range(), Stroke::new(1.0, t.border));
}

/// How tall the editor's ribbon's rows are.
const ROW_H: f32 = 30.0;

/// The editor's ribbon: its buttons in rows, as many as the width takes, each row against the
/// one above. Its rows start at their top: centred in them (egui's `horizontal_wrapped`), a
/// group that had wrapped made every row after it as tall as itself, and a narrow message's
/// ribbon was mostly gaps.
fn wrapped_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = crate::bidi::row_from_start(egui::Align::Min).with_main_wrap(true);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), layout, add).inner
}

/// The message ribbon's row: one line while a button can still give up its words to fit (what
/// runs past its end shows [`crate::widgets::fitted_toolbar`] it must), wrapped once none can.
fn fitted_row<R>(ui: &mut Ui, id: egui::Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    let all_icons = ui.ctx().data(|d| d.get_temp::<usize>(id)) == Some(0);
    let layout = crate::bidi::row_from_start(egui::Align::Min).with_main_wrap(all_icons);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), layout, add).inner
}

pub(super) enum Face<'a> {
    Icon(Icon),
    Letter(&'a str, TextFormat),
}

/// A colour button with its dropdown (font colour, highlight); `auto` under its letter when none
/// is picked, `none` the menu's choice of it, `tip` the button's name.
pub(super) fn color_button(
    ui: &mut Ui,
    t: &Tokens,
    letter: &str,
    auto: Color32,
    current: Option<[u8; 3]>,
    swatches: &[[u8; 3]],
    (none, tip): (&str, &str),
) -> Option<Option<[u8; 3]>> {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, ROW_H), Sense::click());
    let rect = rect.shrink2(vec2(0.0, (ROW_H - 28.0) / 2.0));
    crate::widgets::named(ui, &resp, tl!(tip), true, None);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover);
    }
    ui.painter().text(rect.center() - vec2(4.0, 3.0), egui::Align2::CENTER_CENTER, letter, theme::regular(crate::sizes::BODY), t.text);
    let bar = Rect::from_min_size(egui::pos2(rect.min.x + 6.0, rect.max.y - 7.0), vec2(16.0, 3.5));
    let shown = current.map_or(auto, |c| Color32::from_rgb(c[0], c[1], c[2]));
    ui.painter().rect_filled(bar, 1.0, shown);
    // A light page's dark ink, on the dark theme's ribbon: an edge so the bar is seen (#404).
    if current.is_none() && auto != t.text && auto.a() > 0 {
        ui.painter().rect_stroke(bar.expand(0.5), 1.0, Stroke::new(1.0, t.dim), egui::StrokeKind::Outside);
    }
    icons::paint(ui.painter(), Rect::from_min_size(egui::pos2(rect.max.x - 11.0, rect.center().y - 4.0), vec2(8.0, 8.0)), Icon::ChevronDown, t.dim);
    let resp = resp.on_hover_text(tl!(tip));
    let mut picked = None;
    crate::menus::drop_down(&resp).show(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(6.0 * 26.0);
            for c in swatches {
                let (r, s) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                // A stronger edge under the pointer.
                let edge = if s.hovered() { Stroke::new(2.0, t.text) } else { Stroke::new(1.0, t.border) };
                ui.painter().rect(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]), edge, egui::StrokeKind::Inside);
                if s.clicked() {
                    picked = Some(Some(*c));
                }
            }
        });
        if ui.button(tl!(none)).clicked() {
            picked = Some(None);
        }
    });
    picked
}

/// The Message ribbon: font size, bold / italic / underline / strikethrough, colours, lists,
/// alignment, indent, clear formatting; then names, files, links, pictures, the signature, the
/// date and time, and the word count. `signatures` are the sending account's, by name (its
/// Signature menu).
pub(crate) fn ribbon(
    ui: &mut Ui,
    t: &Tokens,
    ed: &mut Editor,
    c: &mut Compose,
    (signatures, templates): (&[String], &[mailcraft_engine::Template]),
    clock: &Clock,
    acts: &mut Vec<Action>,
) {
    let (sel, cur, para) = ribbon_state(ed, c);
    let mut ops: Vec<Op> = Vec::new();
    // In a narrow pane (a reply in the reading pane), what's used less is in More: where
    // the whole row wouldn't fit even as icons.
    let compact = ui.available_width() < 1010.0;
    // One row, its buttons' words given up from the end as the width needs (as the main
    // ribbon's), wrapping only when even their icons don't fit: it wrapped onto three rows of a
    // reply in the reading pane, over half of it before the text.
    let fit = egui::Id::unique(("message-ribbon", c.id));
    crate::widgets::fitted_toolbar(ui, fit, |ui| {
        fitted_row(ui, fit, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            step_buttons(ui, t, ed, c.sending);
            format_buttons(ui, t, c, (&cur, para), ed.page_ink.unwrap_or(t.text), &mut ops, compact);
            sep(ui, t);
            if !compact
                && crate::widgets::tool_button(ui, Icon::AddressBook, "Address book", t, !c.sending).on_hover_text(tl!("Ctrl+Shift+B")).clicked()
            {
                acts.push(Action::Dialog(Dialog::select_names(c, crate::dialogs::Recipients::To)));
            }
            if crate::widgets::tool_button(ui, Icon::Attach, "Attach file", t, !c.sending).clicked() {
                acts.push(Action::AttachFiles);
            }
            if crate::widgets::tool_button(ui, Icon::Link, "Link", t, !c.sending && !c.plain).on_hover_text(tl!("Ctrl+K")).clicked() {
                ed.link = Some(LinkForm::open(c, sel.clone()));
            }
            if !compact && crate::widgets::tool_button(ui, Icon::Image, "Pictures", t, !c.sending && !c.plain).clicked() {
                acts.push(Action::InsertPicture);
            }
            // An empty table, its size picked on squares (Outlook's Insert › Table, issue #603).
            let tables = ed.tables && !c.sending && !c.plain;
            if !compact {
                let r = crate::widgets::menu_tool_button(ui, Icon::Table, "Table", t, tables);
                crate::menus::drop_down(&r).show(|ui| table_menu::insert_menu(ui, t, ed, c));
            }
            // The account's signatures, one picked replacing the one in the message, or making
            // and changing them, from the message (Outlook's Signature menu on the Message ribbon).
            if !compact {
                let r = crate::widgets::tool_button(ui, Icon::Signature, "Signature", t, !c.sending);
                crate::menus::drop_down(&r).show(|ui| signature_menu(ui, c, signatures, acts));
            }
            // My templates (issue #327): one put in at the cursor; a new one, from the selection.
            if !compact {
                let r = crate::widgets::menu_tool_button(ui, Icon::Template, "My templates", t, !c.sending);
                // Closed by a click outside it (or a template chosen): a click on its scroll bar
                // closed it, as FigCraft found with its own long menus.
                crate::menus::drop_down(&r)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| template_menu(ui, c, templates, &sel, &mut ops, acts));
            }
            // The rest, used less: Check Names, the date and time, the word count; in a narrow
            // pane the formatting left out and the files too.
            let more = crate::widgets::icon_more(ui, "More actions", t);
            crate::menus::drop_down(&more).show(|ui| {
                if compact {
                    less_used_formatting(ui, &mut ops);
                    ui.separator();
                    if ui.add_enabled(!c.sending, egui::Button::new(tl!("Address book"))).on_hover_text(tl!("Ctrl+Shift+B")).clicked() {
                        acts.push(Action::Dialog(Dialog::select_names(c, crate::dialogs::Recipients::To)));
                        ui.close();
                    }
                    if ui.add_enabled(!c.sending && !c.plain, egui::Button::new(tl!("Pictures"))).clicked() {
                        acts.push(Action::InsertPicture);
                        ui.close();
                    }
                    ui.add_enabled_ui(tables, |ui| crate::menus::submenu(ui, tl!("Table"), |ui| table_menu::insert_menu(ui, t, ed, c)));
                    ui.add_enabled_ui(!c.sending, |ui| crate::menus::submenu(ui, tl!("Signature"), |ui| signature_menu(ui, c, signatures, acts)));
                    ui.add_enabled_ui(!c.sending, |ui| {
                        crate::menus::submenu(ui, tl!("My templates"), |ui| template_menu(ui, c, templates, &sel, &mut ops, acts))
                    });
                }
                // The names typed in To, Cc and Bcc looked up (issue #211); Ctrl+K in those boxes.
                if ui.add_enabled(!c.sending, egui::Button::new(tl!("Check names"))).on_hover_text(tl!("Ctrl+K in To, Cc or Bcc")).clicked() {
                    acts.push(Action::Run("compose.checkNames", serde_json::json!({})));
                    ui.close();
                }
                // Today's date or the time at the cursor, in one of a few ways (Outlook's Date &
                // Time).
                ui.add_enabled_ui(!c.sending, |ui| {
                    crate::menus::submenu(ui, tl!("Date & time"), |ui| {
                        for text in date_choices(clock) {
                            if ui.button(text.as_str()).clicked() {
                                ops.push(Op::Insert(text));
                                ui.close();
                            }
                        }
                    });
                });
                // How much is written: the selection's count, or the whole message's.
                if ui.button(tl!("Word count")).clicked() {
                    let range = if sel.is_empty() { 0..c.body.chars().count() } else { sel.clone() };
                    let text: String = chars_in(&c.body, range).filter(|ch| *ch != rich::PICTURE).collect();
                    acts.push(Action::Dialog(Dialog::WordCount(count_words(&text), !sel.is_empty())));
                    ui.close();
                }
                // As its reader will have it, before it goes (issue #323).
                ui.separator();
                for (label, preview) in [(tl!("Print"), false), (tl!("Print preview"), true)] {
                    if ui.add_enabled(!c.sending, egui::Button::new(label)).clicked() {
                        acts.push(Action::PrintWritten { preview });
                        ui.close();
                    }
                }
            });
        })
    });
    link_dialog(ui, t, ed, c);
    apply_ops(ui.ctx(), ed, c, ops);
}

/// The Signature menu: the account's signatures, one picked replacing the one in the message, and
/// Signatures… to make and change them.
fn signature_menu(ui: &mut Ui, c: &Compose, signatures: &[String], acts: &mut Vec<Action>) {
    for name in signatures {
        let on = c.signature_name.eq_ignore_ascii_case(name) && c.signature_at().is_some();
        if ui.add(egui::Button::selectable(on, name.as_str())).clicked() {
            acts.push(Action::InsertSignature(Some(name.clone())));
            ui.close();
        }
    }
    if signatures.is_empty() {
        ui.add_enabled(false, egui::Button::new(tl!("No signatures yet")));
    }
    ui.separator();
    if ui.button(tl!("Signatures…")).clicked() {
        acts.push(Action::EditSignature { account: c.account.clone(), insert: true });
        ui.close();
    }
}

/// My templates (issue #327): each one, by its title (its first words on hover), put in at the
/// cursor in place of the selection; a new one, from the selection when there is one; and the
/// templates to edit.
fn template_menu(ui: &mut Ui, c: &Compose, templates: &[mailcraft_engine::Template], sel: &Range<usize>, ops: &mut Vec<Op>, acts: &mut Vec<Action>) {
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for (i, tm) in templates.iter().enumerate() {
            // The organisation's first, then a line, then the person's.
            if i > 0 && templates.get(i - 1).is_some_and(|p| p.organisation) && !tm.organisation {
                ui.separator();
            }
            let first: String = tm.text.chars().take(200).collect();
            if ui.button(tm.title.as_str()).on_hover_text(first).clicked() {
                let (text, styles) = tm.parts();
                ops.push(Op::Template(text, styles));
                ui.close();
            }
        }
    });
    if templates.is_empty() {
        ui.add_enabled(false, egui::Button::new(tl!("No templates yet")));
    }
    ui.separator();
    let picked = !sel.is_empty() && c.body.chars().skip(sel.start).take(sel.end.saturating_sub(sel.start)).any(|ch| !ch.is_whitespace());
    let label = if picked { tl!("New template from the selection…") } else { tl!("New template…") };
    if ui.button(label).clicked() {
        let text = picked.then(|| Box::new(rich::slice(&c.body, &c.styles, sel.clone())));
        acts.push(Action::Templates { new: true, text });
        ui.close();
    }
    if ui.add_enabled(templates.iter().any(|t| !t.organisation), egui::Button::new(tl!("Edit templates…"))).clicked() {
        acts.push(Action::Templates { new: false, text: None });
        ui.close();
    }
}

/// What a ribbon shows the buttons for: the selection (inside the text), the look there (what
/// typing would take, with nothing selected) and its paragraph's.
fn ribbon_state(ed: &Editor, c: &mut Compose) -> (Range<usize>, Style, rich::Para) {
    c.styles.fit(&c.body);
    let n = c.body.chars().count();
    let sel = ed.sel.start.min(n)..ed.sel.end.min(n);
    let cur =
        ed.typing.clone().unwrap_or_else(|| if sel.is_empty() { typing_style(&c.body, &c.styles, sel.start) } else { c.styles.style(sel.start) });
    let para = c.styles.para(line_at(&c.body, sel.start).0);
    (sel, cur, para)
}

/// Apply what a ribbon's buttons asked for; the text gets the keyboard back when there was any,
/// but not from a drop-down chosen in with its arrows ([`keyed`]).
fn apply_ops(ctx: &egui::Context, ed: &mut Editor, c: &mut Compose, ops: Vec<Op>) {
    let changed = !ops.is_empty();
    for op in ops {
        apply(ed, c, op);
    }
    let keyed = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(KEYED))).unwrap_or(false);
    if changed && !keyed {
        ed.refocus = Some(ed.sel.clone());
    }
}

/// Where [`keyed`] is kept for the frame.
const KEYED: &str = "a toolbar drop-down chosen in with its arrows";

/// A drop-down's choice made with its arrows (issue #175): the keyboard stays on the drop-down,
/// as on Windows, until it's left. The text took it back after each, so the next arrow moved the
/// caret instead of choosing again.
fn keyed(ui: &Ui) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(KEYED), true));
}

/// The font box (issue #166), as Outlook's: the message's own font, then every family installed
/// on the computer, each choice the selection's (or what's typed next). Not where the computer's
/// fonts aren't offered (the browser).
fn font_box(ui: &mut Ui, c: &Compose, cur: &Style, ops: &mut Vec<Op>) {
    let families = crate::mail_fonts::families();
    if families.is_empty() {
        return;
    }
    // With none set on the text, the message's own: the font chosen for new messages, if any.
    let shown = cur.font.clone().or_else(|| c.font.clone()).unwrap_or_else(|| tl!("Default font").to_string());
    let r = egui::ComboBox::from_id_salt(("font-name", c.id))
        .width(140.0)
        .height(360.0)
        .selected_text(shown)
        .truncate()
        .show_choices(ui, |ui| {
            if ui.selectable_label(cur.font.is_none(), tl!("Default font")).clicked() {
                ops.push(Op::Font(None));
            }
            for f in families.iter() {
                let on = cur.font.as_deref().is_some_and(|now| now.eq_ignore_ascii_case(f));
                if ui.selectable_label(on, f.as_str()).clicked() {
                    ops.push(Op::Font(Some(f.clone())));
                }
            }
        })
        .response
        .accessible_name(tl!("Font"));
    let choices: Vec<Option<String>> = std::iter::once(None).chain(families.iter().cloned().map(Some)).collect();
    let mut font = cur.font.clone();
    crate::drop_down::keys(ui, &r, &mut font, &choices);
    if font != cur.font {
        ops.push(Op::Font(font));
        keyed(ui);
    }
    ui.add_space(4.0);
}

/// The font, its size, bold / italic / underline / strikethrough, colours, lists, alignment,
/// indent and clear formatting: the formatting the Message ribbon and the signature editor share.
/// `ink`: the colour text is written in when none is picked ([`Editor::page_ink`]).
fn format_buttons(ui: &mut Ui, t: &Tokens, c: &Compose, (cur, para): (&Style, rich::Para), ink: Color32, ops: &mut Vec<Op>, compact: bool) {
    ui.add_enabled_ui(!c.plain, |ui| {
        // In the middle of the row's height, as the buttons' faces are.
        ui.allocate_ui_with_layout(vec2(0.0, ROW_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            font_box(ui, c, cur, ops);
            // Text with no size of its own is in the message's (issue #267).
            let shown = cur.size.unwrap_or(c.base_size());
            let r = egui::ComboBox::from_id_salt(("font-size", c.id))
                .width(48.0)
                .selected_text(shown.to_string())
                .show_choices(ui, |ui| {
                    for z in rich::SIZES {
                        if ui.selectable_label(shown == z, z.to_string()).clicked() {
                            ops.push(Op::Size(z));
                        }
                    }
                })
                .response
                .accessible_name(tl!("Font size"));
            let mut size = shown;
            crate::drop_down::keys(ui, &r, &mut size, &rich::SIZES);
            if size != shown {
                ops.push(Op::Size(size));
                keyed(ui);
            }
        });
        ui.add_space(4.0);
        let letter = |bold: bool, italic: bool, under: bool, strike: bool| {
            let line = Stroke::new(1.2, t.text);
            TextFormat {
                font_id: if bold { theme::bold(15.0) } else { theme::regular(crate::sizes::BODY) },
                color: t.text,
                italics: italic,
                underline: if under { line } else { Stroke::NONE },
                strikethrough: if strike { line } else { Stroke::NONE },
                ..Default::default()
            }
        };
        for (s, face, on, tip, op) in [
            ("B", letter(true, false, false, false), cur.bold, "Bold (Ctrl+B)", Op::Bold),
            ("I", letter(false, true, false, false), cur.italic, "Italic (Ctrl+I)", Op::Italic),
            ("U", letter(false, false, true, false), cur.underline, "Underline (Ctrl+U)", Op::Underline),
            ("ab", letter(false, false, false, true), cur.strike, "Strikethrough", Op::Strike),
        ] {
            // Narrow: in More.
            if compact && op == Op::Strike {
                continue;
            }
            if fmt_button(ui, t, Face::Letter(s, face), on, tip).clicked() {
                ops.push(op);
            }
        }
        if let Some(h) = color_button(ui, t, "ab", Color32::TRANSPARENT, cur.highlight, &HIGHLIGHTS, ("No color", "Text highlight color")) {
            ops.push(Op::Highlight(h));
        }
        if let Some(col) = color_button(ui, t, "A", ink, cur.color, &COLORS, ("Automatic", "Font color")) {
            ops.push(Op::Color(col));
        }
        sep(ui, t);
        for (ic, on, tip, op) in [
            (Icon::ListBullet, para.list == List::Bullet, "Bullets (Ctrl+Shift+L)", Op::Bullets),
            (Icon::ListNumber, para.list == List::Number, "Numbering", Op::Numbers),
            (Icon::IndentLess, false, "Decrease indent (Ctrl+Shift+T)", Op::Outdent),
            (Icon::IndentMore, false, "Increase indent (Ctrl+T)", Op::Indent),
            (Icon::AlignLeft, para.align == Align::Left, "Align left (Ctrl+L)", Op::Align(Align::Left)),
            (Icon::AlignCenter, para.align == Align::Center, "Center (Ctrl+E)", Op::Align(Align::Center)),
            (Icon::AlignRight, para.align == Align::Right, "Align right (Ctrl+R)", Op::Align(Align::Right)),
            (Icon::ClearFormat, false, "Clear all formatting (Ctrl+Space)", Op::Clear),
        ] {
            // Narrow: all but the lists in More.
            if compact && !matches!(op, Op::Bullets | Op::Numbers) {
                continue;
            }
            if fmt_button(ui, t, Face::Icon(ic), on, tip).clicked() {
                ops.push(op);
            }
        }
    });
}

/// The formatting used less, as menu items: in More when the bar is narrow (strikethrough,
/// indenting, alignment, clearing it).
fn less_used_formatting(ui: &mut Ui, ops: &mut Vec<Op>) {
    for (tip, op) in [
        ("Strikethrough", Op::Strike),
        ("Decrease indent (Ctrl+Shift+T)", Op::Outdent),
        ("Increase indent (Ctrl+T)", Op::Indent),
        ("Align left (Ctrl+L)", Op::Align(Align::Left)),
        ("Center (Ctrl+E)", Op::Align(Align::Center)),
        ("Align right (Ctrl+R)", Op::Align(Align::Right)),
        ("Clear all formatting (Ctrl+Space)", Op::Clear),
    ] {
        if ui.button(tl!(tip)).clicked() {
            ops.push(op);
            ui.close();
        }
    }
}

/// The signature editor's bar (Outlook's signature editor has one): the formatting, a link, and
/// pictures (issue #11: signatures were thought to be plain text, their formatting there only to
/// paste or by its shortcuts). One row: at the dialog's width what's used less is in More (it
/// wrapped onto three rows, Decrease and Increase indent on different ones).
pub(crate) fn signature_bar(ui: &mut Ui, t: &Tokens, ed: &mut Editor, c: &mut Compose, acts: &mut Vec<Action>) {
    format_bar(ui, t, ed, c, acts, true);
}

/// A template's formatting bar (issue #327): the signature's, without pictures, which a template
/// doesn't keep.
pub(crate) fn template_bar(ui: &mut Ui, t: &Tokens, ed: &mut Editor, c: &mut Compose, acts: &mut Vec<Action>) {
    format_bar(ui, t, ed, c, acts, false);
}

/// The formatting bar of a text edited in a dialog: a signature's, with `pictures`, or a
/// template's.
fn format_bar(ui: &mut Ui, t: &Tokens, ed: &mut Editor, c: &mut Compose, acts: &mut Vec<Action>, pictures: bool) {
    let (sel, cur, para) = ribbon_state(ed, c);
    let mut ops: Vec<Op> = Vec::new();
    let compact = ui.available_width() < 700.0;
    wrapped_row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        format_buttons(ui, t, c, (&cur, para), ed.page_ink.unwrap_or(t.text), &mut ops, compact);
        sep(ui, t);
        // Narrow: a link and pictures as icons, named on hover (their words took the row's end).
        let link = if compact {
            crate::widgets::icon_action(ui, Icon::Link, "Link (Ctrl+K)", t)
        } else {
            crate::widgets::tool_button(ui, Icon::Link, "Link", t, true).on_hover_text(tl!("Ctrl+K"))
        };
        if link.clicked() {
            ed.link = Some(LinkForm::open(c, sel.clone()));
        }
        let picture = match (pictures, compact) {
            (false, _) => None,
            (true, true) => Some(crate::widgets::icon_action(ui, Icon::Image, "Pictures", t)),
            (true, false) => Some(crate::widgets::tool_button(ui, Icon::Image, "Pictures", t, true)),
        };
        if picture.is_some_and(|p| p.clicked()) {
            acts.push(Action::SignaturePicture { paste: false });
        }
        if compact {
            let more = crate::widgets::icon_more(ui, "More formatting", t);
            crate::menus::drop_down(&more).show(|ui| less_used_formatting(ui, &mut ops));
        }
    });
    apply_ops(ui.ctx(), ed, c, ops);
}

/// The ways today's date and the time can go in: written out, as numbers, with the time, the
/// time alone; the numbers and the clock as File › Options sets them (issue #46).
pub(crate) fn date_choices(clock: &Clock) -> Vec<String> {
    use mailcraft_engine::model::dates;
    let now = dates::civil(clock.now, clock);
    let date = clock.style.order.day(now.year, now.month, now.day);
    let time = crate::i18n::date(&dates::hm(clock.now, clock));
    vec![crate::calendar::long_date(dates::today(clock)), date.clone(), format!("{date} {time}"), time]
}

/// What Word count shows: words, characters with and without spaces, paragraphs and lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub words: usize,
    pub chars: usize,
    pub chars_no_spaces: usize,
    pub paragraphs: usize,
    pub lines: usize,
}

/// Words in a run without spaces, as word processors count them: `2026-10-22` and `don't` are
/// one; in Chinese, Japanese and Korean each character is one (and the rest around them one each).
pub(super) fn token_words(token: &str) -> usize {
    let wide =
        |c: char| matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x2FA1F);
    let mut n = 0;
    let mut in_run = false;
    for c in token.chars() {
        if wide(c) {
            n += 1;
            in_run = false;
        } else if c.is_alphanumeric() && !in_run {
            n += 1;
            in_run = true;
        }
    }
    // Punctuation alone (a dash between words) is no word.
    n
}

pub(crate) fn count_words(text: &str) -> Counts {
    Counts {
        words: text.split_whitespace().map(token_words).sum(),
        chars: text.chars().filter(|c| *c != '\n' && *c != '\r').count(),
        chars_no_spaces: text.chars().filter(|c| !c.is_whitespace()).count(),
        paragraphs: text.split('\n').filter(|l| !l.trim().is_empty()).count(),
        lines: if text.is_empty() { 0 } else { text.split('\n').count() },
    }
}
