//! Reactions under a message (issue #39): the emoji others sent in answer to it, each with how
//! many and who, and a button to send one, as Outlook offers its reactions beside Reply.

use std::sync::Arc;

use egui::{Sense, Ui, vec2};
use mailcraft_engine::model::MessageKey;
use mailcraft_engine::{Reactions, Session};
use serde_json::json;

/// An emoji's size on a reaction's chip: a picture, bigger than the words beside it (not one of
/// the type ramp's sizes, which are for text).
const EMOJI_SIZE: f32 = 18.0;

use crate::icons::{self, Icon};
use crate::theme::Tokens;
use crate::{Action, widgets};

/// The React button, beside Forward: a menu of the six reactions.
pub(crate) fn react_button(ui: &mut Ui, t: &Tokens, acts: &mut Vec<Action>) {
    let b = widgets::icon_action(ui, Icon::Smile, "React", t);
    crate::menus::drop_down(&b).show(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for emoji in mailcraft_engine::mime::REACTIONS {
                let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, f32::from(crate::sizes::CONTROL_RADIUS), t.hover);
                }
                let r = rect.shrink(5.0);
                if !crate::faces::paint(ui.painter(), r, emoji) {
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, emoji, crate::theme::regular(EMOJI_SIZE), t.text);
                }
                widgets::named(ui, &resp, emoji, true, None);
                if resp.clicked() {
                    acts.push(Action::Run("mail.react", json!({"emoji": emoji})));
                    ui.close();
                }
            }
        });
    });
}

/// The reactions answering the message: one chip per emoji, with how many sent it; who, when
/// pointed at. A chip of the user's own is drawn marked; clicking one sends that reaction too.
pub(crate) fn reactions_row(s: &Session, t: &Tokens, ui: &mut Ui, key: &MessageKey, acts: &mut Vec<Action>) {
    // Gathered again only when what they come from moved (it took a millisecond a frame).
    let stamp = s.reactions_stamp(key);
    // Kept per place it's drawn (a message's window has its own); which message is in the stamp.
    let id = ui.scope_id().with("reactions-found");
    let kept = ui.data(|d| d.get_temp::<(u64, Arc<Vec<Reactions>>)>(id)).filter(|(at, _)| *at == stamp);
    let all = match kept {
        Some((_, all)) => all,
        None => {
            let all = Arc::new(s.reactions(key));
            ui.data_mut(|d| d.insert_temp(id, (stamp, all.clone())));
            all
        }
    };
    if all.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for r in all.iter().take(12) {
            // The emoji drawn when it's one of the six, else as text; then how many.
            let drawn = crate::faces::drawn(&r.emoji);
            let text = if drawn { r.people.len().to_string() } else { format!("{} {}", r.emoji, r.people.len()) };
            let galley = ui.painter().layout_no_wrap(text, crate::theme::regular(crate::sizes::BODY), t.text);
            let art = if drawn { 18.0 } else { 0.0 };
            let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(16.0 + art, 8.0), Sense::click());
            let fill = if r.mine {
                t.accent.gamma_multiply(0.18)
            } else if resp.hovered() {
                t.hover
            } else {
                t.surface
            };
            let stroke = egui::Stroke::new(1.0, if r.mine { t.accent } else { t.border });
            ui.painter().rect(rect, 12.0, fill, stroke, egui::StrokeKind::Inside);
            if drawn {
                let face = egui::Rect::from_min_size(egui::pos2(rect.min.x + 7.0, rect.center().y - 8.0), vec2(16.0, 16.0));
                crate::faces::paint(ui.painter(), face, &r.emoji);
            }
            ui.painter().galley(egui::pos2(rect.min.x + 8.0 + art, rect.center().y - galley.size().y / 2.0), galley, t.text);
            let who = r.people.join(", ");
            let said = tf!("Reacted with {emoji}: {people}", emoji = r.emoji, people = who);
            widgets::named(ui, &resp, &said, true, None);
            let resp = resp.on_hover_text(said);
            if resp.clicked() && !r.mine {
                acts.push(Action::Run("mail.react", json!({"emoji": r.emoji})));
            }
        }
        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        icons::paint(ui.painter(), ir, Icon::Smile, t.dim);
    });
    ui.add_space(6.0);
}
