//! Menus: drop-downs, right-click menus, the menus in them and drop-down lists, their items from the side the
//! interface's text starts on. egui puts every item at the left, whatever the language, so in
//! Arabic and Hebrew a menu's items were at its left and only its submenus' names at its right.
//! Every menu is opened through here; `tests::every_menu_is_mirrored` says where one isn't.

use egui::{InnerResponse, Popup, Response, Ui, WidgetText};

/// A column as wide as its widest item, each against the side the text starts on.
fn items() -> egui::Layout {
    egui::Layout::top_down_justified(if crate::i18n::current().rtl() { egui::Align::Max } else { egui::Align::Min })
}

/// The menu `button` drops down ([`Popup::menu`]).
pub fn drop_down(button: &Response) -> Popup<'static> {
    Popup::menu(button).layout(items())
}

/// What a right click on `on` opens ([`Response::context_menu`]).
pub fn right_click(on: &Response, add: impl FnOnce(&mut Ui)) -> Option<InnerResponse<()>> {
    Popup::context_menu(on).layout(items()).show(add)
}

/// A row of icons at the top of a right-click menu, for what's done most (issue #439, as
/// Thunderbird's message menu and Windows' File Explorer have it), each `(icon, its name
/// translated, whether it can be done now)`: as tall as a menu's controls, the icon in the text's
/// colour, its name on hover and to a screen reader; from the side the text starts on. Returns
/// the one clicked, by its place in `items`.
pub fn icon_row(ui: &mut Ui, t: &crate::theme::Tokens, items: &[(crate::icons::Icon, &str, bool)]) -> Option<usize> {
    let size = egui::vec2(crate::sizes::CONTROL_H, crate::sizes::PANE_CONTROL_H);
    let mut clicked = None;
    crate::bidi::horizontal(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, (icon, label, enabled)) in items.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(size, if *enabled { egui::Sense::click() } else { egui::Sense::hover() });
            crate::widgets::named(ui, &resp, label, *enabled, None);
            if *enabled && resp.hovered() {
                ui.painter().rect_filled(rect, f32::from(crate::sizes::CONTROL_RADIUS), t.hover);
            }
            crate::icons::paint(ui.painter(), crate::icons::centered(rect, 16.0), *icon, if *enabled { t.text } else { t.faint });
            let resp = resp.on_hover_text(*label);
            if *enabled && resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// Whether what `on` draws is lit: under the pointer, or what the right-click menu open is for
/// (the pointer is over the menu then, and nothing said whose it was).
pub fn lit(on: &Response) -> bool {
    on.hovered() || Popup::is_id_open(&on.ctx, Popup::default_response_id(on))
}

/// A menu within a menu ([`Ui::menu_button`]).
pub fn submenu<R>(ui: &mut Ui, label: impl Into<WidgetText>, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>> {
    ui.menu_button(label.into(), |ui| ui.with_layout(items(), add).inner)
}

/// A drop-down list's choices, laid out as a menu's items are.
pub trait Choices {
    /// `ComboBox::show_ui`, the choices from the side the text starts on.
    fn show_choices<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>>;
}

impl Choices for egui::ComboBox<'_> {
    fn show_choices<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<Option<R>> {
        self.show_ui(ui, |ui| ui.with_layout(items(), add).inner)
    }
}

#[cfg(test)]
mod tests {
    /// No menu or list is opened with egui's own calls, which leave its items at the left in Arabic and
    /// Hebrew.
    #[test]
    fn every_menu_is_mirrored() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut dirs, mut wrong) = (vec![src], Vec::new());
        while let Some(dir) = dirs.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|x| x == "rs") && !path.ends_with("look/menus.rs") && !path.ends_with("backstage/tests.rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (n, line) in text.lines().enumerate() {
                        if ["Popup::menu(", "Popup::context_menu(", ".context_menu(", ".menu_button(", ".show_ui("].iter().any(|c| line.contains(c)) {
                            wrong.push(format!("{}:{}", path.display(), n + 1));
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "open these through crate::menus: {wrong:#?}");
    }
}
