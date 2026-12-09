//! Keyboard shortcuts (issue #414): every key in force and what it does, the user's own from
//! `keymap.json` first. To look at: the file is what changes them.

use super::*;
use crate::app::keys::keymap::{Bound, FILE, Keymap};

/// The keys, as they were when the list was opened: each as it's pressed, and what it does.
#[derive(Clone, Debug, Default)]
pub struct KeyList {
    /// From `keymap.json`: the command by its id, with its params, as the file has it.
    pub own: Vec<(String, String)>,
    /// MailCraft's, less those the file takes over or away.
    pub built_in: Vec<(String, &'static str)>,
}

impl KeyList {
    pub(crate) fn new(reg: &mailcraft_engine::Registry, map: &Keymap) -> KeyList {
        let mut own: Vec<(String, String)> = map
            .entries()
            .filter_map(|(keys, bound)| match bound {
                Bound::Run { id, params: Some(p) } => Some((pressed(&keys), format!("{id} {p}"))),
                Bound::Run { id, params: None } => Some((pressed(&keys), id.to_string())),
                Bound::Off => None,
            })
            .collect();
        own.sort();
        let kept = |k: &&str| map.key(k).is_none() && !map.begins_pair(k);
        // The Quick Steps' nine as one line.
        let step = |c: &&mailcraft_engine::CommandSpec| c.id.starts_with("quickStep.");
        let steps = reg.all().iter().filter(|c| !c.shortcut.is_empty()).filter(step).filter(|c| kept(&c.shortcut)).map(|c| pressed(c.shortcut));
        let steps: Vec<String> = steps.collect();
        let built_in = reg.all().iter().filter(|c| !c.shortcut.is_empty() && !step(c)).filter_map(|c| {
            let keys: Vec<String> = c.shortcut.split(" / ").filter(kept).map(pressed).collect();
            (!keys.is_empty()).then(|| (keys.join(", "), c.label))
        });
        let mut built_in: Vec<(String, &'static str)> = built_in.collect();
        if let (Some(first), Some(last)) = (steps.first(), steps.last()) {
            let keys = if steps.len() == 9 { format!("{first} – {}", last.rsplit('+').next().unwrap_or(last)) } else { steps.join(", ") };
            built_in.push((keys, "Quick steps"));
        }
        KeyList { own, built_in }
    }
}

/// A shortcut as it's pressed here: the registry's `Mod` is Ctrl, or Cmd on a Mac.
fn pressed(keys: &str) -> String {
    let named = keys.replace("Mod+", if cfg!(target_os = "macos") { "Cmd+" } else { "Ctrl+" });
    named.replace("PageDown", "Page Down").replace("PageUp", "Page Up").replace("Plus", "+").replace("Minus", "-").replace("Equals", "=")
}

pub(super) fn show(ui: &mut Ui, f: &KeyList, t: &Tokens) -> bool {
    ui.set_width(crate::sizes::DIALOG_L);
    title(ui, t, "Keyboard shortcuts");
    if !f.own.is_empty() {
        heading(ui, t, &tf!("Yours, from {file}", file = FILE));
        rows(ui, t, "own-keys", f.own.iter().map(|(k, what)| (k.as_str(), what.as_str())));
        ui.add_space(crate::sizes::GAP_M);
        heading(ui, t, tl!("MailCraft's"));
    }
    rows(ui, t, "built-in-keys", f.built_in.iter().map(|(k, what)| (k.as_str(), tl!(what))));
    ui.add_space(crate::sizes::GAP_M);
    close_row(ui)
}

fn heading(ui: &mut Ui, t: &Tokens, words: &str) {
    ui.label(RichText::new(words).font(theme::semibold(crate::sizes::CAPTION)).color(t.dim));
    ui.add_space(4.0);
}

fn rows<'a>(ui: &mut Ui, t: &Tokens, id: &str, rows: impl Iterator<Item = (&'a str, &'a str)>) {
    let keys_w = 190.0;
    let what_w = (ui.available_width() - keys_w - crate::sizes::GAP_M).max(120.0);
    crate::widgets::Grid::new(id).num_columns(2).spacing(vec2(crate::sizes::GAP_M, 6.0)).show(ui, |g| {
        for (keys, what) in rows {
            g.cell(|ui| {
                ui.set_width(keys_w);
                ui.add(egui::Label::new(RichText::new(keys).color(t.text)).wrap());
            });
            g.cell(|ui| {
                ui.set_width(what_w);
                ui.add(egui::Label::new(RichText::new(what).color(t.dim)).wrap());
            });
            g.end_row();
        }
    });
}
