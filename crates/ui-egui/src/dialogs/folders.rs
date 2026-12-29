//! Dialogs: moving mail, and making, renaming, moving, deleting and emptying folders.

use super::*;

/// Messages as commands name them.
pub(crate) fn key_ids(keys: &[MessageKey]) -> Vec<String> {
    #[cfg(test)]
    IDS_MADE.with(|n| n.set(n.get() + keys.len()));
    keys.iter().map(MessageKey::to_id).collect()
}

pub(super) fn draw(ui: &mut Ui, d: &mut Dialog, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    match d {
        Dialog::ConfirmDelete { count, keys, one, window } => {
            ui.set_width(crate::sizes::DIALOG_S);
            title(ui, t, "Delete permanently?");
            let what = if *count == 1 {
                tl!("This message will be deleted for good. This can't be undone.").to_string()
            } else {
                tf!("These {n} messages will be deleted for good. This can't be undone.", n = count)
            };
            ui.label(RichText::new(what).color(t.dim));
            let (ok, cancel) = danger_buttons(ui, t, "Delete", true);
            if ok {
                // A row's own Delete: its message alone, as the button does.
                acts.push(match one {
                    // In a message's own window: that message, listed or not.
                    Some(k) if *window => Action::InWindow(k.clone(), Box::new(Action::Run("mail.delete", json!({"permanent": true})))),
                    Some(k) => Action::Run("list.rowAction", json!({"key": k.to_id(), "action": "delete", "permanent": true})),
                    None => Action::Run("mail.delete", json!({"permanent": true, "keys": key_ids(keys)})),
                });
                return false;
            }
            !cancel
        }
        Dialog::MoveTo { keys, filter, copy, window, chosen } => {
            let copy = *copy;
            let keys = keys.as_deref().unwrap_or_default();
            ui.set_width(crate::sizes::DIALOG_S);
            title(ui, t, if copy { "Copy to folder" } else { "Move to folder" });
            let r = ui.add(crate::widgets::line_edit(filter).hint_text(tl!("Search folders")).desired_width(f32::INFINITY));
            // Once, as it opens (it wasn't drawn the frame before), whatever had the keys:
            // asked for every frame, Tab never left the box.
            let (shown, now) = (egui::Id::unique("move-to-shown"), ui.ctx().cumulative_pass_nr());
            let before: Option<u64> = ui.data(|d| d.get_temp(shown));
            ui.data_mut(|d| d.insert_temp(shown, now));
            if before.is_none_or(|last| last.saturating_add(2) < now) {
                r.request_focus();
            }
            let Some(account) = keys.iter().map(|k| k.account.as_str()).min().and_then(|a| s.account(a)) else {
                ui.label(RichText::new(tl!("Select a message first.")).color(t.dim));
                return close_row(ui);
            };
            let needle = filter.to_lowercase();
            // The messages' own account's folders, then every other account's, each under its
            // name: mail goes into any of them (issue #82).
            let own = account.config.id.clone();
            // (Not the feeds' folders: nothing of the user's is kept there.)
            let others = s.mail_accounts().filter(|a| a.config.id != own);
            // (An item of a feed's goes back into its feed's folder, or into Deleted Items.)
            let of_feeds = s.feed_folders_for(keys);
            let folders: Vec<&Folder> = std::iter::once(account)
                .chain(others)
                .flat_map(|a| a.folders.iter())
                .filter(|f| s.feeds_account() != Some(f.account.as_str()) || of_feeds.contains(&f.path.as_str()))
                .filter(|f| f.selectable && folder_matches(f, &needle))
                .collect();
            // A click picks the folder and Move moves the mail there, as Move folder (issue #182):
            // a click moved it at once, and Move was never on. A double click still moves it.
            let mut now = None;
            // As wide as the dialog, its scroll bar at the edge, each row across it (issue #182).
            folder_list(ui, t, |ui| {
                let mut of = own.as_str();
                for f in &folders {
                    if f.account != of {
                        of = f.account.as_str();
                        // By its address, as the folder list names it: the name on its mail
                        // is the user's own, the same for each of their accounts.
                        let name = s.account(of).map(|a| a.shown_name().to_string()).unwrap_or_default();
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new(name).color(t.dim).small());
                        });
                    }
                    let picked = chosen.as_ref().is_some_and(|(a, p)| *a == f.account && *p == f.path);
                    let row = folder_row(ui, t, crate::panes::nav::role_icon(f.look()), &crate::i18n::folder(f), f.depth(), picked);
                    if row.clicked() {
                        *chosen = Some((f.account.clone(), f.path.clone()));
                    }
                    if row.double_clicked() {
                        now = Some((f.account.clone(), f.path.clone()));
                    }
                }
            });
            // A folder picked that the search has since left out isn't moved to unseen.
            if chosen.as_ref().is_some_and(|(a, p)| !folders.iter().any(|f| f.account == *a && f.path == *p)) {
                *chosen = None;
            }
            let (ok, cancel) = buttons(ui, t, if copy { "Copy" } else { "Move" }, chosen.is_some());
            // Enter: the folder picked, or the one the search left.
            let enter = super::frame::enter_pressed(ui);
            let only = (folders.len() == 1).then(|| folders.first().map(|f| (f.account.clone(), f.path.clone()))).flatten();
            let go = now.or_else(|| chosen.clone().filter(|_| ok || enter)).or_else(|| only.filter(|_| enter));
            if let Some((to, path)) = go {
                let id = if copy { "mail.copy" } else { "mail.move" };
                acts.push(match keys {
                    [k] if *window => Action::InWindow(k.clone(), Box::new(Action::Run(id, json!({"folder": path, "account": to})))),
                    _ => Action::Run(id, json!({"folder": path, "account": to, "keys": key_ids(keys)})),
                });
                return false;
            }
            !cancel
        }
        Dialog::FolderName { account, parent, rename, name, error } => {
            ui.set_width(crate::sizes::DIALOG_S);
            let feed = rename.as_deref().is_some_and(|path| s.feed_of(account, path).is_some());
            // (What the feeds' account has beside feeds is groups of them.)
            let group = !feed && s.feeds_account() == Some(account.as_str());
            title(
                ui,
                t,
                if feed {
                    "Rename feed"
                } else if group {
                    if rename.is_some() { "Rename group" } else { "New group" }
                } else if rename.is_some() {
                    "Rename folder"
                } else {
                    "New folder"
                },
            );
            if rename.is_none() {
                let place = parent.as_deref().and_then(|p| s.folder(account, p)).map(Folder::display_name);
                let who = s.account(account).map(|a| crate::feeds::heading(a).unwrap_or_else(|| a.shown_name().to_string())).unwrap_or_default();
                let text = match place {
                    Some(p) => tf!("Inside {folder} ({account})", folder = p, account = who),
                    None => tf!("At the top of {account}", account = who),
                };
                ui.label(RichText::new(text).color(t.dim).small());
                ui.add_space(4.0);
            }
            let label = label_over(
                ui,
                t,
                if feed {
                    "Feed name"
                } else if group {
                    "Group name"
                } else {
                    "Folder name"
                },
            );
            let r = ui.add(crate::widgets::line_edit(name).desired_width(f32::INFINITY)).labelled_by(label);
            // As it opens: renaming, the name it has selected, so what's typed replaces it.
            let mut opening = ui.memory(|m| m.focused().is_none());
            crate::look::fields::focus_selecting_all(ui, &r, name, &mut opening);
            // One field: Enter means OK wherever the focus is.
            let enter = super::frame::enter_pressed(ui);
            if let Some(e) = error {
                field_error(ui, t, e);
            }
            let ready = !name.trim().is_empty();
            let (ok, cancel) = buttons(ui, t, if rename.is_some() { "Rename" } else { "Create" }, ready);
            if (ok || enter) && ready {
                *error = None;
                match rename {
                    Some(path) => acts.push(Action::Submit("folder.rename", json!({"account": account, "folder": path, "name": name.trim()}))),
                    None => acts.push(Action::Submit("folder.create", json!({"account": account, "parent": parent, "name": name.trim()}))),
                }
            }
            !cancel
        }
        Dialog::MoveFolder { account, folder, filter, chosen, error } => {
            ui.set_width(crate::sizes::DIALOG_S);
            let name = s.folder(account, folder).map(Folder::display_name).unwrap_or_default();
            title(ui, t, &tf!("Move “{folder}” to", folder = name));
            let r = ui.add(crate::widgets::line_edit(filter).hint_text(tl!("Search folders")).desired_width(f32::INFINITY));
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            let needle = filter.to_lowercase();
            let Some(acc) = s.account(account) else { return false };
            let d = acc.folders.iter().find_map(|f| f.delimiter);
            // A click picks where it goes, and Move moves it there, as Outlook's Move Folder
            // (issue #182): a click moved it at once, and Move never turned on. A double click
            // still moves it at once.
            let mut now = false;
            // As wide as the dialog, its scroll bar at the edge, each row across it (issue #182).
            folder_list(ui, t, |ui| {
                // The top level, by the account's address as the folder pane names it (it was
                // "(Top level)" in italics).
                if needle.is_empty() {
                    let heading = crate::feeds::heading(acc);
                    let top = folder_row(ui, t, Icon::Folder, heading.as_deref().unwrap_or(acc.shown_name()), 0, *chosen == Some(None));
                    if top.clicked() {
                        *chosen = Some(None);
                    }
                    now |= top.double_clicked();
                }
                // (A feed goes in a group, never in another feed.)
                let takes = |f: &Folder| !acc.is_feeds() || !f.selectable;
                for f in
                    acc.folders.iter().filter(|f| takes(f) && !mailcraft_engine::model::is_within(&f.path, folder, d) && folder_matches(f, &needle))
                {
                    let picked = chosen.as_ref().is_some_and(|c| c.as_deref() == Some(f.path.as_str()));
                    // Under the account's row.
                    let row = folder_row(ui, t, crate::panes::nav::role_icon(f.look()), &crate::i18n::folder(f), f.depth() + 1, picked);
                    if row.clicked() {
                        *chosen = Some(Some(f.path.clone()));
                    }
                    now |= row.double_clicked();
                }
            });
            if let Some(e) = error {
                field_error(ui, t, e);
            }
            let (ok, cancel) = buttons(ui, t, "Move", chosen.is_some());
            let enter = super::frame::enter_pressed(ui);
            if let Some(parent) = chosen.clone().filter(|_| ok || now || enter) {
                *error = None;
                acts.push(Action::Submit("folder.move", json!({"account": account, "folder": folder, "parent": parent})));
            }
            !cancel
        }
        Dialog::CopyFolder { account, folder, filter, chosen, error } => {
            ui.set_width(crate::sizes::DIALOG_S);
            let name = match folder {
                Some(f) => s.folder(account, f).map(crate::i18n::folder),
                None => s.account(account).map(|a| a.shown_name().to_string()),
            };
            title(ui, t, &tf!("Copy “{folder}” to", folder = name.unwrap_or_default()));
            let r = ui.add(crate::widgets::line_edit(filter).hint_text(tl!("Search folders")).desired_width(f32::INFINITY));
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            let needle = filter.to_lowercase();
            let mut now = false;
            folder_list(ui, t, |ui| {
                for a in s.accounts_for_folders(account) {
                    let id = &a.config.id;
                    let mut row = |ui: &mut Ui, icon, name: &str, depth, path: Option<&str>| {
                        let picked = chosen.as_ref().is_some_and(|(a, p)| a == id && p.as_deref() == path);
                        let r = folder_row(ui, t, icon, name, depth, picked);
                        if r.clicked() {
                            *chosen = Some((id.clone(), path.map(str::to_string)));
                        }
                        now |= r.double_clicked();
                    };
                    // The account itself: its top level.
                    if needle.is_empty() || a.shown_name().to_lowercase().contains(&needle) {
                        row(ui, Icon::Folder, a.shown_name(), 0, None);
                    }
                    // (No folder goes in one where the account has none in folders, as POP's.)
                    for f in a.folders.iter().filter(|f| f.delimiter.is_some() && folder_matches(f, &needle)) {
                        row(ui, crate::panes::nav::role_icon(f.look()), &crate::i18n::folder(f), f.depth() + 1, Some(&f.path));
                    }
                }
            });
            ui.add_space(4.0);
            let about = tl!("The folders in it are copied too, and stay here. Messages already there aren't copied twice.");
            ui.add(egui::Label::new(RichText::new(about).color(t.dim).small()).wrap());
            // (docs/gaps.md: Microsoft Graph makes a message only as a draft.)
            if chosen.as_ref().and_then(|(a, _)| s.account(a)).is_some_and(|a| a.config.graph.is_some()) {
                let drafts = tl!("Microsoft 365 shows mail copied there as drafts, in Outlook too.");
                ui.add(egui::Label::new(RichText::new(drafts).color(t.warn).small()).wrap());
            }
            if let Some(e) = error {
                field_error(ui, t, e);
            }
            let (ok, cancel) = buttons(ui, t, "Copy", chosen.is_some());
            let enter = super::frame::enter_pressed(ui);
            if let Some((to, parent)) = chosen.clone().filter(|_| ok || now || enter) {
                *error = None;
                acts.push(Action::Submit("folder.copyTo", json!({"account": account, "folder": folder, "to": to, "parent": parent})));
            }
            !cancel
        }
        Dialog::DeleteFolder { account, folder, name, error } => {
            ui.set_width(crate::sizes::DIALOG_S);
            let q = if s.is_feed_group(account, folder) {
                tf!("Remove the group “{name}”?", name = name)
            } else {
                tf!("Delete “{folder}”?", folder = name)
            };
            title(ui, t, &q);
            // A group of feeds: what's in it stays.
            let group = s.is_feed_group(account, folder);
            let text = if group {
                tl!("Its feeds stay: they move out of it.")
            } else {
                tl!("The folder, its subfolders and all the mail in them will be deleted for good. This can't be undone.")
            };
            ui.label(RichText::new(text).color(t.dim));
            if let Some(e) = error {
                field_error(ui, t, e);
            }
            let (ok, cancel) = danger_buttons(ui, t, if group { "Remove" } else { "Delete" }, true);
            if ok {
                *error = None;
                acts.push(Action::Submit("folder.delete", json!({"account": account, "folder": folder})));
            }
            !cancel
        }
        Dialog::FolderProperties { name, account, location, total, unread, size, count, archive } => {
            // One width with AutoArchive or without (it changed with what it showed).
            ui.set_width(crate::sizes::DIALOG_M);
            title(ui, t, &tf!("{folder} properties", folder = name));
            crate::widgets::Grid::new("folder-props").num_columns(2).spacing(vec2(16.0, 6.0)).show(ui, |g| {
                let rows = [
                    (tl!("Account"), account.clone()),
                    (tl!("Location"), location.clone()),
                    (tl!("Messages"), total.to_string()),
                    (tl!("Unread"), unread.to_string()),
                    (tl!("Size on this computer"), widgets::human_bytes(*size)),
                ];
                for (label, value) in rows {
                    g.cell(|ui| ui.label(RichText::new(label).color(t.dim)));
                    g.cell(|ui| ui.label(value));
                    g.end_row();
                }
            });
            ui.add_space(8.0);
            // What its row in the folder pane counts, as Outlook's General tab (issue #527).
            ui.separator();
            ui.label(RichText::new(tl!("In the folder pane")).strong());
            ui.radio_value(&mut count.all, false, tl!("Show the number of unread messages"));
            ui.radio_value(&mut count.all, true, tl!("Show the number of all messages"));
            ui.add_space(8.0);
            // Its AutoArchive setting (issue #180), as Outlook's AutoArchive tab.
            let Some(a) = archive else {
                let (ok, cancel) = buttons(ui, t, "Save", true);
                if ok {
                    acts.push(Action::Submit("folder.count", count.params()));
                }
                return !cancel;
            };
            ui.separator();
            ui.label(RichText::new(tl!("AutoArchive")).strong());
            ui.radio_value(&mut a.mode, super::FolderMode::Off, tl!("Don't archive this folder"));
            ui.radio_value(&mut a.mode, super::FolderMode::Default, tl!("Archive it by the default settings"));
            ui.radio_value(&mut a.mode, super::FolderMode::Own, tl!("Archive it by these settings"));
            // Its settings under the choice, not set in again (they were two levels in).
            if a.mode == super::FolderMode::Own {
                ui.add_space(4.0);
                super::archiving::rule_fields(ui, &mut a.rule, "folder", acts);
            }
            let ready = a.mode != super::FolderMode::Own || a.rule.delete || !a.rule.path.trim().is_empty();
            if !ready {
                ui.label(RichText::new(tl!("Choose the file old mail goes to, or to delete it.")).color(t.dim).small());
            }
            let (ok, cancel) = buttons(ui, t, "Save", ready);
            if ok {
                acts.push(Action::Run("folder.count", count.params()));
                acts.push(Action::Submit("autoArchive.folder", a.params()));
            }
            !cancel
        }
        Dialog::ConfirmEmpty { account, folder, name } => {
            ui.set_width(crate::sizes::DIALOG_S);
            title(ui, t, &tf!("Empty “{folder}”?", folder = name));
            ui.label(
                RichText::new(tl!(
                    "Everything in it will be deleted for good, including mail not downloaded to this computer. This can't be undone."
                ))
                .color(t.dim),
            );
            // For good: red, and not Enter's.
            let (ok, cancel) = danger_buttons(ui, t, "Empty", true);
            if ok {
                acts.push(Action::Run("folder.empty", json!({"account": account, "folder": folder})));
                return false;
            }
            !cancel
        }
        // Every other kind is shown by its own group (`body`).
        _ => true,
    }
}

/// The folders to pick from, as the folder pane has them, in a framed list that scrolls (they were
/// a bare list of names, indented with spaces).
pub(super) fn folder_list(ui: &mut Ui, t: &Tokens, rows: impl FnOnce(&mut Ui)) {
    egui::Frame::new().stroke(egui::Stroke::new(1.0, t.border)).corner_radius(crate::sizes::CONTROL_RADIUS).inner_margin(Margin::same(4)).show(
        ui,
        |ui| {
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                rows(ui);
            });
        },
    );
}

/// A folder's row to pick: its icon `depth` in, its name; `picked` lit as the folder pane lights
/// the folder open.
pub(super) fn folder_row(ui: &mut Ui, t: &Tokens, icon: Icon, name: &str, depth: usize, picked: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    widgets::named(ui, &resp, name, true, Some(picked));
    if picked {
        ui.painter().rect_filled(rect, crate::sizes::CONTROL_RADIUS, t.accent_soft);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, crate::sizes::CONTROL_RADIUS, t.hover_row);
    }
    let m = crate::bidi::Mirror::new(rect);
    let x = rect.left() + 8.0 + 16.0 * depth.min(8) as f32;
    let icon_rect = m.rect(egui::Rect::from_center_size(egui::pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)));
    crate::icons::paint(ui.painter(), icon_rect, icon, if picked { t.accent } else { t.dim });
    let room = (rect.right() - x - 30.0).max(20.0);
    let galley = widgets::one_line(ui, name, theme::regular(crate::sizes::BODY), t.text, room);
    let at = m.rect(egui::Rect::from_min_size(egui::pos2(x + 24.0, rect.center().y - galley.size().y / 2.0), galley.size()));
    ui.painter().galley(at.min, galley, t.text);
    resp
}

/// A folder the search box's text (lower case) is in: in the name the row shows (translated,
/// or the server's own for a special folder), or in its path on the server.
fn folder_matches(f: &Folder, needle: &str) -> bool {
    needle.is_empty()
        || crate::i18n::folder(f).to_lowercase().contains(needle)
        || mailcraft_engine::model::utf7::decode(&f.path).to_lowercase().contains(needle)
}

#[cfg(test)]
thread_local! {
    /// How many messages' ids [`key_ids`] made (a folder's can be 100,000: never each frame).
    pub(crate) static IDS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What the folder pane counts of a folder, being chosen in its Properties (issue #527).
#[derive(Clone, Debug, Default)]
pub struct FolderCount {
    pub account: String,
    pub folder: String,
    /// All its messages, not only the unread.
    pub all: bool,
}

impl FolderCount {
    pub fn of(s: &Session, f: &mailcraft_engine::model::Folder) -> FolderCount {
        FolderCount { account: f.account.clone(), folder: f.path.clone(), all: s.counts_all(f) }
    }

    /// As `folder.count` takes it.
    fn params(&self) -> serde_json::Value {
        json!({"account": self.account, "folder": self.folder, "counts": if self.all { "all" } else { "unread" }})
    }
}
