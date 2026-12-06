//! Customize toolbar (issue #380): a module's toolbar, its buttons put in an order of the user's
//! own, some taken off and others added, or its own again. Each change shows at once (a setting,
//! with no Save); what was taken off, or the set before Reset, comes back with Undo.

use mailcraft_engine::Module;
use mailcraft_engine::toolbar::{TOOLBAR_MODULES, ToolbarItem, toolbar_code, toolbar_items, toolbar_shown};

use super::*;

/// The dialog: the module whose toolbar it changes.
#[derive(Clone, Debug)]
pub struct ToolbarForm {
    pub module: Module,
}

/// What Undo puts back: the module's set as it was, and what was done to it (shown over the list).
#[derive(Clone)]
struct Undone {
    module: Module,
    before: Vec<&'static str>,
    said: String,
}

pub(super) fn customize(ui: &mut Ui, f: &mut ToolbarForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_L);
    title(ui, t, "Customize toolbar");
    ui.label(RichText::new(tl!("The buttons on the Home tab, in their order. Changes show at once.")).color(t.dim).small());
    ui.add_space(crate::sizes::GAP_M);
    // Which module's.
    let l = ui.label(tl!("Toolbar"));
    let name = |m: Module| tl!(module_name(m));
    let modules: Vec<Module> = TOOLBAR_MODULES.iter().map(|(m, _)| *m).collect();
    let r = egui::ComboBox::from_id_salt("toolbar-module")
        .width(ui.available_width())
        .selected_text(name(f.module))
        .show_choices(ui, |ui| {
            for m in &modules {
                ui.selectable_value(&mut f.module, *m, name(*m));
            }
        })
        .response
        .labelled_by(l.id);
    crate::drop_down::keys(ui, &r, &mut f.module, &modules);
    ui.add_space(crate::sizes::GAP_M);
    let module = f.module;
    let code = toolbar_code(module);
    let on: Vec<ToolbarItem> = toolbar_shown(module, s.prefs.toolbars.get(code));
    let ids: Vec<&'static str> = on.iter().map(|i| i.id).collect();
    // What was just changed, with Undo.
    if let Some(u) = deleted::last::<Undone>(ui, "toolbar")
        && undo_line(ui, t, &u.said)
    {
        deleted::forget::<Undone>(ui, "toolbar");
        acts.push(set(u.module, &u.before));
    }
    let mut change: Option<(Vec<&'static str>, Option<String>)> = None;
    heading(ui, t, "On the toolbar");
    // The rows drawn, by place, for a button dragged to another.
    let mut rows: Vec<(usize, egui::Rect)> = Vec::new();
    list(ui, t, "toolbar-on", on.len(), |ui, row, n| {
        let Some(item) = on.get(n) else { return };
        // Dragged by its row to another place (its buttons, over the row, take their clicks).
        let held = ui.interact(row, egui::Id::unique(("toolbar-row", n)), Sense::drag() - Sense::FOCUSABLE).on_hover_cursor(egui::CursorIcon::Grab);
        if held.drag_started() {
            ui.data_mut(|d| d.insert_temp(egui::Id::unique(DRAGGED), n));
        }
        rows.push((n, row));
        widgets::row_actions(ui, row, |ui| {
            if widgets::tiny_icon_button(ui, Icon::Close, "Remove", t).clicked() {
                let mut now = ids.clone();
                now.remove(n);
                change = Some((now, Some(tf!("“{name}” taken off the toolbar.", name = tl!(item.label)))));
            }
            let last = n + 1 >= on.len();
            if ui.add_enabled_ui(!last, |ui| widgets::tiny_icon_button(ui, Icon::ChevronDown, "Move down", t)).inner.clicked() {
                let mut now = ids.clone();
                now.swap(n, n + 1);
                change = Some((now, None));
            }
            if ui.add_enabled_ui(n > 0, |ui| widgets::tiny_icon_button(ui, Icon::ChevronUp, "Move up", t)).inner.clicked()
                && let Some(to) = n.checked_sub(1)
            {
                let mut now = ids.clone();
                now.swap(n, to);
                change = Some((now, None));
            }
        });
        name_of(ui, t, item);
    });
    if let Some(now) = dragged(ui, t, &ids, &rows) {
        change = Some((now, None));
    }
    if on.is_empty() {
        ui.label(RichText::new(tl!("No buttons on this toolbar. Add one from those below.")).color(t.faint));
    }
    ui.add_space(crate::sizes::GAP_M);
    let more: Vec<&ToolbarItem> = toolbar_items(module).iter().filter(|i| !ids.contains(&i.id)).collect();
    if !more.is_empty() {
        heading(ui, t, "More buttons");
        list(ui, t, "toolbar-more", more.len(), |ui, row, n| {
            let Some(item) = more.get(n) else { return };
            widgets::row_actions(ui, row, |ui| {
                if widgets::tiny_icon_button(ui, Icon::Plus, "Add", t).clicked() {
                    let mut now = ids.clone();
                    now.push(item.id);
                    change = Some((now, None));
                }
            });
            name_of(ui, t, item);
        });
    }
    if let Some((now, said)) = change {
        match said {
            Some(said) => deleted::remember(ui, "toolbar", Undone { module, before: ids.clone(), said }),
            None => deleted::forget::<Undone>(ui, "toolbar"),
        }
        acts.push(set(module, &now));
    }
    ui.add_space(crate::sizes::GAP_M);
    // Its own buttons again (Outlook's Reset): with Undo, as it asks nothing first.
    let own = !s.prefs.toolbars.contains_key(code);
    button_row_from(
        ui,
        |ui| {
            if widgets::secondary_button(ui, "Reset toolbar", t, !own).on_hover_text(tl!("Its own buttons, in their own order")).clicked() {
                let said = tl!("The toolbar has its own buttons again.").to_string();
                deleted::remember(ui, "toolbar", Undone { module, before: ids.clone(), said });
                acts.push(Action::Run("view.toolbar", json!({"module": code, "reset": true})));
            }
        },
        |ui| !widgets::secondary_button(ui, "Close", t, true).clicked(),
    )
}

/// The module's name, as the module switch says it.
fn module_name(m: Module) -> &'static str {
    match m {
        Module::Mail => "Mail",
        Module::Calendar => "Calendar",
        Module::People => "People",
        Module::Tasks => "Tasks",
        Module::Notes => "Notes",
    }
}

/// Where the place of the button being dragged is kept, from its press to its release.
const DRAGGED: &str = "toolbar-dragged";

/// A button being dragged on the list (`rows`: the rows drawn, by place, over `ids`): while it
/// is, a line where it would go; let go there, the new order (`None` while held, or where it
/// was). It goes before the first row whose middle is below the pointer, past the last after it.
fn dragged(ui: &Ui, t: &Tokens, ids: &[&'static str], rows: &[(usize, egui::Rect)]) -> Option<Vec<&'static str>> {
    let key = egui::Id::unique(DRAGGED);
    let from: usize = ui.data(|d| d.get_temp(key))?;
    let let_go = !ui.input(|i| i.pointer.any_down());
    if let_go {
        ui.data_mut(|d| d.remove::<usize>(key));
    }
    let pointer = ui.input(|i| i.pointer.interact_pos());
    // The list changed meanwhile (another module's), or nothing to point with: no move.
    let (Some(p), Some((_, first)), Some((last, end))) = (pointer, rows.first(), rows.last()) else { return None };
    if from >= ids.len() {
        ui.data_mut(|d| d.remove::<usize>(key));
        return None;
    }
    let below = rows.iter().find(|(_, r)| r.center().y > p.y);
    let to = below.map_or(last.saturating_add(1), |(n, _)| *n);
    if let_go {
        let mut now = ids.to_vec();
        let item = now.remove(from);
        let at = if to > from { to - 1 } else { to };
        now.insert(at.min(now.len()), item);
        return (now != ids).then_some(now);
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let y = below.map_or(end.bottom(), |(_, r)| r.top());
    ui.painter().line_segment([egui::pos2(first.left() + 4.0, y), egui::pos2(first.right() - 4.0, y)], egui::Stroke::new(2.0, t.accent));
    None
}

/// `module`'s toolbar given these buttons.
fn set(module: Module, ids: &[&'static str]) -> Action {
    Action::Run("view.toolbar", json!({"module": toolbar_code(module), "items": ids}))
}

/// A list's name over it.
fn heading(ui: &mut Ui, t: &Tokens, words: &str) {
    ui.label(RichText::new(tl!(words)).font(theme::semibold(crate::sizes::CAPTION)).color(t.dim));
    ui.add_space(4.0);
}

/// A list of `n` rows in a frame (as the Rules list), each drawn by `row` given its place.
fn list(ui: &mut Ui, t: &Tokens, id: &str, n: usize, mut row: impl FnMut(&mut Ui, egui::Rect, usize)) {
    if n == 0 {
        return;
    }
    egui::Frame::new().stroke(egui::Stroke::new(1.0, t.border)).corner_radius(crate::sizes::SURFACE_RADIUS).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt(id).max_height(220.0).auto_shrink([false, true]).show_rows(ui, 32.0, n, |ui, range| {
            for i in range {
                let (rect, hover) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                if hover.hovered() {
                    ui.painter().rect_filled(rect, 0.0, t.hover_row);
                } else if i % 2 == 1 {
                    ui.painter().rect_filled(rect, 0.0, t.chrome);
                }
                let mut inner = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((id, i))
                        .max_rect(rect.shrink2(vec2(8.0, 0.0)))
                        .layout(crate::bidi::row_from_end(egui::Align::Center)),
                );
                inner.spacing_mut().item_spacing.x = 6.0;
                row(&mut inner, rect, i);
            }
        });
    });
}

/// A button's icon and name, from the row's start.
fn name_of(ui: &mut Ui, t: &Tokens, item: &ToolbarItem) {
    ui.with_layout(crate::bidi::row_from_start(egui::Align::Center), |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::app::toolbar_icon(item.id), t.dim);
        ui.add(egui::Label::new(RichText::new(tl!(item.label)).color(t.text)).selectable(false).truncate());
    });
}

/// "Done this. Undo": whether Undo was clicked (`said`, in the language shown).
fn undo_line(ui: &mut Ui, t: &Tokens, said: &str) -> bool {
    let mut undo = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(said).color(t.dim));
        undo = ui.add(egui::Link::new(RichText::new(tl!("Undo")).color(t.accent))).clicked();
    });
    ui.add_space(4.0);
    undo
}
