//! The settings the user changes (View tab, File › Options), saved by the app.

use super::invite::AnsweredInvites;
use super::*;

mod columns;
mod ignored;
mod look;
mod offline;

pub use columns::{COLUMN_WIDTH, ListColumn, ListColumns};
pub use ignored::IgnoredIds;
pub use look::{ACCENTS, NORMAL_TEXT, TEXT_SIZE_RANGE, TEXT_SIZES, accent_code, accent_rgb, text_size_step};
use look::{checked_text_size, is_normal_text, normal_text};
use offline::{checked_offline, checked_offline_mb};
pub use offline::{offline_count, offline_mb};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadingPane {
    #[default]
    Right,
    Bottom,
    Off,
}

/// How notes are listed (Outlook's Arrange by for notes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotesOrder {
    /// The last changed first.
    #[default]
    Modified,
    /// A to Z by their first line.
    Title,
    /// By colour, then A to Z.
    Color,
}

/// When a message shown in the reading pane is marked read (with `Prefs::mark_read_on_open`),
/// as Outlook's Reading Pane options have it. Opened in its own window, it always is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadInPane {
    /// When it's shown (after `Prefs::read_after_secs`).
    #[default]
    Shown,
    /// When another message is chosen (or the folder left).
    Left,
}

/// What Ctrl+Enter does in a message being written (issue #115): it sent at once, and a slip of
/// the keys sent a message unfinished. It asks first, as Outlook does the first time, until the
/// answer is kept ("Don't ask again", or File › Options › Mail); Alt+S and Send are as ever.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CtrlEnter {
    #[default]
    Ask,
    Send,
    Nothing,
}

/// What opens at the start (issue #172): the first account's Inbox (Outlook's first mailbox), All
/// Inboxes, the folder open when MailCraft last closed, or a folder chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "open")]
pub enum StartIn {
    #[default]
    FirstInbox,
    AllInboxes,
    Last,
    #[serde(rename_all = "camelCase")]
    Folder {
        account: String,
        folder: String,
    },
}

/// How tightly the folder pane's rows sit (View › Folder density, issue #184): each step a
/// smaller text, a shorter row and less indent a level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolderDensity {
    /// As it always was: room to read.
    #[default]
    Spacious,
    Medium,
    /// About as many folders as Outlook for Mac shows in the same height.
    Compact,
}

impl FolderDensity {
    pub const ALL: [FolderDensity; 3] = [FolderDensity::Spacious, FolderDensity::Medium, FolderDensity::Compact];

    /// As `view.folderDensity` takes it.
    pub fn code(self) -> &'static str {
        match self {
            FolderDensity::Spacious => "spacious",
            FolderDensity::Medium => "medium",
            FolderDensity::Compact => "compact",
        }
    }

    pub fn from_code(code: &str) -> Option<FolderDensity> {
        FolderDensity::ALL.into_iter().find(|d| d.code() == code)
    }
}

/// How a folder's headings are each time it opens (Outlook's Expand/collapse defaults).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenGroups {
    /// Folded as they were left ([`Prefs::folded_groups`]).
    #[default]
    AsLeft,
    Expanded,
    Collapsed,
}

impl OpenGroups {
    pub const ALL: [OpenGroups; 3] = [OpenGroups::AsLeft, OpenGroups::Expanded, OpenGroups::Collapsed];

    /// As `view.groupDefaults` takes it.
    pub fn code(self) -> &'static str {
        match self {
            OpenGroups::AsLeft => "asLeft",
            OpenGroups::Expanded => "expanded",
            OpenGroups::Collapsed => "collapsed",
        }
    }

    pub fn from_code(code: &str) -> Option<OpenGroups> {
        OpenGroups::ALL.into_iter().find(|d| d.code() == code)
    }
}

/// One day's work hours, minutes past midnight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayHours {
    pub start: u16,
    pub end: u16,
}

/// A work time a mailbox (or a calendar server) and MailCraft agreed on: each side as it was
/// then, so a change on either is told as its own, whatever their time zones.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgreedWork {
    /// MailCraft's days and hours, in `zone` (`None`: this computer's): one set for all, the
    /// earliest start to the latest end.
    pub local: mailcraft_model::pim::work_hours::WorkPeriod,
    /// MailCraft's as the server keeps them: each day's own hours (a CalDAV server's), or one set
    /// for all (`local`, Exchange's). Empty in an agreement from before days had their own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_day: Vec<mailcraft_model::pim::work_hours::WorkPeriod>,
    pub zone: Option<mailcraft_model::pim::work_hours::WorkZone>,
    /// The mailbox's, as it gave it.
    pub mailbox: mailcraft_model::pim::work_hours::WorkHours,
}

/// Settings the user changes from the View tab (saved by the app).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub reading_pane: ReadingPane,
    /// Group the list by conversation.
    pub conversations: bool,
    /// Mark messages read in the reading pane at all (when off, only opening one in its own
    /// window does).
    pub mark_read_on_open: bool,
    pub read_in_pane: ReadInPane,
    /// Folders whose mail the reading pane doesn't mark read, with the folders within them (issue
    /// #203: a shared mailbox, where unread mail is what nobody has dealt with yet).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread_folders: Vec<FolderRef>,
    /// Folders the folder pane counts the other way than their kind is counted: all their mail
    /// where it's the unread, or the unread in Drafts (issue #527, Outlook's folder properties).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recounted_folders: Vec<FolderRef>,
    pub notes_order: NotesOrder,
    /// How tasks are listed, and whether the list leaves out those done (Active tasks).
    pub tasks_order: pim::TasksOrder,
    pub tasks_hide_done: bool,
    /// Which tasks the list shows (issue #325): every one (or the active ones, above), those
    /// due in the next seven days, overdue, or done.
    pub tasks_view: pim::TasksView,
    /// The task list's headings folded away (issue #325), each as its arrangement and key.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub tasks_folded: BTreeSet<String>,
    /// The CalDAV task list the Tasks list shows alone (issue #201); `None`: every task.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks_list: Option<String>,
    /// The categories servers had in their own lists (lower-case names, issue #568), put in
    /// `categories` once: one deleted here stays so.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub categories_brought: BTreeSet<String>,
    /// Calendars left out of the calendar (`account/calendar id`), as Outlook's unticked ones.
    pub hidden_calendars: BTreeSet<String>,
    /// Calendars left out of the calendar's side pane as well (issue #496), named as those.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub unlisted_calendars: BTreeSet<String>,
    /// An account's calendar and address book on this computer aren't listed while they're empty
    /// and another account keeps its own on a server (issue #496).
    pub hide_empty_local: bool,
    /// Calendars whose events don't remind here (issue #567), named as those.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub silent_calendars: BTreeSet<String>,
    /// Day and week show each calendar in a column of its own (Outlook's side-by-side view)
    /// rather than all of them together.
    pub calendars_side_by_side: bool,
    /// The Schedule view's time line runs over the hours anyone shown works, not the whole day
    /// (issue #206: most of it was night and off hours, the part that matters a piece to scroll
    /// to), as Outlook's Scheduling Assistant can show only working hours.
    pub schedule_work_hours: bool,
    /// Months shown one under another in the calendar's side pane (1 to 6).
    pub calendar_months: u8,
    /// While [`Prefs::calendar_months`] is 1: more of them where there's room over the calendars
    /// (issue #496; off once one month is asked for).
    pub months_fit: bool,
    /// ISO week numbers beside the calendar's weeks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub calendar_week_numbers: bool,
    /// The weekday the calendar's weeks start on (issue #444, Outlook's First day of week): 0
    /// Monday … 6 Sunday. The months, the week views, the date pickers and "this week" (the
    /// message list's, the To-Do Bar's and a search's) go from it.
    #[serde(skip_serializing_if = "is_zero", deserialize_with = "checked_weekday")]
    pub first_day: u8,
    /// The days and hours worked (issue #185): the work week shows those days, and the day and
    /// week views shade the hours outside.
    pub work_time: mailcraft_model::pim::work_hours::WorkPeriod,
    /// Hours of each weekday's own (0 Monday … 6 Sunday), when they differ from day to day (as
    /// new Outlook's work hours may); none, the work time's hours every day worked.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub day_hours: BTreeMap<u8, DayHours>,
    /// The time zone the work hours are in, as Outlook keeps one with them: `None` for this
    /// computer's; a mailbox's when its hours, taken from it, would run past midnight here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_zone: Option<mailcraft_model::pim::work_hours::WorkZone>,
    /// The work time each Exchange or Microsoft 365 mailbox and MailCraft last agreed on, by
    /// account: what tells which of them changed since.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mailbox_work: BTreeMap<String, AgreedWork>,
    /// Whether the work time was ever set here (in Options, or put back in this computer's
    /// zone): a mailbox met then is given MailCraft's; till then, it keeps its own. One taken
    /// from a mailbox isn't set here. Always saved: settings without it are from before it was
    /// kept ([`Prefs::from_saved`]).
    pub work_time_set: bool,
    /// How long a time free for everyone is looked for (issue #186), in minutes.
    pub free_time_minutes: u16,
    /// The address book Select Names opens with (Outlook's "Show this address list first"):
    /// `all` (everyone written to or heard from, and contacts), `people` (every contact), or
    /// one address book (`book:<account>:<book id>`).
    pub address_book: String,
    /// The newest messages of each folder kept on this computer (0: all of them), as Outlook's
    /// "Mail to keep offline".
    pub keep_messages: u32,
    /// Of those, the newest downloaded in full ahead of reading (the rest when opened);
    /// [`OFFLINE_ALL`](mailcraft_model::OFFLINE_ALL): every one, mail with files too, a thousand
    /// at a time till all are here. Given as `"all"` too.
    #[serde(deserialize_with = "checked_offline")]
    pub keep_offline: u32,
    /// The largest message downloaded ahead, in MB (0: any size), up to 64; larger ones come
    /// when opened.
    #[serde(deserialize_with = "checked_offline_mb")]
    pub keep_offline_mb: u32,
    /// With `ReadInPane::Shown`: after it's been shown this many seconds (0: at once).
    pub read_after_secs: u32,
    /// Show the first line of text under each message.
    pub show_preview: bool,
    /// Tighter rows.
    pub compact: bool,
    /// How tightly the folder pane's rows sit (issue #184).
    pub folder_density: FolderDensity,
    /// Folders in an order of the user's own, by account: their paths in that order (issue
    /// #183). An account without one has them A to Z.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub folder_order: BTreeMap<String, Vec<String>>,
    /// The message list's headings folded away (issue #189), by the folder they're in: each
    /// folder's, by arrangement and heading.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub folded_groups: BTreeMap<String, BTreeSet<String>>,
    /// Each time a folder opens: its headings as they were left, all shown or all folded.
    pub open_groups: OpenGroups,
    /// The list under headings, as it's arranged (Today, Yesterday…; a sender's name): off, its
    /// messages follow one another with nothing between.
    pub groups: bool,
    /// A message on one line, as a table's row: the sender, the subject, the time.
    pub single_line: bool,
    /// The list's categories by name, a small label each in their colour, instead of a dot.
    pub category_names: bool,
    /// A tagged message's row on a pale wash of its first category's colour.
    pub category_tint: bool,
    /// Every other message in the list on a light shade, as a table's rows, so a row is
    /// followed across the list.
    pub striped_list: bool,
    /// The message list's rows have a line between them that's seen at a glance (Discussion 618);
    /// off, only a hint of one.
    pub message_lines: bool,
    /// The single-line list's columns (issue #345): those hidden, and the widths dragged.
    #[serde(skip_serializing_if = "is_default_columns")]
    pub list_columns: ListColumns,
    /// Each module's toolbar as the user made it (issue #380), by module (`mail`, `calendar`…):
    /// its buttons' ids in order ([`crate::toolbar`]). A module without one has its own.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub toolbars: BTreeMap<String, Vec<String>>,
    /// The classic ribbon (issue #8): big icons over their labels, in named groups, instead of
    /// one row of small ones.
    pub classic_ribbon: bool,
    /// The ribbon's buttons hidden, its tabs kept on the top bar: one clicked shows its buttons
    /// until a click elsewhere.
    pub ribbon_hidden: bool,
    /// Send / Receive asked for (F9) opens its progress window. Off unless asked for, as
    /// Outlook's: the status bar says how it goes, and opens the window when clicked.
    pub open_send_receive: bool,
    /// The accent colour (issue #8): empty for MailCraft's teal, a named one ([`ACCENTS`]), or
    /// any colour as `#rrggbb`. The window adjusts it to read well in light and dark.
    pub accent: String,
    /// The top bar in plain pane colours instead of the accent colour (issue #8, as Office's
    /// white theme).
    pub plain_top_bar: bool,
    /// In the dark theme, messages are still shown on a light background, with the colours they
    /// were written in (issue #109, as Outlook can keep them).
    pub light_messages: bool,
    /// Windows: the system's title bar above MailCraft's top bar, instead of the top bar being the
    /// title bar (issue #22). Read as MailCraft starts.
    pub system_title_bar: bool,
    /// How dates and times are written: the order of a date's parts, the clock, and whether the
    /// list gives every message its whole date and time (issue #46).
    pub date_style: mailcraft_model::dates::DateStyle,
    /// Ask before deleting permanently.
    pub confirm_permanent_delete: bool,
    /// Desktop notifications for new mail in an Inbox.
    pub notify: bool,
    /// With the Focused Inbox on, new mail in Other is announced too (issue #199): off, only
    /// Focused mail is, as Outlook does.
    pub notify_other: bool,
    /// A new mail notification plays the system's new mail sound (issue #308), as Outlook's
    /// "Play a sound" does: on Windows its New Mail Notification sound, which Windows' sound
    /// settings can change to any file. On unless turned off.
    pub notify_sound: bool,
    /// Check spelling as you type (issue #174): misspelled words underlined in the message
    /// editor, as Outlook does (on unless turned off).
    pub spelling: bool,
    /// The words added to the dictionary (Add to dictionary), taken as spelled right in every
    /// language.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty", deserialize_with = "checked_words")]
    pub dictionary: BTreeSet<String>,
    /// The typeface new messages, replies and forwards are written in (issue #166), as Outlook's
    /// "New mail messages" font; `None`: MailCraft's own.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "checked_font")]
    pub compose_font: Option<String>,
    /// The size, in points, new messages, replies and forwards are written in (issue #267), with
    /// the font; `None`: MailCraft's own ([`mime::rich::DEFAULT_SIZE`]).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "checked_size")]
    pub compose_size: Option<u8>,
    /// Compose messages in HTML (issue #305), as Outlook's "Compose messages in this format": new
    /// messages, replies and forwards go as HTML with nothing formatted in them too, so what the
    /// server adds (Exchange's HTML signature) is added as HTML. Off: they go as text alone
    /// until something is formatted.
    pub compose_html: bool,
    /// A signature put in starts with the `-- ` line (RFC 3676's delimiter, which mail programs
    /// find a signature by); off (#354), it goes in as Outlook puts one, without.
    pub signature_line: bool,
    /// A reply has one line over the original ("On …, Zoe wrote:") in place of From, Sent, To
    /// and Subject (issue #575).
    pub reply_one_line: bool,
    /// A reply's original is quoted: a line at its left, `> ` in plain text (issue #572), as
    /// Outlook's "Prefix each line of the original message" and Thunderbird's quotes.
    pub reply_quoted: bool,
    /// A message whose text says something is attached ("see attached") but that has nothing
    /// attached is held before it's sent, to look at (issue #406), as Outlook's attachment
    /// reminder. On at first.
    pub attachment_reminder: bool,
    /// Every message sent goes to the address it's from too, in Bcc (issue #497).
    pub bcc_myself: bool,
    /// A reply is kept in the folder of the message it answers, not in Sent (discussion 565), as
    /// Outlook's "save the reply in the same folder": not for one in the Inbox.
    pub replies_in_folder: bool,
    /// The interface's text size in percent (the comment on issue #267): everything in the
    /// window drawn larger or smaller, as a browser zooms; 100 is MailCraft's own.
    #[serde(default = "normal_text", skip_serializing_if = "is_normal_text", deserialize_with = "checked_text_size")]
    pub text_size: u16,
    /// Closing the window leaves MailCraft running in the notification area, where the app
    /// has one (issue #67): mail is still checked and announced.
    pub close_to_tray: bool,
    /// With `close_to_tray`, MailCraft starts with its window put away as a close puts it
    /// (issue #116): at sign-in, it checks for mail and announces it with no window coming up.
    /// Read as MailCraft starts.
    pub start_in_tray: bool,
    /// The notification area's icon shows the Inboxes' unread mail (issue #117).
    pub tray_unread: bool,
    /// The categories offered, in order.
    pub categories: Vec<mailcraft_model::organize::Category>,
    /// Split the Inbox into Focused and Other.
    pub focused_inbox: bool,
    /// Senders the user moved: `true` always Focused, `false` always Other.
    pub focus_overrides: std::collections::BTreeMap<String, bool>,
    /// Show HTML mail formatted (`false`: as plain text).
    pub show_html: bool,
    /// Senders whose pictures from the web load without asking (lower-case addresses).
    pub trusted_senders: BTreeSet<String>,
    /// Junk Email: senders (a lower-case address, or `@domain`) whose mail goes to Junk as it
    /// arrives ([`junk`]).
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub blocked_senders: BTreeSet<String>,
    /// Junk Email: senders whose mail is never junk (taken back out of Junk; pictures load).
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub safe_senders: BTreeSet<String>,
    /// Folders the user pinned to Favorites, in order. `None` until the user changes them: the
    /// Inbox, Sent Items and Drafts of a single account are shown.
    pub favorites: Option<Vec<FolderRef>>,
    /// New messages open in a window of their own (replies start in the reading pane).
    pub new_mail_window: bool,
    /// Replies and forwards open in a window of their own too, not in the reading pane (issue
    /// #11: Pop out each time).
    pub reply_window: bool,
    /// Replying or forwarding from a message's own window closes that window, as Outlook's option
    /// does (issue #461); off, it stays, to read while answering.
    pub reply_closes_window: bool,
    /// What Ctrl+Enter does in a message being written.
    pub ctrl_enter: CtrlEnter,
    /// Seconds a message sent waits in the Outbox, to be undone (issue #135); 0: none.
    pub undo_send_secs: u32,
    /// Minutes between saves of a message being written while it changes (issue #327), as
    /// Outlook's 3 by default; 0: never.
    pub save_drafts_minutes: u32,
    /// What updating MailCraft by itself does (issue #207): as the copy was installed, releases
    /// only, or never.
    pub updates: crate::policy::Updates,
    /// What opens at the start (issue #172).
    pub start_in: StartIn,
    /// The folder open last (All Inboxes or an account's), for [`StartIn::Last`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_open: Option<StartIn>,
    /// The folder pane shows Favorites at its top (issue #11: it could only be collapsed).
    pub show_favorites: bool,
    /// Favorites has All Inboxes, with several accounts (issue #408: it was always there).
    pub all_inboxes: bool,
    /// Favorites has All Sent, with several accounts (issue #408).
    pub all_sent: bool,
    /// Favorites has All Deleted Items and All Junk Email, with several accounts, for whoever
    /// turns them on (issue #606).
    pub all_deleted: bool,
    pub all_junk: bool,
    /// Meeting invitations go into the calendar as tentative when they arrive, before they're
    /// answered, as Outlook shows them (issue #20).
    pub tentative_invites: bool,
    /// Guests' answers to the user's meetings are recorded in the calendar as they arrive, as
    /// Outlook, Exchange and SOGo do (issue #236): one that's genuine, from a guest on the list,
    /// for the meeting as it is. Any other waits for Record the answer.
    pub record_answers: bool,
    /// AI agents may use MailCraft through its MCP server (issue #255): read the mail, calendar,
    /// tasks and people, and run the commands the user allows in the window. Off until turned on
    /// (File › Options › AI agents).
    pub agents: bool,
    /// Agents may ask to run commands, each asked about in the window first. Off, they only
    /// read: the first step the issue asks for.
    pub agents_run: bool,
    /// The commands agents may run without the window asking first (Always allow), by id: one
    /// not marked safe ([`crate::AgentRule`]), kept from before that was so, counts for nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agents_always: Vec<String>,
    /// Agents run every command marked safe ([`crate::AgentRule`]) without the window asking
    /// first; every other is asked about, always.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub agents_always_all: bool,
    /// The accounts kept from agents, by id: what agents read leaves them out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agents_hidden: Vec<String>,
    /// The defaults an organisation's profile gave, as given (issue #245), by setting: each is
    /// put in once, and again only when the organisation gives another, so a default the person
    /// changed stays as they left it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub org_applied: BTreeMap<String, serde_json::Value>,
    /// What becomes of a meeting invitation's mail (and its earlier versions in the Inbox) once
    /// it's answered, in the message or the calendar, and of a cancellation once it's taken in
    /// (issue #31), as Outlook's "Delete meeting requests and notifications from Inbox after
    /// responding". Deleted Items at first, as there; settings saved before the option came
    /// leave the mail where it is, as it was.
    #[serde(default = "AnsweredInvites::kept")]
    pub answered_invites: AnsweredInvites,
    /// With [`AnsweredInvites::Move`]: the folder each account's go to (account id → path).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub answered_folders: BTreeMap<String, String>,
    /// Guests' answers to the user's meetings go the same way once recorded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub answered_replies: bool,
    /// How the message list is arranged (View › Arrange by), and turned the other way round.
    pub arrange: Arrange,
    pub reverse_sort: bool,
    /// The buttons a message in the list shows under the pointer (issue #274), as chosen.
    #[serde(deserialize_with = "checked_row_actions")]
    pub row_actions: Vec<crate::RowAction>,
    /// Work offline (Send / Receive › Work Offline): no account connects; kept across starts.
    pub work_offline: bool,
    /// Ignored conversations (Delete › Ignore): their messages' Message-IDs; replies to any of
    /// them go to Deleted Items as they arrive.
    pub ignored: IgnoredIds,
    /// The folder pane minimized to a narrow strip (View › Folder pane, or its ‹ button).
    pub folder_pane_minimized: bool,
    /// What's collapsed in the folder pane, kept from one start to the next as Outlook keeps it:
    /// `favorites`, `account:<id>`, `folder:<account>/<path>`; and Calendar's calendar groups
    /// folded to their heading (issue #435), [`Session::calendar_group_fold_key`].
    #[serde(default)]
    pub collapsed: BTreeSet<String>,
    /// The folder pane's order of mailboxes, moved by the user ([`Session::pane_sections`]):
    /// account ids, and shared mailboxes as `<account>|<address>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pane_order: Vec<String>,
    /// The To-Do Bar beside the mail (View › To-Do Bar): its parts and its width.
    pub todo_bar: pim::TodoBar,
    /// When flagged messages are due (Follow Up › Today, Tomorrow…): Message-ID → local day.
    /// IMAP has nowhere for it, so it's kept here, as Outlook keeps it for IMAP accounts.
    #[serde(default, deserialize_with = "checked_days")]
    pub follow_up: BTreeMap<String, i64>,
    /// When follow-ups were marked complete (Follow Up › Mark Complete): Message-ID → local day.
    /// The mark itself is the message's [`FOLLOW_UP_COMPLETE`](mailcraft_model::FOLLOW_UP_COMPLETE)
    /// keyword; the day goes into an Outlook data file with it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "checked_days")]
    pub follow_up_done: BTreeMap<String, i64>,
    /// When flagged messages remind (Follow Up › Add Reminder…): Message-ID → Unix seconds. IMAP
    /// has nowhere for it, so it's kept here as the days are; Exchange and Microsoft 365 keep it
    /// on the message.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "checked_reminders")]
    pub mail_reminders: BTreeMap<String, i64>,
    /// The imports' due-day notes taken into `follow_up`, by account: each note's fingerprint
    /// ([`Session::imported_follow_up_at_start`]). Saved with `follow_up`, it says at the next
    /// start that the note's days are kept here, so the note can go.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub follow_up_taken: BTreeMap<String, u64>,
    /// Quick Steps: actions done to the selection in one go ([`quick_steps`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quick_steps: Vec<quick_steps::QuickStep>,
    /// Play animations: hovers and selections easing, panes sliding, notices sliding in (off:
    /// everything changes at once).
    pub animations: bool,
    /// The Reminders window comes up over other apps' windows, without taking the keyboard
    /// (issue #299: drawn in MailCraft's window, it was behind the app being worked in).
    pub reminders_on_top: bool,
    /// A calendar file opened asks which calendar its events go to, when there's more than one
    /// (issue #506; off: the default one of the account on screen).
    pub ask_calendar_file: bool,
    /// Compact data files as MailCraft closes, when one has room to give back and that takes
    /// no longer than closing waits for (File › Options › Data files; off unless chosen: it's
    /// done when MailCraft is left alone, or by hand, either way).
    pub compact_on_close: bool,
    /// AutoArchive (issue #180): when it runs, and what it does with each folder's old mail.
    pub auto_archive: AutoArchive,
    /// Search Folders: saved searches shown as folders ([`search_folders`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_folders: Vec<search_folders::SearchFolder>,
    /// Reminders answered ([`Session::due_reminders`]), by occurrence
    /// (`<account>|<uid>|<occurrence>`): 0 dismissed, else snoozed until that Unix time.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reminders: BTreeMap<String, i64>,
    /// Where the search box looks unless told (its menu, as Outlook's; Current Mailbox at first).
    pub search_scope: SearchScope,
    /// The last searches, newest first (the search box's list; cleared from it).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_searches: Vec<String>,
    /// Photos go with where they were taken (the place a phone writes into them). Off, as at
    /// first: it's taken out of every JPEG and PNG attached as the message is sent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_photo_location: bool,
    /// Links from a message open where they really go: out of redirect wrappers, without the
    /// tags that say who clicked ([`mime::clean_link`]). On at first.
    pub clean_links: bool,
    /// Web pictures load as a message opens, unless it looks suspicious
    /// ([`Session::pictures_load_alone`]). Off at first: every message asks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_pictures: bool,
    /// With [`Prefs::auto_pictures`], every message's web pictures load, looking suspicious or
    /// not, as Outlook's do with automatic downloads on (issue #276): all but those in Junk and
    /// from blocked senders. Off at first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all_pictures: bool,
    /// The notes above a message about what tracks its reader and the text it hides from them
    /// (issue #276: some would rather not see them). On at first.
    pub message_notes: bool,
    /// Ask a signer's certificate's authority whether it was withdrawn (OCSP or its CRL), as
    /// signed mail is shown. Off at first: the authority learns whose mail is being read.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub check_revocation: bool,
    /// When the message list shows a sender's address after their name (issue #29): Outlook
    /// shows names only, which lets anyone pass for anyone.
    pub sender_addresses: SenderAddresses,
    /// Tag mail from outside the organisation "External" (issue #29). Off at first: outside a
    /// company nearly every message is, and a tag on everything is a tag nobody reads.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub external_tag: bool,
    /// The organisation's domains, for the External tag (empty: those of the user's accounts,
    /// mail services left out).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub org_domains: Vec<String>,
    /// Online meetings (issue #25): the user's own rooms (a BigBlueButton or Jitsi room's
    /// permanent link and access code), added to a meeting with Add online meeting; the first is
    /// the one added unless another is picked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub meeting_rooms: Vec<mailcraft_model::ical::MeetingRoom>,
    /// More hosts whose links join a meeting (`jitsi.example.org`, `example.edu/rooms/`), for
    /// self-hosted servers other organisations run ([`mailcraft_model::ical::host_entry`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub meeting_hosts: Vec<String>,
    /// Add the first room's meeting to every new meeting with guests (Outlook's "Add online
    /// meeting to all meetings").
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub meeting_for_all: bool,
    /// The user's LDAP directories (issue #536). Their passwords are the network layer's to keep.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ldap_directories: Vec<mailcraft_model::LdapDirectory>,
    /// The organisation's directories the user signed in to, each as it was then: whose sign-in
    /// it is, and where its password was given for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ldap_signed_in: Vec<mailcraft_model::LdapDirectory>,
}

/// When the message list shows a sender's address after their name (issue #29).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SenderAddresses {
    Always,
    /// For senders the user doesn't know (not a contact, never written to, not in the
    /// directory): where an unknown address hides behind a familiar name.
    #[default]
    Strangers,
    Never,
}

impl SenderAddresses {
    pub fn code(self) -> &'static str {
        match self {
            SenderAddresses::Always => "always",
            SenderAddresses::Strangers => "strangers",
            SenderAddresses::Never => "never",
        }
    }

    pub fn from_code(code: &str) -> Option<SenderAddresses> {
        [SenderAddresses::Always, SenderAddresses::Strangers, SenderAddresses::Never]
            .into_iter()
            .find(|a| a.code() == code.trim().to_ascii_lowercase())
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            reading_pane: ReadingPane::Right,
            conversations: false,
            mark_read_on_open: true,
            read_in_pane: ReadInPane::Shown,
            unread_folders: Vec::new(),
            recounted_folders: Vec::new(),
            notes_order: NotesOrder::Modified,
            tasks_order: pim::TasksOrder::Due,
            tasks_hide_done: false,
            tasks_view: pim::TasksView::All,
            tasks_folded: BTreeSet::new(),
            tasks_list: None,
            categories_brought: BTreeSet::new(),
            hidden_calendars: BTreeSet::new(),
            unlisted_calendars: BTreeSet::new(),
            hide_empty_local: true,
            silent_calendars: BTreeSet::new(),
            calendars_side_by_side: false,
            schedule_work_hours: false,
            calendar_months: 1,
            months_fit: true,
            calendar_week_numbers: false,
            first_day: 0,
            work_time: mailcraft_model::pim::work_hours::WorkPeriod::default(),
            day_hours: BTreeMap::new(),
            work_zone: None,
            mailbox_work: BTreeMap::new(),
            work_time_set: false,
            free_time_minutes: 30,
            address_book: "all".into(),
            keep_messages: 1000,
            keep_offline: 40,
            keep_offline_mb: mailcraft_model::OFFLINE_MB,
            read_after_secs: 0,
            show_preview: true,
            compact: false,
            folder_density: FolderDensity::Spacious,
            folder_order: BTreeMap::new(),
            folded_groups: BTreeMap::new(),
            open_groups: OpenGroups::AsLeft,
            groups: true,
            single_line: false,
            category_names: false,
            category_tint: false,
            striped_list: false,
            message_lines: false,
            list_columns: ListColumns::default(),
            toolbars: BTreeMap::new(),
            classic_ribbon: false,
            ribbon_hidden: false,
            open_send_receive: false,
            accent: String::new(),
            plain_top_bar: false,
            light_messages: false,
            system_title_bar: false,
            date_style: mailcraft_model::dates::DateStyle::default(),
            confirm_permanent_delete: true,
            ctrl_enter: CtrlEnter::Ask,
            undo_send_secs: 0,
            save_drafts_minutes: 3,
            updates: crate::policy::Updates::On,
            start_in: StartIn::FirstInbox,
            last_open: None,
            favorites: None,
            notify: true,
            notify_other: false,
            notify_sound: true,
            spelling: true,
            dictionary: BTreeSet::new(),
            compose_font: None,
            compose_size: None,
            compose_html: false,
            signature_line: true,
            reply_one_line: false,
            reply_quoted: false,
            attachment_reminder: true,
            bcc_myself: false,
            replies_in_folder: false,
            text_size: NORMAL_TEXT,
            close_to_tray: false,
            start_in_tray: false,
            tray_unread: true,
            categories: mailcraft_model::organize::default_categories(),
            focused_inbox: false,
            focus_overrides: std::collections::BTreeMap::new(),
            show_html: true,
            trusted_senders: BTreeSet::new(),
            blocked_senders: BTreeSet::new(),
            safe_senders: BTreeSet::new(),
            new_mail_window: true,
            reply_window: false,
            reply_closes_window: false,
            show_favorites: true,
            all_inboxes: true,
            all_sent: true,
            all_deleted: false,
            all_junk: false,
            tentative_invites: true,
            record_answers: true,
            agents: false,
            agents_run: false,
            agents_always: Vec::new(),
            agents_always_all: false,
            agents_hidden: Vec::new(),
            org_applied: BTreeMap::new(),
            answered_invites: AnsweredInvites::Delete,
            answered_folders: BTreeMap::new(),
            answered_replies: false,
            arrange: Arrange::Date,
            reverse_sort: false,
            row_actions: crate::RowAction::DEFAULT.to_vec(),
            work_offline: false,
            ignored: IgnoredIds::default(),
            follow_up: BTreeMap::new(),
            follow_up_done: BTreeMap::new(),
            mail_reminders: BTreeMap::new(),
            follow_up_taken: BTreeMap::new(),
            reminders: BTreeMap::new(),
            search_folders: Vec::new(),
            animations: true,
            reminders_on_top: true,
            ask_calendar_file: true,
            compact_on_close: false,
            auto_archive: AutoArchive::default(),
            search_scope: SearchScope::Mailbox,
            recent_searches: Vec::new(),
            keep_photo_location: false,
            clean_links: true,
            auto_pictures: false,
            all_pictures: false,
            message_notes: true,
            check_revocation: false,
            sender_addresses: SenderAddresses::Strangers,
            external_tag: false,
            org_domains: Vec::new(),
            ldap_directories: Vec::new(),
            ldap_signed_in: Vec::new(),
            meeting_rooms: Vec::new(),
            meeting_hosts: Vec::new(),
            meeting_for_all: false,
            quick_steps: Vec::new(),
            folder_pane_minimized: false,
            collapsed: BTreeSet::new(),
            pane_order: Vec::new(),
            todo_bar: pim::TodoBar::default(),
        }
    }
}

impl Prefs {
    /// The preferences as the app saved them, from this version or another that names or types
    /// a setting otherwise: a setting that can't be read starts as it does for everyone (its name
    /// is in the answer), the others are kept. `None` when `saved` isn't preferences at all.
    pub fn from_saved(saved: &serde_json::Value) -> Option<(Prefs, Vec<String>)> {
        let (mut p, unread) = Prefs::read_saved(saved)?;
        // Saved before MailCraft kept whether the work time was set here: one not as it starts
        // was (no mailbox's could be taken then).
        if saved.get("workTimeSet").is_none() {
            p.work_time_set = p.work_time != mailcraft_model::pim::work_hours::WorkPeriod::default() || p.day_hours.keys().any(|d| *d < 7);
        }
        Some((p, unread))
    }

    fn read_saved(saved: &serde_json::Value) -> Option<(Prefs, Vec<String>)> {
        if let Ok(p) = serde_json::from_value::<Prefs>(saved.clone()) {
            return Some((p, Vec::new()));
        }
        // One at a time: each read alone (the rest as they start), those that can be kept.
        let mut kept = serde_json::Map::new();
        let mut unread = Vec::new();
        for (name, value) in saved.as_object()? {
            let alone = serde_json::Value::Object(std::iter::once((name.clone(), value.clone())).collect());
            if serde_json::from_value::<Prefs>(alone).is_ok() {
                kept.insert(name.clone(), value.clone());
            } else {
                unread.push(name.clone());
            }
        }
        serde_json::from_value(serde_json::Value::Object(kept)).ok().map(|p| (p, unread))
    }
}

/// Follow-up days read from disk: only what are days (a key too long or empty, a day out of
/// [`FOLLOW_UP_DAYS`](mailcraft_model::organize::FOLLOW_UP_DAYS), past
/// [`MAX_FOLLOW_UP`](mailcraft_model::organize::MAX_FOLLOW_UP) are left out).
fn checked_days<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, i64>, D::Error> {
    let read = <BTreeMap<String, i64> as serde::Deserialize>::deserialize(d)?;
    let mut kept = BTreeMap::new();
    mailcraft_model::organize::merge_follow_up(&mut kept, read);
    Ok(kept)
}

/// Flags' reminders read from disk: only times on the days a follow-up may have, by a key that
/// may be a follow-up's ([`merge_reminders`](mailcraft_model::organize::merge_reminders)).
fn checked_reminders<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, i64>, D::Error> {
    let read = <BTreeMap<String, i64> as serde::Deserialize>::deserialize(d)?;
    let mut kept = BTreeMap::new();
    mailcraft_model::organize::merge_reminders(&mut kept, read);
    Ok(kept)
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// A weekday, 0 (Monday) to 6 (Sunday): another from a hand-edited file is Monday.
fn checked_weekday<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    Ok(serde_json::Value::deserialize(d).ok().and_then(|v| v.as_u64()).and_then(|n| u8::try_from(n).ok()).filter(|n| *n < 7).unwrap_or(0))
}

fn is_default_columns(c: &ListColumns) -> bool {
    *c == ListColumns::default()
}

/// A row's buttons read from disk: each once, as many as a row holds.
fn checked_row_actions<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<crate::RowAction>, D::Error> {
    Ok(crate::RowAction::tidy(<Vec<crate::RowAction> as serde::Deserialize>::deserialize(d)?))
}

/// The most words the dictionary keeps, and the longest word.
pub const DICTIONARY_MAX: usize = 10_000;
pub const DICTIONARY_WORD_MAX: usize = 100;

/// The most commands AI agents may run without asking (issue #255).
pub const AGENTS_ALWAYS_MAX: usize = 200;

/// A word as the dictionary keeps it, when it's one: trimmed, one word (no space or control
/// character), at most [`DICTIONARY_WORD_MAX`] characters.
pub fn dictionary_word(w: &str) -> Option<String> {
    let w = w.trim();
    let ok = !w.is_empty() && w.chars().count() <= DICTIONARY_WORD_MAX && !w.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| w.to_string())
}

/// The font for new messages read from disk: only a name a style can carry
/// ([`mime::rich::font_name`]).
fn checked_font<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let read = <Option<String> as serde::Deserialize>::deserialize(d)?;
    Ok(read.as_deref().and_then(mailcraft_mime::rich::font_name))
}

/// The size for new messages read from disk: only one the size box offers
/// ([`mime::rich::SIZES`]).
fn checked_size<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    let read = <Option<serde_json::Value> as serde::Deserialize>::deserialize(d)?;
    Ok(mailcraft_mime::rich::font_size(read.and_then(|v| v.as_u64()).and_then(|v| u8::try_from(v).ok())))
}

/// The dictionary's words read from disk: only what are words, up to [`DICTIONARY_MAX`].
fn checked_words<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeSet<String>, D::Error> {
    let read = <Vec<String> as serde::Deserialize>::deserialize(d)?;
    Ok(read.iter().filter_map(|w| dictionary_word(w)).take(DICTIONARY_MAX).collect())
}
