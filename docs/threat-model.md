# Threat model

What MailCraft keeps safe, from whom, what the code does about each, and what it doesn't do yet.
It's for people deciding whether to use MailCraft at work, and for contributors: a change that
makes a line here untrue changes this page too. How to report a problem is in
[SECURITY.md](../SECURITY.md).

## Scope

The desktop app (`apps/mailcraft`) and its command line (`apps/mailcraft-cli`) on Windows, macOS,
Linux and FreeBSD, as the release workflow builds them, and the browser app
(`apps/mailcraft-web`) where it differs. The mail, calendar and contacts servers are the user's
or their organisation's; how they're run is outside this page.

## What MailCraft keeps

| What | Where it is | How it's kept |
|---|---|---|
| Mail, attachments, drafts, calendars, contacts, tasks | Each account's data file, `<Documents>/MailCraft Files/<name>.mailcraft`, a redb database (`crates/store/src/packed.rs`); an Outlook data file opened as a mailbox has its copy beside it (`crates/store/src/beside.rs`) | Unencrypted; the folder has the permissions the system gives a new folder in Documents |
| The search index | In the account's data file, beside its mail (`crates/store/src/search.rs`) | As the data file |
| The account list and settings | `accounts.json`, `datafiles.json`, `ui.json` in the app folder (`crates/store/src/lib.rs`, `default_root`) | Unencrypted, with no passwords in them. On Linux and the BSDs the app folder is the user's alone, 0700 (`private_dir`, `crates/store/src/files/atomic.rs`) |
| Passwords and sign-ins (OAuth tokens) | The system keychain: Credential Manager, the macOS Keychain, the Secret Service (`apps/mailcraft/src/platform/secrets.rs`) | The system's protection. A portable copy keeps them in memory only and asks again at the next start, unless **Remember on this computer** is ticked: then that computer's keychain keeps the account's sign-in, under a name of the portable copy's own (`apps/mailcraft/src/startup/portable.rs`) |
| S/MIME and OpenPGP private keys | The system keychain, or a smart card that never lets its key out (`crates/keys`, `crates/engine/src/session/security.rs`, `security/pgp.rs`) | The system's or the card's |
| Mail that came encrypted | The data file, still encrypted; decrypted for showing, in memory only (`crates/engine/src/session/security.rs`) | As it came |
| The log | `mailcraft.log` in the app folder (`apps/mailcraft/src/startup/logfile.rs`) | Names accounts, folders and errors; never a message's content or a password |
| Files handed to other apps | Attachments opened, pictures and video frames made of them, messages printed: the user's own temporary folder (`scratch_dir`, `crates/store/src/lib.rs`) | Unencrypted; see [someone with the computer](#someone-with-the-computer) |
| What the user reads, and when | Nowhere outside the computer, unless a picture from the web or a link tells | See [a sender](#a-sender) |

## Who it's kept from

Each section says what that attacker can do, what MailCraft does about it, and what remains.

### A sender

**Can:** send any message: HTML, pictures from the web, links, attachments, a forged or lookalike
sender, hidden text, malformed MIME meant to crash the reader.

**MailCraft:**
- HTML is turned into MailCraft's own rich text; there's no browser engine and nothing in a
  message runs (`crates/mime/src/html.rs`, `css.rs`).
- Pictures from the web load only when asked, for that message or that sender. A setting loads
  them for mail whose sender the mail server confirmed, never in Junk; off at first, and an
  organisation can lock it off (`crates/engine/src/session/opening/pictures.rs`,
  `crates/engine/src/session/prefs.rs`). Tracking pictures stay unloaded even then, and an
  encrypted message never loads anything from the web (`crates/mime/src/trackers.rs`).
- Links open where they really go, out of redirect wrappers and without the tags that say who
  clicked (`clean_link`, `crates/mime/src/trackers.rs`).
- Who sent it: the receiving server's `Authentication-Results` are read (DMARC, DKIM, SPF;
  `crates/mime/src/trackers/sender_check.rs`); a domain that imitates a known one is pointed out
  (`crates/model/src/addresses/lookalike.rs`), and so is a sender named inside a message that no
  signature confirms.
- Hidden text, a trick for spam filters and for AI assistants, is counted and shown above the
  message (`crates/mime/src/hidden.rs`).
- An attachment that would run code (a program, script, installer, shortcut…) is never handed to
  another app; it can only be saved (`runs_code`, `crates/mime/src/attachments/files.rs`). A file
  name that hides its real extension is cleaned first.
- Signed and encrypted mail counts as such only when the whole message is protected; encryption
  that isn't authenticated says so (`crates/engine/src/session/security.rs`).
- Nothing from a message may crash MailCraft: no `unwrap`, `expect` or `panic!` outside tests
  (each crate's lints), `Session::run` turns a panic that escapes into an error
  (`crates/engine/src/session.rs`), and the readers of mail, files and server answers are fuzzed
  every week (`fuzz/`).

**Remains:**
- A picture loaded or a link opened tells its sender that, when, and from which IP address.
- A sender check is only as good as the receiving server's header; without one, MailCraft can't
  tell.
- An attachment opened in another app is that app's to handle.

### A mail or calendar server, or the network in between

**Can:** read and change what goes over the wire, answer with anything, ask for a password.

**MailCraft:**
- Every connection is checked against Mozilla's roots and the system's own, less what the system
  distrusts (`crates/net/src/stream/trust.rs`, rustls).
- A certificate trusted by hand (by its fingerprint, or from a file) is for that account's mail
  servers alone, never a web address; on a server other than this computer, only one in date and
  for the server's name, never a major mail service's, and asked again when it changes (`crates/net/src/stream/trust/own.rs`). An organisation can forbid it
  (`certificateExceptions`, [organisations](organisations.md)).
- A connection without encryption is the account's explicit setting; an organisation can forbid
  it (`requireEncryption`).
- Answers are hostile input: line and literal sizes are capped (`crates/net/src/protocols/imap.rs`,
  `smtp/wire.rs`), and the protocol readers are fuzzed.
- Microsoft and Google sign in through the system browser with PKCE, so MailCraft never sees
  those passwords ([OAuth](oauth.md), `crates/net/src/oauth.rs`).

**Remains:**
- A server the account uses can read the mail it holds; that's the server's job.
- Looking for an address's servers asks the address's domain, Thunderbird's provider database and
  DNS; an organisation can turn each off (`accounts.lookups`).

### A file opened

**Can:** hand over a damaged or crafted `.pst`, `.ost`, `.msg`, `.eml`, `.ics`, `.vcf` or data
file.

**MailCraft:**
- Each reader is hostile-input code, fuzzed (`fuzz/fuzz_targets/`: `pst`, `msg`, `mime_parse`,
  `ical`, `vcard`, `data_file` and others).
- A data file that can't be read is set aside as `.damaged` and a new one started, never a crash
  (`crates/store/src/packed.rs`); a damaged search index is made again (`crates/store/src/search.rs`).
- An Outlook data file the user opens is never written: changes go to a `.mailcraft` copy beside
  it (`crates/store/src/beside.rs`).
- A message file opened to look at shows its web pictures only when asked, whoever it says it's
  from (`crates/engine/src/session/opening/pictures.rs`).

**Remains:** Data files aren't signed or authenticated: one changed by someone with the computer
reads as it was changed.

### Someone with the computer

**Can:** another user on a shared computer, a thief with a laptop, malware running as the user.

**MailCraft:**
- Passwords, sign-ins and private keys are in the system keychain or on a card, never in
  MailCraft's files ([what MailCraft keeps](#what-mailcraft-keeps)).
- On Linux and the BSDs, the app folder and MailCraft's temporary folder are the user's alone
  (0700), not the shared `/tmp` (`private_dir`, `scratch_dir`).
- A portable copy leaves nothing in the user's folders, nor in the keychain unless a password is
  remembered on that computer, and clears what it handed to other apps when it closes
  (`apps/mailcraft/src/main.rs`, `clear_scratch`); so does an account that keeps its mail online
  only.

**Remains:**
- **Data files, the search index, the settings and the log aren't encrypted.** Without
  full-disk encryption (BitLocker, FileVault, LUKS), copying one data file copies an account's
  mail. Encrypting them, with the key in the keychain, is #333. The data files' folder
  (`MailCraft Files` in Documents) has the permissions the system gives a new folder there.
- Attachments opened with other apps and their thumbnails stay in the temporary folder, apart
  from a portable copy's and an online-only account's; messages printed (`scratch_dir("print")`)
  aren't in `SCRATCH`, so they stay in every case (#336).
- Malware running as the user can do what the user can: read the keychain where the system lets
  it, and the data files.

### An update or a dependency

**Can:** a release changed on the way, or a crate that turns hostile.

**MailCraft:**
- An update installs only when its checksum is in the release's `SHA256SUMS.txt` and that file's
  minisign signature checks out against the project's key built into the app, naming that release
  ([updates](updates.md#signed-updates), `crates/net/src/updates/signed.rs`). An organisation can
  limit updates to releases, or turn them off (`updates`).
- Dependencies are pinned in `Cargo.lock`; `cargo-deny` checks their licences, advisories and
  sources (`deny.toml`: crates.io and listed forks only). No GPL code, and no `unsafe` but in
  `crates/keys`' two system bindings.

**Remains:** The builds aren't code-signed, so Windows and macOS can't vouch for a download
([gaps](gaps.md#4-signed-updates-and-releases), #233). One maintainer holds the signing key.

### An AI agent

**Can:** an assistant connected through MailCraft's MCP server, or text in a message written to
steer it.

**MailCraft:**
- Off at first. Reading needs one switch, running commands a second; accounts can be left out
  ([MCP](mcp.md)).
- Each command is shown in MailCraft with what it names, to allow or deny. Sending to other
  people, accounts and passwords, the web, keys, files and deleting for good are asked about even
  when every command is allowed ([You decide](mcp.md#you-decide)).
- The control channel listens on this computer only and wants the token from
  `agent-connection.json` ([the control channel](mcp.md#the-control-channel)).
- **File › Info › What AI agents did** lists what agents read and ran. An organisation can set
  agents to read only, or off (`AIAgents`).
- Hidden text in a message is pointed out, for the reader and the assistant alike.

**Remains:** What an agent reads, it can pass on to wherever it runs. Text in a message can still
try to steer an agent; the checks above limit what it can do, not what it's told.

### In the browser

`apps/mailcraft-web` keeps its cache in the browser's IndexedDB (`apps/mailcraft-web/src/idb.rs`),
unencrypted, and settings in local storage; passwords never go there. A certificate's password
kept between visits is sealed with a key the browser won't let out
(`apps/mailcraft-web/src/vault.rs`). Accounts are JMAP only. Anyone who can use that browser
profile can read the cache.

## Outside this page

- The operating system, the keychain and the disk's own encryption.
- The mail servers, and what their operators can read.
- Another app a file is opened in.
- Someone who can watch the screen or type at the keyboard while MailCraft is open.

## What's open

| What | Where it's followed |
|---|---|
| Data files, search index, settings and log not encrypted on disk | #333 |
| Printed messages, and outside portable mode attachments opened, left in the temporary folder | #336 |
| Builds not code-signed | #233, [gaps](gaps.md#4-signed-updates-and-releases) |
| The browser app's cache not encrypted | (this page) |

## Keeping this true

A change that stores something new, opens a new connection, reads a new kind of input or lets
an agent do something new updates this page in the same pull request: a line under
[what MailCraft keeps](#what-mailcraft-keeps), under the attacker it concerns, and under
[what's open](#whats-open) for what it doesn't do yet.
