//! An account's own name (issue #450, Outlook's Account name): what the folder pane and the
//! lists show it by, apart from the name on mail it sends and from its address.

use super::*;

/// The longest name kept, in characters.
const NAME_MAX: usize = 100;

impl AccountState {
    /// What the folder pane and the lists show the account by: the name given to it, else its
    /// address (a data file's name, for an opened data file).
    pub fn shown_name(&self) -> &str {
        match self.config.account_name.trim() {
            "" => self.mailbox_name(),
            named => named,
        }
    }

    /// What a folder's name goes with where it's shown apart from its account (Favorites): the
    /// name given to it, else its address up to the @.
    pub fn short_name(&self) -> &str {
        match self.config.account_name.trim() {
            "" => self.mailbox_name().split('@').next().unwrap_or_default(),
            named => named,
        }
    }
}

impl Session {
    /// Show account `id` by `name`: its first [`NAME_MAX`] characters, a line break or another
    /// control character in it as a space, and none at its ends. Empty, by its address again.
    /// Nothing about how it connects or what it sends changes.
    pub fn rename_account(&mut self, id: &str, name: &str) -> CmdResult {
        let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().chars().take(NAME_MAX).collect();
        let name = name.trim().to_string();
        let Some(a) = self.accounts.iter_mut().find(|a| a.config.id == id) else {
            return Err(CmdError::Params(format!("no account `{id}`")));
        };
        if a.config.account_name != name {
            a.config.account_name.clone_from(&name);
            self.save_accounts();
        }
        Ok(serde_json::json!({ "account": id, "name": name }))
    }
}

#[cfg(test)]
mod tests;
