# How MailCraft syncs

MailCraft shows only what is in its local cache, so it works offline. One worker thread per
account (`crates/net/src/worker.rs`) keeps that cache in step with the server.

## The local cache

The local cache lives on disk and is managed by the `store` crate (`crates/store`).

- Each folder keeps a `FolderState` with the folder's message summaries, newest first, and three
  counters from the server:
  - `validity`, the folder's UIDVALIDITY. The server changes it when the folder's message numbers
    (UIDs) are no longer valid.
  - `uid_next`, the folder's UIDNEXT: the UID the next new message will get.
  - `highest_modseq`, the server's change counter. It comes from CONDSTORE (RFC 7162), which lets
    MailCraft ask only for flags that changed. It is 0 on servers without CONDSTORE.
- Each message's source is saved as `<validity>/<uid>.eml`.
- A message is identified by its account, folder, UIDVALIDITY and UID (`MessageKey`). A key is
  never reused for another message.

## Syncing an IMAP folder

`crates/net/src/sync.rs` syncs one folder in these steps:

1. **Open the folder** with `SELECT … (CONDSTORE)`. When the folder is already cached, MailCraft
   uses `(QRESYNC …)` instead. QRESYNC (RFC 7162) makes the server report deleted messages and
   changed flags itself.
2. **Check UIDVALIDITY.** If it changed, MailCraft drops the folder's cache and its pending
   changes (RFC 4549).
3. **Update flags.** With CONDSTORE, MailCraft fetches only flags `CHANGEDSINCE <modseq>`, and
   skips this step when nothing changed. Without it, MailCraft fetches every flag.
4. **Remove deleted mail.** A `UID SEARCH` over the cached range finds which UIDs remain. Cached
   messages that are missing are removed.
5. **Fetch new mail.** `UID SEARCH UID <UIDNEXT>:*` finds new messages, and their headers arrive
   in chunks. A first sync takes the newest 1,000 by default.
6. **Save** the folder atomically: MailCraft writes a temporary file, then renames it.
7. **Download the newest messages ahead:** 40 to start, or as many as **File › Options › Mail**
   sets (All for every message kept), each up to 20 MB (2, 5, 10, 20 MB or no limit). Other
   messages download when opened. One sync downloads at most 1,000, and stops after 200 MB;
   when there are more, the folder is synced again once nothing else waits (what was asked
   meanwhile and new mail go first), until all are here, a sync brings none of those it asked
   for, or receiving is cancelled. The folder's list is shown
   before its messages download, and again every 100 messages, with the changes waiting for the
   server put back on it each time. With All, Exchange Online's mail with files is downloaded
   ahead too (Graph lists no sizes): one past the limit is left when it comes, and its size kept,
   so it isn't downloaded again until the limit is raised.
8. **Count unread mail** with `UID SEARCH UNSEEN`.

Every fetch uses `PEEK`, so syncing never marks mail as read.

## The worker loop

Each account's worker repeats these stages:

- **Connect.** The worker connects over TLS or STARTTLS and signs in with `AUTHENTICATE PLAIN` or
  `LOGIN`. It then turns on QRESYNC with `ENABLE QRESYNC`, or CONDSTORE where QRESYNC is missing.
- **Sync everything.** The worker:
  1. replays pending offline changes;
  2. lists the folders with `LIST`, and finds each folder's role (Sent, Drafts…) from SPECIAL-USE
     (RFC 6154) or from the usual folder names;
  3. syncs every folder, Inbox first, and downloads messages the user opens between folders;
  4. syncs calendars, contacts and tasks (an account whose calendars were never read has them read
     right after its Inbox, so a big mailbox's first sync doesn't leave the calendar empty).
- **Wait for new mail.** IDLE (RFC 2177) keeps a connection open so the server can announce new
  mail at once. The worker IDLEs on the Inbox and renews it every 10 minutes. Mail the server's
  own rules file into other folders is announced too where the server has NOTIFY (RFC 5465);
  where it has IDLE without NOTIFY (Zimbra), the worker leaves IDLE every 2 minutes and asks each
  other folder's `STATUS`, syncing those that changed. On servers without IDLE it checks every
  2 minutes. Every 15 minutes it runs a full sync.
- **Know new mail over a restart.** The newest message seen in the Inbox is kept with the
  account's mail (`arrived.json`), with the arrivals whose text is still to be looked through for
  an invitation, so mail that came while MailCraft was closed is taken as new at the next start.
  An account whose mail stays on the server keeps those numbers and the Inbox's name, and nothing of
  the messages; one that does over JMAP, Microsoft Graph or Exchange keeps none, as its messages
  are numbered afresh at each start.
- **Handle failures.**
  - A lost connection is retried after a growing pause, from 5 seconds up to 5 minutes.
  - If the server refuses the password, MailCraft asks the user for it (`NeedsPassword`).
  - If the server refuses a command, MailCraft reports it and syncs the folder again.
- **Compact the data file.** While `worker/data_files/compact.rs` compacts the account's data file, the
  account's sync pauses.

## Offline changes

MailCraft follows RFC 4549, which describes how a client works while disconnected.

- Flags, moves, deletes and folder changes show in the local cache at once. `worker/edits.rs`
  also queues them, in order, in `<account>/ops.json`.
- Once connected, the worker replays the queue, oldest first. It removes each entry when the
  server answers.
- Each change becomes one IMAP command:
  - **Flags:** `UID STORE ±FLAGS.SILENT`.
  - **Move:** `UID MOVE`. On servers without MOVE: `UID COPY`, then `\Deleted`, then
    `UID EXPUNGE`.
- If a queued change carries an outdated UIDVALIDITY, the worker skips it.
- If the server refuses a change, the worker drops it, syncs the folder again from scratch and
  tells the user.
- Deleting a folder moves it to **Deleted Items** first.

## Sending

Mail that can't go right away waits in the **Outbox** (`<account>/outbox/`) and goes later.

- MailCraft builds each message with `mail-builder`. The message has no Bcc header.
- It sends over SMTP on port 465 (TLS from the start) or 587 (STARTTLS).
- It files a copy in **Sent Items** with `APPEND (\Seen)`. Gmail files its own copy, so MailCraft
  doesn't for an account that reads Gmail's folders over IMAP. One that only sends through Gmail
  (its mail comes in with POP, or from another server) gets a copy as any other.
- That copy is kept in `<account>/sent-copies/` until the server has it. One that didn't get there
  is tried again at once, then after a minute, ten, an hour and each day after, and at each **Send /
  Receive**; from the second try on it's looked for in the folder first, by its Message-ID. It's
  never given up: a server that keeps refusing it leaves it on this computer.
- A reply sets `In-Reply-To` and `References`. The original message gets the `\Answered` or
  `$Forwarded` flag.
- A message waits in the Outbox when MailCraft is offline, the server times out or SMTP answers
  with a temporary error (4xx). MailCraft retries it after connecting, after each sync and on
  **Send now**.
- If SMTP refuses a message for good (5xx), it stays in the Outbox with the error. Edit or delete
  it to clear it.

## Other account types

Every account type shares the same jobs, events, local cache and Outbox. Servers that name
messages with strings get stable numbers in their place, used as UIDs under UIDVALIDITY 1.

- **JMAP** (`crates/jmap`) bundles calls into a few HTTPS requests: `Email/query`, `Email/get`,
  `Email/set` and `EmailSubmission/set`. The server pushes changes over an event stream; without
  one, MailCraft checks every 2 minutes. The client is async over an `Http` trait, so the
  browser uses it too.
- **Microsoft Graph** (`crates/net/src/exchange/graph.rs`) serves Exchange Online accounts
  without IMAP.
  - It signs in with OAuth and asks for ids that don't change when a message moves.
  - It fetches headers in `$batch` requests and waits as told by `Retry-After` when the server
    answers 429 (too many requests).
  - It sends the message's MIME source with `sendMail`.
  - With every message kept, a folder's first sync lists its newest 1000 and each next one four
    times as many (`listed_now` in `exchange/window.rs`), one after another, so a folder of
    tens of thousands shows in seconds. EWS does the same. A part takes nothing
    out of the list; the listing that ends it does.
  - Once a folder is listed whole, the syncs that only download its next batch ahead list just
    its newest 1000 (`SyncOptions::newest_only`), for new mail, and take nothing out; what was
    removed on the server goes with the next full sync's whole listing.
  - Each folder is brought up to date by a delta query (`/messages/delta`, `graph/sync/delta.rs`):
    its first sync lists its newest window through one, and the link that ends it, kept in
    `jmap.json`, says what changed since at the next. A link Graph no longer knows (410) lists
    the folder again (another 40X with a lost sync state too); a server that refuses delta
    queries has its folders listed whole, and so does a window past 5,000, what a delta query
    filtered by date says at most. Keep all messages (no window) is brought up to date the same
    way: its first round is the whole folder, by a delta query with no date filter (#499). Its
    newest thousand are listed first, the round's pages go into the list as they come, and one
    that stopped on the way goes on from there at the next sync (from the start after MailCraft
    was closed). A delta query can't say a flag's reminder (Microsoft 365 refuses its `$expand`,
    #503): the flagged messages of a round are asked for theirs through `$batch`.
  - Mail's categories (`exchange/categories.rs`, EWS's too) are kept by name on the server and by
    keyword here: the engine tells the workers its list (`Job::Categories`), by which each side's
    are named. A folder's categories from before they were synced go up once, before its first
    sync that reads them (`State::categorized`). The server's own list (Outlook's Color
    Categories) is read with each full sync, and each name comes into MailCraft's list once.
  - The Inbox is read every 2 minutes, and between the folders of a full sync that takes
    longer.
  - Calendars and contacts are mapped to MailCraft's PIM model. Microsoft To Do task lists and
    their tasks are read and written through the `/todo` endpoints, with the delegated
    `Tasks.ReadWrite` permission. What To Do does with a task's days and repeat, which Graph's
    docs don't say, is in `graph_pim/tasks/days.rs`: a task changed here is read first, and its
    days and repeat are sent only when they differ from those there.
- **EWS** (`crates/net/src/exchange/ews.rs`), Exchange Web Services, serves on-premises Exchange
  2010 SP2 and later.
  - It signs in with NTLMv2 (Windows sign-in) or Basic, and finds the server with Autodiscover.
  - The account's online archive (`ews/mailbox/archive.rs`) is listed as a mailbox of the account's
    own address. It may be on another server: when it can't be read and the mailbox itself
    answers, its folders and cache stay as they were, changes made in it wait in
    their order while the account's others go ahead, and it's left until the next listing.
    Settings that keep every message aren't applied to it (`worker/account/sync/archive.rs`).
  - Calendars and contacts are in `ews_pim.rs`, read a step at a time (`ews_pim/pass.rs`): the
    mail is looked at between steps, and Send / Receive reads it then. A calendar read once is
    listed with its items' change keys, and only those that changed are read again
    (`ews_pim/known.rs`); that's kept for the run, so the first read is whole.
  - A pull subscription to the mailbox's folders (`ews/watch.rs`) says which changed. It's
    asked every 30 seconds, and the folders it names are read then, so mail an Inbox rule files
    elsewhere doesn't wait for the full sync; the Inbox is read every 2 minutes besides, and
    the user's own calendar when its size or last change isn't what it was (`Known`). One
    naming the Calendar, Contacts, Tasks or Notes folder has that folder alone read then
    (`Pass::of`), not others' calendars or the public folders. A pass under way when the
    subscription names a folder it read, or when Send / Receive is asked, reads it again before
    its next step (`Pass::again`). The
    looks count from the last, whatever else is done meanwhile, and go on between the folders
    of a long full sync. A subscription that lapsed is made again.
  - What a pass sends (an answer to an invitation, an event changed here) is told to the engine
    as soon as it's stored (`sent_only`), before the pass reads anything: an answered
    invitation leaves the Inbox then.
  - A moved message shows as a new one.
- **POP** (`crates/net/src/protocols/pop.rs`) gives an Inbox plus local folders. MailCraft
  downloads each message whose `UIDL` it hasn't seen. With `popDelete` set, it then deletes them
  from the server.

## Calendars and contacts

`crates/net/src/protocols/dav.rs` syncs calendars over CalDAV and contacts over CardDAV.

- MailCraft finds the servers as RFC 6764 describes, or uses the ones set by hand in
  `account.dav`.
- A sync sends local changes first, each guarded by its etag so it never overwrites a newer
  server copy. It then reads each collection whose `getctag` changed.
- Meeting invitations travel by mail as iMIP (RFC 6047). **Accept**, **Tentative** or
  **Decline** updates the calendar and sends the reply. One not answered yet is stored on the
  server too. SOGo mails the organizer itself for any answer changed in a copy it has, so
  MailCraft stores the copy there without its guests first, then with the answer it mails.

## Notes

Notes are messages of class `IPM.StickyNote` in the mailbox's Notes folder, on an Exchange server
(`ews_pim`) and on Microsoft 365 and Outlook.com (`graph_pim/notes.rs`).

- Microsoft Graph's reference doesn't mention the folder: it isn't in the list of folders, and
  asked for itself it answers 404, but `/me/mailFolders/notes/messages` reads and takes notes. A
  mailbox that doesn't give them keeps its notes on this computer, and nothing is said.
- On Graph a changed note is made again and the one before deleted once the new one is there, its
  files carried over: Microsoft's Sticky Notes takes no notice of a text changed in place.
- A note changed in another app and here since it was read is kept as two notes. On Graph, so is
  one with a file that can't be carried over (over 3 MB): the note before keeps it.
- Notes written before their account kept any on its server are sent the first time it does,
  but those that came from an Outlook data file, which stay on this computer.

## News feeds

A feed followed (RSS, Atom or JSON Feed) is read by `crates/net/src/protocols/web_feed.rs` and filed by
`crates/engine/src/session/accounts/feeds.rs`.

- The feeds are folders of one account of their own, "RSS feeds", which has no server: it's made
  with the first feed and goes with the last. Nothing in it is sent or synced. A group is a folder
  holding feeds; removed, its feeds move out of it.
- A feed is read when it's added, then every hour, or as seldom as it asks for (`ttl`,
  `sy:updatePeriod`) up to a day. The request carries the `ETag` and `Last-Modified` the site gave
  last time, no cookie, and nothing of who reads. A read is over within 90 seconds of reaching
  the site, and takes 10 MB at most. One that fails is tried again in an hour.
- An item becomes a message once, known by its id (`guid`, `atom:id`), else its link, else its
  words. One that changed takes the place of the old, with its flags and its date; one deleted
  stays deleted.
- The newest 1,000 items of each feed are kept, and any flagged, pinned, in a category or open.
- An address that gives a web page is searched once for the feeds it names, and nothing it links to
  is asked for. One feed named is followed; with several, the user chooses; with none to follow,
  the page is read again once a day at most (a feed's site being worked on answers with one too),
  or when the user refreshes it.
- A feed whose server asks for a sign-in waits until the user gives one: Basic or Digest (Basic
  alone in the browser), the password in the system keychain (`Credentials`). It goes only to the
  scheme, host and port it was given for, never on to where a redirect leads (but from plain HTTP
  to HTTPS on the same host), and the user is told first when the address isn't encrypted. A page
  that names a feed on another server ends the sign-in: the password is forgotten, and asked for
  again if that server wants one. The command line has no keychain: a password it's to forget is
  forgotten as the app next opens. A portable copy keeps it only where it's asked to. One
  the server refused isn't sent again until the user signs in anew or refreshes that feed.
- Working offline, no feed is read and a download going on stops.
- An item's files (a podcast's sound) are addresses in it. One is downloaded when the user asks,
  to the file they choose or to a temporary one to open, 4 GB at most and eight at once; a program
  is saved, never opened from MailCraft. It goes on when the item or its feed is removed, and
  Activity lists it, with **Stop**. Nothing of one stopped, by the user or by MailCraft closing,
  is left. On Windows and macOS it's marked as from the internet before it takes its name.
- Rules made for the feeds, or for one of them, mark, flag, pin, categorise or delete an item; those
  that move or copy aren't for them. They stay when the last feed goes, for those followed next:
  the feeds' account has an id (`feeds-1`) no mail account ever takes. **Focused** isn't for them, on
  purpose: it parts mail the user asked for from mail they didn't, and they chose each feed.
- An address on the user's own network is read when the user gave it. A site that sends MailCraft
  on to another server can only send it to the internet.

## Automatic replies on IMAP

`crates/net/src/protocols/sieve.rs` sets automatic replies through ManageSieve. It writes a Sieve
`vacation` script that `include`s the user's existing script, so the user's own rules keep
working.

## .pst files

`crates/net/src/data_files/pst.rs` opens a `.pst` file (Outlook data file) as an account with no
server.

- It reads the file with MailCraft's own `pst` crate and rebuilds each item as a standard message.
- It treats the file as hostile input. Bad items are skipped and counted, and sizes are capped.
- It reads `.ost` files (Outlook's offline copies of server accounts) as it reads `.pst` files, and
  never writes them. Outlook 2013 and later keep theirs in 4 KiB pages with zlib-compressed blocks,
  a layout MS-PST leaves out; `crates/pst/src/ndb/header.rs` says what differs.

## In the browser

In the web build (`apps/mailcraft-web`), the local cache lives in memory and is copied to
IndexedDB. Jobs run over JMAP through `fetch`. New mail comes by push, and MailCraft checks every
2 minutes when the push stream is closed. Passwords stay in the browser tab only. See
[hosting the web build](../packaging/web/README.md).
