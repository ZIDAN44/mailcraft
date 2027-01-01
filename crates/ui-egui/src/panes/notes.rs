//! Notes, as Outlook's Notes module: coloured sticky notes, written straight onto. A click on a
//! note writes on it (the text is saved when the note is left); right-click gives its colours
//! and Delete. Exchange, Microsoft 365 and Outlook.com accounts keep them in the mailbox's Notes
//! folder, others on this computer.
//! A note from an Outlook data file may carry files: a paperclip at its foot lists them, each to
//! open or save.

use egui::{Color32, Margin, RichText, Sense, Ui, vec2};
use mailcraft_engine::Session;
use mailcraft_engine::model::dates;
use serde_json::json;

use crate::icons::{self, Icon};
use crate::shown;
use crate::theme::{self, Tokens};
use crate::{Action, UiState, widgets};

/// Outlook's note colours, in its order: blue, green, pink, yellow, white.
pub(crate) const NAMES: [&str; 5] = ["Blue", "Green", "Pink", "Yellow", "White"];

/// A note's paper (light in both themes, as sticky notes are), and its text.
pub(crate) fn paper(color: u8, dark: bool) -> Color32 {
    let c = match color {
        0 => [0xD4, 0xEC, 0xFB],
        1 => [0xD6, 0xF5, 0xD6],
        2 => [0xFB, 0xD8, 0xEE],
        4 => [0xFF, 0xFF, 0xFF],
        _ => [0xFF, 0xF4, 0xC2],
    };
    let c = Color32::from_rgb(c[0], c[1], c[2]);
    if dark { c.gamma_multiply(0.9) } else { c }
}

const INK: Color32 = Color32::from_rgb(0x1F, 0x23, 0x28);

/// "1 note", "3 notes".
fn how_many(n: usize) -> String {
    if n == 1 { tl!("1 note").to_string() } else { tf!("{n} notes", n = n) }
}

/// The side pane: how many notes there are, as Tasks' says how many tasks; the modules' buttons
/// at its foot, where every module has them (issue #387: Notes had the minimized pane's strip
/// alone, and the buttons moved to the left going there). Minimized, the count is over the notes
/// ([`show`]).
pub fn nav(s: &Session, st: &mut UiState, ui: &mut Ui, _acts: &mut Vec<Action>) {
    let t = st.tokens;
    let n = shown::notes(s, &mut st.shown, &st.notes_query).len();
    ui.with_layout(crate::bidi::column(), |ui| {
        ui.label(RichText::new(how_many(n)).color(t.faint).small());
    });
}

/// Start a note and write on it at once (the app makes it, then opens it by its uid).
pub(crate) fn new_note(st: &mut UiState, acts: &mut Vec<Action>) {
    save_edit(st, acts);
    acts.push(Action::NewNote);
}

/// The main pane: the notes, side by side.
pub fn show(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let notes = shown::notes(s, &mut st.shown, &st.notes_query);
    // Where the note being written on is; gone (deleted, or another search): keep what was typed.
    let editing = st.note_edit.as_ref().map(|(uid, _)| notes.iter().position(|at| shown::note(s, at).is_some_and(|n| &n.note.uid == uid)));
    if editing == Some(None) {
        save_edit(st, acts);
    }
    let editing = editing.flatten();
    if notes.is_empty() {
        let empty = st.notes_query.trim().is_empty();
        widgets::empty_state(ui, &t, Icon::Note, tl!(if empty { "No notes yet: New note starts one." } else { "No note matches." }));
        return;
    }
    // How many there are (searched from the box at the top): the side pane says it; minimized, in
    // the margin over them at their end (the left in Arabic and Hebrew).
    if s.prefs.folder_pane_minimized {
        let count = ui.painter().layout_no_wrap(how_many(notes.len()), theme::regular(crate::sizes::CAPTION), t.faint);
        let m = crate::bidi::Mirror::new(ui.max_rect());
        let x = m.start(ui.max_rect().right() - 18.0 - count.size().x, count.size().x);
        ui.painter().galley(egui::pos2(x, ui.max_rect().top() + 2.0), count, t.faint);
    }
    let mut clicked_off = ui.input(|i| i.pointer.primary_pressed()) && ui.rect_contains_pointer(ui.max_rect());
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("notes").show_viewport(ui, |ui, viewport| {
        egui::Frame::new().inner_margin(Margin::same(18)).show(ui, |ui| {
            let size = 210.0;
            let gap = 14.0;
            let cols = (((ui.available_width() + gap) / (size + gap)).floor() as usize).max(1);
            // Only the rows in view are laid out, each where it would be with all of them, and
            // the row of the note being written on (its text box keeps the keyboard).
            let pitch = size + ui.spacing().item_spacing.y + gap;
            let rows = notes.len().div_ceil(cols);
            shown::rows(
                ui,
                viewport,
                rows,
                |k| 18.0 + k as f32 * pitch,
                editing.map(|i| i / cols),
                |ui, k| {
                    // From where the interface's text starts: the first note at the right in
                    // Arabic and Hebrew.
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), size), crate::bidi::row_from_start(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for n in notes.iter().skip(k.saturating_mul(cols)).take(cols).filter_map(|at| shown::note(s, at)) {
                            if note(s, &t, st, ui, &n, size, acts) {
                                clicked_off = false;
                            }
                        }
                    });
                    ui.add_space(gap);
                },
            );
        });
    });
    // A click anywhere else leaves the note: what was typed is kept.
    if clicked_off && st.note_edit.is_some() && !ui.ctx().any_popup_open() {
        save_edit(st, acts);
    }
}

/// Save what was typed on the note being written on, and stop writing on it.
pub(crate) fn save_edit(st: &mut UiState, acts: &mut Vec<Action>) {
    if let Some((uid, text)) = st.note_edit.take() {
        acts.push(Action::Run("note.update", json!({"uid": uid, "text": text})));
    }
}

/// One note: its paper, its text (or the text box, while written on), when it last changed.
/// True when the pointer pressed on it.
fn note(s: &Session, t: &Tokens, st: &mut UiState, ui: &mut Ui, n: &mailcraft_engine::NoteRef, size: f32, acts: &mut Vec<Action>) -> bool {
    let uid = &n.note.uid;
    let editing = st.note_edit.as_ref().is_some_and(|(u, _)| u == uid);
    let picked = editing || st.note_picked.as_deref() == Some(uid.as_str());
    let id = ui.scope_id().with(("note", uid));
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let hovered = resp.hovered() || editing;
    let fill = paper(n.note.color, t.dark);
    // A shadow, the paper, its folded corner.
    ui.painter().rect_filled(rect.translate(vec2(0.0, 2.0)), 4.0, Color32::from_black_alpha(if hovered { 40 } else { 22 }));
    ui.painter().rect(
        rect,
        4.0,
        fill,
        egui::Stroke::new(if picked { 2.0 } else { 1.0 }, if picked { t.accent } else { fill.gamma_multiply(0.85) }),
        egui::StrokeKind::Inside,
    );
    // Its folded corner at the end of its foot, its date at the start (mirrored in Arabic and
    // Hebrew).
    let m = crate::bidi::Mirror::new(rect);
    let fold = 18.0;
    let corner =
        [rect.right_bottom() - vec2(0.0, fold), rect.right_bottom() - vec2(fold, 0.0), rect.right_bottom() - vec2(fold, fold)].map(|p| m.pos(p));
    ui.painter().add(egui::Shape::convex_polygon(corner.to_vec(), fill.gamma_multiply(0.8), egui::Stroke::NONE));
    let inner = rect.shrink2(vec2(12.0, 10.0));
    let when = crate::i18n::date(&dates::list_time(n.note.modified, &s.clock));
    ui.painter().text(
        m.pos(egui::pos2(inner.left(), inner.bottom())),
        m.align(egui::Align2::LEFT_BOTTOM),
        when,
        theme::regular(crate::sizes::CAPTION),
        INK.gamma_multiply(0.55),
    );
    let on_files = files(ui, n, inner, id, acts);
    let text_rect = egui::Rect::from_min_max(inner.min, egui::pos2(inner.right(), inner.bottom() - 18.0));
    let mut pressed = resp.is_pointer_button_down_on() || resp.clicked() || on_files;
    if editing {
        let mut text = st.note_edit.as_ref().map(|(_, x)| x.clone()).unwrap_or_default();
        // In a child of its own over the paper, so the row of notes doesn't move.
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
        let edit = child.add(
            crate::widgets::text_area(&mut text)
                .id(id.with("text"))
                .frame(egui::Frame::NONE)
                .text_color(INK)
                .font(theme::regular(crate::sizes::BODY))
                .hint_text(RichText::new(tl!("Write your note…")).color(INK.gamma_multiply(0.45)))
                .desired_width(text_rect.width())
                .min_size(text_rect.size()),
        );
        if std::mem::take(&mut st.note_focus) {
            edit.request_focus();
        }
        pressed |= edit.is_pointer_button_down_on() || edit.has_focus() && ui.input(|i| i.pointer.primary_pressed()) && edit.contains_pointer();
        if let Some((_, buf)) = st.note_edit.as_mut() {
            *buf = text;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            save_edit(st, acts);
        }
    } else {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = text_rect.width();
        let title = n.note.title().to_string();
        let rest: String = n.note.text.trim_start().split_once('\n').map(|(_, r)| r.to_string()).unwrap_or_default();
        job.append(&title, 0.0, egui::TextFormat { font_id: theme::semibold(crate::sizes::BODY), color: INK, ..Default::default() });
        if !rest.trim().is_empty() {
            job.append(
                &format!("\n{}", rest.trim()),
                0.0,
                egui::TextFormat { font_id: theme::regular(crate::sizes::BODY), color: INK.gamma_multiply(0.85), ..Default::default() },
            );
        }
        let galley = ui.painter().layout_job(job);
        ui.painter().with_clip_rect(text_rect).galley(text_rect.min, galley, INK);
        // A click picks it (the ribbon's Delete and Color take it; they stayed off, a click
        // having opened it), a double click writes on it.
        if resp.clicked() {
            save_edit(st, acts);
            st.note_picked = Some(uid.clone());
        }
        if resp.double_clicked() {
            st.note_edit = Some((uid.clone(), n.note.text.clone()));
            st.note_focus = true;
        }
    }
    crate::menus::right_click(&resp, |ui| {
        for (i, name) in NAMES.iter().enumerate() {
            let c = u8::try_from(i).unwrap_or(3);
            let clicked = ui
                .horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    ui.painter().rect(r, 3.0, paper(c, false), egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                    ui.selectable_label(n.note.color == c, tl!(name)).clicked()
                })
                .inner;
            if clicked {
                acts.push(Action::Run("note.update", json!({"uid": uid, "color": c})));
                ui.close();
            }
        }
        ui.separator();
        if ui.button(RichText::new(tl!("Delete")).color(t.danger)).clicked() {
            if editing {
                st.note_edit = None;
            }
            acts.push(Action::Run("note.delete", json!({"uid": uid})));
            ui.close();
        }
    });
    pressed
}

/// A note's files, when it has some: a paperclip and their number at its foot (left of its folded
/// corner), whose menu lists each with its size, to open or save. True when the pointer pressed
/// on it.
fn files(ui: &mut Ui, n: &mailcraft_engine::NoteRef<'_>, inner: egui::Rect, id: egui::Id, acts: &mut Vec<Action>) -> bool {
    let files = n.note.kept_files();
    if files.is_empty() {
        return false;
    }
    let count = files.len().to_string();
    // Placed as for left to right, mirrored over the note in Arabic and Hebrew.
    let m = crate::bidi::Mirror::new(inner);
    let chip = egui::Rect::from_min_size(egui::pos2(inner.right() - 52.0, inner.bottom() - 16.0), vec2(40.0, 16.0));
    let resp = ui.interact(m.rect(chip), id.with("files"), Sense::click()).on_hover_text(if files.len() == 1 {
        tl!("1 attachment").to_string()
    } else {
        tf!("{n} attachments", n = files.len())
    });
    let ink = if resp.hovered() { INK } else { INK.gamma_multiply(0.7) };
    let icon = egui::Rect::from_min_size(chip.min + vec2(4.0, 1.0), vec2(14.0, 14.0));
    icons::paint(ui.painter(), m.rect(icon), Icon::Attach, ink);
    let at = m.pos(egui::pos2(icon.right() + 3.0, chip.center().y));
    ui.painter().text(at, m.align(egui::Align2::LEFT_CENTER), count, theme::regular(crate::sizes::CAPTION), ink);
    let uid = &n.note.uid;
    crate::menus::drop_down(&resp).show(|ui| {
        for (index, f) in files.iter().enumerate() {
            ui.label(format!("{} ({})", f.file_name(), widgets::human_size(f.size())));
            ui.horizontal(|ui| {
                if ui.button(tl!("Open")).clicked() {
                    acts.push(Action::NoteFile { uid: uid.clone(), index, open: true });
                    ui.close();
                }
                if ui.button(tl!("Save as…")).clicked() {
                    acts.push(Action::NoteFile { uid: uid.clone(), index, open: false });
                    ui.close();
                }
            });
        }
    });
    resp.is_pointer_button_down_on() || resp.clicked()
}
