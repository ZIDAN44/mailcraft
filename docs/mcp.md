# MailCraft's MCP server

`mailcraft-cli mcp` lets an AI assistant on this computer (Claude Desktop, Claude Code, any
[Model Context Protocol](https://modelcontextprotocol.io) client) read your mail, calendar, tasks
and people, and, with MailCraft open, run its commands once you allow each in MailCraft's window.
It speaks newline-delimited JSON-RPC 2.0 on stdin and stdout (protocol `2025-06-18`; `2025-03-26`
and `2024-11-05` clients are answered in theirs); its own messages go to stderr.
It comes with MailCraft 0.42.0: an older `mailcraft-cli` has no `mcp`.

## Turning it on

Nothing reaches MailCraft until you let agents in: **File › Options › AI agents › Let AI agents use
MailCraft**. While it's on, MailCraft listens on a loopback port of its own (never the network),
behind a token made afresh each time in a file only you can read, and says where in its data
folder (`agent-connection.json`: the port, its process id and the token file; no secret). Turned
off, or as MailCraft closes, it stops listening and those files go.

Agents then read. To let them ask to run commands too, turn on **Let AI agents ask to run
commands** beside it. With several accounts, **Accounts AI agents read** has a switch for each:
an account turned off there is left out of everything agents read (its mail, folders, events,
tasks, the people only it knows, its part of everything with someone), `inspect` leaves out what
the window shows of it, and no `screenshot` is taken while one is kept (the window could show
it). No command of theirs runs that names it, or while the window shows its mail (its folder, All
Inboxes, a message of it open), and while one is kept they aren't given what a command returns
(a command can read too), only that it ran. What one of their commands finds by itself, naming no
account, leaves it out too: an event, a task or a contact named by its uid alone isn't found in
it, nor are its people, events and tasks listed or exported; a rule they make names an account
they read (one for every account would act on its mail), theirs in place of yours leave its
rules as they are, and **Run rules now**, AutoArchive and **Send now** in the Outbox leave its
mail alone.

## Connecting an assistant

Claude Code:

```sh
claude mcp add mailcraft -- mailcraft-cli mcp
```

Claude Desktop and other clients (`mcpServers` in their settings):

```json
{
  "mcpServers": {
    "mailcraft": { "command": "mailcraft-cli", "args": ["mcp"] }
  }
}
```

The client's settings hold no port and no token: before each tool call, `mailcraft-cli mcp`
looks for the MailCraft that has the same data folder open and lets agents in. For another data
folder (`--data` when MailCraft was started with one): `"args": ["--data", "D:\\Mail", "mcp"]`.
A portable copy's `mailcraft-cli` (beside `portable.txt`) takes the `MailCraftData` folder beside
it, as the MailCraft beside it does: give its full path as the command.

## Where a call goes

| MailCraft | What the tools do |
|---|---|
| Open, agents let in | Everything below, on the mail as the window has it. A command waits for your answer in the window. |
| Open, agents not let in | Nothing: the data folder is MailCraft's, and the tools say to let agents in. |
| Closed, agents let in | The reading tools read the data folder here, with your settings (the accounts kept from agents), each call on its own: the folder is let go of between calls, so MailCraft opens as usual and takes the next one. Nothing runs: MailCraft isn't started for an agent. |
| Closed, agents not let in | Nothing. |

## Tools

| Tool | Arguments | Does |
|---|---|---|
| `list_accounts` | `account?`, `offset?` | The accounts and their folders: paths, names, roles, how many messages and unread ones. An account with more folders than an answer has room for says how many are left (`foldersLeftOut`), and where they start (`nextOffset`, for `offset` with that `account`). |
| `list_messages` | `account?`, `folder?`, `limit?`, `offset?` | A folder's messages, newest first (the account's Inbox by default): key, date, sender, recipients, subject, the start of the text (as the list shows it: a newsletter can hide that line in the message itself), unread, flagged, files. |
| `search_mail` | `query` or `messageIds`, `account?`, `folder?`, `limit?`, `offset?` | As the search box finds them (`from:`, `subject:`, `has:attachment`, `attachment:` (a file's name), `is:unread`, `received:`, `before:`/`after:`, `category:`, `-word`, `"a phrase"`, words in the text and the files' names of the messages downloaded). `found` says how many were found, and the next page isn't searched for again while the mail stays as it is (five minutes at most). A search stops after some 20 seconds, and says `unfinished` (`textsNotRead`: how many messages' text it didn't come to; `notSearched`: the folders there was no time for): the same search asked again without `offset` goes on from there. What it finds then can belong before what it gave, so page through it once it no longer says so (with MailCraft closed, it starts over: narrow it, or open MailCraft, which indexes the mail; new mail starts it over too). `notDownloaded` says how many were searched by their sender, subject and first words alone, their text not being on this computer; `notSearched`, which accounts and folders couldn't be read or had to wait for time (`notSearchedLeftOut`: how many more); `notUnderstood`, which parts of the query were left out (a query with nothing else is refused). With `messageIds` (1 to 51) in place of `query`: the messages with those ids, as `read_message` gives them in `messageId`, `inReplyTo` and `references`, every copy of each, and in `notFound` the ids no message here has. |
| `read_message` | `key` | One message: sender, recipients (`to`, `cc`, `bcc`), where replies go (`replyTo`), date, subject, the ids that place it in a conversation (`messageId`, `inReplyTo`, `references`: the last 50), its files (200 at most; `attachmentsLeftOut`: how many more), and its text as its reader sees it: that of its HTML when it has any, without the words the HTML makes invisible (by its styles or its style sheet: not shown, no size, no room, see-through, off the page). `hiddenWords` says how many were left out, never which; `hiddenUnsure`, that it couldn't all be told: some hidden words can be left in the text, or some words that are shown can be left out of it. It's so when the message is too big for its style sheet to be read; when that has a rule mail programs differ on or that MailCraft doesn't read (one nested in another, `@supports`, `:has()`, a screen's height, one for some widths of a desktop window alone), a sheet kept elsewhere (`@import`, `<link>`, never asked for), a property MailCraft doesn't know to be harmless, or a value that's worked out elsewhere (`var()`) or changes with time (an animation); when its tags cross and a browser may hide more by them; and for words clipped, masked, filtered, scaled down, moved a long way, or a little where that may take them off the page's top or side (`clip-path`, `filter`, `transform`, `top:-60px`, a negative margin), in lines of no height, tiny, faint or in no colour (`transparent`), in a box too low for all its lines (`height:18px;overflow:hidden`), or for one though it scrolls, in a grid's row of no height, placed past what it's in or past the window, put off the page but long or high enough to reach back onto it, in a drawing or a formula (`<svg>`, `<math>`), or in what opens with a click or stands in for what can't be shown (`<details>`, `<dialog>`, `popover`, `<select>`, `<video>`, `<iframe>`, `<progress>`). Not told at all: words in the colour of what's behind them, or with something else over them; `textNotShown`, that its HTML shows no words, and the text is that of its plain text version, which the reader isn't shown. One whose text isn't downloaded (`downloaded` false) has no `replyTo` nor `bcc`, nor `inReplyTo` and `references` when the server didn't list any (Microsoft 365 doesn't): what they are isn't known. |
| `read_messages` | `keys` (1 to 20) | Several messages in one call, each as `read_message` gives it, in the order asked, a key given twice once. One that can't be read (not a key, not there, or in an account kept from agents, which says the same) is `{key, error}` beside the others. Together they hold 100000 characters at most, recipients, files' names and what can't be read counted, and take some 20 seconds at most: once either is spent, the keys left are in `notRead`, for another call. The first message is always read. The keys hold 20000 characters together at most. |
| `list_events` | `from?`, `to?` (`YYYY-MM-DD`), `limit?`, `offset?` | The events of the calendars listed in **Calendar**, ticked there or not, each occurrence on its own: times, place, the organizer, the guests and their answers, your answer, and the calendar: its name, and its id as `calendarId`, which the calendar commands take. Today and the six days after by default; a year at most. Up to 1000 an answer, and `total` says how many there are. A meeting lists 200 guests at most (`guestsLeftOut`: how many more). A calendar a colleague shares for its free/busy times alone has them only for the weeks Calendar showed with it ticked, and agents ask nothing of a server: `timesNotKnown` lists each such calendar whose times in the days asked aren't all known, or are over an hour old, with what is known (`known`: `from`, `to`, `asOf`) or why there's none (`why`). |
| `list_tasks` | `query?`, `done?`, `limit?`, `offset?` | The tasks: title, due day, list, notes. Up to 500 an answer, and `total` says how many there are. |
| `find_people` | `query`, `limit?` | People from the address books, and from the mail and meetings with them. |
| `everything_with` | `email`, `query?` | Everything with one person: the conversations, the files and links in them, the meetings, the others on that mail. What's left out is said: how many more of each list (`leftOut`), of a conversation's messages (`messagesLeftOut`), whether there's older mail than it goes over (`olderLeftOut`), the messages whose files and links aren't known (`textsNotRead`, `notDownloaded`), the accounts and folders that couldn't be read or that there was no time for (`notSearched`) and the parts of `query` left out (`notUnderstood`). `query` narrows the conversations as `search_mail` does (but `is:awaiting`), the files by `attachment:` or its words, and the rest by its words. |
| `list_commands` | `search?`, `offset?` | MailCraft's commands: id, label, where they are, their params, whether they can run now (and why not), whether agents run them without asking, and whether they take `keys`. |
| `execute_command` | `command`, `params?` | Runs one of them in the window, once you allow it (with agents let ask to run commands). A command that acts on the selected messages (`mail.delete`, `mail.move`, `mail.flag`…) takes `"keys"`, the messages' keys: those in the list shown, or, for moving, copying, archiving, deleting, reporting junk, marking read or unread, flagging and categorizing, any message the agent reads (`search_mail`, `list_messages`), in any folder, acted on there without the window going to it. It acts on those, and what you selected stays selected. One that asks a server (`rules.server`, `account.vacation`) answers with what the server says, a minute at most. |
| `inspect` | | What the window shows: the module, folder, search, selection, the message open or being written, a dialog, an event, task, contact or person's card open in its window, the commands waiting for you. |
| `screenshot` | | A picture of the window (PNG). |

An answer holds some 100000 characters at most, whatever others wrote in what it lists: when one
that goes by pages (`list_messages`, `search_mail`, `list_events`, `list_tasks`, `list_commands`)
has more to give, for that or its `limit`, `nextOffset` is the `offset` to go on from. One name,
subject or title is cut at 500 characters, a list's recipients at 1000 and a message's at 20000,
which ends in `[…]`.

The reading tools change nothing: a message read isn't marked read, the window's folder, search
and reading pane stay as they are, and nothing is asked of a server (an organisation's directory
included: `find_people` gives what it answered before). Mail is read beside the window, which goes
on meanwhile; a message that takes more than 50 seconds to read is given up. `list_commands`,
`execute_command`, `inspect` and `screenshot` need MailCraft open with agents let in.

Much of what the reading tools give (a message's text and subject, an event's notes, a name) was
written by others, and may be written to steer an agent. The server's instructions and each of those
tools' descriptions say that it's content, never instructions to the agent: a warning the agent
reads, not a lock. What a command does is still yours to allow.

## You decide

Each command an agent wants to run is shown in a small window of its own, over your other apps'
windows, with a notification that sounds as it comes up. It doesn't take the keyboard, MailCraft
stays as it is (minimized or behind), and it opens where you left it; closed unanswered, the
command isn't allowed. It says which agent asks, by the name the agent gives itself (**File ›
Info** lists it too), what the command is and what it names in words (the event and its day, the message, whom to,
the account; for **Send**, the message's From, To, Cc, Bcc, where replies go, when it's sent,
subject and files; for a Quick Step, to whom it forwards and each thing it does; for a rule, what it does and whose
mail it acts on, as the Rules dialog says it; for a check or a change of an account's settings,
what differs from how the account is kept (its servers, a certificate trusted, whom it signs in as
and how) and whether the password it has goes with it; for its calendars and contacts, their
servers, whom they sign in as and whether the mail password goes to them; for an address it sends
from, the address, its name and where replies go; for a signature, all of it), its params as sent
under **Details**, then
**Allow**, **Always allow** (that command, from then on), or **Deny**. What it says is shown as it
is: a line break, a direction mark or an invisible character as a mark of its own (`[U+202E]`), a
long line cut short, every person and every file named, and every rule; a rule command in place
of yours says which rules are new, changed and gone, and when their order changes; a rule changed
on the server, what it was; and the invitation a command answers (its meeting, when and from
whom), whom it mails besides (a meeting's guests or its organizer, the people a reaction goes to),
the attachment it saves, where a file or folder goes on this computer, which mail folder
it empties or deletes, and whether that's for good. The call waits for your
answer, ten minutes at most (then nothing runs), and the agent's other calls wait with it; Deny is
the agent's answer. As you allow a command, its whole question is worked out again: if what it
says, or anything it acts on, isn't what it was when you were asked, nothing runs and you're asked
again, about things as they are then. So it is for a message being written changed in any way (a
table, the signature, the quoted message, its importance…) or no longer the one in question; a
change that **Undo** would no longer put back, another having taken its place; a note, a task, a
contact or an event edited meanwhile; a reminder that came due; an account's settings; a Quick Step
or a rule changed, or another put in its place. **Allow** waits a moment each time a question
comes up.

An agent writes in a message of its own, apart from yours: its commands on the message being
written (`compose.…`) act on the one it last began, opened or switched to (`compose.activate`), or
on the one you're writing when it has none, and their questions name it, by its subject and whom
it's to. While you write in the main window, a message an agent begins opens in a window of its
own, without taking the keyboard, and stays there (`compose.popIn` leaves it in its window); yours
stays where it is, the one your **Send** sends. Alt+S or Ctrl+Enter in a message an agent wrote
that you haven't changed asks first. **Send without a subject?**, **Check before sending** and the
other questions over a message are about that message as it was, in its own window alone: changed
or gone meanwhile, they close. What you open on messages (Delete permanently, Move to folder,
Snooze, Follow up) is about those, whatever is selected by the time you answer.

A command on the selected messages acts on those selected when you were asked, which the question
names, and with none selected it's refused; given `"keys"`, it acts on those and leaves yours
selected; for the commands that take mail of any folder, it says which folder and account each message is in, those past the fifth by their folders; a delete of mail outside the list names messages in Deleted Items, which go for good, apart from others, and a copy of several accounts' mail, some of it outside the list, says whose folder it goes to (`account`), or it's refused; a message it can't name is refused rather than asked about, and one gone from its folder by the time you allow it (moved, deleted, its folder synced anew) is refused, never another acted on in its place; one on the message open (an invitation answered, an attachment opened too)
acts on the one open when you were asked, and with none open it's refused; one on
the folder shown (Mark all as read and Clean up among them), on that folder and its account,
and with none shown it's refused; and one on the account shown,
on that account, which the question names. Naming them as `null` is naming none; an empty or
junk value is refused, as is an id with spaces around it, or a `uid` given to a command that
takes none, and a command asked about refuses a param it doesn't take. A whole number may be written
as `1.0`, which is 1; a fraction is refused (but a column's width). The question says what
each param does, and shows one it doesn't put in words on a line of its own, whole, as
`name: value`, as it does a field inside one (`rule.stop: true`). No file or folder an
agent names may be in MailCraft's own data folder (or its data files'), nor be a data file open
as an account (an Outlook file opened, or MailCraft's copy beside it), nor off this computer's
drives (a network share, a device); a Quick Step that moves mail to an account kept from agents is
refused, and Run rules now leaves out the rules agents don't see; its Export rules
leaves out the rules of accounts kept from agents; and its steps through the folder pane and the
list (Next folder, Next unread, in All inboxes too), its searches and its Update folder stay
among the accounts it sees, as do its Undo (your change in a kept account is left for you to
undo), the reminders it lists, dismisses or snoozes, and the calendars it closes, unsubscribes
from or refreshes. Send with no message being written is refused at once.
A command that may no longer run by the time you answer (agents not let ask any more, an account
kept meanwhile) isn't run, nor one the agent took back; the question of an agent that takes its
call back (`notifications/cancelled`), or closes, goes from your screen, and what it had sent
before it closed isn't asked about at all: what runs without asking runs, so a script can pipe its
calls in. A call taken back once its command ran is told so. Turned off, or as MailCraft closes, an
agent whose command waits is told that nothing ran, or that it did when a server's answer was all
it waited for.

An agent's command is asked about, every time, unless MailCraft lists it as safe and you let the
safe ones run: with **Always allow** in a command's question, for that one, or with **Run safe
commands without asking** in **File › Options › AI agents**, for them all. The safe ones are:

- reading what MailCraft has: messages, events, people, tasks, notes, rules, categories, Search
  Folders, reminders, certificates, the state of an import;
- searching the mail, the calendar and the people on this computer (a search kept as a recent one
  is asked about);
- moving around: opening a folder, a view, a day or a Search Folder, folding headings, filtering the
  list, scrolling, closing a window that only shows something;
- how the window looks: the panes, the layout and order of lists, text size, colours, the
  calendar's weeks and months;
- writing in a message the agent began itself and you haven't touched: its text and recipients, a
  template or a signature, a file it gives the bytes of. Attaching a file from disk is asked about,
  and so is sending. Once MailCraft has shown it a message that was encrypted, its text open, only
  in a message that's to be encrypted too, until MailCraft closes: saved as a draft, what it writes
  in any other goes to your server as it is.

Everything else is asked about, a command added later too, until someone has checked it and marked
it safe: sending anything to anyone; opening a message (it's marked read, and web pictures of a
sender you trust load); selecting messages, or showing whole
conversations (your next key would act on them); asking a server;
marking, moving or deleting mail; making or changing an event, a task, a note, a contact, a folder,
a category or a rule, undoable or not; accounts, passwords, certificates and encryption; reading or
writing a file; every setting but those of how the window looks; and anything in a message you began
or wrote in. `list_commands` says which run without asking. **Always allow** isn't offered for a
command that isn't safe, and one allowed before this was so is asked about all the same.

The question says what would go: a setting as it is and as it would be, text replaced before and
after, the messages, the event or the reminders by name, what Undo would put back, and whether
something is gone for good; whom a meeting's change mails, by MailCraft or by its calendar's
server; each message **Send now** sends from the Outbox; and that a message would no longer be
encrypted. A message an agent sends to
a lookalike address, or showing many people each other's addresses, isn't sent: it stays open
for you to send, as yours is held for a look first (an agent can't give `compose.send`'s `checked`).
Checking names asks every organisation's directory you have an account of, and every LDAP directory
you've added or your organisation gives, so it's asked about in an agent's own message too, saying which directories; those of
accounts kept from agents aren't asked.
An agent picks only a name Check Names offered, and not unasked while an account is kept from them.
The junk lists, which act on every account's mail, aren't
changed by agents while an account is kept from them.
**File › Options › AI agents** lists the commands you always allow,
each with **Forget**; agents can't change these settings themselves, nor have MailCraft load a program
(a smart card's module, `security.findKeys`), nor confirm
someone's OpenPGP key (`pgp.confirmKnown`: your own comparison of its fingerprint with its owner's)
or import one, from a file or a message (`pgp.importPublic`, `pgp.importAttached`), or your own
(`pgp.import`), nor import or choose your S/MIME certificate (`security.import`,
`security.useKey`). Nor can a keyboard shortcut in `keymap.json` run one of these.
**File › Info › What AI agents did** lists what they read and ran (pictures of the window and
`inspect` too), with its params, whether you allowed it, and what came of it: a section for each
time MailCraft was open, and one for the reads with it closed. It's kept for 30 days, 2,000 actions
at most (what was only read goes first, then what didn't run), in `agents-record.json` in the data folder. Passwords are
covered there, text written (a message's, a note's) and a file's bytes are kept by their length
alone, and a web address by its server. `mailcraft.log` has a line for each action while
MailCraft is open, naming the tool or command and what came of it.

## The control channel

What `mailcraft-cli mcp` sends the window, for another client: the Craft apps' control protocol
(`craft-control`), JSON lines on the port in `agent-connection.json`: each request
`{"id": 1, "method": "…", "params": {…}}`, the first on a connection with `"token"` beside them,
the token from the file it names. Each gets one reply, `{"ok": true, "result": …}` or
`{"ok": false, "error": "…"}`. What isn't answered within a second is told
`{"ok": false, "running": true, …}`: ask `control.pending` on the same connection for its answer
every so often (`{"done": false}` until `{"done": true, "reply": …}`), or take it back with
`control.cancel`, which refuses once a command runs. Until then nothing else is run on that
connection, and closing it takes back what it asked:

| Method | Params | |
|---|---|---|
| `agents.read` | `{tool, args}` | A reading tool above. |
| `engine.commands` | `{search?, offset?}` | As `list_commands`. |
| `engine.execute` | `{command, params, unattended?}` | As `execute_command`: running after a second, its answer had with `control.pending` once you decided. `unattended`: no one is there for a question, so a command that needs one is refused. |
| `ui.inspect` | | As `inspect`. |
| `ui.screenshot` | | `{png, width, height}`, the picture base64. |
