//! A folder's row in the folder pane: what's dropped on it, dragging it, and its menu.

use super::*;

/// Where a folder dragged over a row of one of the user's folders lands (issue #183): over the
/// row's top quarter, before it (`false`); its bottom quarter, after it (`true`); its middle,
/// inside it (none, issue #181).
fn place(ui: &Ui, rect: egui::Rect) -> Option<bool> {
    let y = ui.ctx().pointer_interact_pos()?.y;
    let edge = rect.height() / 4.0;
    if y < rect.top() + edge {
        Some(false)
    } else if y > rect.bottom() - edge {
        Some(true)
    } else {
        None
    }
}

/// The selection dropped on a folder: moved there, or copied with Ctrl held (issue #82). The
/// folder may be another account's (a drop there did nothing, and said nothing).
pub(super) fn dropped_mail(ui: &Ui, account: &str, folder: &str) -> Action {
    let copy = ui.input(|i| i.modifiers.command);
    Action::Run(if copy { "mail.copy" } else { "mail.move" }, json!({"folder": folder, "account": account}))
}

/// How long mail or a folder is held over a collapsed folder before it opens (issue #437).
const OPEN_WHEN_HELD: f64 = 1.0;

/// Whether mail or a folder (another than this one) has been held over the row `resp` long
/// enough to open it (issue #437, as Outlook opens a folder to drop into one inside it). The
/// time it came over is kept while it's there; one away, or a row not drawn in the pass before
/// (scrolled out), starts again.
fn held_over(ui: &Ui, resp: &egui::Response, path: &str) -> bool {
    let over = resp.dnd_hover_payload::<DragKeys>().is_some() || resp.dnd_hover_payload::<DragFolder>().is_some_and(|p| p.path != path);
    let id = resp.id.with("held-over");
    if !over {
        ui.data_mut(|d| d.remove::<(f64, u64)>(id));
        return false;
    }
    let now = ui.input(|i| i.time);
    let pass = ui.ctx().cumulative_pass_nr();
    let since = ui.data_mut(|d| {
        let since = match d.get_temp::<(f64, u64)>(id) {
            Some((since, seen)) if seen.saturating_add(1) >= pass => since,
            _ => now,
        };
        d.insert_temp(id, (since, pass));
        since
    });
    let left = OPEN_WHEN_HELD - (now - since);
    if left <= 0.0 {
        ui.data_mut(|d| d.remove::<(f64, u64)>(id));
        return true;
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
    false
}

/// The folder last picked from Favorites (its account and path): its favourite's row is the one lit.
pub(super) fn favorite_pick_id() -> egui::Id {
    egui::Id::unique("nav-favorite-pick")
}

/// A folder's row; `collapse` is whether it's collapsed, for one with folders in it (it gets
/// an arrow).
pub(super) fn folder_row(
    s: &Session,
    t: &Tokens,
    ui: &mut Ui,
    acts: &mut Vec<Action>,
    f: &Folder,
    depth: usize,
    favorite: bool,
    collapse: Option<bool>,
) {
    // The folder open lit once: in Favorites when it was picked there, else in its account's tree
    // (both rows were lit).
    let open = s.search.is_none() && matches!(&s.view, View::Folder { account, folder } if *account == f.account && *folder == f.path);
    let from_favorites = ui.data(|d| d.get_temp::<(String, String)>(favorite_pick_id())).is_some_and(|(a, p)| a == f.account && p == f.path);
    let selected = open && favorite == from_favorites;
    // In Favorites, a shared mailbox's folder says whose it is (its Inbox isn't the account's).
    let shared_top = f.mailbox.as_ref().and_then(|_| {
        let top = f.delimiter.and_then(|d| f.path.split(d).next()).unwrap_or(&f.path);
        s.folder(&f.account, top).map(crate::i18n::folder)
    });
    let name = match s.account(&f.account) {
        _ if favorite && let Some(top) = shared_top => format!("{} · {top}", crate::i18n::folder(f)),
        Some(a) if favorite && several_mailboxes(s) => {
            format!("{} · {}", crate::i18n::folder(f), a.short_name())
        }
        _ => crate::i18n::folder(f),
    };
    // Unread counts matter for mail you receive, not for Sent or Drafts.
    let unread = crate::list::unread_of(f);
    let user_folder = !f.is_fixed();
    // Drafts says how many it holds, as Outlook's (a saved draft is never unread), and so does
    // a folder chosen to in its properties (issue #527).
    let count = if s.counts_all(f) { Count::Items(f.total) } else { Count::Unread(unread) };
    let resp = row(ui, t, role_icon(f.look()), &name, count, depth, RowIs { selected, drop_ok: f.selectable, draggable: user_folder && !favorite });
    // All its mail and its unread, on hover (issue #441), as new Outlook says them.
    let resp = if f.total > 0 { resp.on_hover_text(crate::list::items(f.total, unread)) } else { resp };
    if let Some(collapsed) = collapse {
        let indent = super::rows::sizes(ui).indent;
        let x = resp.rect.min.x + 10.0 + depth as f32 * indent - 14.0;
        let m = crate::bidi::Mirror::new(resp.rect);
        let chev = m.rect(egui::Rect::from_min_size(egui::pos2(x, resp.rect.center().y - 6.0), vec2(12.0, 12.0)));
        let c = ui.interact(chev.expand(4.0), resp.id.with("collapse"), Sense::click());
        crate::widgets::named(ui, &c, &format!("{name}: {}", tl!(if collapsed { "Expand" } else { "Collapse" })), true, None);
        icons::paint(ui.painter(), chev, if collapsed { m.closed() } else { Icon::ChevronDown }, if c.hovered() { t.text } else { t.dim });
        if c.clicked() {
            acts.push(Action::Run("view.collapse", json!({"key": folder_key(&f.account, &f.path)})));
        } else if collapsed && held_over(ui, &resp, &f.path) {
            acts.push(Action::Run("view.collapse", json!({"key": folder_key(&f.account, &f.path), "collapsed": false})));
        }
    }
    if f.selectable && resp.clicked() {
        ui.data_mut(|d| {
            if favorite {
                d.insert_temp(favorite_pick_id(), (f.account.clone(), f.path.clone()));
            } else {
                d.remove::<(String, String)>(favorite_pick_id());
            }
        });
        acts.push(Action::Run("folder.open", json!({"account": f.account, "folder": f.path})));
    }
    if f.selectable && dropped::<DragKeys>(&resp).is_some() {
        acts.push(dropped_mail(ui, &f.account, &f.path));
    }
    // A folder over one of the user's: at its edges, put beside it (a line says where); over
    // the middle, inside it.
    let orderable = mailcraft_engine::model::is_orderable(f) && !favorite;
    let beside = if orderable { place(ui, resp.rect) } else { None };
    if let Some(after) = beside
        && resp.dnd_hover_payload::<DragFolder>().is_some_and(|p| p.account == f.account && p.path != f.path)
    {
        let y = if after { resp.rect.bottom() } else { resp.rect.top() };
        ui.painter().line_segment([egui::pos2(resp.rect.left() + 4.0, y), egui::pos2(resp.rect.right() - 4.0, y)], egui::Stroke::new(2.0, t.accent));
    }
    if let Some(p) = dropped::<DragFolder>(&resp)
        && p.account == f.account
        && p.path != f.path
    {
        acts.push(match beside {
            Some(after) => {
                let side = if after { "after" } else { "before" };
                Action::Run("folder.order", json!({"account": f.account, "folder": p.path, side: f.path}))
            }
            None => Action::Run("folder.move", json!({"account": f.account, "folder": p.path, "parent": f.path})),
        });
    }
    if user_folder && !favorite && resp.drag_started() {
        resp.dnd_set_drag_payload(DragFolder { account: f.account.clone(), path: f.path.clone() });
    }
    // The menu borrows the folder: nothing is copied or looked up unless it's open.
    let (account, path) = (&f.account, &f.path);
    crate::menus::right_click(&resp, |ui| {
        if ui.button(tl!("Open")).clicked() {
            acts.push(Action::Run("folder.open", json!({"account": account, "folder": path})));
            ui.close();
        }
        if ui.button(tl!("Update folder")).clicked() {
            acts.push(Action::Run("folder.open", json!({"account": account, "folder": path})));
            acts.push(Action::Run("folder.sync", json!({})));
            ui.close();
        }
        // That folder, all of it, where it is: it isn't opened (issue #197).
        if ui.button(tl!("Mark all as read")).clicked() {
            acts.push(Action::Run("mail.markAllRead", json!({"account": account, "folder": path})));
            ui.close();
        }
        // Its mail, and its subfolders', left unread when shown in the reading pane (issue #203:
        // a shared mailbox, where unread mail is what nobody has dealt with yet). Off on a folder
        // above it, it's greyed: that folder's to change. Greyed too while the reading pane marks
        // nothing read (File › Options › Mail).
        let own = s.prefs.unread_folders.iter().any(|r| r.account == *account && r.folder == *path);
        let above = !own && s.unread_folder_of(account, path).is_some();
        let mut on = !own && !above;
        let r = ui.add_enabled(s.prefs.mark_read_on_open && !above, egui::Checkbox::new(&mut on, tl!("Mark as read in the reading pane")));
        let r = if above { r.on_disabled_hover_text(tl!("Turned off for a folder it's in")) } else { r };
        if r.changed() {
            acts.push(Action::Run("folder.markReadWhenShown", json!({"account": account, "folder": path, "on": on})));
            ui.close();
        }
        // Delete All, as Outlook's: Deleted Items and Junk are emptied for good, asked first; any
        // other folder's mail goes to Deleted Items at once, with Undo.
        let for_good = matches!(f.look(), FolderRole::Trash | FolderRole::Junk);
        if f.selectable && ui.button(tl!(if for_good { "Delete all…" } else { "Delete all" })).clicked() {
            if for_good {
                acts.push(Action::Dialog(Dialog::ConfirmEmpty { account: account.clone(), folder: path.clone(), name: crate::i18n::folder(f) }));
            } else {
                acts.push(Action::Run("folder.empty", json!({"account": account, "folder": path})));
            }
            ui.close();
        }
        ui.separator();
        if ui.button(tl!("New folder…")).clicked() {
            acts.push(Action::Dialog(Dialog::new_folder(account, Some(path))));
            ui.close();
        }
        if user_folder {
            if ui.button(tl!("Rename folder…")).clicked() {
                acts.push(Action::Dialog(Dialog::rename_folder(f)));
                ui.close();
            }
            if ui.button(tl!("Move folder…")).clicked() {
                acts.push(Action::Dialog(Dialog::move_folder(f)));
                ui.close();
            }
            // Its place among those beside it (issue #183), as Outlook's Move up and Move down.
            if orderable {
                for (by, label, id) in [(-1, "Move up", "folder.moveUp"), (1, "Move down", "folder.moveDown")] {
                    if ui.add_enabled(s.can_reorder_folder(account, path, by), egui::Button::new(tl!(label))).clicked() {
                        acts.push(Action::Run(id, json!({"account": account, "folder": path})));
                        ui.close();
                    }
                }
            }
            // For good (in Deleted Items) asked first; else into Deleted Items, with Undo.
            let for_good = crate::dialogs::folder_goes_for_good(s, f);
            if ui.button(RichText::new(tl!(if for_good { "Delete folder…" } else { "Delete folder" })).color(t.danger)).clicked() {
                if for_good {
                    acts.push(Action::Dialog(Dialog::delete_folder(f)));
                } else {
                    acts.push(Action::Run("folder.delete", json!({"account": account, "folder": path})));
                }
                ui.close();
            }
        }
        ui.separator();
        let is_favorite = s.favorites().iter().any(|r| r.account == *account && r.folder == *path);
        let label = tl!(if is_favorite { "Remove from Favorites" } else { "Show in Favorites" });
        if ui.button(label).clicked() {
            acts.push(Action::Run("folder.favorite", json!({"account": account, "folder": path, "on": !is_favorite})));
            ui.close();
        }
        ui.separator();
        if ui.button(tl!("Properties…")).clicked() {
            acts.push(Action::Dialog(Dialog::folder_properties(s, f)));
            ui.close();
        }
    });
}
