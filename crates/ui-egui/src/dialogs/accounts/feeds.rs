//! News feeds (issue #543): one followed by its address, and one or all of them left.

use mailcraft_engine::model::feed::feed_link;

use super::*;

impl Dialog {
    /// Follow a feed: its address, and what to call it.
    pub fn add_feed() -> Dialog {
        Dialog::AddFeed { url: String::new(), name: String::new(), error: None }
    }
}

pub(in crate::dialogs) fn draw(ui: &mut Ui, d: &mut Dialog, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    match d {
        Dialog::AddFeed { url, name, error } => {
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, "Add feed");
            let about = tl!(
                "New items come into a folder of their own, kept on this computer. The feed is read again every hour, or less often if it asks for that."
            );
            ui.add(egui::Label::new(RichText::new(about).color(t.dim)).wrap());
            ui.add_space(16.0);
            let l = label_over(ui, t, "Address of an RSS or Atom feed");
            let before = url.clone();
            let r = ui.add(widgets::line_edit(url).hint_text("https://example.com/feed.xml").desired_width(f32::INFINITY)).labelled_by(l);
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            // What was wrong with the address typed before says nothing of this one.
            if *url != before {
                *error = None;
            }
            if let Some(e) = error {
                ui.add_space(4.0);
                field_error(ui, t, e);
            }
            ui.add_space(16.0);
            let l = label_over(ui, t, "Name (optional)");
            let _ = ui.add(widgets::line_edit(name).desired_width(f32::INFINITY)).labelled_by(l);
            let ready = feed_link(url).is_some();
            let enter = super::super::frame::enter_pressed(ui);
            let (ok, cancel) = buttons(ui, t, "Add", ready);
            if (ok || enter) && ready {
                acts.push(Action::Submit("feed.add", json!({"url": url.trim(), "name": name.trim(), "open": true})));
            }
            !cancel
        }
        Dialog::RemoveFeeds { feed, name } => {
            ui.set_width(crate::sizes::DIALOG_S);
            title(ui, t, if feed.is_some() { "Remove feed?" } else { "Remove all feeds?" });
            let text = match feed {
                Some(_) => tf!("“{name}” and its items will be removed from MailCraft. This can't be undone.", name = name),
                None => tl!("Every feed and its items will be removed from MailCraft. This can't be undone.").to_string(),
            };
            ui.add(egui::Label::new(RichText::new(text).color(t.dim)).wrap());
            let (ok, cancel) = danger_buttons(ui, t, "Remove", true);
            if ok {
                acts.push(Action::Run("feed.remove", feed.as_ref().map_or_else(|| json!({"all": true}), |f| json!({"feed": f}))));
                return false;
            }
            !cancel
        }
        _ => true,
    }
}
