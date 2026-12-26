//! Deleting for good: what asks first (File › Options › Mail › Ask before deleting for good), and
//! what Shift does with Delete, the key and the buttons.

use serde_json::{Value, json};

use super::*;

impl Action {
    /// What a button does pressed with Shift held: Delete deletes for good, wherever it is (the
    /// ribbon, a row's button or menu, the reading pane, a message's own window); the rest is as
    /// without it.
    pub(crate) fn with_shift(self) -> Action {
        let given = |p: &Value| p.get("permanent").is_some();
        match self {
            Action::Run("mail.delete", p) if !given(&p) => Action::DeleteForGood(None),
            Action::Run("list.rowAction", p) if !given(&p) && p.get("action").and_then(Value::as_str) == Some("delete") => {
                match p.get("key").and_then(Value::as_str).and_then(MessageKey::from_id) {
                    Some(key) => Action::DeleteForGood(Some(key)),
                    None => Action::Run("list.rowAction", p),
                }
            }
            Action::InWindow(key, inner) => Action::InWindow(key, Box::new(inner.with_shift())),
            Action::InModule(m, inner) => Action::InModule(m, Box::new(inner.with_shift())),
            other => other,
        }
    }
}

impl MailApp {
    /// Deleting from Deleted Items is for good: asked first, wherever it's asked from (a row's
    /// bin, the menu, the ribbon, Delete, a message's own window and the reading pane's button).
    /// Whether it was asked (and the delete waits for the answer).
    pub(crate) fn ask_before_deleting(&mut self) -> bool {
        let asks = self.needs_delete_confirm();
        if asks {
            self.ask_for_good();
        }
        asks
    }

    /// Ask whether the messages selected (a message's own window's: that one) go for good.
    fn ask_for_good(&mut self) {
        // In a message's own window: that message alone.
        if let Some(key) = self.session.window_acted_on().cloned() {
            self.open_over_this(Dialog::ConfirmDelete { count: 1, keys: Vec::new(), one: Some(key), window: true });
            self.ui.focus_main = true;
            return;
        }
        let keys = self.session.still_listed(&self.session.selection);
        self.open_over_this(Dialog::ConfirmDelete { count: self.session.with_conversations(&keys).len(), keys, one: None, window: false });
    }

    /// Delete the messages selected, or the row's `key` alone, for good rather than to Deleted
    /// Items (issue #495): asked first, unless Options says not to.
    pub(crate) fn delete_for_good(&mut self, key: Option<MessageKey>) {
        let asks = self.session.prefs.confirm_permanent_delete;
        match key {
            Some(key) if asks => self.ask_for_row(key),
            Some(key) => self.run("list.rowAction", json!({"key": key.to_id(), "action": "delete", "permanent": true})),
            // (Nothing selected: the command says so.)
            None if asks && (self.session.window_acted_on().is_some() || self.session.selected_iter().next().is_some()) => self.ask_for_good(),
            None => self.run("mail.delete", json!({"permanent": true})),
        }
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
        self.ask_for_row(key);
        true
    }

    fn ask_for_row(&mut self, key: MessageKey) {
        let count = self.session.with_conversations(std::slice::from_ref(&key)).len();
        self.ui.dialog = Some(Dialog::ConfirmDelete { count, keys: Vec::new(), one: Some(key), window: false });
    }

    /// Deleting from Deleted Items is permanent: ask first.
    pub fn needs_delete_confirm(&self) -> bool {
        self.session.prefs.confirm_permanent_delete
            && !self.session.selection.is_empty()
            // (One whose message is in the list: a message's own window may show one that isn't.)
            && self.session.selected_iter().next().is_some()
            && self.session.selected_iter().all(|m| self.in_deleted_items(&m.key))
    }

    /// Whether message `k` is in the Deleted Items it would go to (in the online archive, the
    /// archive's own).
    fn in_deleted_items(&self, k: &MessageKey) -> bool {
        self.session.in_deleted_items(k)
    }
}
