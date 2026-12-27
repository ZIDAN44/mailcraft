//! Modal dialogs: add an account, sign in again, move to a folder, confirmations, settings.

use egui::{Margin, Rect, RichText, Sense, Ui, vec2};
use mailcraft_engine::Compose;
use mailcraft_engine::Session;
use mailcraft_engine::model::organize::{Condition, Rule, RuleAction};
use mailcraft_engine::model::{AccountConfig, Folder, FolderRole, MessageKey, Security, SignInMethod};
use serde_json::json;

use crate::theme::{self, Tokens};
use crate::{Action, Icon, widgets};

mod accounts;
mod archiving;
mod backup;
mod categories;
mod closing;
mod deleted;
mod folders;
mod frame;
mod importing;
mod kinds;
pub(crate) mod mailbox;
mod organize;
mod other;
mod person;
pub(crate) mod pim_dialogs;
pub(crate) use categories::colour_name;
pub(crate) use frame::{MAIN_FIRST, body_room, button_row, button_row_from, enter_pressed};
use frame::{buttons, buttons_also, close_row, danger_buttons, title_id};
pub(crate) use frame::{dialog_frame, form_width, from_start, in_a_window, show, show_in_window};
pub(crate) use frame::{field_error, label_over, title, title_as_is};
pub use pim_dialogs::calendars::CalendarFileForm;
pub(crate) use pim_dialogs::calendars::can_choose;
#[cfg(test)]
pub(crate) use writing::has_web_pictures;
mod writing;

pub use accounts::*;
use accounts::{addresses, dav, feeds, ldap, trust};
pub use addresses::AddressForm;
pub use archiving::{ArchiveForm, AutoArchiveForm, FolderArchiveForm, FolderMode};
pub use backup::RestoreForm;
pub use dav::DavForm;
pub use folders::FolderCount;
#[cfg(test)]
pub(crate) use folders::IDS_MADE;
pub(crate) use folders::key_ids;
pub(crate) use importing::skip_line;
pub use ldap::LdapForm;
pub use mailbox::*;
pub use organize::*;
pub(crate) use person::PEOPLE_OFFERED;
pub use person::PersonForm;
#[cfg(test)]
pub(crate) use person::{PersonTab, lookup_id as person_lookup_id, search_id as person_search_id};
pub use writing::SignatureForm;
pub use writing::*;

#[derive(Clone, Debug)]
pub enum Dialog {
    AddAccount(Box<AccountForm>),
    /// Outlook's Select Names: the address book, to add people to To, Cc and Bcc.
    SelectNames(Box<NamesForm>),
    /// Check Names' question: who a name typed is, of the people it could be (issue #211).
    CheckNames(Box<CheckNamesForm>),
    /// Closing a message window with something written in it.
    SaveChanges,
    Password {
        account: String,
        email: String,
        /// The user name it signs in with, when that isn't its address; else empty.
        user: String,
        password: String,
        /// A portable copy's box: keep it in this computer's keychain (issue #260).
        remember: bool,
        /// It signs in in the browser: no password to type (issue #549).
        browser: bool,
    },
    /// Deleting for good, asked first: `count` messages, those selected as it opened (`keys`,
    /// their conversations with them where those are shown), or (`one`) a row's own Delete
    /// button's message alone.
    ConfirmDelete {
        count: usize,
        keys: Vec<mailcraft_engine::model::MessageKey>,
        one: Option<mailcraft_engine::model::MessageKey>,
        /// `one` from its own window: that message, whatever the list shows.
        window: bool,
    },
    /// Closing MailCraft with messages being written (how many): save them as drafts?
    SaveOnClose(usize),
    /// Closing would lose what online-only accounts hold in memory only (issue #4), or messages
    /// still on their way to the server (`sending`).
    LostOnClose {
        unsent: usize,
        changes: usize,
        sending: usize,
        /// Notes, tasks, events and contacts kept only in MailCraft ([`Session::pim_lost_on_close`]).
        kept: usize,
    },
    /// Closing with an update about to be installed, or still downloading: what becomes of it.
    UpdateOnClose(crate::UpdateState),
    /// Closing while a data file is imported (`permille`: how far, when that's known): it goes
    /// on the next time MailCraft opens.
    ImportOnClose {
        file: String,
        permille: Option<u16>,
    },
    /// An account's data file being compacted: how it goes, and stopping it where it can be
    /// stopped; `closing`, MailCraft closes once it's done. `since`: when the window saw it take
    /// the file to itself (its bar goes by the time that was expected to take).
    Compacting {
        account: String,
        closing: bool,
        since: Option<f64>,
    },
    /// Closing, with a data file to compact that takes longer than closing waits for (about
    /// `seconds` on close): compact it by hand first, or close.
    CompactOnClose {
        account: String,
        seconds: u64,
    },
    /// A data file chosen to open: what it holds and where its copy goes, before it's imported.
    OpenDataFile {
        path: String,
    },
    /// Stopping the import of `file` into `account`.
    StopImport {
        account: String,
        file: String,
    },
    /// What an import came to.
    ImportDone {
        account: String,
        report: Box<mailcraft_engine::model::job::ImportReport>,
    },
    /// Confirmation before `contact.delete`, which can't be undone.
    ConfirmDeleteContact {
        uid: String,
        name: String,
    },
    /// Pick the folder the messages selected as it opened are moved to, or (`copy`) copied to.
    MoveTo {
        /// Those messages; `None` until it opens ([`Dialog::opened_on`]).
        keys: Option<Vec<mailcraft_engine::model::MessageKey>>,
        filter: String,
        copy: bool,
        /// From a message's own window: that message, whatever the list shows.
        window: bool,
        /// The folder picked (its account and path), which Move moves the mail to.
        chosen: Option<(String, String)>,
    },
    EmptySubject,
    /// Ctrl+Enter pressed in a message (issue #115): send it? `remember`: "Don't ask again".
    CtrlEnter {
        remember: bool,
        /// Asked whatever Ctrl+Enter does, and of Alt+S too: an AI agent wrote the message and
        /// the user changed nothing in it (found in GHSA-j6hp-9m89-5m2c's twenty-seventh review:
        /// keys meant for the user's own could land on one that had just come up).
        agents: bool,
    },
    /// What `compose.send` held the message for (a lookalike recipient, many people seeing each
    /// other's addresses).
    SendCheck(Vec<mailcraft_engine::SendCheck>),
    RemoveAccount {
        account: String,
        email: String,
    },
    /// What the folder pane shows an account by (issue #450): `name`, empty for its address.
    RenameAccount {
        account: String,
        name: String,
        error: Option<String>,
    },
    /// Microsoft signed the account in but won't open its mailbox over IMAP: why, and the way out.
    MailboxClosed {
        account: String,
        email: String,
        error: String,
        /// It's sending that's closed: the organisation turned off sending over SMTP (issue
        /// #403), not IMAP.
        sending: bool,
    },
    /// A mail server showed a certificate no authority vouches for (issues #77 and #105): whether
    /// to trust that one for the account.
    TrustCertificate {
        account: String,
        shown: Box<mailcraft_engine::model::UntrustedCertificate>,
    },
    Signature(Box<SignatureForm>),
    /// An account's name, user name and servers.
    EditAccount(Box<EditForm>),
    /// An account's automatic replies.
    Vacation(Box<VacationForm>),
    /// Empty Deleted Items or Junk, for good. (Delete All in another folder moves its mail to
    /// Deleted Items at once, with Undo: nothing to ask.)
    ConfirmEmpty {
        account: String,
        folder: String,
        name: String,
    },
    /// Open someone else's calendar by their address (Outlook's Open Calendar).
    OpenSharedCalendar {
        email: String,
        error: Option<String>,
    },
    /// Subscribe to a calendar by its link (Outlook's Add Calendar › From Internet, issue #7).
    /// One of the user's own meeting rooms added (File › Options › Online meetings): its name,
    /// link, access code and the lines for the invitation (a form of four boxes packed into a
    /// wrapping row of the settings, it was).
    AddRoom {
        name: String,
        url: String,
        code: String,
        details: String,
        error: Option<String>,
    },
    /// Which calendar an opened calendar file's events go to (issue #506).
    CalendarFile(Box<CalendarFileForm>),
    /// Which of an account's calendars are listed in Calendar (issue #496).
    ChooseCalendars {
        account: String,
    },
    SubscribeCalendar {
        url: String,
        name: String,
        /// The Gmail account (its id) whose calendar is wanted: how to find its private address
        /// (issue #420).
        google: Option<String>,
        /// The account it's added to, the one on screen as it opened ([`Dialog::opened_on`]).
        account: Option<String>,
        error: Option<String>,
    },
    /// Follow a news feed (issue #543), its folder called `name`, else as the feed is.
    AddFeed {
        url: String,
        name: String,
        /// The group it goes in (its folder's path).
        group: Option<String>,
        error: Option<String>,
    },
    /// Which of a site's feeds to follow: the address given was a web page's.
    ChooseFeed {
        feed: String,
        chosen: Option<String>,
        error: Option<String>,
    },
    /// A feed whose server wants a user name and password.
    SignInFeed {
        feed: String,
        user: String,
        password: String,
        /// Kept in this computer's keychain, by a portable copy.
        remember: bool,
        error: Option<String>,
    },
    /// Stop following a news feed (`None`: every one), its items with it: asked first, for it
    /// can't be undone.
    RemoveFeeds {
        feed: Option<String>,
        name: String,
    },
    /// Microsoft Graph offered for the calendar of an Outlook.com account read over IMAP (issue
    /// #420).
    GraphCalendar {
        account: String,
        email: String,
    },
    /// Open another mailbox in an Exchange account by its address (Outlook's "Open these
    /// additional mailboxes").
    AddSharedMailbox {
        account: String,
        address: String,
        error: Option<String>,
    },
    /// Where an account's calendars and contacts are, given by hand (issue #7).
    Dav(dav::DavForm),
    /// Another address an account's mail is sent from (issue #81), added or changed.
    Address(addresses::AddressForm),
    /// A backup of what the browser keeps (issue #83): about to be saved, and one picked to
    /// be brought back.
    Backup(backup::BackupForm),
    Restore(backup::RestoreForm),
    /// The password of a certificate file being imported (S/MIME): from `path`, or `data` as the
    /// browser's picker gives it; neither, the one the browser keeps, unlocked.
    Certificate {
        account: String,
        path: String,
        data: Option<Vec<u8>>,
        password: String,
    },
    /// The passphrase of an OpenPGP secret key file being imported, from `path`.
    PgpKey {
        account: String,
        path: String,
        passphrase: String,
    },
    /// A certificate on a smart card (its PKCS #11 module and PIN), or (`system`) in the system's
    /// own store.
    SmartCard {
        account: String,
        module: String,
        pin: String,
        system: bool,
    },
    /// Word count of the message being written (or its selection: the `bool`).
    WordCount(crate::rich_edit::Counts, bool),
    /// A folder's Properties: where it is, how many messages, how much is on this computer.
    FolderProperties {
        name: String,
        account: String,
        location: String,
        total: usize,
        unread: usize,
        size: u64,
        /// What the folder pane counts of it (issue #527).
        count: FolderCount,
        /// Its AutoArchive setting (issue #180); none where AutoArchive doesn't take the
        /// account's mail.
        archive: Option<Box<FolderArchiveForm>>,
    },
    Event(Box<crate::pim_dialogs::EventForm>),
    Task(Box<crate::pim_dialogs::TaskForm>),
    /// Follow Up › Custom… on a flagged message of the To-Do Bar (issue #160).
    FollowUp(Box<crate::pim_dialogs::FollowUpForm>),
    /// Snooze › Choose a date… (issue #274).
    Snooze(Box<crate::pim_dialogs::SnoozeForm>),
    /// Propose new time, for a meeting the user is invited to (issue #238).
    Propose(Box<crate::pim_dialogs::ProposeForm>),
    /// Invitations in the Inbox the calendar hasn't got (issue #237).
    WaitingInvites(Box<crate::pim_dialogs::WaitingForm>),
    /// An occurrence of a repeating event opened (issue #241): that occurrence on its own, or
    /// the series, as Outlook asks.
    OpenRecurring {
        /// Whose copy (empty: the first account's with it).
        account: String,
        uid: String,
        occurrence: i64,
        summary: String,
    },
    /// Forward or delegate a meeting the user is invited to (issues #234, #254): to whom.
    PassMeeting(Box<crate::pim_dialogs::PassForm>),
    /// Delete a meeting the user organizes (issue #235): the guests told, with a message, or not.
    CancelMeeting(Box<crate::pim_dialogs::CancelForm>),
    Contact(Box<crate::pim_dialogs::ContactForm>),
    /// Everything with one person (issue #178).
    Person(Box<PersonForm>),
    /// File › Info › Clean up old items: old mail archived to a data file (issue #179).
    Archive(Box<ArchiveForm>),
    /// File › Options › Data files › AutoArchive settings (issue #180).
    AutoArchive(Box<AutoArchiveForm>),
    /// AutoArchive is due, and asks first.
    AutoArchiveDue,
    /// New folder (in `parent`), or rename `rename`.
    FolderName {
        account: String,
        parent: Option<String>,
        rename: Option<String>,
        name: String,
        error: Option<String>,
    },
    MoveFolder {
        account: String,
        folder: String,
        filter: String,
        /// Where it's to go, picked in the list (issue #182): `Some(None)`, the top level.
        chosen: Option<Option<String>>,
        error: Option<String>,
    },
    /// Copy a folder, or all of an account's, into another account (issue #583).
    CopyFolder {
        account: String,
        /// `None`: all of them.
        folder: Option<String>,
        filter: String,
        /// Where it's to go: the account, and the folder there (`None`: the top level).
        chosen: Option<(String, Option<String>)>,
        error: Option<String>,
    },
    /// Delete a folder for good: one in Deleted Items, or in an account without it. (Any other
    /// goes to Deleted Items at once, with Undo.)
    DeleteFolder {
        account: String,
        folder: String,
        name: String,
        error: Option<String>,
    },
    /// A task list to make on the calendars' server (issue #294): its name.
    NewTaskList {
        name: String,
        /// The account it's made in, as it opened ([`Dialog::opened_on`]).
        account: Option<String>,
        error: Option<String>,
    },
    /// A category made or changed ([`Dialog::new_category`], [`Dialog::edit_category`],
    /// [`Dialog::name_keyword`]).
    NewCategory {
        name: String,
        color: u8,
        /// The keyword it's kept as on the server (empty: one made from the name).
        keyword: String,
        /// The category being changed (its name before), `None` for a new one.
        editing: Option<String>,
        error: Option<String>,
    },
    /// The category list (Outlook's Color Categories).
    Categories,
    Rules,
    EditRule(Box<RuleForm>),
    /// A Search Folder made or changed (Outlook's New Search Folder).
    SearchFolder(Box<SearchFolderForm>),
    /// A Quick Step made or changed.
    QuickStep(Box<QuickStepForm>),
    /// A picture attachment, larger.
    PicturePreview {
        key: mailcraft_engine::model::MessageKey,
        index: usize,
        name: String,
    },
    /// An attachment shown as text (a file, or an attached email's header and text).
    Preview {
        title: String,
        header: Vec<(String, String)>,
        text: String,
        /// An email whose sender doesn't add up.
        warning: Option<mailcraft_engine::model::lookalike::SenderWarning>,
        /// The message and attachment it's of, for Open beside Close (as a picture's preview
        /// has); none for a file dropped on the window.
        open: Option<(mailcraft_engine::model::MessageKey, usize)>,
    },
    /// My templates (issue #327), opened from a message being written. Last, as a new kind goes:
    /// a dialog's window is known by its kind's place in this list, and one put among them
    /// changed the others' (two tests that click in a task's form then clicked elsewhere).
    Templates(Box<TemplatesForm>),
    /// A module's toolbar changed (issue #380): its buttons, their order, its own again.
    Toolbar(Box<ToolbarForm>),
    /// Every key and what it does (issue #414).
    Keys(Box<KeyList>),
    /// An LDAP directory people are looked up in, added or changed (issue #536).
    Directory(Box<LdapForm>),
    /// Remove one of them?
    RemoveDirectory {
        id: String,
        name: String,
    },
}

/// Whether deleting `f` deletes it for good (it's in Deleted Items, or its account has none),
/// which is asked first; else it goes to Deleted Items, with Undo. The Deleted Items of
/// `f`'s mailbox counts, the engine files there ([`Session::delete_folder`]): a shared
/// mailbox's folder with none listed goes for good.
pub(crate) fn folder_goes_for_good(s: &Session, f: &Folder) -> bool {
    // The feeds' Deleted Items takes no folders.
    if s.feeds_account() == Some(f.account.as_str()) {
        return true;
    }
    let trash = s.account(&f.account).and_then(|a| match f.mailbox.as_deref() {
        Some(mb) => a
            .folders
            .iter()
            .find(|t| {
                t.mailbox_role == mailcraft_engine::model::FolderRole::Trash && t.mailbox.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(mb))
            })
            .map(|t| t.path.clone()),
        None => a.folder(mailcraft_engine::model::FolderRole::Trash).map(|t| t.path.clone()),
    });
    trash.is_none_or(|t| mailcraft_engine::model::is_within(&f.path, &t, f.delimiter))
}

fn body(ui: &mut Ui, d: &mut Dialog, s: &Session, pics: &mut crate::reading::Pictures, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    // Each kind is drawn by its group; listing them all here keeps the match exhaustive.
    match d {
        Dialog::LostOnClose { .. }
        | Dialog::SaveOnClose(..)
        | Dialog::UpdateOnClose(..)
        | Dialog::ImportOnClose { .. }
        | Dialog::Compacting { .. }
        | Dialog::CompactOnClose { .. } => closing::draw(ui, d, s, t, acts),
        // Removing an account whose data file is being imported asks its own question.
        Dialog::RemoveAccount { account, .. } if s.import_state(account).is_some_and(|st| st.live) => importing::draw(ui, d, s, t, acts),
        Dialog::OpenDataFile { .. } | Dialog::StopImport { .. } | Dialog::ImportDone { .. } => importing::draw(ui, d, s, t, acts),
        Dialog::AddAccount(..)
        | Dialog::Password { .. }
        | Dialog::RemoveAccount { .. }
        | Dialog::RenameAccount { .. }
        | Dialog::MailboxClosed { .. }
        | Dialog::GraphCalendar { .. }
        | Dialog::EditAccount(..)
        | Dialog::AddSharedMailbox { .. } => accounts::draw(ui, d, s, t, acts),
        Dialog::TrustCertificate { .. } => trust::draw(ui, d, s, t, acts),
        Dialog::AddFeed { .. } | Dialog::ChooseFeed { .. } | Dialog::SignInFeed { .. } | Dialog::RemoveFeeds { .. } => feeds::draw(ui, d, s, t, acts),
        Dialog::Signature(..) | Dialog::Vacation(..) => mailbox::draw(ui, d, s, t, acts),
        Dialog::Dav(f) => dav::draw(ui, f, t, acts),
        Dialog::Directory(f) => ldap::draw(ui, f, s, t, acts),
        Dialog::RemoveDirectory { id, name } => ldap::remove(ui, id, name, t, acts),
        Dialog::Address(f) => addresses::draw(ui, f, s, t, acts),
        Dialog::Backup(..) | Dialog::Restore(..) => backup::draw(ui, d, t, acts),
        Dialog::Archive(..) | Dialog::AutoArchive(..) | Dialog::AutoArchiveDue => archiving::draw(ui, d, s, t, acts),
        Dialog::ConfirmDelete { .. }
        | Dialog::MoveTo { .. }
        | Dialog::FolderName { .. }
        | Dialog::MoveFolder { .. }
        | Dialog::CopyFolder { .. }
        | Dialog::DeleteFolder { .. }
        | Dialog::FolderProperties { .. }
        | Dialog::ConfirmEmpty { .. } => folders::draw(ui, d, s, t, acts),
        Dialog::NewCategory { .. } | Dialog::Categories => categories::draw(ui, d, s, t, acts),
        Dialog::Rules | Dialog::EditRule(..) | Dialog::SearchFolder(..) | Dialog::QuickStep(..) | Dialog::Toolbar(..) | Dialog::Keys(..) => {
            organize::draw(ui, d, s, t, acts)
        }
        Dialog::SelectNames(..)
        | Dialog::CheckNames(..)
        | Dialog::SaveChanges
        | Dialog::EmptySubject
        | Dialog::CtrlEnter { .. }
        | Dialog::SendCheck(_)
        | Dialog::WordCount(..)
        | Dialog::Templates(..) => writing::draw(ui, d, s, t, acts),
        Dialog::ConfirmDeleteContact { .. }
        | Dialog::PicturePreview { .. }
        | Dialog::Preview { .. }
        | Dialog::OpenSharedCalendar { .. }
        | Dialog::SubscribeCalendar { .. }
        | Dialog::AddRoom { .. }
        | Dialog::Certificate { .. }
        | Dialog::PgpKey { .. }
        | Dialog::SmartCard { .. }
        | Dialog::Event(..)
        | Dialog::Task(..)
        | Dialog::NewTaskList { .. }
        | Dialog::FollowUp(..)
        | Dialog::Snooze(..)
        | Dialog::Propose(..)
        | Dialog::PassMeeting(..)
        | Dialog::CancelMeeting(..)
        | Dialog::OpenRecurring { .. }
        | Dialog::WaitingInvites(..)
        | Dialog::Contact(..) => other::draw(ui, d, s, pics, t, acts),
        Dialog::CalendarFile(..) | Dialog::ChooseCalendars { .. } => pim_dialogs::calendars::draw(ui, d, s, t, acts),
        Dialog::Person(f) => person::draw(ui, f, s, t, acts),
    }
}
