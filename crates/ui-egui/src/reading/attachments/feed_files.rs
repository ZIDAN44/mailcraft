//! The files a news feed's item comes with (a podcast's episode, issue #543): what each is, and
//! the way to download it, which nothing does by itself.

use std::sync::Arc;

use mailcraft_engine::FeedDownload;
use mailcraft_engine::mime::feed::file_name;
use mailcraft_engine::model::feed::FeedFile;

use super::*;

/// The height of a file's two lines and its buttons.
const ROW_H: f32 = 36.0;

/// The files of the item `key`, read from it once, not every frame.
fn files(ctx: &egui::Context, s: &Session, key: &MessageKey) -> Arc<Vec<FeedFile>> {
    type Kept = ((MessageKey, String), Arc<Vec<FeedFile>>);
    let id = egui::Id::unique("feed-item-files").with(ctx.viewport_id());
    // (A folder made again counts its keys from one: told by the item too.)
    let of = (key.clone(), s.summary(key).map(|m| m.message_id.clone()).unwrap_or_default());
    if let Some((was, files)) = ctx.data(|d| d.get_temp::<Kept>(id))
        && was == of
    {
        return files;
    }
    let files = Arc::new(s.feed_files(key));
    ctx.data_mut(|d| d.insert_temp(id, (of, files.clone())));
    files
}

/// The files of the item open, one under another.
pub(in crate::reading) fn strip(s: &Session, t: &Tokens, ui: &mut Ui, key: &MessageKey, acts: &mut Vec<Action>) {
    if !s.is_feed_item(key) {
        return;
    }
    let files = files(ui.ctx(), s, key);
    let item = s.summary(key).map(|m| m.message_id.as_str()).unwrap_or_default();
    for (index, f) in files.iter().enumerate() {
        let going = s.feed_downloads().iter().find(|d| d.item == item && d.url == f.url);
        card(s, t, ui, (key, index, f), going, acts);
        ui.add_space(8.0);
    }
}

fn card(
    s: &Session,
    t: &Tokens,
    ui: &mut Ui,
    (key, index, f): (&MessageKey, usize, &FeedFile),
    going: Option<&FeedDownload>,
    acts: &mut Vec<Action>,
) {
    let name = file_name(f);
    // What it is in few words: its size, as the feed says it, and where it comes from.
    let host = mailcraft_engine::model::feed::host_of(&f.url);
    let about = match going {
        Some(d) => crate::feeds::downloading(d),
        None if f.size > 0 => format!("{} · {host}", widgets::human_bytes(f.size)),
        None => host.to_string(),
    };
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(crate::sizes::SURFACE_RADIUS)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(crate::sizes::DIALOG_L));
            // (Of a height of its own: centred in all the room under it, it was out of sight.)
            ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), crate::bidi::row_from_end(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // Which file each button is for, to a screen reader.
                let described = |ui: &Ui, r: &egui::Response| ui.ctx().accesskit_node_builder(r.id, |n| n.set_description(name.as_str()));
                if let Some(d) = going {
                    let r = ui.button(tl!("Stop"));
                    described(ui, &r);
                    if r.clicked() {
                        acts.push(Action::Run("feed.stopFile", json!({"download": d.id})));
                    }
                } else {
                    for (label, open) in [("Open", true), ("Save as…", false)] {
                        let r = ui.add_enabled(!s.prefs.work_offline, egui::Button::new(tl!(label)));
                        described(ui, &r);
                        if r.clicked() {
                            acts.push(Action::FeedFile { key: key.clone(), index, open });
                        }
                    }
                }
                ui.with_layout(crate::bidi::row_from_start(egui::Align::Center), |ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    icons::paint(ui.painter(), ir, if going.is_some() { Icon::Download } else { Icon::File }, t.dim);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(egui::Label::new(RichText::new(&name).color(t.text)).truncate()).on_hover_text(f.url.as_str());
                        ui.add(egui::Label::new(RichText::new(&about).color(t.dim).small()).truncate());
                    });
                });
            });
            if let Some(d) = going {
                ui.add_space(6.0);
                let share = (d.total > 0).then(|| u16::try_from(d.done.min(d.total).saturating_mul(1000) / d.total).unwrap_or(1000));
                crate::progress::bar(ui, t, share, vec2(ui.available_width(), 4.0));
            }
        });
}
