//! Keyboard shortcuts, Outlook's and the user's own, dispatched to commands.

use crate::*;

mod close_window;
mod edit_menu;
pub(crate) mod keymap;
mod panes;
pub(crate) use close_window::close_on_cmd_w;
pub use close_window::window_close_input;
pub use edit_menu::{EditItem, edit_item_input};
pub(crate) use edit_menu::{own_menu, pick, picked_input, text_box_menu};
use keymap::Bound;
pub(crate) use panes::Pane;

/// Where the keyboard was this frame, for the keys the window's parts keep for themselves.
#[derive(Clone, Copy)]
struct Keyboard {
    /// A text box has focus.
    typing: bool,
    /// Text is selected in a message (its body, headers).
    text_selected: bool,
    /// A message's text had the keyboard last frame.
    text_keys: bool,
}

impl MailApp {
    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        close_on_cmd_w(ctx);
        // A message's text had the keyboard last frame (it says so again while it keeps it).
        let text_keys = std::mem::take(&mut self.ui.text_selection.keys);
        if self.ui.backstage.is_none() {
            self.ui.backstage_typing = false;
        }
        self.keymap_changed(ctx);
        if self.modal_keys(ctx) {
            return;
        }
        let typing = ctx.text_edit_focused();
        self.attachments_let_go(ctx);
        // Text selected in a message (its body, headers): Ctrl+A and Ctrl+C are the text's.
        let text_selected = ctx.plugin_opt::<egui::text_selection::LabelSelectionState>().is_some_and(|p| p.lock().has_selection());
        let keyboard = Keyboard { typing, text_selected, text_keys };
        let reg = self.session.registry();
        let now = ctx.input(|i| i.time);
        let keymap = &self.ui.keymap;
        let known = |c: &str| keymap.key(c).is_some() || keymap.in_pair(c) || reg.by_shortcut(c).is_some();
        let runs = runs(|c| step_of(&reg, keymap, c), pressed(ctx, known));
        for (key, m, combo, n) in runs {
            if self.key_taken(ctx, key, m, &combo, keyboard) {
                self.ui.second_key = None;
                continue;
            }
            let Some((id, given)) = self.bound(ctx, &reg, &combo, now) else { continue };
            // Left folds and Right shows: the other way round where the text starts at the right.
            let id = match (combo.as_str(), id) {
                ("Left" | "Right", "list.foldFocused") if crate::i18n::current().rtl() => "list.showFocused",
                ("Left" | "Right", "list.showFocused") if crate::i18n::current().rtl() => "list.foldFocused",
                _ => id,
            };
            let Some(spec) = reg.get(id) else { continue };
            if self.intercepted(ctx, id, &combo) {
                continue;
            }
            // Page Up and Page Down go as many rows as the list shows.
            let params = if let Some(given) = given {
                given
            } else if id.ends_with("PageUp") || id.ends_with("PageDown") {
                json!({"rows": self.ui.list_page})
            } else if steps(id) {
                json!({"by": n})
            } else {
                json!({})
            };
            let answer = self.answer(id, params);
            // A setting switched from the keyboard says how it's left (issue #175): nothing
            // where the keyboard is may show it (Ctrl+F1 hides the ribbon it's in).
            if let Some(percent) = answer.as_ref().and_then(|v| v.get("percent")).and_then(Value::as_u64) {
                crate::a11y::announce(ctx, tf!("Text size: {percent}%", percent = percent), false);
            }
            if let Some(on) = answer.as_ref().and_then(|v| v.get("on")).and_then(Value::as_bool) {
                let name = tl!(spec.label);
                crate::a11y::announce(ctx, if on { tf!("{name}: on", name = name) } else { tf!("{name}: off", name = name) }, false);
            }
            // (Left or Right with nothing to fold moved nothing.)
            let still = answer.as_ref().and_then(|v| v.get("heading")).is_some_and(Value::is_null);
            if id.starts_with("folderPane.") || answer.as_ref().is_some_and(|v| steps_unread(id) && v.get("opened").is_some()) {
                crate::nav::stepped(ctx);
            }
            let unread = steps_unread(id) && answer.as_ref().and_then(|v| v.get("key")).is_some_and(|k| !k.is_null());
            if (moves_focus(id) && !still) || unread {
                self.ui.scroll_to_focus = true;
                self.ui.focus_row_at = Some(ctx.input(|i| i.time));
            }
        }
    }

    /// The window comes forward: `keymap.json` is read again if it was changed meanwhile (issue
    /// #414), so a key tried out needs no restart.
    fn keymap_changed(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            return;
        }
        if let Some((map, said)) = self.ui.keymap.read_again(&self.session.registry()) {
            self.ui.keymap = map;
            self.ui.second_key = None;
            if let Some(said) = said {
                self.session.notice(said, true);
            }
        }
    }

    /// What a key runs, with the params the user's own keys give it (issue #348): the second of
    /// two of theirs, else one of theirs, else MailCraft's shortcut. `None` for nothing: a key
    /// taken away, or the first of two (waiting for the second, and said so).
    fn bound(&mut self, ctx: &egui::Context, reg: &mailcraft_engine::Registry, combo: &str, now: f64) -> Option<(&'static str, Option<Value>)> {
        let first = self.ui.second_key.take().filter(|(_, at)| now - at <= keymap::SECOND_KEY_WAIT).map(|(first, _)| first);
        let mine = match first.and_then(|first| self.ui.keymap.pair(&first, combo)) {
            Some(b) => Some(b.clone()),
            None if self.ui.keymap.begins_pair(combo) => {
                self.ui.second_key = Some((combo.to_string(), now));
                crate::a11y::announce(ctx, tf!("{key}, waiting for the next key", key = combo), false);
                return None;
            }
            None => self.ui.keymap.key(combo).cloned(),
        };
        match mine {
            Some(Bound::Run { id, params }) => Some((id, params)),
            Some(Bound::Off) => None,
            None => reg.by_shortcut(combo).map(|spec| (spec.id, None)),
        }
    }

    /// A dialog or the File page has the keys: Esc puts it away. Whether one had them.
    fn modal_keys(&mut self, ctx: &egui::Context) -> bool {
        // Esc with a list open (a drop-down's) closes the list alone, as egui does: not the
        // dialog or page it's on as well, with what was typed there (issue #175).
        let escape = ctx.input(|i| i.key_pressed(Key::Escape)) && !egui::Popup::is_any_open(ctx);
        if let Some(d) = &self.ui.dialog {
            // Not the part of a compaction that has a data file to itself: it can't be put away.
            let stays = matches!(d, Dialog::Compacting { account, .. } if self.session.compaction.exclusive(account));
            if !stays && escape {
                self.ui.dialog = None;
            }
            return true;
        }
        if self.ui.backstage.is_some() {
            // Esc in one of its fields leaves the field; from outside one, the page (as
            // GridCraft's File page).
            if escape && !std::mem::take(&mut self.ui.backstage_typing) {
                self.ui.backstage = None;
            }
            return true;
        }
        false
    }

    /// A press anywhere but on an attachment hands the keyboard back from the attachments and
    /// clears their selection; not one in a menu over them (Save Selected… is one).
    fn attachments_let_go(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.primary_pressed()) && !self.ui.attachment_hovered {
            let in_menu =
                ctx.input(|i| i.pointer.interact_pos()).and_then(|p| ctx.layer_id_at(p)).is_some_and(|l| l.order != egui::Order::Background);
            if !in_menu {
                self.ui.attachments_active = false;
                self.ui.attachment_selected = None;
            }
        }
        self.ui.attachment_hovered = false;
    }

    /// Whether a key is kept by where the keyboard is (a text box, the message being written,
    /// the attachments, a message's text) or done here (Ctrl+E, Esc): not a command's then.
    fn key_taken(&mut self, ctx: &egui::Context, key: Key, m: egui::Modifiers, combo: &str, keyboard: Keyboard) -> bool {
        let Keyboard { typing, text_selected, text_keys } = keyboard;
        // From pane to pane, wherever the keyboard is (a text box too, as in Outlook).
        if matches!(combo, "F6" | "Shift+F6") {
            self.next_pane(ctx, combo == "Shift+F6");
            return true;
        }
        let plain = !(m.command || m.ctrl || m.alt);
        // Single keys type text when a text box has focus.
        if typing && plain && !matches!(key, Key::F9 | Key::Escape) {
            return true;
        }
        // Writing a message: its own keys (formatting, Ctrl+R aligns right…), not the main
        // window's; Ctrl+Shift+B opens the address book from any of its boxes.
        if typing && let Some(c) = self.session.compose.as_ref().filter(|c| compose_inline(c, ctx)) {
            if combo == "Mod+Shift+B" {
                self.open_over_this(Dialog::select_names(c, crate::dialogs::Recipients::To));
            }
            if !matches!(combo, "Mod+S" | "Mod+Enter") {
                return true;
            }
        }
        if combo == "Mod+E" {
            self.ui.focus_search = true;
            return true;
        }
        if combo == "Escape" {
            // Escape lets go of selected attachments first.
            if self.ui.attachment_selected.as_ref().is_some_and(|(_, v)| !v.is_empty()) {
                self.ui.attachment_selected = None;
                self.ui.attachments_active = false;
                return true;
            }
            // Escape in the reading pane's subject box puts the box away alone (issue #392).
            let subject_box = self.session.reading.as_ref().is_some_and(|r| crate::reading::subject_box_holds(ctx, false, &r.key));
            if subject_box {
                return true;
            }
            if self.session.search.is_some() {
                self.ui.search_text.clear();
                self.run("search.clear", json!({}));
            }
            return true;
        }
        // In a text box these edit the text (select all, undo, redo, and paste as plain text:
        // the browser's own paste, issue #464, which runs no clipboard keys to take it first).
        if typing && matches!(combo, "Mod+A" | "Mod+Z" | "Mod+Y" | "Mod+Shift+Z" | "Mod+Shift+V") {
            return true;
        }
        // Ctrl+A in the attachments selects them all, as Outlook's does.
        if combo == "Mod+A" && self.ui.attachments_active {
            self.select_all_attachments();
            return true;
        }
        if text_selected && matches!(combo, "Mod+A" | "Mod+C") {
            return true;
        }
        // Text selected in a message, its text clicked into, or its attachments: Left and Right
        // there aren't the list's, which would fold the message's group and put it away.
        if matches!(combo, "Left" | "Right") && (text_selected || text_keys || self.ui.attachments_active) {
            return true;
        }
        // Clicked into a message's text: Ctrl+A, the copy and Shift with the arrows, Home
        // and End (Ctrl too) select in it, not in the message list.
        text_keys && text_key(combo)
    }

    /// The commands whose shortcut is done otherwise, or not here: whether `id`'s was (and so
    /// isn't run).
    fn intercepted(&mut self, ctx: &egui::Context, id: &str, combo: &str) -> bool {
        // Ctrl+Enter sends the message being written beside the list, as its Send
        // button does: asked first when it has no subject (the command's own words
        // came up instead, in English, braces and all), and not while the keys are
        // the search box's, a dialog's or another part of MailCraft's (it went, half
        // written, from Calendar or with a search typed).
        if id == "compose.send" {
            // With the keys in the message (or nowhere): not in a box beside it, a
            // new task's in the To-Do bar.
            let area = self.ui.compose_area.filter(|(pass, _)| pass.saturating_add(3) > ctx.cumulative_pass_nr()).map(|(_, r)| r);
            let in_it = ctx.memory(|m| m.focused()).is_none_or(|id| match (area, ctx.read_response(id)) {
                (Some(area), Some(r)) => area.contains(r.rect.center()),
                _ => true,
            });
            let here = self.session.module == Module::Mail && !self.ui.search_focused && self.ui.dialog.is_none() && in_it;
            let Some(c) = self.session.compose.as_ref().filter(|c| here && !c.sending && compose_inline(c, ctx)) else { return true };
            // An AI agent's, untouched: never sent by a key alone.
            if self.session.agents_own(c) {
                self.open_over_this(Dialog::CtrlEnter { remember: false, agents: true });
                return true;
            }
            // Ctrl+Enter asks first, or does nothing, as set (issue #115); Alt+S sends as ever.
            if combo == "Mod+Enter" && self.session.prefs.ctrl_enter != mailcraft_engine::CtrlEnter::Send {
                if self.session.prefs.ctrl_enter == mailcraft_engine::CtrlEnter::Ask {
                    self.open_over_this(Dialog::CtrlEnter { remember: false, agents: false });
                }
                return true;
            }
            if c.subject.trim().is_empty() && self.session.compose_send_block().is_none() {
                self.open_over_this(Dialog::EmptySubject);
                return true;
            }
        }
        if id == "search.run" {
            return true;
        }
        if id == "help.keys" {
            self.ui.dialog = Some(Dialog::keys(&self.session.registry(), &self.ui.keymap));
            return true;
        }
        // The message list's keys, and those acting on the mail selected, are Mail's: in
        // Calendar, People or Notes the list isn't there, and End read its last message,
        // Delete or Backspace took mail away unseen (found testing issue #26).
        if self.session.module != Module::Mail && list_key(id) {
            return true;
        }
        // The list's arrows, Home, End and pages, while another control has the keyboard, are
        // that control's (issue #175): egui's arrows go from control to control, a drop-down's
        // choose, and with a screen reader they read a message's text. The list moved too, to
        // another message under the one being read. A message row's are the list's.
        if moves_focus(id) && ctx.memory(|m| m.focused()).is_some_and(|f| Some(f) != self.ui.row_keyboard) {
            return true;
        }
        if id == "mail.delete" && self.ask_before_deleting() {
            return true;
        }
        if id == "mail.move" {
            self.open_over_this(Dialog::move_to());
            return true;
        }
        false
    }

    /// Deleting from Deleted Items is for good: asked first, wherever it's asked from (a row's
    /// bin, the menu, the ribbon, Delete, a message's own window and the reading pane's button).
    /// Whether it was asked (and the delete waits for the answer).
    pub(crate) fn ask_before_deleting(&mut self) -> bool {
        if !self.needs_delete_confirm() {
            return false;
        }
        // In a message's own window: that message alone.
        if let Some(key) = self.session.window_acted_on().cloned() {
            self.open_over_this(Dialog::ConfirmDelete { count: 1, keys: Vec::new(), one: Some(key), window: true });
            self.ui.focus_main = true;
            return true;
        }
        let keys = self.session.still_listed(&self.session.selection);
        self.open_over_this(Dialog::ConfirmDelete { count: self.session.with_conversations(&keys).len(), keys, one: None, window: false });
        true
    }

    /// A row's own Delete button (`list.rowAction` with `p`) on a message in Deleted Items: asked
    /// first too (it was deleted for good unasked). Whether it was asked.
    pub(crate) fn ask_before_row_delete(&mut self, p: &serde_json::Value) -> bool {
        let key = p.get("key").and_then(serde_json::Value::as_str).and_then(MessageKey::from_id);
        let Some(key) = key.filter(|k| p.get("action").and_then(serde_json::Value::as_str) == Some("delete") && self.in_deleted_items(k)) else {
            return false;
        };
        if !self.session.prefs.confirm_permanent_delete {
            return false;
        }
        let count = self.session.with_conversations(std::slice::from_ref(&key)).len();
        self.ui.dialog = Some(Dialog::ConfirmDelete { count, keys: Vec::new(), one: Some(key), window: false });
        true
    }

    /// Deleting from Deleted Items is permanent: ask first.
    pub fn needs_delete_confirm(&self) -> bool {
        self.session.prefs.confirm_permanent_delete
            && !self.session.selection.is_empty()
            // (One whose message is in the list: a message's own window may show one that isn't.)
            && self.session.selected_iter().next().is_some()
            && self.session.selected_iter().all(|m| self.in_deleted_items(&m.key))
    }

    /// Whether message `k` is in its account's Deleted Items.
    fn in_deleted_items(&self, k: &MessageKey) -> bool {
        self.session.account(&k.account).and_then(|a| a.folder(mailcraft_engine::model::FolderRole::Trash)).is_some_and(|t| t.path == k.folder)
    }
}

/// The keys pressed this frame, with their modifiers.
fn pressed(ctx: &egui::Context, known: impl Fn(&str) -> bool) -> Vec<(Key, egui::Modifiers)> {
    ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                // The digit row by where it is: with Shift, or on a layout whose top row types
                // other characters (AZERTY), Ctrl+Shift+1 is still 1, not `!` or `&`.
                egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                    let digit = physical_key.filter(|p| {
                        matches!(
                            p,
                            Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9
                        )
                    });
                    // A punctuation key with Shift is the character it types (Ctrl+Shift+/ comes
                    // as `?`): where that names no shortcut, the key where it is (`Ctrl+Shift+/` in
                    // keymap.json), as SoundCraft matches it. One that names one keeps it.
                    let key = digit.unwrap_or(*key);
                    let placed = physical_key.filter(|p| modifiers.shift && *p != key && punctuation(*p));
                    let key = match placed {
                        Some(p) if !known(&combo_of(key, *modifiers)) && known(&combo_of(p, *modifiers)) => p,
                        _ => key,
                    };
                    Some((key, *modifiers))
                }
                _ => None,
            })
            .collect()
    })
}

/// The keys that type punctuation, where Shift types another character on them.
fn punctuation(k: Key) -> bool {
    matches!(
        k,
        Key::Slash
            | Key::Backslash
            | Key::Comma
            | Key::Period
            | Key::Semicolon
            | Key::Quote
            | Key::OpenBracket
            | Key::CloseBracket
            | Key::Minus
            | Key::Equals
            | Key::Backtick
    )
}

/// The keys pressed, each with its shortcut and how many times in a row it goes. A key held
/// down repeats faster than a frame is drawn: the presses of Down or Up (J, K, with Shift too)
/// queued in a row go as one step of so many messages, so only the message landed on is read,
/// and a frame costs one step whatever the repeat rate.
fn runs(step_of: impl Fn(&str) -> Option<&'static str>, pressed: Vec<(Key, egui::Modifiers)>) -> Vec<(Key, egui::Modifiers, String, i64)> {
    let mut runs: Vec<(Key, egui::Modifiers, String, i64)> = Vec::new();
    for (key, m) in pressed {
        let combo = combo_of(key, m);
        if let Some(last) = runs.last_mut()
            && let Some(id) = step_of(&combo)
            && step_of(&last.2) == Some(id)
        {
            last.3 = last.3.saturating_add(1);
            continue;
        }
        runs.push((key, m, combo, 1));
    }
    runs
}

/// In the browser: whether a key pressed (the `KeyboardEvent`'s `key` and its modifiers) is
/// MailCraft's, the browser's own action for it held back. Ctrl (⌘ on a Mac) with a key that runs
/// a command, and a function key that does: Ctrl+R replies, where the browser reloaded the page
/// and what was open went (as AniCraft found, 167a090). Never a key that types, nor copy, cut and
/// paste (the browser's events for them carry the clipboard), Ctrl+Shift+V among them (the
/// browser's paste of the text alone, issue #464), nor AltGr's Ctrl and Alt together.
pub fn browser_claims_key(key: &str, ctrl: bool, alt: bool, shift: bool, meta: bool) -> bool {
    let Some(k) = Key::from_name(key).or_else(|| Key::ALL.iter().copied().find(|k| k.name().eq_ignore_ascii_case(key))) else {
        return false;
    };
    if ctrl && alt {
        return false;
    }
    let function = k.name().strip_prefix('F').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if !(ctrl || meta || function) {
        return false;
    }
    let m = egui::Modifiers { alt, ctrl, shift, mac_cmd: meta, command: ctrl || meta };
    let combo = combo_of(k, m);
    !matches!(combo.as_str(), "Mod+C" | "Mod+X" | "Mod+V" | "Mod+Shift+V") && mailcraft_engine::cmd::registry().by_shortcut(&combo).is_some()
}

/// The command a key goes a message at a time with, the user's own or MailCraft's, if it does:
/// none for one of two keys, each press of which goes alone.
fn step_of(reg: &mailcraft_engine::Registry, keymap: &keymap::Keymap, combo: &str) -> Option<&'static str> {
    if keymap.in_pair(combo) {
        return None;
    }
    let id = match keymap.key(combo) {
        Some(Bound::Run { id, params: None }) => Some(*id),
        Some(_) => None,
        None => reg.by_shortcut(combo).map(|spec| spec.id),
    };
    id.filter(|id| steps(id))
}

/// Whether a shortcut's command is the message list's or acts on the mail selected in it (new
/// mail and Send/Receive aren't: they work from anywhere).
fn list_key(id: &str) -> bool {
    id.starts_with("list.")
        || id.starts_with("folderPane.")
        || id.starts_with("reading.")
        || id.starts_with("quickStep.")
        || (id.starts_with("mail.") && !matches!(id, "mail.new" | "mail.sync"))
}

/// The keys a message's text takes while it has the keyboard.
fn text_key(combo: &str) -> bool {
    let shifted = combo.strip_prefix("Mod+").unwrap_or(combo).strip_prefix("Shift+");
    matches!(combo, "Mod+A" | "Mod+C") || shifted.is_some_and(|k| matches!(k, "Left" | "Right" | "Up" | "Down" | "Home" | "End"))
}

/// A shortcut as the registry names it: `Mod+Shift+Down`.
fn combo_of(key: Key, m: egui::Modifiers) -> String {
    let mut combo = String::new();
    if m.command || m.ctrl {
        combo.push_str("Mod+");
    }
    if m.alt {
        combo.push_str("Alt+");
    }
    if m.shift {
        combo.push_str("Shift+");
    }
    combo.push_str(match key {
        Key::ArrowDown => "Down",
        Key::ArrowUp => "Up",
        Key::Enter => "Enter",
        k => k.name(),
    });
    combo
}

/// The commands that go a message at a time (`{"by": n}`: so many at once).
fn steps(id: &str) -> bool {
    matches!(id, "list.next" | "list.prev" | "list.extendNext" | "list.extendPrev")
}

/// The commands that go to an unread message: the list's focus moves with them, as with those of
/// [`moves_focus`], but they're no arrow another control would want.
fn steps_unread(id: &str) -> bool {
    matches!(id, "list.nextUnread" | "list.prevUnread")
}

/// Whether a command moves the list's focus (which is then scrolled into view).
pub(crate) fn moves_focus(id: &str) -> bool {
    matches!(id, "list.next" | "list.prev" | "list.first" | "list.last" | "list.pageUp" | "list.pageDown" | "list.foldFocused" | "list.showFocused")
        || id.starts_with("list.extend")
}
