# Known gaps

This page lists what MailCraft still lacks against the everyday Outlook mail workflow, most-hit
first. Each item says who it affects, what to do meanwhile and why it happens.

See [what comes next](../ROADMAP.md) and [what each version added](../CHANGELOG.md); a gap that gets
fixed moves to the changelog. Some things are left out on purpose; they are listed under
[Not planned](#not-planned).

## Open

### 1. Dragging attachments out on a Wayland-only desktop

- **Impact:** You can't drag an attachment out of MailCraft on a Wayland-only desktop, or when
  `MAILCRAFT_WAYLAND=1` is set, nor a message from the list onto a message being written in a
  window of its own (#270). Dragging works on Windows, macOS and X11.
- **Workaround:** Run under X11 or XWayland (the default), or use **Save**.
- **Cause:** winit 0.30 can't start a drag on Wayland. winit 0.31 can, with
  `ActiveEventLoop::start_drag` (rust-windowing/winit#4571), once egui and the Craft forks move
  to it. Wayland doesn't tell an app where its windows are, so a message let go over another of
  its windows can't be told from one let go anywhere else.

### 2. Signed updates and releases

Test builds update themselves ([how test builds update](updates.md)). These parts are missing:

- **Impact:**
  - The builds aren't code-signed (Windows SmartScreen, macOS notarization): an update is
    checked by the project's own signature on the release's checksums
    ([signed updates](updates.md#signed-updates)), not by a certificate the system knows.
  - On a standard (non-administrator) macOS account, a copy in `/Applications` isn't replaced.
  - Every tester gets a new build within the hour. There is no staged rollout.
  - Each update downloads the whole installer. There are no delta downloads.
  - On macOS, after each update the system asks once whether MailCraft may read its passwords
    from the keychain.
- **Workaround:** On a standard macOS account, keep MailCraft in `~/Applications`. On macOS,
  choose **Always Allow** when asked (it lasts until the next update).
- **Cause:** Code-signing certificates (Windows, Apple) are paid for and in a person's or a
  company's name. The keychain
  ties an app's passwords to its Apple developer team, and a build signed without an Apple
  certificate has none, so each build is a new app to it; a designated requirement by bundle id
  doesn't change that.

### 3. OpenPGP: what isn't done yet

- **Impact:** Your own OpenPGP key works in the desktop app only: in the browser, OpenPGP mail
  sent to you stays locked and can't be signed or encrypted with OpenPGP. A message whose
  encryption follows its recipients (S/MIME's too) goes in plain text once one of them can't
  receive it encrypted, and so does its draft on the server. Inline PGP is read only
  in a message that is one plain text (quoted-printable or 8-bit); a PGP block in an HTML message,
  in a base64 text, or beside attachments isn't. MailCraft encrypts with version 4 keys
  (SEIPDv1), so a correspondent with only a version 6 key can't be encrypted to. A key's
  trust comes from where it came from (their own mail, or a file you imported): there's no web of
  trust and no key servers. In the browser, someone's key you import that carries more
  withdrawals than a read checks holds the page up while every one is checked.
- **Workaround:** Read OpenPGP mail in the desktop app; ask for version 4 keys.
- **Cause:** The browser keeps no secret keys yet (its S/MIME certificates' way, a file locked
  with its password, would need an unlock dialog of its own), and a page has no other thread to
  check a key on away from the window. The rest is left for later.

### 4. Newsletters nested past what's read

- **Impact:** A newsletter whose copy for Outlook has more than 200,000 elements, nests them more
  than 256 deep, or nests more than two dozen tables one in another (real newsletters nest about
  four to eight), shows the copy it gives other programs (as a browser shows it), not Outlook's.
- **Workaround:** None needed for most: that copy is the one browsers show. Most newsletters also
  have a link at the top to see them in a browser.
- **Cause:** Outlook's copy is read into a tree of MailCraft's own, which stops at those sizes so
  that hostile or huge mail stays quick: a copy cut there would run its paragraphs together, and
  past two dozen tables, each one nested deeper makes its text slower to read.

### 5. EteSync

- **Impact:** MailCraft can't sign in to an EteSync account itself. EteSync encrypts contacts,
  calendars, tasks and notes end to end, with its own protocol (Etebase).
- **Workaround:** Run EteSync's own bridge, `etesync-dav`, which offers the account as a calendar
  and contacts server on this computer. In MailCraft, add an account and, under its form, click
  **Add a CalDAV and CardDAV account**: the address `http://localhost:37358/`, the EteSync user
  name, and the password the bridge shows (not the EteSync password). Calendars and
  contacts sync both ways, and task lists the bridge offers as a CalDAV server's (not tried
  through the bridge); it doesn't offer notes.
- **Cause:** It needs an Etebase client of MailCraft's own: the Rust library EteSync publishes
  brings C libraries with it (OpenSSL and libsodium), which MailCraft doesn't build with.

### 6. Spelling: what isn't checked yet

- **Impact:** Spelling is checked as you type in the interface's language only, and in the
  message's text only (not its subject). There's no Spelling window to go through a message's
  mistakes one by one (Outlook's F7), and no check before sending. In the browser, only English
  is checked.
- **Workaround:** Install a Hunspell dictionary for your language (Linux: the `hunspell-xx`
  package; macOS: `.aff` and `.dic` files in `~/Library/Spelling`; any system: LibreOffice and its
  language's dictionary).
- **Cause:** The checker is the Craft apps' shared `craft-proof`, whose English is SCOWL from
  storytold's `craft-i18n`. The other languages' dictionaries there are download packs, mostly
  under GPL, LGPL or MPL, which MailCraft doesn't ship; it brings no dictionaries of its own for
  them.

### 7. Screen readers: what isn't read yet

- **Impact:** A message's text is read as one text, by line, word and letter, but not what it's
  made of: a heading, a list's items, a table's cells and a link are read as lines of text, with
  nothing saying what they are, and a screen reader can't go from heading to heading. Beside
  the calendar, a calendar's tick is read as "Shown: click to hide it", without saying which
  calendar or that it's a tick box; and in an event's form, its title, dates and times are among
  the boxes read by what's in them alone.
- **Workaround:** Tab goes to each link in a message, read as a link.
- **Cause:** A message's text is drawn in runs laid out from it, which don't keep its headings,
  lists and tables as such; a screen reader needs them told, as WordCraft tells its page's. The
  calendars' ticks are drawn without saying what they are, and those boxes aren't tied to the
  words by them.

### 8. Archiving: what isn't done yet

- **Impact:** **Clean up old items** and AutoArchive take mail only: old calendar items and
  completed tasks stay where they are, where Outlook archives them too. A message can't be kept
  out of AutoArchive on its own (Outlook's "Do not AutoArchive" on an item), and AutoArchive
  doesn't delete expired items.
- **Workaround:** Give a folder that holds what must stay **Don't archive this folder** in its
  **Properties**, or move that mail to such a folder.
- **Cause:** The archive writes a folder's mail as an export does, without the calendar, contacts
  and tasks, which an export writes whole. No server keeps a message's own AutoArchive setting
  for MailCraft to read, nor does MailCraft keep settings of its own for single messages, and it
  keeps no expiry for mail.

### 9. Finding a time: what isn't done yet

- **Impact:** Every guest counts as required, in a meeting's Scheduling Assistant and in the
  calendar's **Next free time**. The meeting's band in the assistant is moved with a click, not
  dragged, and the days shown start with the meeting's. Exchange's own suggested times aren't
  asked for. **Rooms…** lists no rooms on Exchange Online (Microsoft 365) or SOGo, and shows no room's size or what's
  in it; on Exchange it lists the rooms of the organisation's room lists alone, as Outlook's Room
  Finder does. A room SOGo turns down (booked at that time) leaves the meeting unsaved on the
  server, the sync saying why each time, until its time or its room is changed. Where MailCraft
  mails a meeting's invitations, a room invited by its address alone (not picked from
  **Rooms…**) gets one by mail too, as a person does.
- **Workaround:** Leave an optional guest out while finding the time, and add them after; for
  days before the meeting's, change its date. Invite a room **Rooms…** doesn't list by its
  address: its server answers for it all the same, and its times show in the assistant.
- **Cause:** The search goes over the times MailCraft has (the calendar's, and the guests'
  free/busy times), which works for every kind of account, where the servers' own suggestions
  (Exchange's `SuggestionsViewOptions`, Microsoft Graph's `findMeetingTimes`) come from those
  servers alone. A meeting's guests can be optional now, kept as the server has them, but the
  search takes the guests as typed, which says nothing of who's optional, and there's no way yet
  to make one optional in MailCraft. Microsoft Graph lists rooms only to an app allowed to read
  the organisation's places (`Place.Read.All`), which MailCraft isn't; SOGo names its rooms as
  people (`INDIVIDUAL`) to the calendar apps, and refuses a booking
  that clashes as the meeting is stored, where other servers have the room decline it.

### 10. Moving an event: what isn't done yet

- **Impact:** An all-day event's days aren't changed by dragging its ends (along the all-day row
  or in the Month view), and a meeting someone else organized isn't dragged (its time is theirs
  to change).
- **Workaround:** Open the all-day event and change its end in its form.
- **Cause:** Only a timed event's edges are dragged: its top and bottom in Day, Work week and
  Week, its left and right in the Schedule view.

### 11. People's photos: what isn't shown yet

- **Impact:** On Exchange Online (Microsoft 365) and Gmail, colleagues show their initials, not
  the photos their organisation has. Your own photo isn't shown for your account, and a
  contact's picture can't be added or changed in a Microsoft 365 account's contacts (it can on
  this computer, in CardDAV address books and in an on-premises Exchange account's contacts).
- **Workaround:** Save the photo in the person's contact elsewhere (Outlook, a phone, the
  address book's website): it shows here once the address book syncs.
- **Cause:** Only on-premises Exchange is asked for photos (`GetUserPhoto`); Microsoft Graph's
  own photo request isn't made yet. Microsoft 365 contacts are sent field by field, and a picture
  isn't one of them (Graph's contact photo isn't sent).

### 12. Meetings: what isn't done yet

- **Impact:** A new time for one occurrence of a series can't be proposed from its invitation. An
  account with calendars only (no mail) can't delegate a meeting. Invitations already in the
  Inbox aren't offered as an account is added: Invitations in the Inbox… in the calendar finds
  them.
- **Workaround:** Suggest the occurrence's new time in a reply to the organizer. Delegate from an
  account with mail, or in the server's web calendar.
- **Cause:** A proposal is made for the meeting as a whole; one for an occurrence would have to
  name it. A delegate is told by the account's mail: without mail, the server would have to tell
  them, and Nextcloud and Stalwart don't (Nextcloud doesn't tell the organizer whom either).

### 13. Tasks on CalDAV servers: what isn't done yet

- **Impact:** A task's due or start time of day (Nextcloud's Tasks can give one) shows beside
  its day, and stays when the day is changed here, but can't be set or changed here. MailCraft
  makes a task list (**New task list…** in Tasks), but doesn't rename or delete one, nor sync
  checklist items in Microsoft To Do. Subtasks made elsewhere show under their task and keep it
  when changed here, but a subtask isn't made here, nor moved under another task. There is no board
  nor timeline of tasks (Outlook's Tasks has neither): the list arranged by status, with tasks
  dragged between its headings, is what there is. A task's files
  (`ATTACH`) are kept as they are, not shown. In Microsoft To Do a repeating task made,
  moved or done here starts on the day it's due, and one moved to a day its repeat hasn't (a
  Friday, for every Monday and Wednesday) goes to the next it has. To Do gives a
  day back as a time in UTC alone: one set 11 hours behind UTC (American Samoa) is a day late on
  a computer elsewhere, as that's New Zealand's summer midnight too. A task made from a message
  in an Exchange account doesn't link to it, as one in a CalDAV task list does.
- **Workaround:** Rename or delete a task list, set due times, make subtasks and see a task's
  files or Microsoft To Do's checklist items in the server's own web page (Nextcloud's Tasks,
  Microsoft To Do) or in Thunderbird.
- **Cause:** Tasks are kept by day, as Outlook's are. A collection is taken for a task list only
  when it says it takes `VTODO`s: one that says nothing (SOGo's calendars' `.ics` and `.xml`
  views) isn't, so tasks don't go where they'd be lost. Outlook has no subtasks to follow, and
  Microsoft To Do's checklist items aren't separate task resources, and it counts a repeat from
  the start day, moving the due day; Exchange keeps a task's
  message as a file in it: Exchange's tasks are written field by field, files aside.

### 14. Everything with one person: what isn't done yet

- **Impact:** Its files and links come from the mail with them that's on this computer, the
  newest 300 messages; mail not downloaded yet (an account kept online only) isn't counted, and
  it says how many. Its search finds a word of a message's text in those 300; older mail by its
  subject, names and first lines. Only the newest of their messages with a signature is read
  for the numbers and web addresses offered for their contact. Someone writing from an address
  their contact doesn't have shows apart.
- **Workaround:** Open a message to download it. Add their other addresses to their contact to
  see them as one person.
- **Cause:** It's made from what's on this computer, nothing asked of a server.

### 15. AI agents: what isn't done yet

- **Impact:** With MailCraft closed, agents read its data folder but run no command and see no
  window: MailCraft isn't started for them. What they read is what's on this computer: a message
  not downloaded yet is listed without its text, and a search says how many it couldn't look in.
  The times of a colleague who shares only when they're free or busy are there for the weeks
  **Calendar** showed since MailCraft opened; for other days `list_events` says they aren't known.
  A Microsoft 365 message not downloaded yet doesn't say which message it answers (`inReplyTo`,
  `references`).
  Words a message hides from its reader are left out of what agents read, but not those it only
  makes hard to see, in the colour of what's behind them or with something else over them, nor
  those put out of sight by many things at once, each of which hides nothing alone (moved to the
  left a little by each of the boxes they're in), nor those in a table's cell that says nothing of
  it itself but is left no width, by its table or by the other cells (`<col width=1>`), or in a box
  as high as all of one with no height (`height:100%`).
- **Workaround:** Open MailCraft for an agent to run commands; open a folder to download its
  mail, and show a colleague's weeks in **Calendar**.
- **Cause:** Only the open window asks you about a command, so nothing runs while it's closed; and
  what reads for an agent asks nothing of a server. Colours, and what's over what, are told where
  text is drawn, not where it's read. Microsoft 365 lists what a message answers only with all of
  its header, which makes a folder's list slow enough to fail, and refuses to give it alone beside
  a folder's changes; a request for each message would slow every sync.
- **Impact:** An organisation's profile can turn agents off, let them only read, or have every
  command asked about, but can't let them reach only some accounts (its own domain's): which
  accounts agents read is each person's choice.
- **Workaround:** Each person turns accounts off under **File › Options › AI agents**.
- **Cause:** The accounts kept from agents are the person's own setting, by account; a profile
  names domains, and isn't read where that setting is checked yet.

### 16. An organisation's profile: what isn't done yet

- **Impact:** A profile can't set the interface's font, nor point updates at a mirror of the
  organisation's own; the browser build reads none. Locks hold in MailCraft on this computer,
  not for someone with an administrator's rights or another mail program.
- **Workaround:** Updates can be turned off for the organisation to deploy each version itself.
  What must hold everywhere (a disclaimer, encryption) is set on the mail server too.
- **Cause:** MailCraft has a setting for the font mail is written in (#166), none for the
  interface's. Updates are looked for at MailCraft's own address only. Locks are a program's own,
  which its user's system can override.

### 17. Work and school accounts: Need admin approval

- **Impact:** Where an organisation doesn't let its people approve apps that read mail, **Sign in
  with Microsoft** stops at **Need admin approval**, and the account can't be added.
- **Workaround:** An administrator approves MailCraft once for everyone, or the organisation
  gives its own app in its profile ([how](oauth.md#your-organisation-needs-to-approve-mailcraft)).
- **Cause:** The organisation's own setting. Microsoft's default leaves apps that read mail to an
  administrator, but for a few mail apps it names, and MailCraft isn't one. MailCraft's Microsoft
  app has a verified publisher, which is enough only where the organisation lets people approve
  such apps for mail.

### 18. Starting at sign-in: a portable copy, Flatpak and Snap, a Mac's Login Items

- **Impact:** **File › Options › General › Start MailCraft when you sign in** isn't offered in a
  portable copy, nor in the Flatpak or a Snap. On a Mac, MailCraft turned off under **System
  Settings › General › Login Items › Allow in the Background** still shows the option on.
- **Workaround:** A portable copy on Windows: a shortcut to `mailcraft.exe` in the Startup folder
  (type `shell:startup` in Explorer's address bar). The Flatpak: the desktop's own list of apps
  started at sign-in (GNOME Tweaks' Startup Applications, KDE's Autostart). On a Mac, turn it
  on again there.
- **Cause:** A portable copy leaves nothing on the computer, and the path it would name changes
  with the USB stick's drive letter. A sandbox starts an app at sign-in only through its Background
  portal, which MailCraft doesn't ask yet. macOS keeps Login Items' switches where apps can't read
  them.

### 19. Backups on a schedule

- **Impact:** MailCraft on a computer doesn't back itself up (#266); in the browser, **File › Open
  & Export › Back up…** saves everything as one file, when asked.
- **Workaround:** A backup program that copies MailCraft's two folders, with MailCraft closed or
  from a snapshot of the disk ([which folders](../README.md#build-and-run)); **Export to Outlook
  data file** for an account's mail as a `.pst`.
- **Cause:** On a computer, MailCraft's data is files a backup program copies already. A backup
  MailCraft made itself while it runs would have to read each data file as it was at one moment,
  while it goes on writing to it; the browser's backup is made in memory, too small a place for a
  computer's mailboxes.

### 20. Tables in a message being written: what isn't done yet

- **Impact:** In a table of a message (#603), cells can't be merged or split, columns made wider
  by dragging, nor the lines and colours of its cells changed; what's selected stays within one
  cell. A picture in a table that's pasted is left out. A table of many thousands of cells
  (more than 20,000, or a megabyte of code, which some 5,000 with lines around them fill) is
  pasted as its text, and one written in here gets no bigger than that, 1,000 rows or 50 columns.
- **Workaround:** Change the table where it was made (Excel, the web page) and paste it again. A
  picture goes in a cell with **Pictures**. Send a bigger sheet as a file.
- **Cause:** Each cell is a text box of its own in the message's editor, which has no table tools
  beyond rows and columns. The pictures of a table that's copied are on the web or in the other
  program, and MailCraft doesn't fetch them.

### 21. A portable copy's notifications in the notification centre

- **Impact:** On Windows, a portable copy's new-mail notification clicked once its banner has
  gone, in the notification centre, does nothing; one clicked while it shows brings MailCraft
  forward at that mail (#273). An installed MailCraft's does from the notification centre too.
- **Workaround:** Click MailCraft on the taskbar or in the notification area; the mail is at the
  top of the Inbox.
- **Cause:** Windows answers a click in the notification centre by starting the program a link
  in the notification is registered for (`mailcraft:`). The installer registers it for everyone;
  a portable copy writes nothing to the registry, and Windows doesn't start a link one program
  registers for its user alone from a notification.

### 22. Moving an event to another calendar: what isn't done yet

- **Impact:** An event moves to another calendar of its account from its form's **Calendar** box
  (#279), not by dragging it onto a calendar in the side pane or from a menu on it. Exchange's
  calendars (Microsoft 365, on-premises Exchange) aren't moved between. A meeting on a CalDAV
  server that won't move items stays in its calendar, and one on the server isn't moved to this
  computer's.
- **Workaround:** Open the event and pick its calendar. On Exchange, move it in Outlook on the
  web.
- **Cause:** The calendar views have no menu on an event, and dragging stops at their own days
  and times. Moving between Exchange's calendars takes Graph's and EWS's own move, not written
  yet. A meeting is moved with a WebDAV MOVE, which tells no one; copied and deleted instead, a
  server that schedules sends the guests the meeting again (Stalwart did), or a cancellation.

### 23. Rules on other headers

- **Impact:** A rule can look at a message's mailing list (its `List-Id`, #288), but not at any
  other header (`X-Mailer`, a header a service adds). A List-Id rule can't be an Exchange
  server's rule.
- **Workaround:** A rule on the sender, the recipients or the subject; for a list, its List-Id.
- **Cause:** MailCraft's own rules run on the message list's entries, which keep a few headers,
  not all; Exchange's server rules have no test of one header, only of words anywhere in them.

### 24. Groups in a message's To: what isn't done yet

- **Impact:** An Exchange (EWS) account's distribution groups can be expanded in To, Cc and Bcc
  (#321), but not an Exchange Online account's, nor a contact group in the address book (one
  imported from an Outlook data file, say).
- **Workaround:** Put the group's people in by hand, or write from an on-premises Exchange account.
- **Cause:** Graph lists a group's members only with directory permissions MailCraft doesn't ask
  for. A contact group is kept as a card with its members but no address of its own, so it can't
  be put in To to be expanded: that needs picking a group from the suggestions or the address book.

### 25. Exchange rules that do more than MailCraft's

- **Impact:** An Exchange mailbox's rule made in Outlook that forwards, replies, has an exception,
  or looks at what MailCraft's rules don't (the body, importance, a size) is listed, turned on or
  off, moved and deleted, but not edited (#214); nor is one with several people or words in one
  condition beside another condition. A rule for every message, and one that copies, are
  MailCraft's own there, run while it's open (#494).
- **Workaround:** Edit it in Outlook or Outlook on the web.
- **Cause:** MailCraft's rule editor has one condition of each kind and the actions MailCraft's own
  rules have; several texts are "any of them" only when they're the rule's one condition.

### 26. Calendar colours: what isn't done yet

- **Impact:** A colour chosen for a calendar in MailCraft (#337) is one of eight, and shows on this
  computer only: the server and other devices keep the calendar's own. A calendar subscribed to by
  its link, and an on-premises Exchange (EWS) account's, have MailCraft's colours, not their own.
- **Workaround:** Set the colour on the server (Nextcloud's or SOGo's web page, Outlook on the web):
  MailCraft shows it at the next sync, for every device alike.
- **Cause:** The choice isn't written to the server: a calendar can be someone else's, or shared
  with people who'd see it change (Radicale keeps one colour for everyone). EWS has no calendar
  colour; a calendar file's own (`X-APPLE-CALENDAR-COLOR`, RFC 7986's `COLOR`) isn't read yet.

### 27. Two Exchange accounts behind a proxy that pools its connections

- **Impact:** Two accounts of different people on one on-premises Exchange server that signs in
  with NTLM, behind a proxy that passes requests on over a shared set of its own connections to
  the server (Envoy, as it's set up by default), can be answered as each other: a request goes
  on the server connection the other account signed in, and Exchange answers it for that one (an
  Inbox listed as the other's, a folder refused "access denied"). One account, or a proxy that
  keeps each client connection to its own, isn't affected (#342).
- **Workaround:** Keep one of the two accounts in another program, or ask the server's
  administrators to keep each client connection to one of the server's (Envoy's
  `connection_pool_per_downstream_connection`), as NTLM needs.
- **Cause:** NTLM signs in a connection, not a request: once signed in, MailCraft's requests
  carry no sign-in, and the proxy hands each to whichever of its connections is free, signed in
  by either account. Signing every request in again would take two more round trips each.

### 28. Following up mail sent: what isn't done yet

- **Impact:** A message flagged after it was sent (#297) isn't marked complete by a reply, nor is
  one flagged in Outlook. A reply counts only by the message it answers (`In-Reply-To`,
  `References`), not by its subject, and not in Junk Email or Deleted Items. A draft's follow-up
  is known to the MailCraft that kept it: opened on another computer, the draft has none.
  Outlook's flag for the recipients isn't offered.
- **Workaround:** Mark those complete by hand; choose the follow-up again on the other computer.
- **Cause:** What's watched for a reply is the mail sent with a follow-up, by its Message-ID, and
  a draft's follow-up is kept in MailCraft's own data rather than in the draft, where it would go
  to the recipients with it.

### 29. Automatic replies: what isn't done yet

- **Impact:** A reply formatted on the server (in Outlook or Outlook on the web) is kept as it is
  while its words aren't changed, but edited here as plain text: changing its words saves it
  without its formatting (#330). Outlook on the web's "block my calendar" and "decline
  meetings" while away aren't offered.
- **Workaround:** Change a formatted reply's words where it was made. Put an all-day event shown
  as Away in the calendar, and decline meetings in that time from their invitations.
- **Cause:** The replies' editor is a text box, not the message editor. Neither Exchange Web
  Services nor Microsoft Graph keeps the calendar choices with the replies: Outlook on the web
  makes the event and sends the declines itself, which MailCraft would have to do too.

### 30. Printing: what isn't done yet

- **Impact:** On Windows, **Print** opens the PDF in the viewer rather than Windows' print
  dialog, and **Quick print** prints only where the PDF's app gives a print command (Edge, Windows'
  own viewer, gives none); on a Mac, **Print** opens the PDF in Preview rather than the print
  panel (#329).
- **Workaround:** Print from the PDF viewer (Preview's and Edge's **Print** are the system's
  dialog).
- **Cause:** Windows' print dialog and its printing (GDI, XPS) and AppKit's print panel are
  reached from Rust only through `unsafe` calls, which MailCraft keeps to its smart-card keys.

### 31. The message list's columns: what isn't done yet

- **Impact:** The single-line list's columns can't be moved or widened from the keyboard, and the
  two-line list has none, as in Outlook (#345). Mail of a Microsoft 365 account through Graph
  shows no size. Columns Outlook has beyond MailCraft's nine (To, Sent, Due date, Mailbox and
  more) aren't there.
- **Workaround:** The columns are chosen from the keyboard in **By Date ⏷ › Columns**, and an
  order or a width can be given with `view.listColumns` (`{"order": ["subject", "from"]}`,
  `{"column": "from", "width": 200}`).
- **Cause:** The headers aren't keyboard stops (the list is one stop, issue #175): a column is
  moved and widened with the pointer, from its header. Graph's messages don't say their size
  unless asked for an extended property for each one, which hasn't been tried on a tenant.

### 32. A contact's details: what isn't done yet

- **Impact:** On an Exchange account (EWS or Microsoft 365), a contact's middle name, prefix,
  suffix, nickname, department, profession, web pages, IM addresses and anniversary aren't read
  from the server or sent to it: what's typed there stays on this computer until the contact
  changes on the server (#324). A `.pst` file gives Outlook a contact's name parts and department,
  but keeps its nickname, profession, IM addresses and anniversary (and web pages past the first)
  in MailCraft's own text, which MailCraft reads back. A contact's categories, time zone and
  related people are kept and printed, not edited. Nextcloud gives a vCard 4.0 card as 3.0, so one
  saved here goes back as 3.0, in Nextcloud's conversion.
- **Workaround:** Edit those details of an Exchange contact in Outlook or Outlook on the web.
- **Cause:** Exchange's contacts are read and written field by field, and these fields aren't
  among them yet (EWS has no prefix field to write). People has no **Categorize** for contacts.
  MailCraft asks a CardDAV server for its cards without saying which vCard version it wants: a
  server that holds only 3.0 may refuse one asked for in 4.0 (RFC 6352), which hasn't been tried
  on each.

### 33. Drawn by the processor: costly frames

- **Impact:** On a Windows PC where DirectX 12 offers no graphics card (no driver from the card's
  maker, a card too old for DirectX 12, Remote Desktop), Windows' software renderer draws the
  window, and each frame keeps every core of the processor busy for a tenth of a second or more:
  moving the pointer over the window or dragging it uses the whole processor, and dragging
  stutters (#168). An idle window draws a frame every 20 seconds, each costing up to a few
  seconds of processor time spread over its cores. On Linux and the BSDs, Mesa's software
  renderer draws it where no graphics card's driver has Vulkan, OpenGL 3.3 or OpenGL ES 3.0
  (`window/start_again.rs`); how much that costs hasn't been measured.
- **Workaround:** Install the graphics card maker's driver; `mailcraft.log` names the display
  drivers Windows has when this happens. Over Remote Desktop, the policy *Use hardware graphics
  adapters for all Remote Desktop Services sessions* lets the session use the card.
- **Cause:** The software renderer spreads each frame over all the cores yet gains little from
  them: a 1600 × 1000 fill takes 164 ms on one core and 76 ms on 32, using 14 times the processor
  time. egui draws the whole window for each frame, and draws one for every pointer move and
  window move (storytold/egui's `egui-winit`). Vulkan isn't tried instead: a card with a Vulkan
  driver has a DirectX 12 one that MailCraft draws with, and on PCs without a graphics card,
  starting Vulkan (with OpenGL) kept the window from opening (`apps/mailcraft/src/window/graphics.rs`).

### 34. A server that offers only older encryption

- **Impact:** A mail server that offers only TLS 1.0 or 1.1, or TLS 1.2 with RSA or DHE key
  exchange or CBC ciphers alone, can't be used: MailCraft refuses it, naming the version and
  cipher it chose. Outlook still connects to such servers, through Windows' own TLS.
- **Workaround:** Ask the server's administrator to turn on TLS 1.2 with an ECDHE cipher and
  AES-GCM or ChaCha20, or TLS 1.3; the error says what it offers now. A host's other servers
  (its SMTP server, or IMAP) may already have it.
- **Cause:** rustls, MailCraft's TLS, has none of the older kinds, on purpose: RSA key exchange
  keeps no forward secrecy, and a 1024-bit DHE key is too short. Using the system's TLS for such
  a server, when the user asks, would be a second TLS path through `net/src/stream.rs`.

### 35. Mail copied into a Microsoft 365 account

- **Impact:** Mail you copy or move into a Microsoft 365 account (one signed in through
  Microsoft Graph) is kept there as drafts, as Outlook shows them too. Sent mail moved there
  doesn't count as people you write to: they aren't suggested as you type an address, and mail
  from their domains can be pointed out as a lookalike's.
- **Workaround:** It fills back in as you send from that account. An Exchange account signed in
  through EWS, or an IMAP one, keeps copies as they were.
- **Cause:** Microsoft Graph makes a message from its source only as a draft, and a message's
  draft state can't be changed once it's been saved.

### 36. Which servers are one site's

- **Impact:** MailCraft gives a calendar or contacts server the account's password, and follows
  a redirect with it, only on the account's own site: its mail server's, or its address's. A
  name given out to anyone that MailCraft doesn't know (a small dynamic DNS service, a region's
  name under a country's) is taken for one person's, so two strangers' servers there count as
  one site; a provider's own name it takes for a registry's counts as two, and a calendar
  server beside its mail server is then not found by itself.
  Beside the mail server, only a server named for its service (`caldav.`, `dav.`, `calendar.`,
  `contacts.`, `sync.` and the like) counts as the account's, as a provider's other machines
  there may be rented by anyone: a provider whose calendar server has another name beside its
  mail server (a numbered one, say) isn't found by itself, except iCloud's and Yahoo's, which
  MailCraft knows.
  Every host under the address's own domain counts as the account's, so at a free mail
  provider that also gives its users web addresses under its own domain (personal pages at
  `<user>.<provider>`), another user's server there counts as the account's too.
- **Workaround:** Type the calendar and contacts servers' addresses in the account's settings
  (**Calendars and contacts**); an address typed is used as it is.
- **Cause:** Which names are given out to anyone is the Public Suffix List, under MPL-2.0, which
  MailCraft's licences don't take. A short rule and a list kept by hand stand in for it
  (`crates/model/src/site.rs`): the names under a country's short ones, and the shared hosting,
  dynamic DNS and tunnel names most used.

### 37. Boxes in a row: what's still stretched

- **Impact:** Boxes side by side in a message are as wide as their words, as in a browser, but
  still share the whole row when the row has a width or a colour of its own, spreads its boxes
  (`justify-content: space-between`), floats one to the right, or is a flex row in centred words.
- **Workaround:** None: everything in them can be read, only wider than in a browser.
- **Cause:** A row is laid out as one table, as wide as its colour and its width: boxes narrower
  than it need the room left over kept beside, between or after them
  (`crates/mime/src/layout/box_row.rs`).

### 38. Scrolling a message reached with F6

- **Impact:** **F6** into the reading pane puts the keyboard on its first button, so the arrows go
  from control to control there; they scroll the message once it's clicked into (#559).
- **Workaround:** A message opened in a window of its own scrolls at once; or keys of your own for
  `reading.scrollDown` and `reading.scrollUp` (`docs/keyboard.md`).
- **Cause:** The message's text takes the keyboard from **F6** only when a screen reader reads it
  (`crates/ui-egui/src/app/keys/panes.rs`).

### 39. Categories on Exchange and Microsoft 365: what isn't done yet

- **Impact:** A category made in MailCraft shows without a colour in Outlook on an Exchange server
  (EWS); on Microsoft 365 it gets the nearest of Outlook's. A category renamed or given another
  colour in MailCraft keeps its old ones in Outlook's list, and so does one deleted.
- **Workaround:** Change the list in Outlook (**Categorize** > **All Categories**) too.
- **Cause:** Exchange keeps the list as one document of Outlook's, which MailCraft reads and
  doesn't write; Microsoft Graph can't rename a category.

### 40. Sticky notes: what isn't shown yet

- **Impact:** Notes show and are written as plain text. The bold words and lists of a note made in
  Microsoft's Sticky Notes go when its text is changed in MailCraft (a new colour alone keeps
  them), and its pictures aren't shown.
- **Workaround:** Change such a note in Sticky Notes or Outlook.
- **Cause:** MailCraft's notes hold text and a colour. On an Exchange server a changed note is made
  again without its pictures; on Microsoft 365 they're carried over.

### 41. Lists, indents and spaces in a message: what isn't kept yet

- **Impact:** In a reply to an HTML message, a list, an indent, an alignment or doubled spaces
  written in the original itself (between its paragraphs, or in its cells) come back as plain text
  when the draft is opened again. So do those in a signature, once it's put into a message. Empty
  lines with no text beside them (between two tables, or above a signature without its `-- ` line
  in a message with nothing else) go when it's saved or sent. And two spaces in a row in a
  formatted message show as one to who gets it.
- **Workaround:** Write lists above the original, and set figures apart with a table.
- **Cause:** The original and signatures are read as anyone's HTML is, whose layout is kept but not
  each paragraph's. HTML shows spaces in a row as one unless they're written as no-break spaces,
  which MailCraft doesn't do.

## Not planned

These are outside MailCraft's control, or accepted as they are.

- **IMAP and SMTP accounts in the browser.** A browser can't open those connections. It would
  take a separate relay server.
- **LDAP directories in the browser.** A browser can't open those connections either.
- **An LDAP server whose certificate the computer doesn't trust.** The certificates trusted by
  choice are for an account's mail servers alone. An organisation's own authority goes into the
  computer's trust store, which MailCraft uses.
- **Every news feed in the browser.** A browser lets MailCraft read a feed only where its site
  allows other sites' pages to (CORS), as it does a calendar followed by its link. The desktop
  app reads the others.
- **News feeds behind a website's own sign-in page.** MailCraft signs in to a feed with a user
  name and a password as the web's own standard has it (Basic and Digest). A site that signs
  people in on a page of its own keeps them by a cookie, which only a browser has. Many such
  sites give each reader a private address for the feed, which works.
- **Outlook's Journal** (#599). Microsoft Graph, which Microsoft 365 accounts go through, has no
  way to it, so its entries couldn't sync. Those in a `.pst` file are imported as notes, each
  with its time and its text.
- **Public folders on Exchange Online.** They can only be reached through EWS (Exchange Web
  Services), which Microsoft is retiring.
- **S/MIME revocation checks, smart cards and the system certificate store in the browser.**
  Browsers don't allow them.
- **Speed on very large `.pst` files.** Files of tens of GB import a little slower than our
  targets and use up to about 1 GB of memory.
- **Outlook's rules in `.pst` files.** They aren't imported or exported.
- **Rules turned off in Outlook, and those it runs only on its computer** (#214). Outlook keeps
  them in its own copy of the rules, in a form of its own; the Exchange server keeps, and gives
  MailCraft, only the rules it runs. **Rules** says they aren't listed, and changing the rules
  there asks first, as it removes that copy.
- **Linked files on another computer or the web.** `.pst` import and export leave them out.
- **Repeat rules Outlook can't express.** Export writes such a series as its occurrences, up to
  2,000 of them.
- **The system's Share menu.** Windows 11's Share window lists only apps installed as signed MSIX
  packages, and the Mac's Share menu only apps with a signed extension; GNOME Files and COSMIC
  Files take no menu entry from a package, and a Flatpak or an AppImage can't add one anywhere.
  Instead: **Send to › MailCraft** in Explorer (added for whoever installs or updates MailCraft;
  another user on the computer can copy it into their own `shell:sendto` folder), **Send with
  MailCraft** in Dolphin, Nemo and PCManFM-Qt, and files dropped on MailCraft's Dock icon or
  window.
- **Windows Server 2016, and Windows 10 before version 1709, without a graphics card** (over
  Remote Desktop, a virtual machine without one): the window can't open (#256). MailCraft draws
  with DirectX 12 through wgpu, which needs more than those versions' own software renderer
  has. A graphics card whose driver has DirectX 12 draws it there (over Remote Desktop, with the
  policy that lets its sessions use it), as does Windows 10 version 1709, Windows Server 2019 or
  later.
