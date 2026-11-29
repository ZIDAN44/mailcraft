//! The engine is sans-I/O: it never touches the network. It queues [`Job`]s, the network layer
//! runs them (one worker per account) and answers with [`Event`]s, which the engine applies.
//! The same split lets tests drive the engine with scripted events, and lets a web build plug in
//! a different transport.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{AccountConfig, Flags, Folder, Identity, MessageKey, Summary};

mod compact;
pub mod eta;
mod import;
mod keys;
mod op;
pub mod progress;
mod status;
mod transfer;
mod vacation;
pub mod work;
pub use compact::*;
pub use eta::Eta;
pub use import::*;
pub use keys::{HeldKey, Revocation};
pub use op::{FollowUpDay, Op};
pub use progress::Work;
pub use status::{FailureKind, LOCAL_CERTIFICATE, REMOTE_CERTIFICATE, SyncStatus, UntrustedCertificate};
pub use transfer::{Transfer, TransferKind, TransferState};
pub use vacation::{Vacation, is_day};

/// A password in transit. Its `Debug` form is redacted so it never reaches a log.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "Secret(<empty>)" } else { "Secret(<redacted>)" })
    }
}

/// What a protected message says in clear (a message about to be signed or encrypted, a decrypted
/// one), in transit between the engine and the network layer. Its `Debug` form gives only its
/// size, so it never reaches a log.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Private(pub Vec<u8>);

impl fmt::Debug for Private {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Private(<{} bytes>)", self.0.len())
    }
}

/// A published MailCraft release.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// As tagged (`v0.19.0-test.15`).
    pub tag: String,
    /// `0.19.0`, and its test build (15; 0 for none).
    pub version: String,
    pub build: u32,
    /// A test build (or another pre-release: its tag has a `-` part, `v0.19.0-test.15`), not
    /// the version's release (`v0.19.0`), which comes after all of them.
    #[serde(default)]
    pub pre: bool,
    /// The commit it was built from (empty when not said).
    pub commit: String,
    /// Its page (release notes and every file).
    pub page: String,
    /// The installer for this system, when there is one to offer (else the page).
    pub download: String,
    /// That installer's SHA-256 (lowercase hex) as GitHub records it, when it does.
    #[serde(default)]
    pub sha256: String,
    /// That installer's size in bytes (0 when not said).
    #[serde(default)]
    pub size: u64,
    /// The release's `SHA256SUMS.txt`, for checking a download GitHub gives no digest for.
    #[serde(default)]
    pub sums: String,
    /// That file's minisign signature (`SHA256SUMS.txt.minisig`), when the release has one.
    #[serde(default)]
    pub sums_sig: String,
}

/// Work for the network layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "job", rename_all = "camelCase")]
pub enum Job {
    /// Start (or restart) the worker for an account. `password` is set when the user just typed
    /// it (the app stores it in the system keychain); otherwise the keychain is asked.
    Start { account: AccountConfig, password: Option<Secret> },
    /// Keep the outgoing server's own password (an account whose SMTP sign-in isn't the incoming
    /// server's: `smtp_username`), in the system keychain apart from the account's password.
    SmtpPassword { account: AccountConfig, password: Secret },
    /// Keep the password of an account's calendar and contacts server (its [`crate::DavSettings`]'s
    /// own user name) in the keychain.
    DavPassword { account: AccountConfig, password: Secret },
    /// Stop the worker and forget the stored password.
    Remove { account: String },
    /// Refresh the folder list and every folder.
    SyncAll { account: String },
    /// Refresh one folder (new mail, flag changes, deletions).
    SyncFolder { account: String, folder: String },
    /// Keep `more` of a folder's older messages than it keeps now, fetched from the server
    /// (issue #4: mail past what's kept on this computer, shown when asked for).
    MoreMail { account: String, folder: String, more: u32 },
    /// Search these folders on the server for `query` (the search box's words), for mail past
    /// what's kept here; the messages found come into their folders' lists, answered by
    /// [`Event::ServerSearched`], as they're found. `search` names the search: every account's
    /// share of one carries the same, and a newer one (or [`Job::StopSearch`]) stops it.
    SearchServer { account: String, folders: Vec<String>, query: String, search: u64 },
    /// Stop the servers' searches (the search box cleared, issue #4): what's found so far stays.
    StopSearch,
    /// Bring the account's search index up to its mail in these folders (none: every folder),
    /// in the background; asks close together are one pass. Progress and the end come as
    /// [`Event::Indexed`].
    Index { account: String, folders: Vec<String> },
    /// Stop the account's index pass (what it added is kept) and forget what was asked of it.
    StopIndex { account: String },
    /// Download a message's full source.
    FetchBody { key: MessageKey },
    /// Apply a mailbox change on the server.
    Apply { account: String, op: Op },
    /// Submit a message over SMTP, then file a copy in the Sent folder (when the server doesn't
    /// already, which the worker can't know: so always when a Sent folder exists).
    Send { account: String, id: u64, raw: Vec<u8>, from: String, recipients: Vec<String>, sent_folder: Option<String> },
    /// Store a draft (`APPEND` with `\Draft`), replacing an earlier copy.
    SaveDraft { account: String, raw: Vec<u8>, folder: String, replaces: Option<MessageKey> },
    /// A draft kept on this computer at once, filed in Drafts on the server at the next
    /// connection: MailCraft is closing with the message being written.
    KeepDraft { account: String, raw: Vec<u8>, folder: String, replaces: Option<MessageKey> },
    /// Try to send what waits in the Outbox now.
    FlushOutbox { account: String },
    /// Stop the account's Send / Receive where it can be stopped (between two messages, or two
    /// folders): what came before stays. Empty: every account's (Cancel All). Answered by
    /// [`Event::Transfer`]s that say so.
    CancelTransfers { account: String },
    /// Download a picture a message links to (only after the user asked to see pictures).
    FetchUrl { url: String },
    /// Read a calendar subscribed to by its link (issue #7), unless it's unchanged since the
    /// version named by `etag` / `modified`; answered by [`Event::CalendarFetched`].
    FetchCalendar { account: String, calendar: String, url: String, etag: String, modified: String },
    /// Look up the server settings for an address (autoconfiguration), the ways `rules` allow.
    Discover { email: String, rules: crate::DiscoverRules },
    /// Sign an OAuth account in through the browser; it starts once signed in.
    SignIn { account: AccountConfig },
    /// Work offline (every account's connection closed, changes and mail kept to send later), or
    /// connect again.
    WorkOffline { on: bool },
    /// How much mail is kept on this computer: the newest `messages` of each folder (0: all of
    /// them), and the newest `offline` of them downloaded in full ahead of reading.
    SetSync { messages: u32, offline: u32 },
    /// Read the account's automatic replies from the server.
    GetVacation { account: String },
    /// Change them.
    SetVacation { account: String, vacation: Vacation },
    /// Read the mailbox's rules on its server (Exchange's, issue #139; Sieve's, issue #243); answered by
    /// [`Event::ServerRules`].
    GetServerRules { account: String },
    /// Change them, then read them again; `drop_outlook_list`: remove Outlook's own copy of the
    /// rules, which the server won't change them beside.
    /// `keywords`: each category's keyword by its name, for rules written as Sieve (issue #243).
    SetServerRules { account: String, ops: Vec<crate::organize::ServerRuleOp>, drop_outlook_list: bool, keywords: Vec<(String, String)> },
    /// Sync the account's calendars and address books with its CalDAV / CardDAV server (changes
    /// made here first).
    SyncDav { account: String },
    /// Read the calendars of these people just opened (Open shared calendar, a calendar group;
    /// addresses, lower-case) on their own, not with the whole calendar pass (issue #208: they
    /// came minutes later, after it); answered by [`Event::DavSynced`] with only theirs.
    ReadShared { account: String, people: Vec<String> },
    /// Look people up in the account's organisation directory (Exchange's Global Address List,
    /// issue #9), asked of the server each time; answered by [`Event::Directory`].
    SearchDirectory { account: String, query: String },
    /// Ask the account's server for the photo the organisation has for someone (issue #223,
    /// Exchange's `GetUserPhoto`); answered by [`Event::Photo`].
    FetchPhoto { account: String, email: String },
    /// Ask the server when these people's calendars are taken, between `from` and `to` (issue
    /// #140, Exchange's availability service); answered by [`Event::FreeBusy`].
    FreeBusy { account: String, people: Vec<String>, from: i64, to: i64 },
    /// Ask the user, in the browser, to let an Exchange Online account search its organisation's
    /// directory (issue #9: a sign-in of its own, for the directory's permissions alone); answered
    /// by [`Event::DirectoryAllowed`].
    AllowDirectory { account: AccountConfig },
    /// Ask where MailCraft is published for its recent releases (File › About › Check for
    /// updates); answered by [`Event::Releases`].
    CheckUpdates,
    /// Ask the account's server which addresses its mail is sent from (issue #81: a JMAP
    /// server keeps them, as identities). Answered by [`Event::IdentitiesFound`].
    FindIdentities { account: String },
    /// Ask the account's server who's in each of these groups (issue #321: a distribution group
    /// in a message's To, Exchange's `ExpandDL`); answered by [`Event::GroupsExpanded`].
    ExpandGroups { account: String, addresses: Vec<String> },
    /// Put message files into a folder of the account, as mail received and read: `.eml` as they
    /// are, Outlook's `.msg` made standard messages (issue #38). Answered by
    /// [`Event::MessagesFiled`].
    FileMessages { account: String, folder: String, paths: Vec<String> },
    /// Put copies of messages kept here (each by its key, with the flags it's to have) into a
    /// folder of the account, on its server (issue #82: mail copied there, or moved there from
    /// another account). Their sources are read from the cache. Answered by
    /// [`Event::CopiesFiled`], which says `moved` again.
    FileCopies { account: String, folder: String, mail: Vec<(MessageKey, Flags)>, moved: bool },
    /// Read a message file (an Outlook `.msg`) as a standard message, to show it. Answered by
    /// [`Event::MessageFileRead`].
    ReadMessageFile { path: String },
    /// Read an Outlook data file (`.pst`) into an account with no server; `resume`: go on with an
    /// import that stopped, from where it stopped. Progress comes as [`Event::ImportProgress`],
    /// the end as [`Event::Imported`].
    ImportPst {
        account: String,
        path: String,
        #[serde(default)]
        resume: bool,
    },
    /// Read an Outlook data file again into the account that keeps its copy, the file having
    /// changed since: what it has that the copy hasn't is added, and nothing of the copy changes
    /// otherwise. Progress and the end come as for [`Job::ImportPst`].
    RereadDataFile { account: String, path: String },
    /// Look at a data file before importing it: what it holds, and the room its copy needs.
    /// Answered by [`Event::DataFileInspected`].
    InspectDataFile { path: String },
    /// Stop an account's import, keeping what came in or not as `how` says. Answered by
    /// [`Event::Imported`].
    StopImport { account: String, how: StopHow },
    /// Keep what a stopped import brought in as it is, the folder it was part-way through
    /// included: it won't go on. Answered by [`Event::ImportKept`] (after [`Event::Folders`] when
    /// the folder list changed).
    KeepImport { account: String },
    /// Write the account's mail to an Outlook data file, which opens as `name`; `follow_up`:
    /// when flagged messages are due, and when completed ones were done.
    ExportPst {
        account: String,
        path: String,
        name: String,
        #[serde(default)]
        follow_up: crate::organize::FollowUpDays,
    },
    /// Write the account's mail received before `before` (Unix seconds), in `folders` and the
    /// folders under them (all of them when empty; `only`, those alone, issue #180), to the data
    /// file at `path`, in folders of the same names. Answered by [`Event::Archived`], naming the
    /// messages the file has now.
    ArchivePst {
        account: String,
        path: String,
        folders: Vec<String>,
        #[serde(default)]
        only: bool,
        before: i64,
        #[serde(default)]
        follow_up: crate::organize::FollowUpDays,
    },
    /// Measure how the account's data file is doing (quick: nothing of the mail is read).
    /// Answered by [`Event::DataFileHealth`].
    DataFileHealth { account: String },
    /// Make the account's data file smaller, as [`plan`] says for `mode`, on a thread of its own.
    /// Progress comes as [`Event::Compacting`], the end as [`Event::Compacted`].
    CompactDataFile { account: String, mode: CompactMode },
    /// Stop compacting the account's data file, where it can be stopped (compressing again, or
    /// copying: what was compressed is kept, a copy is thrown away). Answered by
    /// [`Event::Compacted`].
    CancelCompact { account: String },
    /// Keep the certificate and private key in a `.p12` / `.pfx` file (opened with `password`)
    /// for signing and decrypting the account's mail (S/MIME): the key goes to the system's
    /// keychain only. Answered by [`Event::Identity`].
    ImportIdentity { account: AccountConfig, data: Vec<u8>, password: Secret },
    /// Forget the account's certificate and key (the keychain's copy goes). Older ones kept for
    /// reading stay.
    ForgetIdentity { account: AccountConfig },
    /// Forget an older certificate kept to read mail encrypted to it (`fingerprint`, its
    /// SHA-256 as `AB:CD:…` hex pairs), and its key.
    ForgetOlderIdentity { account: AccountConfig, fingerprint: String },
    /// The browser only (gap 7): keep the account's certificates unlocked between visits (`on`),
    /// their password encrypted with a key the browser won't let out, or stop and forget it.
    KeepUnlocked { account: AccountConfig, on: bool },
    /// Sign and encrypt with an older certificate again (`fingerprint`): the one used until now is
    /// kept for reading. Answered by [`Event::Identity`].
    UseOlderIdentity { account: AccountConfig, fingerprint: String },
    /// Sign (`sign`) and/or encrypt (to `encrypt_to`, certificates as DER, the account's own
    /// among them; empty: not encrypted) a message about to be sent, with the account's key:
    /// that of its certificate `signer` (DER; issue #81: the one that names the address the
    /// message is from), else of the one in use. `gcm`: AES-GCM, every recipient reads it. Its
    /// header fields go inside too (RFC 9788); encrypted with `hide_subject`, the Subject
    /// outside is `[...]`. Answered by [`Event::Protected`].
    Protect {
        account: AccountConfig,
        id: u64,
        raw: Private,
        sign: bool,
        encrypt_to: Vec<Vec<u8>>,
        gcm: bool,
        hide_subject: bool,
        signer: Option<Vec<u8>>,
    },
    /// Decrypt an encrypted message (its `smime.p7m`, `cms`) with the account's key, or the older
    /// one it was encrypted to. Answered by [`Event::Decrypted`].
    Decrypt { account: AccountConfig, key: MessageKey, cms: Vec<u8> },
    /// A draft of a message to be encrypted: encrypted to the account's own certificate first, so
    /// the copy in Drafts is no more readable than what will be sent, then saved as
    /// [`Job::SaveDraft`] (or kept as [`Job::KeepDraft`], `keep`).
    SealDraft { account: AccountConfig, raw: Private, folder: String, replaces: Option<MessageKey>, keep: bool },
    /// Ask a signer's certificate's authority whether it withdrew it (OCSP, else its CRL, where
    /// the certificate says): `chain` is the certificate first, then each issuer. Only with File ›
    /// Options › Safety's switch on: the authority learns whose mail is read. Answered by
    /// [`Event::Revocation`].
    CheckRevocation { chain: Vec<Vec<u8>> },
    /// The certificates whose private keys are held where MailCraft can't read them: on the smart
    /// cards the PKCS #11 module at `module` sees (logging in with `pin`), or with no module in
    /// the system's keychain (macOS). Answered by [`Event::HeldKeys`].
    FindHeldKeys { module: Option<String>, pin: Option<Secret> },
    /// Sign and decrypt the account's mail with a key [`Job::FindHeldKeys`] found (`at`, its
    /// [`HeldKey::at`]; `pin` kept in the system's keychain for it). Answered by
    /// [`Event::Identity`].
    UseHeldKey { account: AccountConfig, at: String, cert: Vec<u8>, pin: Option<Secret> },
    /// OpenPGP work with the account's own keys, whose secret parts the network layer keeps in
    /// the system's keychain (issue #36).
    Pgp { account: AccountConfig, work: PgpWork },
}

/// What [`Job::Pgp`] does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "work", rename_all = "camelCase")]
pub enum PgpWork {
    /// Keep the secret key in `file` (a key file as it is, opened with `passphrase`), which then
    /// signs and decrypts; the one in use until now is kept to decrypt. Answered by
    /// [`Event::PgpKeys`].
    Import { file: Private, passphrase: Secret },
    /// Sign and decrypt with key `fingerprint` again; the one in use is kept to decrypt. Answered
    /// by [`Event::PgpKeys`].
    Use { fingerprint: String },
    /// Forget key `fingerprint` and its secret part. Answered by [`Event::PgpKeys`].
    Forget { fingerprint: String },
    /// Decrypt `data` (an OpenPGP message) with the account's keys, a signature inside checked
    /// with `verify_with` (public keys); `inline`: it was a PGP block in a text (what it holds is
    /// text in `charset`, not a MIME entity). Answered by [`Event::PgpDecrypted`].
    Decrypt { key: MessageKey, data: Vec<u8>, inline: bool, charset: String, verify_with: Vec<Vec<u8>> },
    /// Sign (`sign`) and/or encrypt (to `encrypt_to`, public keys, the account's own among them;
    /// empty: not encrypted) a message about to be sent, as PGP/MIME; its header fields inside
    /// too, the Subject outside `[...]` with `hide_subject`. Signed with the account's key
    /// `signer` (its fingerprint; issue #81: the one that names the address the message is
    /// from), else the one in use. Answered by [`Event::Protected`].
    Protect { id: u64, raw: Private, sign: bool, encrypt_to: Vec<Vec<u8>>, hide_subject: bool, signer: Option<String> },
    /// A draft of a message to be encrypted, encrypted to the account's own key first, then saved
    /// as [`Job::SaveDraft`] (or kept as [`Job::KeepDraft`], `keep`).
    SealDraft { raw: Private, folder: String, replaces: Option<MessageKey>, keep: bool },
}

/// What a signature inside an OpenPGP message says (checked with the keys the job gave).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "seal", rename_all = "camelCase")]
pub enum PgpSignature {
    /// It holds, by the `key`th of the keys given, made at `at`; `weak`: over SHA-1 or older.
    Good { key: usize, at: Option<i64>, weak: bool },
    /// It doesn't hold.
    Bad,
    /// It was made by a key not given (its key ID).
    Unknown { key_id: String },
}

impl Job {
    pub fn account(&self) -> &str {
        match self {
            Job::Start { account, .. } | Job::SmtpPassword { account, .. } | Job::DavPassword { account, .. } => &account.id,
            Job::FetchBody { key } => &key.account,
            Job::Remove { account }
            | Job::SyncAll { account }
            | Job::SyncFolder { account, .. }
            | Job::MoreMail { account, .. }
            | Job::SearchServer { account, .. }
            | Job::Apply { account, .. }
            | Job::Send { account, .. }
            | Job::SaveDraft { account, .. }
            | Job::KeepDraft { account, .. }
            | Job::FlushOutbox { account }
            | Job::CancelTransfers { account }
            | Job::GetVacation { account }
            | Job::SetVacation { account, .. }
            | Job::GetServerRules { account }
            | Job::SetServerRules { account, .. }
            | Job::SyncDav { account }
            | Job::ReadShared { account, .. }
            | Job::SearchDirectory { account, .. }
            | Job::FetchPhoto { account, .. }
            | Job::ExpandGroups { account, .. }
            | Job::FreeBusy { account, .. }
            | Job::FetchCalendar { account, .. }
            | Job::ImportPst { account, .. }
            | Job::FileMessages { account, .. }
            | Job::FindIdentities { account }
            | Job::FileCopies { account, .. }
            | Job::RereadDataFile { account, .. }
            | Job::StopImport { account, .. }
            | Job::KeepImport { account }
            | Job::Index { account, .. }
            | Job::StopIndex { account }
            | Job::ExportPst { account, .. }
            | Job::ArchivePst { account, .. }
            | Job::DataFileHealth { account }
            | Job::CompactDataFile { account, .. }
            | Job::CancelCompact { account } => account,
            Job::FetchUrl { .. }
            | Job::ReadMessageFile { .. }
            | Job::InspectDataFile { .. }
            | Job::Discover { .. }
            | Job::WorkOffline { .. }
            | Job::SetSync { .. }
            | Job::CheckUpdates
            | Job::StopSearch
            | Job::CheckRevocation { .. }
            | Job::FindHeldKeys { .. } => "",
            Job::SignIn { account }
            | Job::AllowDirectory { account }
            | Job::ImportIdentity { account, .. }
            | Job::ForgetIdentity { account }
            | Job::ForgetOlderIdentity { account, .. }
            | Job::KeepUnlocked { account, .. }
            | Job::UseOlderIdentity { account, .. }
            | Job::Protect { account, .. }
            | Job::SealDraft { account, .. }
            | Job::UseHeldKey { account, .. }
            | Job::Pgp { account, .. }
            | Job::Decrypt { account, .. } => &account.id,
        }
    }
}

/// What the network layer reports back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Event {
    Status {
        account: String,
        status: SyncStatus,
    },
    /// The folder list (with counts) changed.
    Folders {
        account: String,
        folders: Vec<Folder>,
    },
    /// A folder's cached contents changed on disk: reload it.
    FolderChanged {
        account: String,
        folder: String,
    },
    /// A message's source arrived (it is cached on disk too).
    Body {
        key: MessageKey,
        raw: Vec<u8>,
    },
    /// A message downloaded: its summary as the cached folder has it now, filled in from its
    /// source (its preview, files, conversation). The folder in memory takes it, rather than
    /// reading all of the folder again.
    Filled {
        summary: Box<Summary>,
    },
    BodyFailed {
        key: MessageKey,
        error: String,
    },
    Sent {
        account: String,
        id: u64,
    },
    /// A message went out, but no copy of it could be kept in Sent Items: why (said as a
    /// notice). An event of its own, so what waits for the copy knows it won't come.
    SentCopyNotKept {
        account: String,
        error: String,
    },
    /// A [`Job::SaveDraft`] done: the draft (its `Message-ID`, as written) is in Drafts on the
    /// server, or kept on this computer for it (`error: None`), or neither could keep it.
    DraftSaved {
        account: String,
        message_id: String,
        error: Option<String>,
    },
    SendFailed {
        account: String,
        id: u64,
        error: String,
    },
    /// The message couldn't be sent yet (offline, or the server asked to try later): it waits in
    /// the Outbox and goes out when the account is back online. `kind`: what kind of failure held
    /// it (a certificate to be asked about).
    Queued {
        account: String,
        id: u64,
        error: String,
        #[serde(default, skip_serializing_if = "FailureKind::is_other")]
        kind: FailureKind,
    },
    /// A mailbox change could not be applied on the server (it was rolled back locally).
    OpFailed {
        account: String,
        op: Op,
        error: String,
    },
    /// MailCraft's recent releases (newest first), or why they couldn't be had.
    Releases {
        releases: Vec<Release>,
        error: Option<String>,
    },
    /// A downloaded picture (`data`), or why it couldn't be fetched.
    Fetched {
        url: String,
        data: Option<Vec<u8>>,
        error: Option<String>,
    },
    /// What [`Job::FetchCalendar`] read: the calendar (`ics`) with the version the server named,
    /// unchanged since the one asked about, or why it couldn't be read.
    CalendarFetched {
        account: String,
        calendar: String,
        ics: Option<String>,
        etag: String,
        modified: String,
        unchanged: bool,
        error: Option<String>,
    },
    /// Server settings found for an address (`None`: nothing published; guess instead).
    Discovered {
        email: String,
        config: Option<Box<AccountConfig>>,
        source: String,
    },
    /// Show this page in the browser (an OAuth sign-in page).
    OpenUrl {
        url: String,
    },
    /// An OAuth account is signed in (its token is in the keychain): start it. `user` is who
    /// the provider says signed in, when it said.
    SignedIn {
        account: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<String>,
    },
    /// How much of the account's space on the server is used and its limit, in bytes (`limit`
    /// 0: no limit published).
    Quota {
        account: String,
        used: u64,
        limit: u64,
    },
    /// The mailbox's Inbox rules as its server has them; `None` with an error when it has none
    /// to give (or they couldn't be read); with both when a change failed and they were read
    /// again.
    ServerRules {
        account: String,
        rules: Option<crate::organize::ServerRules>,
        error: Option<String>,
    },
    /// The account's automatic replies as the server has them; `None` with an error when it
    /// offers none (or they couldn't be read or changed).
    Vacation {
        account: String,
        vacation: Option<Vacation>,
        error: Option<String>,
    },
    /// People's free/busy times between `from` and `to`, each with why when it has none.
    FreeBusy {
        account: String,
        from: i64,
        to: i64,
        answers: Vec<crate::pim::free_busy::FreeBusyAnswer>,
    },
    /// A CalDAV / CardDAV sync's result, to merge.
    DavSynced {
        account: String,
        sync: Box<crate::pim::DavSync>,
    },
    /// How a data file import is going (the newest replaces the ones before).
    ImportProgress {
        account: String,
        progress: ImportProgress,
    },
    /// The folders a data file import will bring in, as its plan found them before any item is
    /// read (sent once a run knows them): the window shows those not in yet as an outline.
    ImportPlanned {
        account: String,
        folders: Vec<PlannedFolder>,
    },
    /// What a stopped import brought in is kept as it is ([`Job::KeepImport`]), or couldn't all
    /// be (`error`: it still waits to go on or be kept).
    ImportKept {
        account: String,
        error: Option<String>,
    },
    /// A data file import ended (`done`: finished, stopped, or failed with `error`; an earlier
    /// version also said how it was going with `done` false). The folders come as
    /// [`Event::Folders`] first. `report`: what it came to, every loss by its reason.
    Imported {
        account: String,
        messages: usize,
        skipped: usize,
        done: bool,
        error: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        report: Option<Box<ImportReport>>,
    },
    /// How a [`Job::Index`] pass is going (the newest replaces the ones before): the messages
    /// read of those it found to add, the index's generation now (a search reads again past
    /// it), and `finished` at its end, stopped or not. `failed`: messages that couldn't be read
    /// for search (kept as having no words).
    Indexed {
        account: String,
        work: Work,
        generation: u64,
        #[serde(default)]
        failed: u64,
        finished: bool,
    },
    /// The index found which of a folder's messages carry files (`with`) and which only
    /// pictures their text shows (`without`), by uid, where their summaries said otherwise.
    AttachmentsKnown {
        account: String,
        folder: String,
        with: Vec<u32>,
        without: Vec<u32>,
    },
    /// What [`Job::FileMessages`] did: how many went into the folder, and the files that
    /// couldn't (their names, and why).
    MessagesFiled {
        account: String,
        folder: String,
        added: usize,
        failed: Vec<(String, String)>,
    },
    /// The addresses the account's server says its mail is sent from ([`Job::FindIdentities`]),
    /// the account's own among them maybe; or why they couldn't be asked for.
    IdentitiesFound {
        account: String,
        found: Vec<Identity>,
        error: Option<String>,
    },
    /// What [`Job::FileCopies`] did: the messages whose copies are in the folder now (`done`),
    /// and those whose aren't, and why. `moved`: those done are to be deleted where they were.
    CopiesFiled {
        account: String,
        folder: String,
        done: Vec<MessageKey>,
        failed: Vec<(MessageKey, String)>,
        moved: bool,
    },
    /// A message file read ([`Job::ReadMessageFile`]): the message, or why it can't be read.
    MessageFileRead {
        path: String,
        raw: Result<Vec<u8>, String>,
    },
    /// What [`Job::InspectDataFile`] found (its `error` says why it couldn't look).
    DataFileInspected {
        path: String,
        facts: Box<DataFileFacts>,
    },
    /// How the account's data file is doing ([`Job::DataFileHealth`]): `None` when it has none
    /// (an account kept in memory, or online only), or with `error` when it couldn't be measured.
    DataFileHealth {
        account: String,
        health: Option<Box<DataFileHealth>>,
        error: Option<String>,
    },
    /// How compacting the account's data file is going (the newest replaces the ones before):
    /// where it is, how far that has come, and about how long the part that has the file to
    /// itself takes ([`CompactPhase::Exclusive`]: nothing else of the account is read or written
    /// meanwhile).
    Compacting {
        account: String,
        phase: CompactPhase,
        work: Work,
        exclusive_s: Option<u64>,
    },
    /// Compacting the account's data file ended: what it came to.
    Compacted {
        account: String,
        report: Box<CompactReport>,
    },
    /// How an export to a data file is going (`done`: finished, or failed with `error`).
    Exported {
        account: String,
        messages: usize,
        skipped: usize,
        /// Messages a data file already had, not written again (issue #18).
        #[serde(default)]
        already: usize,
        /// Occurrences of series whose rule Outlook can't keep, each written as an appointment
        /// of its own.
        #[serde(default)]
        occurrences: usize,
        /// Calendar items, contacts, notes and tasks changed since a data file added to had
        /// them, written in place of their earlier copies.
        #[serde(default)]
        replaced: usize,
        /// Folders whose list couldn't be read: their mail isn't in the file.
        #[serde(default)]
        folders_skipped: usize,
        done: bool,
        error: Option<String>,
    },
    /// How archiving to a data file is going ([`Job::ArchivePst`]). Done, `archived` are the
    /// messages the file has now (written, or there already in the same folder), which may leave
    /// the mailbox; `skipped`, old ones not on this computer, which stay.
    Archived {
        account: String,
        path: String,
        messages: usize,
        #[serde(default)]
        archived: Vec<MessageKey>,
        #[serde(default)]
        skipped: usize,
        #[serde(default)]
        folders_skipped: usize,
        done: bool,
        error: Option<String>,
    },
    /// How an account's sending or receiving is going, as Send / Receive shows it (the newest of
    /// its kind replaces the ones before).
    Transfer {
        account: String,
        transfer: Transfer,
    },
    /// Something the user should see in the status bar.
    Notice {
        account: String,
        message: String,
    },
    /// What the server found for a [`Job::SearchServer`]: the messages, now in their folders'
    /// lists, or why it couldn't search. Sent as they're found (more to come until `done`).
    ServerSearched {
        account: String,
        query: String,
        keys: Vec<MessageKey>,
        error: Option<String>,
        done: bool,
    },
    /// Who the directory found for a [`Job::SearchDirectory`], or why it couldn't look.
    /// `consent`: the account needs the user's permission first ([`Job::AllowDirectory`]).
    Directory {
        account: String,
        query: String,
        people: Vec<DirectoryPerson>,
        error: Option<String>,
        consent: bool,
    },
    /// Who's in each group a [`Job::ExpandGroups`] asked about (`None`: the address isn't a
    /// group's), as far as it got, and why it stopped if it did.
    GroupsExpanded {
        account: String,
        groups: Vec<(String, Option<Vec<crate::pim::GroupMember>>)>,
        error: Option<String>,
    },
    /// The photo a [`Job::FetchPhoto`] found (`None`: the server has none), or why it couldn't
    /// ask.
    Photo {
        account: String,
        email: String,
        photo: Option<Vec<u8>>,
        error: Option<String>,
    },
    /// What [`Job::AllowDirectory`] came to: allowed, or why not.
    DirectoryAllowed {
        account: String,
        error: Option<String>,
    },
    /// What [`Job::ImportIdentity`] kept: the certificate that signs and encrypts and its issuers
    /// (DER), and the older ones kept only to read mail encrypted to them (each one's certificate);
    /// or why not. A certificate older than the one in use is kept for reading only.
    Identity {
        account: String,
        chain: Vec<Vec<u8>>,
        older: Vec<Vec<u8>>,
        /// The certificate just kept went among the older ones (it's older than the one in use).
        for_reading: bool,
        error: Option<String>,
    },
    /// A message [`Job::Protect`] signed and/or encrypted, ready to send, or why it couldn't be.
    Protected {
        account: String,
        id: u64,
        raw: Option<Private>,
        error: Option<String>,
    },
    /// What [`Job::Decrypt`] found inside (a MIME entity); `authenticated`: it was encrypted with
    /// AES-GCM, so it can't have been changed on the way.
    Decrypted {
        key: MessageKey,
        content: Option<Private>,
        authenticated: bool,
        error: Option<String>,
    },
    /// What [`Job::FindHeldKeys`] found, or why it couldn't look.
    HeldKeys {
        keys: Vec<HeldKey>,
        error: Option<String>,
    },
    /// What [`Job::CheckRevocation`] heard about `cert` (DER, the chain's first).
    Revocation {
        cert: Vec<u8>,
        status: Revocation,
    },
    /// The account's own OpenPGP keys after [`PgpWork::Import`], `Use` or `Forget`: their public
    /// parts (binary), the one that signs and decrypts first; `imported`: the fingerprint of the
    /// key just kept; or why it couldn't be done.
    PgpKeys {
        account: String,
        keys: Vec<Vec<u8>>,
        imported: Option<String>,
        error: Option<String>,
    },
    /// What [`PgpWork::Decrypt`] found inside (a MIME entity), and what a signature in it says.
    PgpDecrypted {
        key: MessageKey,
        content: Option<Private>,
        signature: Option<PgpSignature>,
        error: Option<String>,
    },
}

#[cfg(test)]
mod tests;

/// Someone the organisation's directory found (Outlook's Global Address List, issue #9): their
/// name and address, and their job title and department where it says (issue #213: namesakes
/// couldn't be told apart).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryPerson {
    pub name: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub department: String,
}
