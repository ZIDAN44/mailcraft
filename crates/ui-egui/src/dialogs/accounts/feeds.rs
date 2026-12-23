//! News feeds (issue #543): one followed by its address or found on a site's page, signed in to
//! where its server asks, and one or all of them left.

use mailcraft_engine::model::feed::{FeedSubscription, FeedWait, feed_link, host_of};

use super::*;

impl Dialog {
    /// Follow a feed: its address, and what to call it. In `group`, when it's from one's menu.
    pub fn add_feed(group: Option<&str>) -> Dialog {
        Dialog::AddFeed { url: String::new(), name: String::new(), group: group.map(str::to_string), error: None }
    }

    /// What a feed that waits for the user asks them; `None` for one that waits for nothing.
    pub fn for_waiting_feed(s: &Session, f: &FeedSubscription) -> Option<Dialog> {
        match f.waits {
            FeedWait::Nothing => None,
            FeedWait::Choice => Some(Dialog::ChooseFeed { feed: f.id.clone(), chosen: None, error: None }),
            FeedWait::SignIn => Some(Dialog::sign_in_feed(s, f)),
        }
    }

    pub fn sign_in_feed(s: &Session, f: &FeedSubscription) -> Dialog {
        Dialog::SignInFeed {
            feed: f.id.clone(),
            user: f.user.clone(),
            password: String::new(),
            remember: s.feed_remembered(&f.id),
            error: f.error.clone().filter(|_| f.waits == FeedWait::SignIn),
        }
    }
}

/// Whether what's sent to `url` can be read by nobody on the way.
fn encrypted(url: &str) -> bool {
    url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

pub(in crate::dialogs) fn draw(ui: &mut Ui, d: &mut Dialog, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    match d {
        Dialog::AddFeed { url, name, group, error } => {
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, "Add feed");
            let about = tl!(
                "New items come into a folder of their own, kept on this computer. The feed is read again every hour, or less often if it asks for that."
            );
            ui.add(egui::Label::new(RichText::new(about).color(t.dim)).wrap());
            ui.add_space(16.0);
            let l = label_over(ui, t, "Address of a feed or a website");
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
            // Which group, once there are any.
            let mut groups: Vec<Option<String>> = vec![None];
            groups.extend(s.feed_groups().map(|g| Some(g.path.clone())));
            if groups.len() > 1 {
                ui.add_space(16.0);
                let l = label_over(ui, t, "Group");
                let said = |g: &Option<String>| match g {
                    None => tl!("None").to_string(),
                    Some(p) => crate::feeds::group_name(p),
                };
                let r = egui::ComboBox::from_id_salt("feed-group")
                    .width(ui.available_width())
                    .selected_text(said(group))
                    .show_choices(ui, |ui| {
                        for g in &groups {
                            ui.selectable_value(group, g.clone(), said(g));
                        }
                    })
                    .response
                    .labelled_by(l);
                crate::drop_down::keys(ui, &r, group, &groups);
            }
            let ready = feed_link(url).is_some();
            let enter = super::super::frame::enter_pressed(ui);
            let (ok, cancel) = buttons(ui, t, "Add", ready);
            if (ok || enter) && ready {
                acts.push(Action::Submit("feed.add", json!({"url": url.trim(), "name": name.trim(), "group": group, "open": true})));
            }
            !cancel
        }
        Dialog::ChooseFeed { feed, chosen, error } => {
            let Some(f) = s.feeds().iter().find(|f| f.id == *feed && f.waits == FeedWait::Choice) else { return false };
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, "Choose a feed");
            let about = tf!("{site} has several feeds. Which one do you want to follow?", site = host_of(&f.url));
            ui.add(egui::Label::new(RichText::new(about).color(t.dim)).wrap());
            ui.add_space(8.0);
            let mut now = false;
            super::super::folders::folder_list(ui, t, |ui| {
                for x in &f.found {
                    // By what the page calls it; the address too, for the page may call it anything.
                    let called = if x.title.is_empty() { x.url.as_str() } else { x.title.as_str() };
                    let row = super::super::folders::folder_row(ui, t, Icon::News, called, 0, chosen.as_ref() == Some(&x.url));
                    if row.clicked() {
                        *chosen = Some(x.url.clone());
                        *error = None;
                    }
                    now |= row.double_clicked();
                }
            });
            if let Some(url) = chosen {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(url.as_str()).color(t.dim).small()).wrap());
            }
            if let Some(e) = error {
                ui.add_space(4.0);
                field_error(ui, t, e);
            }
            let enter = super::super::frame::enter_pressed(ui);
            let (ok, cancel) = buttons(ui, t, "Follow", chosen.is_some());
            if (ok || enter || now)
                && let Some(url) = chosen
            {
                acts.push(Action::Submit("feed.choose", json!({"feed": feed, "url": url})));
            }
            !cancel
        }
        Dialog::SignInFeed { feed, user, password, remember, error } => {
            let Some(f) = s.feeds().iter().find(|f| f.id == *feed) else { return false };
            ui.set_width(crate::sizes::DIALOG_S);
            title(ui, t, "Sign in to a feed");
            let about = tf!("{site} asks for a user name and a password. They're sent to that server alone.", site = host_of(&f.url));
            ui.add(egui::Label::new(RichText::new(about).color(t.dim)).wrap());
            ui.add_space(16.0);
            let l = label_over(ui, t, "User name");
            let r = ui.add(widgets::line_edit(user).desired_width(f32::INFINITY)).labelled_by(l);
            // The first of them that's empty: ready for it.
            let opening = ui.memory(|m| m.focused().is_none());
            if opening && user.is_empty() {
                r.request_focus();
            }
            ui.add_space(8.0);
            label_over(ui, t, "Password");
            let r = widgets::password_field(ui, password, "");
            let mut enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            enter |= super::super::frame::enter_pressed(ui);
            if opening && !user.is_empty() {
                r.request_focus();
            }
            if let Some(e) = error {
                ui.add_space(4.0);
                field_error(ui, t, e);
            }
            if !encrypted(&f.url) {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(tl!("This feed's address isn't encrypted (http): anyone on the way can read your password."))
                            .color(t.warn)
                            .small(),
                    )
                    .wrap(),
                );
            }
            remember_here(ui, s, t, remember);
            let ready = !user.trim().is_empty() && !password.is_empty();
            let (ok, cancel) = buttons(ui, t, "Sign in", ready);
            if (ok || enter) && ready {
                let mut v = json!({"feed": feed, "user": user.trim(), "password": password});
                if s.portable {
                    v["remember"] = json!(*remember);
                }
                acts.push(Action::Submit("feed.signIn", v));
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
