//! The session: accounts, the current view and its message list, the open message, the message
//! being written, preferences, and the queue of jobs for the network layer.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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
pub use organisation::{BY_ORGANISATION, DETAILS, ORG_SETTINGS, camel};
mod organize;
mod photos;
mod prefs;
mod searching;
mod security;
mod send_receive;
mod updates;
mod writing;
#[cfg(test)]
pub(crate) use accounts::REMOVE_BACKSTOP;
pub(crate) use accounts::RuleChange;
pub(crate) use accounts::data_file_path;
pub(crate) use accounts::dav_address;
pub use accounts::{AgeUnit, ArchiveRule, AutoArchive, Compacting, Compaction, FolderArchive, IDLE_AFTER_S};
pub use accounts::{Changes, ImportState, Imports, TrustedCertificate};
use changing::Batch;
use changing::keys_by_account;
#[cfg(test)]
pub(crate) use changing::{MOVED_IN_MAX, MovedIn};
#[cfg(test)]
pub(crate) use opening::source_lines;
pub use opening::{BodyWork, PreparedBody, SOURCE_SHOWN, SourceView, Toward};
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
pub use writing::{Compose, Drafted, Quote, Reactions, SendBlock, SendCheck, UNDO_SEND_MAX, UndoHold, signature_parts};
// The message list's arrangement and rows, named here as before.
#[cfg(test)]
pub(crate) use mailboxes::arrange_list;
pub use mailboxes::{ARRANGE_HEADINGS, Arrange, ListFilter, PINNED_HEADING, ROW_ACTIONS_MAX, Row, RowAction};
// Organizing mail's own parts, named here as before.
pub use opening::SenderMarks;
pub use organize::{junk, quick_steps, search_folders, server_rules};
pub use prefs::{
    ACCENTS, AGENTS_ALWAYS_MAX, CtrlEnter, DICTIONARY_MAX, FolderDensity, NORMAL_TEXT, NotesOrder, Prefs, ReadInPane, ReadingPane, SenderAddresses,
    StartIn, TEXT_SIZE_RANGE, TEXT_SIZES, accent_code, accent_rgb, dictionary_word, text_size_step,
};
pub mod pim;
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
}

/// What is known of an account's automatic replies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VacationState {
    #[default]
    Unknown,
    /// Asked the server.
    Loading,
    Loaded(Vacation),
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

    /// An Outlook data file opened here (its "address" is the file's name).
    pub fn is_data_file(&self) -> bool {
        self.is_local() && !addr::is_valid_email(&self.config.email)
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

/// A mailbox in the folder pane: an account, or a shared mailbox one opens ([`Session::pane_sections`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneSection {
    /// The account's id, or `<account>|<address>` for a shared mailbox.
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
    /// Accounts whose password to ask for now (issue #4: a portable copy keeps none, so each
    /// start asks), once each while MailCraft runs; the window asks when nothing else is open.
    pub ask_password: Vec<String>,
    asked_password: HashSet<String>,
    /// Certificates to ask about now (issue #77): a mail server on this computer showed one no
    /// authority vouches for. The account, the server and the certificate's fingerprint; once
    /// each while MailCraft runs, and the window asks when nothing else is open.
    pub ask_certificate: Vec<(String, mailcraft_model::UntrustedCertificate)>,
    asked_certificate: HashSet<(String, String)>,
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
    /// Held-back Outbox messages already asked to be sent when their time came.
    flushed: BTreeSet<u64>,
    /// Each account's Sent folder by Message-ID, for its replies in conversations.
    pub(crate) sent_indexes: HashMap<String, mailboxes::SentIndex>,
    /// Messages sent that wait in the Outbox to be undone (Undo Send), as they were written.
    pub(crate) undo_holds: Vec<writing::UndoHold>,
    pub(crate) jobs: Vec<Job>,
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
    /// Mail sent from here whose copy in Sent the rules for mail sent wait for (issue #202), by
    /// (account, "", Message-ID).
    pub(crate) sent_here: changing::MovedIn,
    /// When mail was last moved (Unix seconds): its Undo waits for a server to have moved it.
    pub(crate) moved_at: i64,
    /// Mail moved or copied into a folder on this computer, waiting for its source (issue #82).
    pub(crate) transfers: Vec<mailboxes::Transfer>,
    /// Old mail being archived to a data file (issue #179), one at a time.
    pub(crate) archiving: Option<accounts::Archiving>,
    /// An account's mail being written to an Outlook data file, and how far it has come.
    pub(crate) exporting: Option<accounts::Exporting>,
    /// AutoArchive's groups still to archive, and its question (issue #180).
    pub(crate) auto_archiving: accounts::AutoArchiving,
    /// Mail that arrived and may hold an invitation, waiting for its body (issue #20).
    pub(crate) arrived_invites: Vec<MessageKey>,
    /// Answered invitations to put out of the way once the server has the answer (issue #101).
    pub(crate) tidy_waiting: Vec<invite::WaitingTidy>,
    /// New mail to announce (desktop notifications), oldest first.
    pub new_mail: Vec<Summary>,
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
    /// Files the window handed over for a command ([`Session::hand`]), by number, newest last.
    pub(crate) handed: Vec<(u64, Vec<u8>)>,
    pub(crate) last_handed: u64,
    /// Pages to show in the browser (OAuth sign-in), oldest first.
    pub open_urls: Vec<String>,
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
    /// The documents (`rules.json`, `snoozes.json`, `pending-marks.json`) that couldn't be read
    /// at start: never saved over with what's shown or kept in their place.
    pub(crate) docs_unread: HashSet<&'static str>,
    /// Mail, Calendar, People, Tasks or Notes.
    pub module: pim::Module,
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
    /// Send / Receive: each POP or IMAP account's sending and receiving, as it last went.
    pub send_receive: SendReceive,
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
    /// A session over a cache. Remote accounts get a `Start` job (password from the keychain).
    pub fn open(store: Option<Store>, clock: Clock) -> Session {
        let mut s = Session {
            store,
            accounts: Vec::new(),
            view: View::Empty,
            filter: ListFilter::All,
            search: None,
            search_folder: None,
            server_search: None,
            searches: 0,
            recent_in_memory: Vec::new(),
            showing_more: None,
            ask_password: Vec::new(),
            ask_certificate: Vec::new(),
            asked_certificate: HashSet::new(),
            asked_password: HashSet::new(),
            list: Vec::new(),
            threads: Vec::new(),
            nav: Default::default(),
            selection: Vec::new(),
            focus: None,
            anchor: None,
            reading: None,
            windows: Vec::new(),
            sources: Vec::new(),
            compose: None,
            composes: Vec::new(),
            sent_away: Vec::new(),
            saving: Vec::new(),
            drafted: writing::DraftedMemo::default(),
            prefs: Prefs::default(),
            mail_words: pim::invite::MailWords::default(),
            clock,
            notices: Vec::new(),
            filed: Vec::new(),
            opened_file: None,
            opened_files: Vec::new(),
            undo: Vec::new(),
            undo_given: 0,
            revision: 0,
            pim_revision: 0,
            outbox: Vec::new(),
            flushed: BTreeSet::new(),
            sent_indexes: HashMap::new(),
            undo_holds: Vec::new(),
            jobs: Vec::new(),
            cache: HashMap::new(),
            cache_order: Vec::new(),
            echoes: mailboxes::Echoes::default(),
            reported_counts: HashMap::new(),
            counts_stale: HashSet::new(),
            marks_deferred: BTreeMap::new(),
            pending_marks: BTreeMap::new(),
            cache_limit: CACHE_MESSAGES,
            contacts: None,
            contacts_at: 0,
            contacts_kept: None,
            directory: pim::Directory::default(),
            photos: photos::Photos::default(),
            contacts_built: 0,
            senders: None,
            smime: HashMap::new(),
            smime_own: HashMap::new(),
            trust_roots: Vec::new(),
            opened: security::Opened::default(),
            sender_confirmed: HashSet::new(),
            opening: HashSet::new(),
            decrypt_errors: HashMap::new(),
            stale_decrypts: HashMap::new(),
            protecting: HashMap::new(),
            revocation: Default::default(),
            cards: Default::default(),
            pgp: Default::default(),
            seen_uid: HashMap::new(),
            moved_in: changing::MovedIn::default(),
            sent_here: changing::MovedIn::default(),
            moved_at: 0,
            transfers: Vec::new(),
            archiving: None,
            exporting: None,
            auto_archiving: Default::default(),
            arrived_invites: Vec::new(),
            tidy_waiting: Vec::new(),
            new_mail: Vec::new(),
            rules: Vec::new(),
            snoozes: Vec::new(),
            snoozes_looked: organize::SnoozesLooked::default(),
            #[cfg(test)]
            snooze_looks: 0,
            focus_other: false,
            pictures: HashMap::new(),
            pictures_for: BTreeSet::new(),
            discovered: HashMap::new(),
            held: HashMap::new(),
            oauth_available: Vec::new(),
            portable: false,
            jmap_only: false,
            print_fonts: None,
            print_fallbacks: Vec::new(),
            print_typeface: None,
            handed: Vec::new(),
            last_handed: 0,
            open_urls: Vec::new(),
            pim: HashMap::new(),
            pim_unread: HashSet::new(),
            todo: pim::TodoMail::default(),
            free_busy: Default::default(),
            recipient_groups: Default::default(),
            docs_unread: HashSet::new(),
            module: pim::Module::Mail,
            cal_mode: pim::CalMode::Week,
            cal_day: None,
            free_slot: None,
            search_state: Default::default(),
            shown: 0,
            body: Default::default(),
            importing: Imports::default(),
            send_receive: SendReceive::default(),
            indexing: Default::default(),
            compaction: Compaction::default(),
            read_due: None,
            read_on_leave: None,
            registry: Arc::new(crate::cmd::registry()),
            // Compose ids also name Outbox entries, which outlive a session: start from the clock.
            next_id: u64::try_from(clock.now.max(0)).unwrap_or(0).saturating_mul(1000),
            seed: (clock.now as u64) ^ 0x9E37_79B9_7F4A_7C15 ^ process_random(),
            build_sha: None,
            updates_stable_only: false,
            organisation: std::sync::Arc::default(),
            org: crate::policy::Effective::default(),
            update: UpdateCheck::NotAsked,
        };
        if let Some(store) = s.store.clone() {
            match store.load_doc(RULES_DOC) {
                Ok(r) => s.rules = r,
                Err(e) => {
                    log::warn!("the rules couldn't be read: {e}");
                    s.docs_unread.insert(RULES_DOC);
                    s.notice("Your rules couldn't be read: changes to them won't be saved", true);
                }
            }
            match store.load_doc(SNOOZES_DOC) {
                Ok(z) => s.snoozes = z,
                Err(e) => {
                    log::warn!("snoozed mail couldn't be read: {e}");
                    s.docs_unread.insert(SNOOZES_DOC);
                    s.notice("Snoozed mail couldn't be read: changes to it won't be saved", true);
                }
            }
            match store.load_doc::<Vec<(u64, MessageKey, Flag)>>(PENDING_MARKS) {
                Ok(marks) => s.pending_marks = marks.into_iter().map(|(id, k, f)| (id, (k, f))).collect(),
                Err(e) => {
                    // The Replied and Forwarded flags replies in the Outbox owe: ones owed from
                    // now on are set if they go before MailCraft closes, but never saved over it.
                    // Said, as for the rules and the snoozed mail: what they answer may never show
                    // as answered.
                    log::warn!("the flags owed by replies in the Outbox couldn't be read: {e}");
                    s.docs_unread.insert(PENDING_MARKS);
                    s.notice("What replies waiting in the Outbox answer couldn't be read: that mail may not be marked as answered", true);
                }
            }
        }
        s.load_accounts();
        for id in s.accounts.iter().map(|a| a.config.id.clone()).collect::<Vec<_>>() {
            s.mark_role(&id, FolderRole::Junk);
            s.read_drafts(&id);
        }
        s.refresh_outbox();
        s.restore_unsent();
        s.load_pim();
        s.load_smime();
        s.view = s.default_view();
        s.refresh_list();
        s
    }

    /// A session with no cache (tests, previews).
    pub fn blank() -> Session {
        Session::open(None, Clock::default())
    }

    pub fn registry(&self) -> Arc<Registry> {
        self.registry.clone()
    }

    /// Run a command by id. Disabled commands fail with [`CmdError::Disabled`]. A panic inside a
    /// command is caught and reported as an error rather than taking the app down.
    pub fn run(&mut self, id: &str, params: &Value) -> CmdResult {
        let result = self.run_command(id, params);
        // A file handed over for it that it didn't take (refused before it looked for it).
        self.drop_handed(params);
        // What the organisation locked stays as it locked it (issue #245), whatever ran.
        self.hold_org_locks();
        result
    }

    fn run_command(&mut self, id: &str, params: &Value) -> CmdResult {
        let reg = self.registry.clone();
        let spec = reg.get(id).ok_or_else(|| CmdError::Unknown(id.to_string()))?;
        // What the command acts on is the message as shown: its body, still being got ready on
        // another thread, is got ready here first (moving about the list doesn't wait for it).
        if !spec.leaves_body && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.finish_pending_body())).is_err() {
            log::error!("the open message couldn't be shown");
            PANICS_CAUGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        // The messages it acts on named (issue #255): selected first, as clicks would, from the
        // list shown, as a click can.
        if spec.on_selection
            && let Some(keys) = params.get("keys").and_then(Value::as_array)
        {
            let keys: Vec<MessageKey> = keys.iter().filter_map(Value::as_str).filter_map(MessageKey::from_id).collect();
            if keys.is_empty() || keys.iter().any(|k| self.index_of(k).is_none()) {
                return Err(CmdError::Params("`keys`: messages in the list shown (its folder opened first: folder.open)".into()));
            }
            self.selection = keys;
        }
        if let Some(why) = (spec.enabled)(self) {
            return Err(CmdError::Disabled(why.to_string()));
        }
        if let Some(why) = self.compaction_blocks(id, params) {
            return Err(CmdError::Disabled(why));
        }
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
        self.clock = Clock::new(now, offset).in_zone(self.clock.zone).styled(self.prefs.date_style);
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
