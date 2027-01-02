//! The session: accounts, the current view and its message list, the open message, the message
//! being written, preferences, and the queue of jobs for the network layer.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use mailcraft_mime::{self as mime, OutAttachment, Parsed, ReplyMode};
use mailcraft_model::contacts::{Contact, ContactBook};
use mailcraft_model::dates::{Clock, DateGroup};
use mailcraft_model::job::{Secret, Vacation};
use mailcraft_model::search::{Doc, Query, SummaryText, TextField, TextSource, Tri};
use mailcraft_model::thread::{Thread, threads};
use mailcraft_model::{
    AccountConfig, EmailAddress, Event, FailureKind, Flag, Folder, FolderRole, Job, MessageKey, Op, SharedSummary, Summary, SyncStatus, addr,
    sort_folders, sort_newest_first,
};
use mailcraft_store::{Filing, FolderMarks, FolderState, LongWrite, MarksAfter, OutboxItem, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CmdError, CmdResult, Registry};

mod accounts;
mod changing;
mod events;
mod mailboxes;
mod opening;
mod organisation;
pub(crate) use organisation::NO_EXCEPTIONS;
pub use organisation::{BY_ORGANISATION, ORG_SETTINGS, camel};
mod organize;
mod photos;
mod prefs;
mod searching;
mod security;
mod send_receive;
mod startup;
mod updates;
mod writing;
#[cfg(test)]
pub(crate) use accounts::REMOVE_BACKSTOP;
pub(crate) use accounts::RuleChange;
pub(crate) use accounts::data_file_path;
pub(crate) use accounts::dav_address;
pub use accounts::{AccountCheck, Changes, FeedDownload, ImportState, Imports, ProviderServers, SNOOZED_ITEMS, TrustedCertificate, is_feeds_id};
pub use accounts::{AgeUnit, ArchiveRule, AutoArchive, Compacting, Compaction, FolderArchive, IDLE_AFTER_S, ReplyTime};
use changing::Batch;
pub use changing::SentFollowUp;
use changing::keys_by_account;
#[cfg(test)]
pub(crate) use changing::{DraftFollowUp, MOVED_IN_MAX, MovedIn, ReplyWatch, sound_drafts, sound_watches};
#[cfg(test)]
pub(crate) use opening::source_lines;
pub use opening::{AlreadyThere, BodyWork, KEYS_ANYWHERE, PreparedBody, SOURCE_SHOWN, SourceView, Toward, brings_events, event_numbers};
pub use photos::card_photo;
pub(crate) use searching::{AgentFound, newest_first, query_awaits};
pub use searching::{
    IndexPass, PersonActivity, PersonFile, PersonLink, PersonMeeting, PersonPeer, PersonThread, SearchProgress, SearchScope, SearchStats, SearchWork,
    ServerSearch,
};
pub use security::{
    CardSearch, KeySource, KnownCert, KnownKey, Lock, NO_HELD_KEYS, PGP_DOC, PgpSettings, Reach, RevocationCheck, SMIME_DOC, Scheme, Seal, Security,
    SignedBy, SmimeSettings,
};
pub use send_receive::{SendReceive, TransferRow};
pub use updates::{UpdateCheck, newer_release};
pub use writing::{
    AutoSave, Compose, CopiedText, Drafted, OutboxGoing, Quote, Reactions, SAVE_DRAFTS_MAX, SendBlock, SendCheck, TEMPLATE_TITLE_MAX, Template,
    UNDO_SEND_MAX, UndoHold, WrittenAs, same_text, signature_parts,
};
#[cfg(test)]
pub(crate) use writing::{ROWS_READ, TEMPLATE_TEXT_MAX, TEMPLATES_MAX};
// The message list's arrangement and rows, named here as before.
pub(crate) use mailboxes::FolderAside;
#[cfg(test)]
pub(crate) use mailboxes::arrange_list;
pub use mailboxes::{ARRANGE_HEADINGS, Arrange, FolderCopying, ListFilter, PINNED_HEADING, ROW_ACTIONS_MAX, Row, RowAction};
// Organizing mail's own parts, named here as before.
pub use opening::SenderMarks;
pub use organize::{junk, quick_steps, search_folders, server_rules};
pub use prefs::{
    ACCENTS, AGENTS_ALWAYS_MAX, AgreedWork, COLUMN_WIDTH, CtrlEnter, DICTIONARY_MAX, DayHours, FolderDensity, ListColumn, ListColumns, NORMAL_TEXT,
    NotesOrder, OpenGroups, Prefs, ReadInPane, ReadingPane, SenderAddresses, StartIn, TEXT_SIZE_RANGE, TEXT_SIZES, accent_code, accent_rgb,
    dictionary_word, offline_count, offline_mb, text_size_step,
};
pub mod pim;
pub(crate) use pim::TimesUnknown;
pub use pim::invite;

/// One account and what the session knows about it.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountState {
    pub config: AccountConfig,
    pub folders: Vec<Folder>,
    pub status: SyncStatus,
    /// Space used on the server and its limit in bytes, once reported.
    pub quota: Option<(u64, u64)>,
    /// The automatic replies as last read from the server.
    pub vacation: VacationState,
    /// Its Inbox rules on the server (Exchange's), as last read.
    pub server_rules: server_rules::ServerRulesState,
    /// Its shared mailboxes the last folder listing couldn't open, each one's address and why
    /// (an Exchange or Microsoft 365 account's; said in Account settings).
    pub shared_refused: Vec<(String, String)>,
}

/// What is known of an account's automatic replies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VacationState {
    #[default]
    Unknown,
    /// Asked the server.
    Loading,
    Loaded(Box<Vacation>),
    /// The server offers none, or reading or changing them failed.
    Failed(String),
}

impl AccountState {
    pub fn folder(&self, role: FolderRole) -> Option<&Folder> {
        self.folders.iter().find(|f| f.role == role)
    }

    /// A local-only account (the sample mailbox): no server, changes apply to the cache alone.
    pub fn is_local(&self) -> bool {
        self.config.is_local()
    }

    /// An Outlook data file opened here (its "address" is the file's name, which can look like
    /// one: Outlook names an offline copy `me@corp.example.ost`).
    pub fn is_data_file(&self) -> bool {
        self.is_local()
            && (!addr::is_valid_email(&self.config.email)
                || mailcraft_model::job::DataFileKind::of(&self.config.email) != mailcraft_model::job::DataFileKind::Unknown)
    }

    /// What the folder pane, Favorites and the folder pickers call this mailbox: an account's
    /// address, a data file's name without its file's extension ("Local Folders" for `Local
    /// Folders.mailcraft`), as Outlook names a data file (discussion #407).
    pub fn mailbox_name(&self) -> &str {
        let name = self.config.name.trim();
        if self.is_data_file() && !name.is_empty() { name } else { &self.config.email }
    }
}

/// What the message list shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum View {
    /// Nothing yet (no accounts).
    Empty,
    Folder {
        account: String,
        folder: String,
    },
    /// The same folder of every account (Favorites › All Inboxes).
    Unified {
        role: FolderRole,
    },
    /// Messages waiting to be sent, from every account.
    Outbox,
}

/// The pseudo-folder of Outbox message keys (NUL never appears in a server's folder names).
pub const OUTBOX: &str = "\u{0}outbox";

/// The pseudo-account (and folder) of a message file opened to be looked at (issue #56): no
/// account's, so nothing done to it reaches a mailbox.
pub const OPENED_FILE: &str = "\u{0}file";

/// A mailbox in the folder pane: an account, a shared mailbox one opens, or its online archive
/// ([`Session::pane_sections`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneSection {
    /// The account's id, or `<account>|<address>` for a shared mailbox (the account's own address
    /// for its online archive).
    pub key: String,
    pub account: String,
    /// A shared mailbox: its top folder's path.
    pub mailbox: Option<String>,
}

/// A change the user made that Undo can put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undo {
    /// Messages moved (deleted to Deleted Items, archived, moved), by account: where they went,
    /// and each one's Message-ID (a move gives them new keys, so they're found again in that
    /// folder by it) with the folder it's moved back to. One action over several accounts (All
    /// Inboxes) is one entry.
    Move { moves: Vec<(String, String, Vec<(String, String)>)> },
    /// Flags or keywords changed: the changes that put them back, by account.
    Ops { ops: Vec<(String, Vec<Op>)> },
    /// Follow-ups changed (flagged, cleared, marked complete, a reminder given): the flag,
    /// keyword and reminder changes that put them back, by account, and each message's due and
    /// done days and reminder as MailCraft kept them.
    FollowUp { ops: Vec<(String, Vec<Op>)>, days: Vec<FollowUpWas> },
    /// A folder deleted into Deleted Items: its account, where it went (`from`) and where it was
    /// (`to`).
    Folder { account: String, from: String, to: String },
    /// A message's subject changed (issue #392): the message, and the subject it had.
    Subject { key: MessageKey, subject: String },
    /// Something taken off Favorites (issue #408).
    Favorite(Favorite),
}

/// What's in Favorites: every account's folder of a role together (All Inboxes, All Sent, All
/// Deleted Items, All Junk Email), or a folder and its place there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Favorite {
    All(FolderRole),
    Folder { folder: FolderRef, at: usize },
}

/// A message's follow-up as MailCraft kept it, for Undo: by its follow-up id, its due and done
/// days and when it reminded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowUpWas {
    pub id: String,
    pub due: Option<i64>,
    pub done: Option<i64>,
    pub reminder: Option<i64>,
}

/// Changes Undo remembers.
const UNDO_DEPTH: usize = 20;

/// A folder of an account, by path.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FolderRef {
    pub account: String,
    pub folder: String,
}

/// What a drop of message files on a folder did (issue #38).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filed {
    pub account: String,
    pub folder: String,
    pub added: usize,
    /// The files that couldn't go in: their names, and why.
    pub failed: Vec<(String, String)>,
}

/// Said of the files of a message whose text came first, while they come (issue #24).
pub(crate) const STILL_COMING: &str = "its attachments are still downloading: a moment";

/// The most messages open in their own windows at once.
pub const MAX_WINDOWS: usize = 8;

/// Messages whose key changed together: each as it was, and as it is (`None`: it's gone). One
/// the server replaced by a copy (a subject changed, issue #392), or the Outbox's, which count
/// its rows.
pub type Rekeyed = Vec<(MessageKey, Option<MessageKey>)>;

/// The message open in the reading pane (or in a window of its own).
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub key: MessageKey,
    /// Shared, so the pane and windows copy it each frame for nothing (a reply takes its own).
    pub parsed: Option<Arc<Parsed>>,
    pub error: Option<String>,
    /// The other messages of its conversation in this list, oldest first.
    pub thread: Vec<MessageKey>,
    /// The user's own messages of its conversation in Sent Items (issue #148), not in this list:
    /// shown in its conversation, oldest first, and opened in a window of their own.
    pub aside: Vec<SharedSummary>,
    /// Who it says it's from doesn't add up: a lookalike of a domain the user deals with, or
    /// another address shown in the sender's name.
    pub warning: Option<mailcraft_model::lookalike::SenderWarning>,
    /// Signed or encrypted (S/MIME), and how that went.
    pub security: Option<Security>,
    /// What's shown is its text first, its files still coming (issue #24).
    pub text_first: bool,
}

/// A status-bar message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub at: i64,
    pub error: bool,
}

/// File for the Replied/Forwarded flags still owed by replies and forwards in the Outbox.
const PENDING_MARKS: &str = "pending-marks.json";
/// The mail rules, and the snoozed mail to bring back.
const RULES_DOC: &str = "rules.json";
const SNOOZES_DOC: &str = "snoozes.json";

/// Message summaries kept in memory at most, besides the folders on screen (a big data file's
/// whole mailbox is several times this).
const CACHE_MESSAGES: usize = 300_000;

/// A typeface's font file, by its name and whether it's the bold one ([`Session::print_typeface`]).
pub type PrintTypeface = std::sync::Arc<dyn Fn(&str, bool) -> Option<std::sync::Arc<[u8]>> + Send + Sync>;

/// How many command panics [`Session::run`] has caught in this process: none is the only right
/// number, so tests that drive the whole window check it (a caught panic is otherwise only a
/// line in the log).
pub static PANICS_CAUGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub struct Session {
    pub store: Option<Store>,
    pub accounts: Vec<AccountState>,
    pub view: View,
    pub filter: ListFilter,
    /// The active search (query text and scope).
    pub search: Option<(String, SearchScope)>,
    /// The Search Folder last opened ([`Session::open_search_folder_name`]: while the search is
    /// still its own).
    pub search_folder: Option<String>,
    /// The search box's query asked of the servers too (issue #4: mail past what's kept here).
    pub server_search: Option<ServerSearch>,
    /// Server searches asked so far (each one's id).
    searches: u64,
    /// The recent searches while an account is kept online only (issue #4): in memory only,
    /// since what's searched for can tell what the mail says.
    recent_in_memory: Vec<String>,
    /// A folder whose older mail is being fetched (Show more), until its list changes.
    pub showing_more: Option<(String, String)>,
    /// The accounts removed while MailCraft runs, by id: none is given to another account until it
    /// opens again, so what was asked for one and answered after it went (its own key being
    /// imported, its mail) is never taken for another's (GHSA-h8qq-2hj9-h9vg, found in review).
    pub(crate) gone_ids: HashSet<String>,
    /// Accounts whose password to ask for now (issue #4: a portable copy keeps none, so each
    /// start asks), once each while MailCraft runs; the window asks when nothing else is open.
    pub ask_password: Vec<String>,
    asked_password: HashSet<String>,
    /// Accounts whose sign-in a portable copy keeps in this computer's keychain, as the user
    /// asked (issue #260): asked for it again, the box to keep it starts ticked.
    pub remembered: HashSet<String>,
    /// Certificates to ask about now (issue #77): a mail server on this computer showed one no
    /// authority vouches for. The account, the server and the certificate's fingerprint; once
    /// each while MailCraft runs, and the window asks when nothing else is open.
    pub ask_certificate: Vec<(String, mailcraft_model::UntrustedCertificate)>,
    asked_certificate: HashSet<(String, String, Option<String>, bool)>,
    /// Accounts signed in with Microsoft whose organisation turned off sending over SMTP (issue
    /// #403): Microsoft Graph, which sends without it, is offered once each while MailCraft runs,
    /// when nothing else is open.
    pub ask_graph: Vec<String>,
    asked_graph: HashSet<String>,
    /// The servers an account's mail service gives, by the account and the server whose
    /// certificate is made out to other names (issue #402): looked for once each while MailCraft
    /// runs, `None` while that's under way.
    provider_servers: HashMap<(String, String), Option<accounts::ProviderServers>>,
    /// The latest check of an account's settings (Connect and Save in its windows), and the
    /// number the last one was asked with.
    account_check: Option<accounts::AccountCheck>,
    checks: u64,
    /// The messages on screen, newest first.
    pub list: Vec<SharedSummary>,
    /// Conversations over `list` (when [`Prefs::conversations`] is on).
    pub threads: Vec<Thread>,
    /// Where each message of `list` is (built with it).
    pub(crate) nav: mailboxes::ListNav,
    pub selection: Vec<MessageKey>,
    pub focus: Option<MessageKey>,
    /// Where a range of selected messages starts (Shift+click, Shift+Down): it stays put while
    /// `focus`, the other end, moves (issue #26).
    pub anchor: Option<MessageKey>,
    /// What the user has chosen, put aside while a command acts on other messages.
    chosen: Vec<opening::Chosen>,
    /// The messages whose own windows are acted on ([`Session::stand_in`]), the last one now.
    stood_in: Vec<opening::StoodIn>,
    /// Mail an AI agent's command names that the list shown hasn't, found in its folders
    /// ([`Session::found_elsewhere`]): while it runs.
    named_elsewhere: HashMap<MessageKey, SharedSummary>,
    /// The heading of the list the arrows stopped on, while no message has the focus, and which of
    /// those that say the same ([`Session::on_heading`]).
    pub(crate) heading: Option<(Row, usize)>,
    /// What's folded in the folder open now, when each opens all shown or all folded.
    pub(crate) folder_folds: Option<mailboxes::FolderFolds>,
    pub reading: Option<Reading>,
    /// Messages opened in their own windows (double-click), oldest first.
    pub windows: Vec<Reading>,
    /// Messages' sources, each shown in a window of its own (issue #27), oldest first.
    pub sources: Vec<SourceView>,
    /// The message being written that commands act on (`compose.*`).
    pub compose: Option<Compose>,
    /// Other messages being written, each in a window of its own (Outlook keeps every one
    /// open): starting another sets the current one aside here rather than losing it.
    /// [`Session::activate_compose`] brings one back to act on.
    pub composes: Vec<Compose>,
    /// Messages closed while they were being sent, kept until word of the send comes: one that
    /// isn't sent after all opens again, where it was lost (in neither Drafts nor the Outbox).
    pub(crate) sent_away: Vec<Compose>,
    /// Messages closed or made way for with their drafts still on the way to a server (#53):
    /// held here, out of sight, until the server or this computer has kept the draft
    /// ([`Event::DraftSaved`]), and given back to be written if neither could.
    pub saving: Vec<Compose>,
    /// Messages handed out to be kept as drafts, each with whether it was as MailCraft closes:
    /// those to be encrypted filed encrypted, not kept as they are on this computer (found in
    /// review: they were, in plain text, at every quit), and the rest kept on this computer
    /// first. One whose draft is refused, or not kept, is kept here as it is when it's to be
    /// encrypted, and otherwise comes back open ([`Session::draft_saved`]; found in review: a POP
    /// account's, and one held for its save, were lost). One sent since is `sending`.
    pub(crate) sealing: Vec<(Compose, bool)>,
    /// One of those couldn't be kept here either: the window doesn't close
    /// ([`Session::take_unkept_on_close`]).
    pub(crate) unkept_on_close: bool,
    /// Accounts whose certificate or OpenPGP key is on its way (imported, or a key found on a
    /// card taken): a draft to be encrypted meanwhile is said to wait for it, not that there's
    /// none ([`mailcraft_model::DRAFT_KEY_NOT_READY`], found in review).
    pub(crate) keys_coming: HashSet<String>,
    /// The accounts whose last draft save to end was one made on its own (issue #327): where
    /// that draft went ([`Event::DraftNotice`]) isn't said, as the message says it was saved.
    pub(crate) quiet_saves: HashSet<String>,
    /// The messages a draft answers or forwards, as last found ([`Session::drafted`]).
    pub(crate) drafted: writing::DraftedMemo,
    pub prefs: Prefs,
    /// What the meeting mail MailCraft writes says, in the window's language (issue #235).
    pub mail_words: pim::invite::MailWords,
    pub clock: Clock,
    pub notices: Vec<Notice>,
    /// Message files put into folders (issue #38), for the window to say: what each drop did,
    /// taken as said ([`Session::take_filed`]).
    pub filed: Vec<Filed>,
    /// A message file the network layer read (an Outlook `.msg`) to show, as `file.open` answers
    /// one it reads itself; taken as shown.
    pub opened_file: Option<CmdResult>,
    /// The message files open in windows of their own: kept only while their windows are, never
    /// written.
    pub(crate) opened_files: Vec<opening::OpenedFile>,
    /// What the last changes can be put back to, newest last (Undo, Ctrl+Z).
    pub undo: Vec<Undo>,
    /// How many changes have been remembered for Undo since MailCraft opened: tells the last
    /// from a newer one once `undo` is full (its length stays the same then).
    pub undo_given: u64,
    /// Bumped whenever `list` changes.
    pub revision: u64,
    /// Bumped whenever a calendar, a task list or an address book changes (an account's go with
    /// it), and when a reminder is dismissed or snoozed.
    pub pim_revision: u64,
    /// Messages waiting in the Outbox, per account (oldest first).
    pub outbox: Vec<(String, OutboxItem)>,
    /// Outbox messages already asked to be sent, as their time came or with Send now: not asked
    /// for again as it comes, nor taken back with Undo Send.
    flushed: BTreeSet<u64>,
    /// Each account's Sent folder by Message-ID, for its replies in conversations.
    pub(crate) sent_indexes: HashMap<String, mailboxes::SentIndex>,
    /// Messages sent that wait in the Outbox to be undone (Undo Send), as they were written.
    pub(crate) undo_holds: Vec<writing::UndoHold>,
    pub(crate) jobs: Vec<Job>,
    /// The list of categories as the servers that keep mail's by name were told it.
    told_categories: Option<Vec<mailcraft_model::organize::Category>>,
    pub(crate) cache: HashMap<(String, String), FolderState>,
    /// The cached folders, the least recently used first.
    pub(crate) cache_order: Vec<(String, String)>,
    /// Flag and category changes sent for a server account's mail, their echo still to come
    /// (`mailboxes/echo.rs`).
    pub(crate) echoes: mailboxes::Echoes,
    /// Each folder's counts (unread, total) as the pool last reported them: a report with the
    /// same is no news, and what was counted here since (mail read, moved) stands.
    pub(crate) reported_counts: HashMap<(String, String), (u32, u32)>,
    /// Folders synced since their count was last reported: the next report is news, whatever it
    /// says (a mark undone on another device, refused by the server).
    pub(crate) counts_stale: HashSet<(String, String)>,
    /// Folders not read from disk while their read marks were still being written (the read
    /// would have waited for them in the window's frame): read once they're written. True for one
    /// that changed on disk meanwhile (its list in memory kept until then, as on screen).
    pub(crate) marks_deferred: BTreeMap<(String, String), bool>,
    /// Flags owed to originals, keyed by the Outbox id of the reply or forward that earns them:
    /// set when the server accepts that message. Saved to disk so a restart keeps them.
    pending_marks: BTreeMap<u64, (MessageKey, Flag)>,
    /// Summaries kept cached at most ([`CACHE_MESSAGES`]; tests make it small).
    pub(crate) cache_limit: usize,
    /// Built on first use from the cached mail; dropped when mail arrives.
    contacts: Option<ContactBook>,
    /// When `contacts` was counted.
    contacts_at: i64,
    /// The address book dropped last and when it was counted: the Focused split sorts by it a
    /// while rather than counting the book again after every sync ([`Session::focus_book`]).
    contacts_kept: Option<(ContactBook, i64)>,
    /// The organisation directory's answers (issue #9).
    pub directory: pim::Directory,
    /// People's photos (issue #223).
    pub photos: photos::Photos,
    /// Address books counted so far (each count starts the sender check again).
    pub(crate) contacts_built: u64,
    /// The sender check ([`Session::keep_senders`]): kept a while, since the address book is
    /// counted again after every sync.
    senders: Option<opening::Senders>,
    /// S/MIME: each account's settings, the roots trusted for email, decrypted messages (in
    /// memory only: the MIME entity inside, and whether it was authenticated), the ones being
    /// decrypted and why others couldn't be, and messages waiting to be signed or encrypted.
    smime: HashMap<String, SmimeSettings>,
    /// What each account's own certificates are, read once each time they change.
    smime_own: HashMap<String, security::OwnCerts>,
    trust_roots: Vec<Vec<u8>>,
    opened: security::Opened,
    /// Messages whose protected From differs from the outer one and is confirmed by a signature
    /// that holds for it ([`Session::unwrap`]): shown so when they're read again unchecked
    /// ([`Session::as_written`]); any other is shown from its outer From.
    sender_confirmed: HashSet<MessageKey>,
    opening: HashSet<MessageKey>,
    decrypt_errors: HashMap<MessageKey, String>,
    /// Answers still to come for messages asked to be decrypted before their keys came to
    /// name others (the Outbox's rows moved): how many, by key. Each is let pass.
    stale_decrypts: HashMap<MessageKey, u32>,
    protecting: HashMap<u64, security::Protecting>,
    revocation: security::Revocations,
    cards: security::CardSearch,
    /// OpenPGP: each account's keys and its correspondents', signatures found in decrypted mail.
    pgp: security::PgpState,
    /// The highest UID seen per Inbox (and Junk), with the UIDVALIDITY it's of, so only mail that
    /// arrives later is announced.
    pub(crate) seen_uid: HashMap<(String, String), (u32, u32)>,
    /// Mail the user put in a server account's Inbox or Junk, not mail arriving there.
    pub(crate) moved_in: changing::MovedIn,
    /// The messages whose subject was changed here, until the server says where its copy went
    /// or refuses it (issue #392): only one of them is followed to a copy listed first.
    pub(crate) subject_sent: VecDeque<MessageKey>,
    /// Mail sent from here whose copy in Sent the rules for mail sent wait for (issue #202), by
    /// (account, "", Message-ID).
    pub(crate) sent_here: changing::MovedIn,
    /// Mail sent with a follow-up flag, waiting for its copy in Sent, then a reply (issue #297).
    pub(crate) reply_watches: Vec<changing::ReplyWatch>,
    /// The follow-ups chosen for messages kept as drafts, by the draft's Message-ID (issue #297).
    pub(crate) draft_follow_ups: Vec<changing::DraftFollowUp>,
    /// The person's templates, as kept (issue #327): shared with the window, which lists them in
    /// each message's ribbon, without a copy a frame.
    pub(crate) templates: Arc<Vec<Template>>,
    /// The organisation's templates, then the person's ([`Session::templates`]).
    pub(crate) templates_shown: Arc<Vec<Template>>,
    /// When mail was last moved (Unix seconds): its Undo waits for a server to have moved it.
    pub(crate) moved_at: i64,
    /// When each account's mailbox was last asked for its work time (Unix seconds).
    pub(crate) work_read: HashMap<String, i64>,
    /// Each account's latest ask of its mailbox's work time: its request, and for a write, the
    /// work time (hours and zone) it was asked with. An answer to another (older, or the
    /// account's before it was removed) is let go.
    pub(crate) work_asked: HashMap<String, (u64, Option<crate::session::AgreedWork>)>,
    /// The last work time request made.
    pub(crate) work_requests: u64,
    /// Mail moved or copied into a folder on this computer, waiting for its source (issue #82).
    pub(crate) transfers: Vec<mailboxes::Transfer>,
    /// A folder being copied into another account (issue #583), one at a time.
    pub(crate) folder_copy: Option<mailboxes::FolderCopy>,
    /// Messages rules are copying, each moved once its copies are there when a rule moves it too
    /// (issue #494); and those as last saved.
    pub(crate) rule_copies: Vec<organize::RuleCopy>,
    pub(crate) rule_copies_saved: Vec<organize::RuleCopy>,
    /// Old mail being archived to a data file (issue #179), one at a time.
    pub(crate) archiving: Option<accounts::Archiving>,
    /// An account's mail being written to an Outlook data file, and how far it has come.
    pub(crate) exporting: Option<accounts::Exporting>,
    /// AutoArchive's groups still to archive, and its question (issue #180).
    pub(crate) auto_archiving: accounts::AutoArchiving,
    /// Mail that arrived and may hold an invitation, waiting for its body (issue #20).
    pub(crate) arrived_invites: Vec<MessageKey>,
    /// What of it is kept from one start to the next, and what was asked for.
    pub(crate) arriving: mailboxes::Arriving,
    /// Messages whose key changed, until the window has followed them
    /// ([`Session::take_replaced`]).
    pub(crate) replaced: Vec<Rekeyed>,
    /// Answered invitations to put out of the way once the server has the answer (issue #101).
    pub(crate) tidy_waiting: Vec<invite::WaitingTidy>,
    /// New mail to announce (desktop notifications), oldest first.
    pub new_mail: Vec<Summary>,
    /// The new mail announced since a window was last used, still unread (issue #542).
    pub(crate) came_in: Vec<MessageKey>,
    /// Inbox rules, run on mail as it arrives (`rules.json`).
    pub rules: Vec<mailcraft_model::organize::Rule>,
    /// Snoozed messages and when they come back (`snoozes.json`).
    pub snoozes: Vec<mailcraft_model::organize::Snooze>,
    /// When due snoozes were last looked for in their folders, and what has changed since: one
    /// not found waits for that, or a minute, not the next frame.
    pub(crate) snoozes_looked: organize::SnoozesLooked,
    #[cfg(test)]
    pub(crate) snooze_looks: u64,
    /// The Other tab of a Focused/Other Inbox is showing.
    pub focus_other: bool,
    /// Pictures from the web, by address: downloaded only after the user asked.
    pub pictures: HashMap<String, Picture>,
    /// Messages whose pictures the user asked to see this time.
    pictures_for: BTreeSet<MessageKey>,
    /// Server settings looked up per address (lower case): `None` while looking.
    pub discovered: HashMap<String, Option<(Option<AccountConfig>, String)>>,
    /// Accounts waiting for a data file to come in before they connect (their start).
    held: HashMap<String, Job>,
    /// OAuth providers this copy can sign in with (set by the app).
    pub oauth_available: Vec<String>,
    /// Running portable (set by the app): everything is kept beside it, passwords only in memory.
    pub portable: bool,
    /// Only JMAP accounts can be added (the browser, which can't open IMAP or SMTP connections).
    pub jmap_only: bool,
    /// The fonts PDFs embed (regular, bold): the system's, set by the app.
    pub print_fonts: Option<(Vec<u8>, Option<Vec<u8>>)>,
    /// The fonts a PDF draws what those don't have with, as the window does (issue #291).
    pub print_fallbacks: Vec<std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>>,
    /// A typeface of the computer's as a PDF embeds it (its bold for `true`): one face, TrueType
    /// outlines, set by the app (issue #323: a message written in a font printed in the usual
    /// one). `None` where there are none (the browser, the CLI).
    pub print_typeface: Option<PrintTypeface>,
    /// The paper PDFs are laid out on: the system's default, else the region's (set by the
    /// window as it prints; A4 until then, and in the CLI).
    pub print_paper: mailcraft_print::Paper,
    /// Files the window handed over for a command ([`Session::hand`]), by number, newest last.
    pub(crate) handed: Vec<(u64, Vec<u8>)>,
    pub(crate) last_handed: u64,
    /// Pages to show in the browser (OAuth sign-in), oldest first.
    pub open_urls: Vec<String>,
    /// Pages of news feeds' items to open in the browser.
    pub open_pages: Vec<String>,
    /// The account the command running names (its `account`): whose copy of an event it acts
    /// on, when two of the user's accounts each have one (issue #429; `find_event`).
    pub(crate) event_account: Option<String>,
    /// The command running is an AI agent's ([`Session::run_for_agent`]), or what it would do is
    /// being looked at ([`Session::as_agent`]): what it finds and acts on by itself, naming no
    /// account, leaves out accounts kept from agents. A cell, so the look needs no `&mut`.
    pub(crate) for_agent: std::cell::Cell<bool>,
    /// The messages being written that an AI agent began, each as an agent last left it
    /// ([`Session::agents_own`]).
    pub(crate) agents_wrote: Vec<(u64, writing::AsMade)>,
    /// An AI agent was given text of an encrypted message since MailCraft opened
    /// ([`Session::agents_see_window`]).
    pub(crate) agents_had_decrypted: bool,
    /// The message AI agents' commands on the one being written act on, apart from the user's
    /// ([`Session::agents_turn`]).
    pub(crate) agents_at: Option<u64>,
    /// Each account's calendars and address books.
    pub pim: HashMap<String, mailcraft_model::pim::Pim>,
    /// The accounts whose calendars and contacts couldn't be read: never saved over.
    pub(crate) pim_unread: HashSet<String>,
    /// The flagged mail of every folder, for the To-Do Bar's task list.
    pub(crate) todo: pim::TodoMail,
    /// Colleagues' free/busy times, asked for while the calendar shows them (issue #140).
    pub(crate) free_busy: pim::FreeBusyKept,
    /// The groups found in messages' To, Cc and Bcc, and who's in them (issue #321).
    pub(crate) recipient_groups: writing::RecipientGroups,
    /// The documents (`rules.json`, `snoozes.json`, `pending-marks.json`, `reply-watches.json`)
    /// that couldn't be read at start: never saved over with what's shown or kept in their place.
    pub(crate) docs_unread: HashSet<&'static str>,
    /// Mail, Calendar, People, Tasks or Notes.
    pub module: pim::Module,
    /// The modules open in windows of their own (issue #577), and the one asked for again, whose
    /// window is to come forward.
    pub module_windows: Vec<pim::Module>,
    pub module_raised: Option<pim::Module>,
    pub cal_mode: pim::CalMode,
    /// The local day the calendar shows (`None`: today).
    pub cal_day: Option<i64>,
    /// The time last found free for everyone shown (issue #186), marked in the calendar.
    pub(crate) free_slot: Option<(i64, i64)>,
    /// Search: the one running (or done and shown), and what it keeps between searches.
    search_state: searching::SearchState,
    /// How many times a message was shown in the reading pane ([`Session::messages_shown`]).
    shown: u64,
    /// The open message's body, when it's got ready on another thread.
    pub(crate) body: opening::BodyLane,
    /// Data files imported into accounts: running, waiting on the user, or done (`imports.json`).
    /// While one is read, its account's folders' search words wait for the end.
    importing: Imports,
    /// The news feeds followed (issue #543).
    feeds: accounts::feeds::Feeds,
    /// Send / Receive: each POP or IMAP account's sending and receiving, as it last went.
    pub send_receive: SendReceive,
    /// The message in the reading pane to be scrolled (issue #414), for the window to do: which,
    /// and how many steps of a few lines and how many pages down (up, when less than 0).
    pub reading_scroll: Option<(MessageKey, i32, i32)>,
    /// The search indexes kept up in the background.
    indexing: searching::Indexing,
    /// Data files made smaller: how each is doing, and the compactions running.
    pub compaction: Compaction,
    /// The message in the reading pane to mark read, and when (`ReadInPane::Shown` with a wait).
    read_due: Option<(MessageKey, i64)>,
    /// The message to mark read once another is chosen (`ReadInPane::Left`).
    read_on_leave: Option<MessageKey>,
    registry: Arc<Registry>,
    next_id: u64,
    seed: u64,
    /// The commit this build was made from (release builds: `MAILCRAFT_BUILD_SHA`), for
    /// telling its test build from a later one of the same version.
    pub build_sha: Option<String>,
    /// This is a build of a release, which is offered releases only, never test builds
    /// (`MAILCRAFT_UPDATE_CHANNEL=stable`).
    pub updates_stable_only: bool,
    /// The organisation's profile as read (issue #245; empty: there's none), set by the app as
    /// it starts ([`Session::set_organisation`]).
    pub organisation: std::sync::Arc<crate::policy::Organisation>,
    /// What of it applies, given the accounts' domains.
    pub org: crate::policy::Effective,
    /// File › About's update check.
    pub update: UpdateCheck,
}

const NOTICE_MAX: usize = 50;
const ACCOUNT_COLORS: u8 = 8;

impl Session {
    pub fn registry(&self) -> Arc<Registry> {
        self.registry.clone()
    }

    /// Commands of a test's own, in place of MailCraft's.
    #[cfg(test)]
    pub(crate) fn use_registry(&mut self, registry: Registry) {
        self.registry = Arc::new(registry);
    }

    /// Run a command by id. Disabled commands fail with [`CmdError::Disabled`]. A panic inside a
    /// command is caught and reported as an error rather than taking the app down.
    pub fn run(&mut self, id: &str, params: &Value) -> CmdResult {
        // An event's copy in that account, for what it does (a command it runs keeps it, unless
        // it names its own).
        let named = params.get("account").and_then(Value::as_str).map(str::to_string).or_else(|| self.event_account.clone());
        let was = std::mem::replace(&mut self.event_account, named);
        let result = self.on_copy_shown(params).and_then(|()| self.run_command(id, params));
        self.event_account = was;
        // A file handed over for it that it didn't take (refused before it looked for it).
        self.drop_handed(params);
        // What the organisation locked stays as it locked it (issue #245), whatever ran.
        self.hold_org_locks();
        // A message no longer to be encrypted, or no longer from a server account, isn't kept
        // on this computer as one (found in review: kept, it opened at every start).
        self.unsent_follows();
        result
    }

    fn run_command(&mut self, id: &str, params: &Value) -> CmdResult {
        let reg = self.registry.clone();
        let spec = reg.get(id).ok_or_else(|| CmdError::Unknown(id.to_string()))?;
        // What the command acts on is the message as shown: its body, still being got ready on
        // another thread, is got ready here first (moving about the list doesn't wait for it).
        if !spec.leaves_body {
            self.pending_body_ready();
        }
        // The messages it acts on named (issue #255): selected first, as clicks would, from the
        // list shown, as a click can.
        // Given as no list of them (found in the seventh review: taken for none, it acted on
        // whatever was selected), refused.
        if spec.on_selection
            && let Some(given) = params.get("keys").filter(|k| !k.is_null())
        {
            let listed = given.as_array().map(Vec::as_slice).unwrap_or_default();
            let keys: Vec<MessageKey> = listed.iter().filter_map(Value::as_str).filter_map(MessageKey::from_id).collect();
            // An AI agent's may name mail of any folder it reads, for the commands that take it so
            // ([`KEYS_ANYWHERE`]): found in its folder, the window as it was.
            let anywhere = self.for_agent.get() && KEYS_ANYWHERE.contains(&id);
            if keys.is_empty() || keys.len() != listed.len() || (!anywhere && keys.iter().any(|k| self.index_of(k).is_none())) {
                return Err(CmdError::Params("`keys`: messages in the list shown (its folder opened first: folder.open)".into()));
            }
            // An AI agent's acts on those, and what the user selected stays selected (found in
            // the twenty-eighth review: the agent's messages were left selected, and what the
            // user did next was done to them).
            if self.for_agent.get() {
                self.named_elsewhere = if anywhere { self.found_elsewhere(id, params, &keys)? } else { HashMap::new() };
                let users = self.choose_instead(keys);
                let result = self.run_spec(spec, id, params);
                self.elsewhere_over();
                let users = self.chosen_before(users);
                self.give_back_selection(users);
                return result;
            }
            self.selection = keys;
        }
        self.run_spec(spec, id, params)
    }

    /// The open message's body got ready here, where it's still being so on another thread.
    fn pending_body_ready(&mut self) {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.finish_pending_body())).is_err() {
            log::error!("the open message couldn't be shown");
            PANICS_CAUGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// What was selected before an agent's command selected others to act on, but what's no
    /// longer listed. All of it gone, what the command went on to stays.
    fn give_back_selection(&mut self, users: opening::Chosen) {
        let kept: Vec<MessageKey> = users.selection.into_iter().filter(|k| self.listed(k)).collect();
        if users.had && kept.is_empty() {
            return;
        }
        self.selection = kept;
        self.focus = users.focus.filter(|k| self.listed(k));
        self.anchor = users.anchor.filter(|k| self.listed(k));
    }

    /// Which of `keys` are still in the list shown, as commands take them (`keys`): what a
    /// dialog opened on them is still about.
    pub fn still_listed(&self, keys: &[MessageKey]) -> Vec<MessageKey> {
        keys.iter().filter(|k| self.listed(k)).cloned().collect()
    }

    fn run_spec(&mut self, spec: &crate::CommandSpec, id: &str, params: &Value) -> CmdResult {
        if let Some(why) = (spec.enabled)(self) {
            return Err(CmdError::Disabled(why.to_string()));
        }
        if let Some(why) = self.compaction_blocks(id, params) {
            return Err(CmdError::Disabled(why));
        }
        if let Some(why) = self.feeds_refuse(spec, params) {
            return Err(CmdError::Disabled(why.into()));
        }
        // Here for every command on the message open, not in each (found in the thirty-first
        // review: Reply and Forward had no such check, and answered whichever was open).
        crate::cmd::on_the_message_named(self, spec, params)?;
        let locked = self.org_locked_run(id)?;
        let run = spec.run;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(self, params)));
        match result {
            Ok(r) => self.org_refuses_change(locked).map_or(r, Err),
            Err(_) => {
                log::error!("command {id} panicked");
                PANICS_CAUGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.refresh_list();
                Err(CmdError::Failed(format!("{id} failed unexpectedly")))
            }
        }
    }

    /// Jobs for the network layer, oldest first.
    pub fn take_jobs(&mut self) -> Vec<Job> {
        self.tell_categories();
        let jobs = std::mem::take(&mut self.jobs);
        // As the organisation allows them (issue #245); without its rules, as they are.
        if !self.org.require_encryption && !self.org.no_certificate_exceptions {
            return jobs;
        }
        jobs.into_iter().filter_map(|j| self.org_job(j)).collect()
    }

    pub fn push_job(&mut self, job: Job) {
        self.jobs.push(job);
    }

    pub fn set_clock(&mut self, now: i64, offset: i32) {
        self.clock = Clock::new(now, offset).in_zone(self.clock.zone).styled(self.prefs.date_style).weeks_from(u32::from(self.prefs.first_day));
    }

    /// The local time zone, by the name the system gives (`Europe/Berlin`): times then show
    /// with the offset of their own date. One it doesn't know, or that doesn't fit the clock's
    /// offset now, leaves today's offset for all dates.
    pub fn set_zone(&mut self, name: Option<&str>) {
        let (now, offset) = (self.clock.now, i64::from(self.clock.offset));
        self.clock.zone = name.and_then(mailcraft_model::zone::Zone::named).filter(|z| z.offset_at(now) == offset);
    }

    pub fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.notices.push(Notice { text: text.into(), at: self.clock.now, error });
        if self.notices.len() > NOTICE_MAX {
            self.notices.remove(0);
        }
    }

    pub(crate) fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// A fresh `Content-ID` for a picture placed in a message.
    pub fn new_cid(&mut self) -> String {
        format!("{:016x}@mailcraft", self.random())
    }

    /// Add `bits` from the system's randomness to what Message-IDs are made from (a front end
    /// whose platform gives Rust none, as the browser).
    pub fn mix_random(&mut self, bits: u64) {
        self.seed ^= bits;
        if self.seed == 0 {
            self.seed = 0x9E37_79B9_7F4A_7C15;
        }
    }

    pub(crate) fn random(&mut self) -> u64 {
        // xorshift64*: unique Message-IDs, not cryptography.
        let mut x = self.seed.max(1);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.seed = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Bits this run of MailCraft draws at random (the system's, which hash maps are keyed with): the
/// clock alone, in seconds, gave two sessions started in the same second the same Message-IDs,
/// and a mail service that has seen one drops the other message as a copy. Where the system
/// gives Rust none (the browser), the front end adds its own ([`Session::mix_random`]).
fn process_random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(0x5DEE_CE66_D1CE_4E5B);
    h.finish()
}

/// Most web pictures loaded for one message.
const MAX_PICTURES: usize = 60;

/// A picture from the web.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picture {
    Loading,
    Ready(Arc<Vec<u8>>),
    Failed(String),
}

/// Where a move goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveTarget {
    Role(FolderRole),
    Folder(String),
}

/// `{"key": "a1:7:42:INBOX"}` or `{"account":…,"folder":…,"validity":…,"uid":…}`.
pub fn parse_key(v: &Value) -> Option<MessageKey> {
    if let Some(s) = v.get("key").and_then(Value::as_str) {
        return MessageKey::from_id(s);
    }
    serde_json::from_value::<MessageKey>(v.clone()).ok().filter(|k| !k.account.is_empty())
}
