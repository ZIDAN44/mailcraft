//! The events: what the network layer reports back to the engine.

use super::*;

/// Why a draft of a message to be encrypted wasn't saved on the server: the account's
/// certificate or OpenPGP key couldn't be used. It's never saved there as it is; the message
/// stays open, and is kept on this computer. A copy saved there earlier is as it was.
pub const DRAFT_NOT_ENCRYPTED: &str = "The draft couldn't be encrypted, so it isn't saved on the server: it's kept on this computer, and the message stays open until its certificate or key can be used. A copy saved there before, or on its way, stays as it was.";

/// [`DRAFT_NOT_ENCRYPTED`] or [`DRAFT_NO_KEY`], when this computer couldn't keep the message
/// either (`unsent.json` full or not written): matched before them, as it holds neither's words
/// that it's kept (found in review: a message lost was said to be kept).
pub const DRAFT_NOT_KEPT: &str = "The draft couldn't be encrypted, so it isn't saved on the server, and this computer couldn't keep it either. The message stays open: don't close it until it's saved or sent, or encryption is turned off for it.";

/// How many drafts an earlier version kept to be filed as they were still wait on this computer
/// (`{n}`): there was no room to open them yet, or they can't be read.
pub const DRAFTS_HELD: &str = "Drafts an earlier version kept unencrypted, still held on this computer and not saved on the server: {n}. MailCraft opens as many as there's room for each time it starts, once those already open are saved, sent or thrown away. One that can't be read stays held.";

/// [`DRAFT_NOT_ENCRYPTED`], when the account has no certificate or OpenPGP key at all.
pub const DRAFT_NO_KEY: &str = "This account has no certificate or OpenPGP key to encrypt the draft with, so it isn't saved on the server: it's kept on this computer. Set one up in File › Info › Security, or turn encryption off for this message. A copy saved there before, or on its way, stays as it was.";

/// [`DRAFT_NO_KEY`], while the account's certificate or OpenPGP key is still being set up (an
/// import on its way).
pub const DRAFT_KEY_NOT_READY: &str = "This account's certificate or OpenPGP key is still being set up, so the draft isn't saved on the server yet: it's kept on this computer. Save it again once it's ready. A copy saved there before, or on its way, stays as it was.";

/// What the network layer reports back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Event {
    Status {
        account: String,
        status: SyncStatus,
    },
    /// A CalDAV or CardDAV connection showed a certificate that needs the user's decision.
    CertificateRefused {
        account: String,
        certificate: Box<UntrustedCertificate>,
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
    /// server, or kept on this computer for it (`error: None`), or neither could keep it. Also a
    /// draft of a message to be encrypted that couldn't be ([`DRAFT_NOT_ENCRYPTED`]): not saved.
    DraftSaved {
        account: String,
        message_id: String,
        error: Option<String>,
    },
    /// A [`Job::KeepDraft`] done, as MailCraft closes: the draft (its `Message-ID`, as written) is
    /// kept on this computer to be filed, or couldn't be (`error`).
    DraftKept {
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
    /// The categories in an Exchange or Microsoft 365 account's own list (Outlook's Color
    /// Categories), read as it syncs.
    CategoriesRead {
        account: String,
        list: Vec<crate::organize::Category>,
    },
    /// The shared mailboxes added to an Exchange or Microsoft 365 account that its folder
    /// listing couldn't open, each one's address and why (said in Account settings); none when
    /// every one opened. Said after each listing of its folders.
    SharedRefused {
        account: String,
        refused: Vec<(String, String)>,
    },
    /// A message the server can't change in place was replaced by a changed copy ([`Op::SetSubject`],
    /// issue #392): it's `to` now, where it was `from`.
    Replaced {
        from: MessageKey,
        to: MessageKey,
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
    /// What [`Job::FetchFeed`] came to, for the feed `feed`: the one of that number, so an answer
    /// that was on its way as the feed was signed in to, or its address changed, isn't that one's.
    FeedFetched {
        account: String,
        feed: String,
        asked: u64,
        read: crate::feed::FeedRead,
    },
    /// How a [`Job::FetchFeedFile`] goes: `done` bytes of `total` (0: not said), until `end` says
    /// how it went (an error's text; `None`: whole).
    FeedFile {
        download: u64,
        done: u64,
        total: u64,
        end: Option<Result<(), String>>,
    },
    /// Server settings found for an address (`None`: nothing published; guess instead).
    Discovered {
        email: String,
        config: Option<Box<AccountConfig>>,
        source: String,
    },
    /// The servers the mail service of an account's address gives, for each of its kinds, where
    /// the certificate `host` showed is made out to that server's name; `None` where it isn't,
    /// or nothing was found ([`Job::FindProviderServers`], issue #402).
    ProviderServers {
        account: String,
        host: String,
        imap: Option<ServerConfig>,
        pop: Option<ServerConfig>,
        smtp: Option<ServerConfig>,
    },
    /// How an account's settings checked ([`Job::CheckAccount`] with this `check`): its incoming
    /// server (IMAP, POP, JMAP or Exchange) and its outgoing one (SMTP).
    AccountChecked {
        check: u64,
        incoming: Checked,
        outgoing: Checked,
    },
    /// How an LDAP directory checked ([`Job::CheckLdap`] with this `check`). `found`: a search of
    /// it finds people; one that went through and finds none is likely searched in the wrong
    /// place, or shows them only once signed in.
    LdapChecked {
        check: u64,
        result: Checked,
        found: bool,
        /// The other servers it sends MailCraft on to that the user hasn't allowed.
        others: Vec<ServerConfig>,
    },
    /// More on what an LDAP directory answered to `query`, before its [`Event::Directory`].
    LdapFound {
        directory: String,
        query: String,
        /// There are more people than it gave.
        more: bool,
        /// The other servers it named that weren't asked: the user hasn't allowed them.
        others: Vec<ServerConfig>,
        /// Why servers the user allowed couldn't be asked, each with its name.
        unreached: Vec<String>,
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
    /// A portable copy found the account's sign-in in this computer's keychain, where the user
    /// asked for it to be kept (issue #260): asked for it again, the box to keep it is ticked.
    Remembered {
        account: String,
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
    /// The work time an account's mailbox keeps ([`Job::WorkTime`]): `None` without an error
    /// when it has none (Outlook never set one); with one, it couldn't be read or changed (an
    /// account whose server keeps none says so). `written`: it's the mailbox's after MailCraft's
    /// was written, as the server keeps it. `request`: the [`Job::WorkTime`]'s it answers.
    WorkTime {
        account: String,
        request: u64,
        work: Option<crate::pim::work_hours::WorkHours>,
        error: Option<String>,
        written: bool,
    },
    /// People's free/busy times between `from` and `to`, each with why when it has none.
    FreeBusy {
        account: String,
        from: i64,
        to: i64,
        answers: Vec<crate::pim::free_busy::FreeBusyAnswer>,
    },
    /// The meeting rooms and equipment the account's server lists (issue #293), or why they
    /// couldn't be had.
    Rooms {
        account: String,
        rooms: Vec<crate::pim::rooms::Room>,
        error: Option<String>,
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
    /// Where a draft whose save just ended ([`Event::DraftSaved`]) went when not to Drafts: kept
    /// on this computer, and why. Said as a notice, unless the session saved that draft on its
    /// own while it was being written (issue #327), when the message says it was saved.
    DraftNotice {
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
    /// The keys of [`PgpWork::CheckKeys`], each with only what its owner made, every withdrawal
    /// checked (one that can't be read left out), and whose they are; or why they couldn't be
    /// checked.
    PgpChecked {
        account: String,
        keys: Vec<Vec<u8>>,
        keys_for: KeysFor,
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
