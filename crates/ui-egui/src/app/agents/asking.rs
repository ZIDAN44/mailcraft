//! The question an AI agent's command waits on (issue #255): Allow, Always allow or Deny, in a
//! window of its own over other apps', as Reminders is. It comes up without taking the keyboard
//! (typing in another app went on in it, and could have answered it), with MailCraft left as it
//! is, minimized or behind; a notification with a sound says so, in front too.

use super::*;
use crate::app::{close_on_cmd_w, forget_open, opening, track_place};
use crate::widgets::{ButtonKind, dialog_button};

/// The kind its place is kept under (`UiState::places`).
const PLACE: &str = "agent-question";

/// What the user answered, and whether it's for that command from then on.
type Answer = Option<(bool, bool)>;

pub(crate) fn viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("agents-asking-window")
}

impl MailApp {
    /// The commands agents asked to run, waiting for the user, and those awaiting a server's
    /// answer: in `logic`, which runs with MailCraft minimized or hidden too, where the question
    /// has a window of its own; in `ui` inside a page.
    pub(crate) fn agents_asking(&mut self, ctx: &egui::Context, in_logic: bool) {
        if ctx.embed_viewports() == in_logic {
            return;
        }
        if self.agents_settling() {
            // By the clock: with MailCraft minimized, `logic` has the last pass's time.
            self.agents_settle(self.session.clock.now);
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.agents_recheck();
        let Some(ask) = self.ui.agents.asks.first().cloned() else {
            forget_open(ctx, viewport());
            return;
        };
        // Easy to miss (issue #255: calls timed out waiting): each ask, as it comes up, is said in
        // a notification that sounds, and the taskbar shows it.
        if ask.ticket != self.ui.agents.announced {
            self.ui.agents.announced = ask.ticket;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
            let mut body = wants(&ask);
            for line in ask.about.iter().take(3) {
                body.push('\n');
                body.push_str(line);
            }
            self.services.notify_reminder(tl!("An AI agent asks"), &body);
        }
        // By the agent's own message, as it was asked about.
        let always = self.in_agents_turn(&ask.command, |app| !app.agent_still_asks(&ask.command, Some(&ask.params)));
        let title = tl!("An AI agent asks");
        let answer = if in_logic {
            let zoom = ctx.zoom_factor();
            let mut builder = reminders::own_window(title, zoom);
            if opening(ctx, viewport())
                && let Some(at) = reminders::left_at(&self.ui.places, PLACE, zoom)
            {
                builder = builder.with_position(at);
            }
            let fill = self.ui.tokens.surface;
            ctx.show_viewport_immediate(viewport(), builder, |ui, _| {
                close_on_cmd_w(ui.ctx());
                track_place(&mut self.ui.places, PLACE, ui);
                let margin = reminders::MARGIN;
                let frame = egui::Frame::new().fill(fill).inner_margin(margin);
                let (answer, tall) = egui::CentralPanel::default().frame(frame).show(ui, |ui| self.agent_question_body(ui, &ask, always)).inner;
                reminders::fit_height(ui, tall + 2.0 * f32::from(margin));
                // Closed unanswered, it isn't allowed: the agent is told now, not in ten minutes.
                let closed = ui.input(|i| i.viewport().close_requested());
                answer.or(closed.then_some((false, false)))
            })
        } else {
            egui::Window::new(title)
                .id(egui::Id::unique("agents-asking"))
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -40.0))
                .show(ctx, |ui| {
                    ui.set_max_width(crate::sizes::DIALOG_M);
                    self.agent_question_body(ui, &ask, always).0
                })
                .and_then(|r| r.inner)
                .flatten()
        };
        if let Some((allow, always)) = answer {
            self.agent_decide(ask.ticket, allow, always);
            ctx.request_repaint();
        }
    }

    /// The question's words and buttons: the answer, and how tall it is with what scrolls whole
    /// (to its most), however tall its window is now.
    fn agent_question_body(&mut self, ui: &mut Ui, ask: &AgentAsk, always_offered: bool) -> (Answer, f32) {
        let t = self.ui.tokens;
        let top = ui.cursor().top();
        // Asked again, changed, or another come to the front: Allow waits a moment. By this
        // window's own time, which goes on with MailCraft minimized.
        let now = ui.input(|i| i.time);
        if self.ui.agents.front != ask.ticket {
            (self.ui.agents.front, self.ui.agents.front_since) = (ask.ticket, now);
        }
        let new_in_front = now - self.ui.agents.front_since < ALLOW_HOLD;
        let held =
            new_in_front || (ask.changed && self.ui.agents.asks.first_mut().is_some_and(|a| now - *a.held_from.get_or_insert(now) < ALLOW_HOLD));
        if held {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(ALLOW_HOLD));
        }
        ui.add(egui::Label::new(RichText::new(wants(ask)).strong()).wrap());
        if ask.changed {
            let changed = if ask.command == "compose.send" {
                tl!("The message changed after you were asked. This is what Send sends now:")
            } else {
                tl!("What it acts on changed after you were asked. This is what it does now:")
            };
            ui.add(egui::Label::new(RichText::new(changed).color(t.warn)).wrap());
        }
        // What it's about, in words, scrolled where it's long (Allow stays in sight); the command
        // and its params as sent, folded away.
        let mut hidden = 0.0;
        let mut scrolled = |ui: &mut Ui, id: &str, add: &mut dyn FnMut(&mut Ui)| {
            let most = crate::sizes::SCROLLED_MAX_H;
            ui.scope(|ui| {
                // Its scroll bar beside the words, at the window's edge: floating, it was drawn
                // against them (issue #255).
                crate::theme::solid_scroll_bars(ui);
                let area = egui::ScrollArea::vertical().id_salt((id, ask.ticket)).auto_shrink([false, true]);
                let out = area.max_height(most).min_scrolled_height(0.0).show(ui, |ui| add(ui));
                hidden += (out.content_size.y.min(most) - out.inner_rect.height()).max(0.0);
            });
        };
        scrolled(ui, "agent-ask-about", &mut |ui| {
            for line in &ask.about {
                ui.add(egui::Label::new(RichText::new(line.as_str()).color(t.text)).wrap());
            }
        });
        egui::CollapsingHeader::new(tl!("Details")).id_salt(("agent-ask", ask.ticket)).default_open(ask.about.is_empty()).show(ui, |ui| {
            ui.label(RichText::new(ask.command.as_str()).monospace().color(t.dim));
            if ask.params.as_object().is_some_and(|o| !o.is_empty()) {
                scrolled(ui, "agent-ask-params", &mut |ui| {
                    ui.add(egui::Label::new(RichText::new(ask.shown.as_str()).monospace().small()).wrap());
                });
            }
        });
        ui.add_space(crate::sizes::GAP_S);
        let mut answer = None;
        let buttons = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(crate::sizes::GAP_S, crate::sizes::GAP_S);
            if dialog_button(ui, ButtonKind::Primary, "Allow", &t, !held).clicked() {
                answer = Some((true, false));
            }
            // Not for what's asked about however agents are allowed: it would ask again.
            if always_offered
                && dialog_button(ui, ButtonKind::Secondary, "Always allow", &t, !held)
                    .on_hover_text(tl!("Agents run this command from now on without asking"))
                    .clicked()
            {
                answer = Some((true, true));
            }
            if dialog_button(ui, ButtonKind::Secondary, "Deny", &t, true).clicked() {
                answer = Some((false, false));
            }
        });
        // Under the buttons: over them, another ask coming moved them down as one was clicked.
        let mut foot = buttons.response.rect.bottom();
        if self.ui.agents.asks.len() > 1 {
            foot = ui.label(RichText::new(tf!("{n} more waiting", n = self.ui.agents.asks.len() - 1)).color(t.dim).small()).rect.bottom();
        }
        // (Its last row's foot: the panel it's in is as tall as the window.)
        (answer, foot - top + hidden)
    }
}

/// What it asks, and by whom: the name the agent gives itself, when it gives one (issue #255:
/// with more than one, which asked wasn't said). It's the agent's own word, so it's in quotes.
fn wants(ask: &AgentAsk) -> String {
    let command = tl!(ask.label);
    if ask.by.is_empty() {
        tf!("An AI agent wants to: {command}", command = command)
    } else {
        tf!("“{agent}”, an AI agent, wants to: {command}", agent = ask.by, command = command)
    }
}
