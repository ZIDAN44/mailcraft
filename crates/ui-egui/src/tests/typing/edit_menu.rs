//! The Mac menu bar's Edit items, done by the text box being typed in (the search box here).

use super::*;
use crate::{EditItem, edit_item_input};

/// A clipboard holding text.
struct Board(Option<String>);

impl crate::ClipboardRead for Board {
    fn files(&mut self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    fn paste(&mut self) -> Option<Event> {
        self.0.clone().map(Event::Paste)
    }
}

/// A frame `t` seconds in, its input `events` and then `item` done in it, then MailCraft's
/// clipboard keys, as a Mac window's input hooks run them; what it copied. Seconds apart, so the
/// text box's undo keeps each change apart.
fn at(ctx: &egui::Context, a: &mut MailApp, board: &mut Board, t: f64, events: Vec<Event>, item: Option<EditItem>) -> Option<String> {
    let mut input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        time: Some(t),
        events,
        ..Default::default()
    };
    if let Some(item) = item {
        edit_item_input(&mut input, item);
    }
    crate::clipboard_keys(ctx, &mut input, board);
    let mut out = ctx.run_ui(input, |ui| a.ui(ui));
    out.textures_delta.clear();
    out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
}

/// Select all, Copy, Cut, Undo, Redo and Paste do in the search box what ⌘A, ⌘C, ⌘X, ⌘Z, ⇧⌘Z
/// and ⌘V do.
#[test]
fn the_edit_items_act_on_the_text_box_being_typed_in() {
    let (mut a, _) = app("edit-menu");
    let ctx = egui::Context::default();
    let mut board = Board(Some("pasted".into()));
    let mut t = 0.0;
    let mut step = |a: &mut MailApp, events: Vec<Event>, item: Option<EditItem>| {
        t += 2.0;
        let copied = at(&ctx, a, &mut board, t, events, item);
        t += 2.0;
        at(&ctx, a, &mut board, t, vec![], None);
        copied
    };
    step(&mut a, vec![], None);
    step(&mut a, vec![key(Key::E, Modifiers::COMMAND)], None);
    step(&mut a, vec![Event::Text("budget".into())], None);
    assert_eq!(a.ui.search_text, "budget");
    step(&mut a, vec![], Some(EditItem::SelectAll));
    assert_eq!(step(&mut a, vec![], Some(EditItem::Copy)).as_deref(), Some("budget"));
    assert_eq!(a.ui.search_text, "budget", "copying leaves the text");
    assert_eq!(step(&mut a, vec![], Some(EditItem::Cut)).as_deref(), Some("budget"));
    assert_eq!(a.ui.search_text, "");
    step(&mut a, vec![], Some(EditItem::Undo));
    assert_eq!(a.ui.search_text, "budget");
    step(&mut a, vec![], Some(EditItem::Redo));
    assert_eq!(a.ui.search_text, "");
    step(&mut a, vec![], Some(EditItem::Paste));
    assert_eq!(a.ui.search_text, "pasted");
}
