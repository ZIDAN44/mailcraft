//! What isn't for a feed: its items came from a web site, not from a person, so there's nobody
//! to answer or to block, and its account holds nothing but what the feeds bring.

use mailcraft_model::organize::{Rule, RuleAction};

use super::*;

/// Why a rule isn't one the feeds take ([`Session::feeds_take_rule`]).
pub(crate) const FEED_RULES: &str = "news feeds' items can only be marked read, flagged, pinned, categorized or deleted, and no mail goes among them";

/// Commands on messages that aren't for a feed's items: those that answer or judge a sender,
/// and those that file mail where the feeds have no folder.
const NOT_FOR_ITEMS: &[&str] = &[
    "contact.fromMessage",
    "junk.blockSender",
    "junk.neverBlockDomain",
    "junk.neverBlockSender",
    "mail.archive",
    "mail.editSubject",
    "mail.ignore",
    "mail.junk",
    "mail.moveToFocused",
    "mail.moveToOther",
    "mail.notJunk",
    "mail.react",
    "mail.reply",
    "mail.replyAll",
    "message.reply",
    "message.replyAll",
    "view.trustSender",
];

/// Commands on an account that do nothing for the feeds' own: the rest of `account.` and what
/// belongs to a mailbox's calendar, contacts, tasks, notes, keys and rules is refused there.
const FOR_THE_ACCOUNT: &[&str] = &["account.exportPst", "account.importStatus", "account.list", "account.mailbox", "account.move", "account.remove"];
const NOT_FOR_THE_ACCOUNT: &[&str] = &[
    "account.",
    "autoArchive.",
    "calendar.",
    "contact.",
    "dataFile.archive",
    "event.",
    "invite.",
    "meetings.",
    "note.",
    "pgp.",
    "rules.server",
    "security.",
    "task.",
];

/// What a rule can do with an item, which stays in its feed's folder or goes to Deleted Items.
fn for_an_item(a: &RuleAction) -> bool {
    match a {
        RuleAction::MarkRead | RuleAction::Flag | RuleAction::Pin | RuleAction::Categorize(_) | RuleAction::Delete => true,
        RuleAction::MoveToRole(r) => *r == FolderRole::Trash,
        RuleAction::MoveTo(_) | RuleAction::MoveToAccount { .. } | RuleAction::CopyTo { .. } => false,
    }
}

const NOT_AN_ITEM: &str = "that's for mail, not for an item of a news feed";
const NOT_THE_FEEDS: &str = "the account of the news feeds holds only what the feeds bring";

impl Session {
    /// Why command `id` can't run on message `key`: an item of a news feed, which has no sender
    /// to answer or judge. `None`: it can.
    pub fn feed_item_refuses(&self, id: &str, key: &MessageKey) -> Option<&'static str> {
        (NOT_FOR_ITEMS.contains(&id) && self.is_feed_item(key)).then_some(NOT_AN_ITEM)
    }

    /// Why the feeds refuse a command with these params; `None`: they don't.
    pub(crate) fn feeds_refuse(&self, spec: &crate::CommandSpec, params: &Value) -> Option<&'static str> {
        let feeds = self.feeds_account()?;
        let id = spec.id;
        if NOT_FOR_ITEMS.contains(&id) {
            let one = params.get("key").and_then(Value::as_str).into_iter();
            let named: Vec<MessageKey> = one
                .chain(params.get("keys").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str))
                .filter_map(MessageKey::from_id)
                .collect();
            let on: Vec<&MessageKey> = match (named.is_empty(), spec.on_selection) {
                (false, _) => named.iter().collect(),
                (true, true) => self.selection.iter().collect(),
                (true, false) => self.reading.iter().map(|r| &r.key).collect(),
            };
            return on.into_iter().find_map(|k| self.feed_item_refuses(id, k));
        }
        let named = match params.get("account").and_then(Value::as_str) {
            Some(a) => a == feeds,
            None => spec.on_shown_account && self.account_for(id).is_some_and(AccountState::is_feeds),
        };
        let refused = NOT_FOR_THE_ACCOUNT.iter().any(|p| id.starts_with(p)) && !FOR_THE_ACCOUNT.contains(&id);
        (named && refused).then_some(NOT_THE_FEEDS)
    }

    /// Refuses what would put mail of the user's, or a folder, among the feeds: the oldest there
    /// go by themselves.
    pub(crate) fn feeds_hold_only_theirs(&self, account: &str) -> Result<(), CmdError> {
        if self.feeds_account() == Some(account) { Err(CmdError::Disabled(NOT_THE_FEEDS.into())) } else { Ok(()) }
    }

    /// The feed that item `key` is of, wherever it is now.
    pub fn feed_of_item(&self, key: &MessageKey) -> Option<&FeedSubscription> {
        let m = self.summary(key).filter(|_| self.is_feed_item(key))?;
        self.feeds.list.iter().find(|f| m.message_id.ends_with(&mailcraft_model::feed::item_id("", &f.id)))
    }

    fn feed_folder_of(&self, key: &MessageKey) -> Option<&str> {
        self.feed_of_item(key).map(|f| f.folder.as_str())
    }

    /// Whether rule `r` is one the feeds take: made for them, it does what can be done with an
    /// item; made for mail, it puts none among them.
    pub(crate) fn feeds_take_rule(&self, r: &Rule) -> bool {
        // (Its feeds all gone, it's for those followed next.)
        if r.account.as_deref().is_some_and(is_feeds_id) {
            return !r.sent && r.actions.iter().all(for_an_item);
        }
        !r.actions.iter().any(|a| match a {
            RuleAction::MoveToAccount { account, .. } | RuleAction::CopyTo { account: Some(account), .. } => is_feeds_id(account),
            _ => false,
        })
    }

    /// The folders of the feeds' account that `keys` may all be moved to: back into their feed's,
    /// or into Deleted Items. None for what isn't an item.
    pub fn feed_folders_for(&self, keys: &[MessageKey]) -> Vec<&str> {
        let Some(a) = self.accounts.iter().find(|a| a.is_feeds()).filter(|_| keys.iter().all(|k| self.is_feed_item(k))) else { return Vec::new() };
        let own: HashSet<Option<&str>> = keys.iter().map(|k| self.feed_folder_of(k)).collect();
        let all_from = |f: &Folder| own.len() == 1 && own.contains(&Some(f.path.as_str()));
        a.folders.iter().filter(|f| f.role == FolderRole::Trash || all_from(f)).map(|f| f.path.as_str()).collect()
    }

    /// Refuses moving a feed's item into another feed's folder: back into its own, or into
    /// Deleted Items, is all there is.
    pub(crate) fn feed_item_goes_to(&self, key: &MessageKey, folder: &str) -> Result<(), CmdError> {
        let deleted = self.folder(&key.account, folder).is_some_and(|f| f.role == FolderRole::Trash);
        let ok = deleted || !self.is_feed_item(key) || self.feed_folder_of(key) == Some(folder);
        if ok { Ok(()) } else { Err(CmdError::Disabled(NOT_THE_FEEDS.into())) }
    }
}
