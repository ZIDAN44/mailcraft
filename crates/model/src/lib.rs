//! MailCraft data model.
//!
//! Pure data and algorithms shared by every layer: accounts and servers, folders (with their
//! RFC 6154 special-use roles), message keys and summaries, flags, the jobs the engine asks the
//! network layer to run and the events it gets back, conversation threading (JWZ), search queries
//! and Outlook-style date grouping. Nothing here does I/O, so it builds for wasm.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod addresses;
pub mod app_link;
pub mod dates;
pub mod encoding;
pub mod feed;
pub mod grid;
pub mod job;
pub mod mailto;
pub mod messages;
pub mod pim;
pub mod search;
pub mod site;
pub mod written_links;

mod account;
mod certificate;
mod folder;

pub use account::{
    AccountConfig, DavSettings, DiscoverRules, EWS_AUTODISCOVER, FILTER_BRACKETS, FILTER_CONDITION, FILTER_MAX, FILTER_TOO_DEEP, FILTER_TOO_LONG,
    GOOGLE_APP_PASSWORD_NEEDED, GOOGLE_APP_PASSWORDS, GRAPH_URL, IncomingServer, LdapCertificate, LdapDirectory, LdapFilter, LdapSignIn,
    MAX_AUTHORITY_BYTES, MAX_CHECK_MINUTES, MAX_PROVIDER_HELP, MAX_TRUSTED_AUTHORITIES, MAX_TRUSTED_CERTIFICATES, MAX_TRUSTED_DAV_CERTIFICATES,
    MAX_USER_AGENT, MICROSOFT_IMAP_CLOSED, MICROSOFT_NO_PASSWORDS, MICROSOFT_SMTP_CLOSED, ProviderHelp, SHARED_MAILBOX_DENIED, SHARED_MAILBOX_EMPTY,
    SHARED_MAILBOX_REFUSED, Security, ServerConfig, SignInMethod, TrustedDavCertificate, files_sent_mail_itself, google_mail,
    google_wants_app_password, is_certificate_fingerprint, microsoft_consumer, microsoft_password_account, oauth_provider_for, user_agent,
};
pub use folder::{
    Folder, FolderRole, arrange_folders, child_path, inbox_root, is_orderable, is_within, mark_root, pane_order, rebase_path, sort_folders,
};

pub use account::signature;
pub use addresses::{addr, contacts, lookalike};
pub use messages::{organize, summary, thread};
pub use pim::{ical, vcard};

pub use addr::EmailAddress;
pub use addr::identity::Identity;
pub use dates::zone;
pub use encoding::path;
pub use encoding::{base64, utf7};
pub use job::{
    CertificateKey, Checked, CheckedAt, DRAFT_KEY_NOT_READY, DRAFT_NO_KEY, DRAFT_NOT_ENCRYPTED, DRAFT_NOT_KEPT, DRAFTS_HELD, DirectoryPerson, Event,
    FailureKind, FollowUpDay, HeldKey, Job, KeysFor, LOCAL_CERTIFICATE, OFFLINE_ALL, OFFLINE_MB, OTHER_NAMES_CERTIFICATE, Op, PgpSignature, PgpWork,
    Private, REMOTE_CERTIFICATE, Revocation, Secret, SyncProgress, SyncStatus, UntrustedCertificate,
};
pub use path::file_name;
pub use signature::Signature;
pub use summary::{
    FOLLOW_UP_COMPLETE, Flag, Flags, Meeting, MessageKey, PINNED, SharedSummary, Smime, Summary, is_keyword, keyword_for, sort_newest_first,
};
// Clean Up is a part of conversations, kept under its old path.
pub use thread::cleanup;
// The work passes over hostile text do, counted for the tests.
pub use job::work;
// FNV-1a, for keys and fingerprints (with the message keys it mostly makes).
pub use summary::hash;
