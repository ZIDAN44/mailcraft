//! A task dragged to another heading of the list (issue #325), as Outlook's Tasks takes one
//! dragged from group to group: a line round the group it would go in, and dropped there it takes
//! what the heading stands for. Over a heading that stands for nothing it can take (Overdue), and
//! over its own, nothing is outlined and a drop does nothing.

use egui::{Rect, Ui, pos2, vec2};
use mailcraft_engine::{Session, TaskLine};
use serde_json::json;

use crate::theme::Tokens;
use crate::{Action, UiState};

/// How near the list's top or bottom a dragged task scrolls it.
const BAND: f32 = 28.0;

/// The task dragged, and the heading it was dragged from.
pub(super) struct DragTask {
    uid: String,
    from: Option<String>,
    title: String,
}

/// The list's lines and where each starts, down from its top.
pub(super) struct Lines<'a> {
    pub(super) list: &'a [TaskLine],
    pub(super) tops: &'a [f32],
    pub(super) end: f32,
}

impl Lines<'_> {
    /// The heading line `k` is under, or is.
    fn heading(&self, k: usize) -> Option<(usize, &str)> {
        self.list.get(..=k)?.iter().enumerate().rev().find_map(|(i, l)| match l {
            TaskLine::Heading { key, .. } => Some((i, key.as_str())),
            TaskLine::Task { .. } => None,
        })
    }

    pub(super) fn key_over(&self, k: usize) -> Option<String> {
        self.heading(k).map(|(_, key)| key.to_string())
    }

    /// The group at `y` down the list: its key, and where it starts and ends.
    fn group_at(&self, y: f32) -> Option<(&str, f32, f32)> {
        if y < 0.0 || y >= self.end {
            return None;
        }
        let k = self.tops.partition_point(|t| *t <= y).checked_sub(1)?;
        let (at, key) = self.heading(k)?;
        let next = self.list.iter().enumerate().skip(at + 1).find(|(_, l)| matches!(l, TaskLine::Heading { .. })).map(|(i, _)| i);
        let end = next.and_then(|i| self.tops.get(i).copied()).unwrap_or(self.end);
        Some((key, self.tops.get(at).copied()?, end))
    }
}

/// A row picked up: it's the one picked, and goes with the pointer.
pub(super) fn picked_up(resp: &egui::Response, st: &mut UiState, uid: &str, title: &str, from: Option<String>) {
    if resp.drag_started() {
        st.task = Some(uid.to_string());
        resp.dnd_set_drag_payload(DragTask { uid: uid.to_string(), from, title: title.to_string() });
    }
}

/// Where the task dragged would go, outlined, and its change once dropped. After the rows are
/// drawn; `top` is where the first is, scrolled as they are.
pub(super) fn drop_on(s: &Session, t: &Tokens, ui: &Ui, top: f32, lines: &Lines<'_>, acts: &mut Vec<Action>) {
    let ctx = ui.ctx();
    let (Some(task), Some(p)) = (egui::DragAndDrop::payload::<DragTask>(ctx), ctx.pointer_latest_pos()) else { return };
    egui::Tooltip::always_open(ctx.clone(), ui.layer_id(), ui.scope_id().with("task-drag"), egui::PopupAnchor::Pointer).show(|ui| {
        ui.add(egui::Label::new(task.title.as_str()).truncate());
    });
    let view = ui.clip_rect();
    if !view.contains(p) {
        return;
    }
    let dy = crate::reading::text_selection::edge_delta(p.y, view, BAND, ui.input(|i| i.stable_dt));
    let more = if dy > 0.0 { top < view.top() - 0.5 } else { top + lines.end > view.bottom() + 0.5 };
    if dy != 0.0 && more {
        ui.scroll_with_delta_animation(vec2(0.0, dy), egui::style::ScrollAnimation::none());
        ctx.request_repaint();
    }
    let Some((to, from_y, to_y)) = lines.group_at(p.y - top) else { return };
    let takes = s.task_regrouped(&task.uid, task.from.as_deref(), to).is_ok_and(|c| c.as_object().is_some_and(|c| !c.is_empty()));
    if !takes {
        return;
    }
    let x = ui.max_rect().x_range();
    let group = Rect::from_min_max(pos2(x.min, top + from_y), pos2(x.max, top + to_y)).intersect(view);
    ui.painter().rect_stroke(group.shrink(1.0), crate::sizes::CONTROL_RADIUS, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    if ui.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(ctx);
        acts.push(Action::Run("task.regroup", json!({"uid": task.uid, "from": task.from, "group": to})));
    }
}
