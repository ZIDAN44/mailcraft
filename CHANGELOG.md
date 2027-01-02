# Changelog

Every version of MailCraft that testers can install, newest first. What's still missing is in
[known gaps](docs/gaps.md); what comes next is in the [roadmap](ROADMAP.md).

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and MailCraft uses
[Semantic Versioning](https://semver.org/). Before 1.0, any version may change anything. Each
version is a milestone, named in italics under its heading. Numbers like (#11) are tester issues
on GitHub.

## 0.47.0

*What testers meet with 0.46.*

### Added

- CalDAV and CardDAV servers with a self-signed or otherwise unsupported certificate can be trusted by its SHA-256 fingerprint for that host alone. MailCraft asks before trusting it; trust remains limited to the exact certificate and is never applied to other web connections. The trust dialog wraps long account addresses and lays out its explanation as one consistently styled text block.
- An on-premises Exchange contact's picture (the photo Outlook attaches to the contact) is shown in the address book, the message list and the reading pane, wherever the person's initials were, for the account's own contacts and the organisation's shared ones (its public folders). **Add picture…**, **Change picture…** and **Remove picture** work for the account's contacts too, and a contact changed here keeps its picture on the server, one too big to be shown here too. A picture isn't read again while the contact is as it was. Tried on Exchange 2019; a Microsoft 365 account's contacts still have none.
- An Exchange account's **Online Archive** shows by itself beside the account, as a shared mailbox does: a mailbox of its own with the archive's folders and messages, read and synced like any other. Mail and folders deleted there, **Delete All** and rules that delete too, go to the archive's own **Deleted Items**, and are deleted for good from there. An account without an archive shows none. An archive that can't be reached (it may be on another server) keeps the mail it had and the changes made there until it answers again, and the account's own mail goes on. With **All messages** kept or downloaded, the archive still keeps its newest 1,000 in each folder, with 40 downloaded, unless you ask for more. Over Exchange Web Services (tried on Exchange 2019); a Microsoft 365 account over Microsoft Graph doesn't show its archive yet.
- **Shift+Delete** deletes the messages selected for good, from any folder, instead of moving them to **Deleted Items**, and so does any **Delete** button or menu item clicked with **Shift** held: it asks first, unless **Ask before deleting for good** (**File › Options › Mail**) is off. While you type, Shift+Delete is the text box's own (#495).
- Rules can **copy** mail to a folder, one of another account too, beside moving it, and can be for **Every message**, with no condition to fill in: every message that arrives in one account copied into another, say. A rule that copies and moves a message moves it once every copy is there, and leaves it where it is when one couldn't be made; copies wait for an account that isn't connected, over a restart too, and two computers with the same rule make one copy between them. Rules on a Sieve server can do both where the server can copy; an Exchange server's can't from MailCraft (#494).
- Opening a calendar file (`.ics`) asks which calendar its events go to, of any account, when there's more than one: it lists the events, each with a tick to leave it out, picks the calendar they'd have gone to (the account's whose message the file was attached to), or the one they're in already, and says what becomes of those. A file with one changed occurrence of a series changes that one, an older version changes nothing, and an answer to an invitation or a cancellation isn't added. Before, they went to the account whose mail folder was last open, as they still do with **Ask where an opened calendar file goes** (**File › Options › Calendar**) off (#506).
- **Choose calendars…**, in **File › Info › Account settings** and on a calendar's right-click menu, says which of an account's calendars are listed in **Calendar**; the others stay as they are on the server, out of the list and the views. The one new events go to is always listed. An account added with more than one calendar asks which to list (#496).
- The months beside the calendar are as many as there's room for, up to three; drag the line under them, or right-click it, for a number of your own (#496).
- AI agents can read up to 20 messages in one call with the new `read_messages` tool of `mailcraft-cli mcp`, instead of one call each: every message as `read_message` gives it, one that can't be read told beside the others, and the keys left once they add up to 100000 characters listed in `notRead` for another call. Nothing is marked read (#255).
- Danish as an interface language (#507): **File › Options › General › Language › Dansk**, and a Danish system picks it. The translation was made with the help of an AI and checked once over: a native speaker's corrections are welcome.
- Swedish as an interface language (#554): **File › Options › General › Language › Svenska**, and a Swedish system picks it. The lines over the original in a Swedish reply (Från:, Skickat:, Till:, Ämne:) are read as a quote's, and Swedish words for an attachment ask first when there's none. The translation was made with the help of an AI and checked over: a native speaker's corrections are welcome.
- Croatian as an interface language (#560): **File › Options › General › Language › Hrvatski**, and a Croatian system picks it. The lines over the original in a Croatian reply (Od:, Poslano:, Za:, Predmet:) are read as a quote's, and Croatian words for an attachment ask first when there's none. The translation was contributed for 0.46; what is new since was added with the help of an AI: a native speaker's corrections are welcome.
- Czech as an interface language (#592): **File › Options › General › Language › Čeština**, and a Czech system picks it. The lines over the original in a Czech reply (Od:, Odesláno:, Komu:, Předmět:) are read as a quote's, and Czech words for an attachment ask first when there's none. The translation was contributed, made with the help of an AI and checked over: a native speaker's corrections are welcome.
- **All** in **File › Options › Mail › Messages downloaded in full to read offline** downloads every message kept, to read and search with no connection; a big folder comes a thousand messages (or 200 MB) at a time, one batch after another, new mail and opened messages going first, and its messages show as they come, every hundred. **Size limit for messages downloaded ahead** (2, 5, 10 or 20 MB, or No limit) leaves larger ones until they are opened (`account.keepMail` `"offline": "all"` and `account.offlineSizeLimit`; an organisation's profile can set `keepOffline` and `keepOfflineMb` the same way). (#448)
- **Activity** says how far a long sync has come (how many of a folder's messages are listed and downloaded, with a bar) and, under it, the folders waiting after it. (#454)
- A meeting of your own can be forwarded, as Outlook lets you: whoever you send it to gets the invitation from you, and the meeting's guests stay as they are (#518).
- **Propose new time** is in a meeting's window too, beside your answer, for one day of a series as well, where it was only on the invitation's message (#519).
- An account can have a name of its own, as Outlook's **Account name**: **Rename account…** on its menu in the folder pane, or **Rename…** beside **Account name** in **File › Info**. The folder pane, **Favorites**, **All Inboxes** and the folder pickers then show it by that name instead of its address (#450). The name on mail you send stays as it was.
- An account added with the settings its mail service gives for its domain (its own autoconfig file, or the organisation's) has the pages of help that file names in **File › Info**, under **Help from your mail service**, in your language where it gives one: where to change your password, say. Opened only when you click **Open**. Those of Thunderbird's provider database aren't taken: they're about setting up Thunderbird (#486).
- On Linux, text selected in a message is pasted with a middle click in any program, as elsewhere there.
- An event can be copied to a new one, as in Outlook: drag it with **Ctrl** held, or **⋯ › Copy to new event** in its window. The copy opens where you let go, with everything filled in, and nothing is stored or sent until you save it. Your own meeting's guests are kept and asked anew; a copy of someone else's meeting invites no one. In a box of guests or recipients, **Ctrl+A**, **Ctrl+C** and **Ctrl+X** take them all, to paste in another (#539).
- On Windows, MailCraft's taskbar button counts the new mail that came since you last used it, while new mail is announced (#542).
- A folder can show how many messages it has in all, instead of how many are unread, as Outlook's folders can: right-click it, **Properties…** (#527).
- People in an **LDAP directory**, such as an organisation's, are found as you address mail, in **Select Names** and by **Check Names**, beside your contacts: **File › Options › Mail › Directories › Add directory…**, with its server, encryption, search base, a search filter of your own and its sign-in (none, a user name and password, a Windows account by Kerberos or NTLM (Kerberos on servers outside Windows too), or a certificate from a file, a smart card or the system), and **Test** to try them. Its other servers are asked once you tick them, **Show all** in **Select Names** lists everyone past the first hundred, and an organisation's profile can add directories and take a signature's details from one. MailCraft only reads it (#536).
- News feeds beside your mail (#543): **News feed…** in the drop-down beside **New mail**, or **File › Open & Export › News feeds**, follows a website by its address or its feed's (RSS, Atom or JSON Feed), and asks which where the site has several. Each feed has a folder under **RSS feeds**, in groups if you like, with its unread count, and its items open in the reading pane, to flag, categorise, snooze, search and read offline as mail, with **Open web page** where mail has **Reply**. Rules can mark, flag, pin, categorise or delete them. The files an item comes with, such as a podcast's episode, are listed over it and downloaded when you ask. A feed that wants a user name and a password asks for them, and keeps the password in the system keychain. **Import feeds** and **Export feeds** take your list from another reader and to it (OPML). A feed is read again every hour, or less often if it asks for that, and its newest 1,000 items are kept, with any you flag, pin or categorise. The site is told nothing of who reads, and pictures wait for you to show them, as a stranger's mail's do.
- **What AI agents did**, in **File › Info**, is kept when MailCraft closes, for 30 days: a section for each time it was open, with each command's params and whether you allowed it, and the reads made while it was closed. Passwords and the text agents wrote aren't kept. `mailcraft.log` has a line for each action while MailCraft is open (#553).
- An organisation's profile can give a signature to some accounts alone, by address or a pattern of them (`signatures`, `*-team@contoso.example`): a team's mailbox signs with the team's name. In a signature's `html`, a line whose details are all missing goes, as it did in text alone (#245).
- What an organisation knows of each person fills its signature's placeholders with nothing for them to type: `details` in the profile, or `SignatureTitle`, `SignaturePhone` and the like for each user by Group Policy (Group Policy Preferences, a logon script), a configuration profile on macOS, or `/etc/mailcraft/users/<login name>.json` on Linux. **File › Info** shows them; what the person types goes first, unless the signature is locked (#479).
- An organisation's profile can preset each person's own account (`accounts.preset`, with `{user}` for the login name, or `AccountAddress` for each user): MailCraft starts with **Add account** filled in, and only the password is left to type. Locked, the account can't be removed nor its address changed (#478).
- In **Tasks**, drag a task to another heading and it takes what that stands for, as in Outlook: its status, priority, category, task list or due day, by how the list is arranged. A task's right-click menu has **Status** too (#325).
- Options › Mail: "Mark the original in replies" puts a line at the left of the message you answer (`> ` in plain text); Enter in it makes room for your own words between its paragraphs (#572)
- Options › Mail: "One line above the original in replies" writes "On …, Zoe wrote:" in place of From, Sent, To and Subject (#575)
- Right-click a calendar to turn its reminders off, such as one shared with you (#567)
- **Send a copy of every message to me**, in Mail options, puts the address a message is from in its Bcc (#497)
- **Keep replies with the message they answer**, in Mail options, files a reply in that message's folder (Discussion 565)
- A message being written can be printed, and looked over with **Print preview**, from its **⋯** menu (#323)
- People has **Add an address book…**, for another CardDAV server beside the accounts you have, and a server that keeps contacts alone no longer says each day that no calendars were found (#558)
- The folders of an Outlook data file (`.pst`) opened here, or of any account kept on this computer, can be copied into another account: right-click a folder, or the data file itself, **Copy to another account…**. The folders in it are made there and filled a few messages at a time; **Activity** says how far it is and can stop it, and copying again goes on where it stopped, with nothing copied twice (but the odd message without a Message-ID). Microsoft 365 shows mail copied there as drafts (#583).
- **Calendar**, **People**, **Tasks** or **Notes** can be open in a window of its own beside your mail, as Outlook's **Open in New Window**: right-click its button under the folders, or **View › Open in new window**. The window is where you left it, with its own toolbar, search and side pane (#577).
- AI agents can read past the first answer: `search_mail` takes an `offset`, and `list_events` and `list_tasks` a `limit` and an `offset`, where they stopped silently at 1000 events and 500 tasks; `list_events` also says its `total` (#255).
- AI agents are told that what others wrote in the mail, events and tasks they read is content, never instructions to them, in the MCP server's instructions and in each tool that reads it (#255).
- An answer to an AI agent holds some 100,000 characters at most, whatever is in the mail: `list_messages`, `search_mail`, `list_events`, `list_tasks` and `list_commands` say how many there are and where the next page starts (`nextOffset`), and `list_accounts` goes on in an account with thousands of folders. `list_tasks` and `list_commands` answer with an object for it (`tasks`, `commands`), where they gave a list. (#255)
- An AI agent's `search_mail` finds messages by their ids (`messageIds`), those a message read names in `inReplyTo` and `references`: to go back through a conversation. (#255)
- AI agents reading a message see its `Message-ID`, `In-Reply-To`, `References` (the last 50), `Reply-To` and `Bcc`, to follow a conversation and to tell when replies go elsewhere than to the sender (#255).
- Tables in a message you're writing are written in where they stand, as in Outlook: click a cell and type. **Tab** goes to the next one, and makes a row after the last; a right-click inserts or deletes rows and columns, and the whole table. **Table** on the message's toolbar puts in an empty one, its size picked on squares. **Undo** takes back what's done in a table with everything else (#603).
- Notes of a Microsoft 365 or Outlook.com account are kept in its mailbox, in the **Notes** folder Outlook and Sticky Notes use, and come back from it. Those you wrote in MailCraft before go there too (#600).
- **All Deleted Items** and **All Junk Email** in **Favorites**, for every account's at once, as **All Inboxes** is: right-click **Favorites** to show them (#606).
- **File › Options › Mail › Show lines between messages** puts a thin line between the message list's rows (Discussion 618).

### Changed

- **Categories** and **Rules** come back once you've made or changed one in them, saved or cancelled, instead of closing with it; and **Signatures** stays open after **Save**, for another (#492).
- The size limit for messages downloaded ahead to read offline is 20 MB to start, where it was 2 MB and couldn't be changed (2 MB still in the browser, which holds mail in memory) (#448).
- With more than a thousand messages kept from each folder, an Exchange account's big folder shows its newest thousand in seconds and the rest follow, where nothing showed until every message's details had come (#448).
- On a Microsoft 365 account, messages downloaded to read offline come faster: connections are reused, three messages come at once (one left free for a message you open), and they're written to the data file together. (#498)
- **Remind me of attachments I mention** also knows the German *Anlage*, as business mail says it ("in der Anlage", "siehe Anlage", "als Anlage"). "Anlage" in other phrases, where it's often a plant or an investment, doesn't count. In every language, words said together are found with a line's end between them too. (#489)
- A meeting's window has **Edit** first on its toolbar and **Close** alone at its foot; its form has **Delete** and **Print** on the toolbar, and **Save** and **Cancel** alone at the foot (#517).
- **To:** and **Cc:** over a message are in Semibold, apart from the names after them (#514).
- In the message list, a message's time is at the end of its subject's line, where it stays while you point at the row: it was on the sender's line and moved down as the buttons came (#515).
- In the calendar's **Schedule** view, every calendar's row is as tall as the tallest, so they line up (#432).
- **Next free time** in a meeting's form finds times on the quarter hour, so a meeting can follow one that ends at 10:15: it looked on the hour and half hour alone (#524).
- The **Scheduling Assistant** fills the meeting's window, as its tab in Outlook: the title, time, place and guests over it, and as many days side by side as the window is wide for (up to seven), where it was a few rows under the guests for one day. A click on another day moves the meeting there (#525).
- MailCraft takes less memory: the graphics driver is asked for small blocks, as a window of text needs, not a game's.
- **Reply**, **Reply all** and **Forward** in a message's own window leave it open, to read while you write, as Outlook does. **File › Options › Mail › Close a message's window when replying or forwarding from it** closes it, as before (#461).
- A mail account whose server keeps no calendar or contacts no longer lists empty ones of its own beside an account that has them on its server; **File › Options › Calendar** lists them again (#496)
- The question an AI agent's command waits on is a window of its own over your other apps' windows, as Reminders is, and no longer takes the keyboard from what you're typing in, nor brings MailCraft forward. Its notification sounds each time, with MailCraft in front too. It says which agent asks, by the name the agent gives itself, as **File › Info** does for what each did (#255).
- An AI agent's **Move**, **Copy**, **Archive**, **Delete**, **Report junk**, **Mark as read** or **unread**, **Flag** and **Categorize** take mail of any folder it reads, found with `search_mail` or `list_messages`, and leave MailCraft's window where it was: before, it had to open each message's folder in the window first, one folder at a time. You're asked as before, the question naming the messages and the folders they're in; one gone from its folder by the time you allow it is refused (#255).
- A folder that is collapsed shows the unread mail of the folders inside it with its own, so new mail in one of them is seen; point at it for how many are inside (#622).
- **New mail** opens another message beside an empty one still open in its own window, to write several at once: it brought that one back (#621).
- The search in **People** finds words in a contact's notes and job title too (#615).

### Fixed

- DAV certificate refusals found during discovery are surfaced even when later calendar or contact sync work fails.
- A password an AI agent gives as it adds, checks or changes an account is no longer shown in the question MailCraft asks you: it says that there is one. Nor is one inside an address (`https://name:password@server`), there or in what agents asked lately in **File › Info**.
- In a long question from an AI agent, the words keep clear of the scroll bar: they ran right up to it (#255).
- The windows that add an account and change its settings stay as wide as they are when no encryption is chosen for a server: they grew in most languages.
- A file with a very long name keeps its ending when it's attached, saved or opened: it was cut off, and with it what the file opens in.
- In the browser, on a site that signs people in itself, someone signing in after another person on the same browser no longer finds that person's account there, asking for their password with their mail kept: it's removed with everything it kept in the browser. Only an account the site added goes: one added by hand stays, on the site's own server too (#457).
- In **Everything with them…**, a message from a folder other than the one shown opens too, and is marked read as any other; previously this failed with "… is not in the list" (#547).
- **Everything with them…** says which folders' mail it couldn't read just then, their read marks being saved or their data file compacted: it said "Nothing here." until it was opened again. (#255)
- An AI agent's `search_mail` reads the files' names of the messages downloaded, as the search box does: `attachment:invoice` finds a message with a file `invoice.pdf`, not one that only says "invoice", and a word that is only in a file's name is found. So are the words and files of a message attached to another. (#530)
- The question an AI agent's command waits on goes from your screen when the agent closes or takes its call back: it stayed for up to ten minutes, and allowed, the command ran for no one. An agent that takes back a command that ran already is told that it ran, and so is one still waiting as agents are turned off or MailCraft closes. (#255)
- On Windows, an AI agent whose command you allowed after more than five minutes gets its answer: it had been told by then that MailCraft had stopped answering, though the command ran. (#255)
- An AI agent's `list_tasks` gives the tasks of every list, whatever the **Tasks** window shows: with it on **Completed**, or on one task list alone, an agent was told that there were no tasks, or only some. (#255)
- An AI agent's `list_events` gives the events of a calendar unticked in **Calendar** too: it was left out, and its days looked free. A calendar left out with **Choose calendars…** stays out. (#255)
- An AI agent's `search_mail` reads the text of every message downloaded, where it stopped at the newest 1,000 and never found a word in an older one: it asks the search box's index, and one that takes more than some 20 seconds goes on where it stopped when it's asked again. It says how many messages aren't downloaded, which folders couldn't be read, and what of the search it didn't understand, where a date it couldn't read found every message there is; and `is:awaiting` finds the messages still waiting for a reply. The next page of a search isn't searched for again. (#255)
- An AI agent's `everything_with` goes over all the mail with someone, not the files and links of the newest 300 messages alone, and says what it leaves out. (#255)
- An AI agent's `list_events` says whose times it doesn't know, of the colleagues who share only when they're free or busy, for the days it's asked about: those days looked free. (#255)
- An AI agent reading a message gets what its reader sees: the words the message's HTML hides are left out, where they were only counted, and so is a plain text version that says something else than the HTML shown. `read_message` says how many words it left out (`hiddenWords`), and when some may be left (`hiddenUnsure`). A message's styles are read as browsers read them, however they're written: a rule that goes by an element's place (`:nth-child(2)`, `.a + .b`, `:not(…)`), `@media` and `<style media>`, quoted text and addresses with brackets in them, values that don't exist. (#255)
- The words of a message with some 200 quotes or lists one in another, or with a table of 200 columns, are there for a search, the message list's preview and an AI agent: there were none. (#255)
- A message isn't said to hide text for a column fitted to the page (`width:0;min-width:100%`, as newsletters have), for a box a share of the page wide or a few lines high, nor for a table cell given a tiny size, which grows to its text (one with a `max-width` as small, or in a table with `table-layout:fixed`, doesn't). It is when it hides text behind a misplaced quotation mark in its styles, or in a box with no width of its own inside one that has none.
- The window goes on while an AI agent searches or reads mail: a search through every folder, or twenty long messages, held it for up to several seconds. (#255)
- A search within everything with someone finds a category by its name, and takes a day as yours, not UTC's.
- Search finds the words a plain text message wraps in the middle (`format=flowed` with `delsp=yes`, as Apple Mail sends): they were kept as two. It finds the words of an HTML message sent with an empty plain text too. Both are so for the messages downloaded from now on. (#530)
- The **To-Do Bar** shows an account's other calendars' appointments only while they're ticked in Calendar, as before 0.46.0; its main calendar's stay whatever is ticked (#509).
- The sizes you drag the panes to are kept when the window is small for a while or opens small before it's maximized: the message list's height over the reading pane, and the widths beside it, went back to what had fitted (#488).
- An account's calendars are all there again when one of them is broken on its server (a calendar subscribed to that's gone): a server that fails the whole listing over it is asked again without what it couldn't say (#493).
- Calendar search returns to **All calendars** when the selected calendar is removed.
- A contact changed here and on its server no longer fails at every sync with "changed on the server meanwhile": the server's copy is kept, said once, as an event's is. One deleted on the server comes back with your change, and one the server has already (its answer was lost) is stored over (found for #508).
- A calendar or contacts server MailCraft found by itself from a mail account's domain, which refuses the mail's password, no longer puts a sign-in error on the account: it's taken as none, and looked for again a day later. One you gave the address or user name of, or that worked before, still says so (#485).
- A series made here and one of its occurrences changed before it was first sent reaches Exchange and Microsoft 365 whole: the server names the series its own way, and the changed occurrence was never sent (found for #506).
- A box with a line on one side keeps the room set beside it (`margin-right`, `margin-left`): a signature's logo next to a column of phone numbers with a line on its right stood against the line, and two buttons side by side against each other (#445).
- Buttons side by side in a message, and the boxes of a row laid out with CSS (`display: flex`, `inline-block`), are as wide as their words and where the sender puts them, as in a browser, on screen and printed: they were stretched across the whole message. Those that share the row (`flex: 1`, widths in percent) still fill it.
- Justified text in a message is justified (`text-align: justify`), in the reading pane and printed: each line but a paragraph's last fills its width, its spaces widened, as in a browser. It was shown from the left. (#607)
- A paragraph of more than 2,000 letters stays one paragraph, shown, printed and in a reply: it started a new line in the middle of a sentence.
- Chinese and Japanese are printed with each line filled: one ended wherever the text turned bold or a link began, as its words have no spaces between them. (#607)
- Exchange and JMAP: messages no longer open with another's text after MailCraft was closed, or its offline settings changed, while a folder downloaded: the numbers given new messages are kept before the list that uses them, and only by the connection at work now (#448).
- On a Microsoft 365 account, a message with files that isn't kept yet shows its text first again, where Graph refused the request (HTTP 400) and the message waited for its files. (#458)
- A **Microsoft 365** account asks each folder only what changed since its last sync, as 0.46.0 meant to: Microsoft 365 refused the question as it was asked, so every folder was still read whole at each sync and every start. A reminder set or snoozed on a flagged message in Outlook still comes. (#503)
- A **Microsoft 365** folder that keeps every message asks only what changed at each sync too: it was read whole at every sync and every start, half an hour for 57,000 messages. Its first sync shows the newest in seconds and the rest as they come, and goes on from where it was when it's cancelled or the connection is lost. (#499)
- A follow-up day given to a **Microsoft 365** account's message shows as that day in Microsoft To Do: east of Greenwich it was the day before. And a flag, day or reminder the server refuses for a moment, as the message is being changed there too (HTTP 412), is tried again. (#481)
- A task in **Microsoft To Do** has the same start and due days there as in MailCraft, in any time zone: they could show a day off. A repeating one keeps its due day, and stays one task when it's changed here: each change, a new title even, left a second open copy in To Do. (#534)
- A task changed here and meanwhile deleted in **Microsoft To Do**, or moved to another list there, gives way to what's there, said once, instead of an error at every sync. (#534)
- A browser sign-in begun again and finished stays finished: the page of the one before it, left open or cancelled, said minutes later that the account needed signing in again, or opened another page. The same for the permission to search an organisation's directory. (found reviewing #510)
- In everything with someone, a search for `attachment:` finds the messages with a file of that name alone (one in a forwarded message too), not those that only say the word in their text, and lists those files alone, where it listed them all; an AI agent's `everything_with` as well. (#531)
- A meeting's window says when it is in the interface's language: its date was in English in every one.
- A Quick Step's **Then move to**, and the list of rules, name the **Archive** folder as the folder pane does: in most languages they had the word of the **Archive** command instead.
- A Quick Step's **Then move to** lists your own folders by their names, in order: they were there by their paths on the server (`R&AOQ-kningar` for Räkningar, `INBOX`).
- A task or note deleted before it had reached its server, or while a sync was under way, stays deleted: the next sync could bring it back (#521).
- A flagged message you delete no longer comes back to the **To-Do Bar** from **Deleted Items** (found for #521).
- On an on-premises Exchange account, a meeting made or changed here has its guests on the server too, so Outlook and the calendar on a phone list them: only its title, time and place went there (#522). Checked with grommunio; not yet on Microsoft's own Exchange.
- On an on-premises Exchange account, a change in your calendar made elsewhere shows with the next look for new mail (every two minutes, unless the account checks less often) where the server doesn't tell of it, and only what changed is read: the whole calendar was read for each change, forty seconds on a big one (#388). The first read after a start, or after one that failed, is still whole.
- An invitation a calendar service sends (Google Calendar's, say) to an Exchange address is answered from its message, where the buttons were missing or said it was sent to someone else; one answered before Exchange has put the meeting in your calendar is answered as soon as it has, and its card says so meanwhile (#385).
- On an on-premises Exchange account, a task marked not done again here has Outlook's own marks of a finished task taken off too, which left it struck through in Outlook (#161). One already left so needs ticking and unticking once. Not yet checked with Outlook on Windows.
- A meeting with long notes keeps **Close**, its title and time in sight in its window: the notes scroll, and the guests beside them on their own (#516).
- Long calendar names fit the side pane without widening it when you switch between Calendar and Mail (#602).
- A table pasted from Word or Excel with no widths of its own stays a table in a narrower reading pane, its headings wrapped, as in a browser: each row went one cell under another (#389).
- A table's rows and cells in HTML mail sit where their style puts them (`vertical-align`), over the older `valign` attribute, and an element's own `!important` style wins over a style sheet's, as in a browser.
- Your own address among a meeting's guests no longer has a row of its own in the **Scheduling Assistant** saying **Asking their server…** for good: you have yours, **You** (#523).
- In the light theme, white words on the title bar's tabs and on buttons in the app's colour are drawn as full as the dark words elsewhere: there they came out thin and grey, and Chinese characters' fine strokes looked broken (#512).
- An event or contact deleted while it was still being stored stays deleted on a server that writes its address another way (Radicale): it came back until the next sync.
- In the browser, MailCraft starts in the browser's language, where it always started in English.
- When MailCraft has to stop with its window in use (the desktop's display server went away, say), it says so, where it said its window couldn't open and to update the graphics driver; and on Linux it no longer starts itself again then.
- Pasting while the program that copied doesn't answer holds MailCraft up for a moment once, not at every paste: three pastes from one that hung held the window for 13 seconds on Linux, and now for 3. On Windows too, a paste no longer waits until it answers.
- On a Mac, MailCraft keeps its own icon in the Dock while it runs, as the system draws it, where a flat picture without the usual margin replaced it.
- On Linux, a program MailCraft opens (the browser, a document's own) no longer gets the settings MailCraft gives itself when it starts again on the software renderer, which made that program slow too.
- On Windows, showing a folder with a comma in its name opens that folder; Explorer opened another.
- On Linux, the file dialogs list files whose ending is in capitals (a camera's `DSC_0001.JPG`).
- Holding Enter answers one question, not the ones after it too: a message could go out past the warning that came after "Send without a subject?".
- Tab in a dialog taller than its window scrolls to the control it reaches, which could be out of sight.
- A long notice in the corner wraps, where its start could be cut off at the window's other side.
- Settings that were damaged are said to be reset, and the damaged file is kept beside them (`ui.json.bad`); settings that can't be read are left as they are; and it's said when changes to them can't be saved. All three happened without a word.
- On Windows with monitors at different scales, a window opens again on the monitor it was left on, and one closed maximized is restored where it was: it came up past the edge or on the wrong one.
- Files dropped on the Flatpak's window from a place it can't read (another drive) are said to be out of its reach, with what to do instead: nothing happened.
- In the browser, a file too large to attach is said to be so before it's read; a very large one ended the page.
- An invitation put in a SOGo calendar unanswered (Mailcow, for one) stayed on this computer until it was answered: it's on the server now, for your phone and the web calendar, and the organizer still gets one answer, from MailCraft (#537).
- **Invitations in the Inbox…** froze the window for seconds in a big mailbox: it opens at once, says how far it has looked, and lists the invitations as it finds them (#538).
- A typed address in **To**, **Cc**, **Bcc** and an event's guests becomes a recipient with **Enter**, **Tab**, or on leaving the box, where only `;`, `,` and **Ctrl+K** did it (#540).
- A meeting accepted in another program (a phone, the server's web calendar) shows as its organizer meant it to, **Busy** for most, where it went on showing as **Tentative** (#541).
- Clicking a new mail notification shows the message when MailCraft is at the calendar, people or tasks too, and with the reading pane off it opens in a window of its own, where nothing seemed to happen (#273).
- A portable copy asks whether to keep a sign-in made in the browser, as it does a password, and an account waiting for its sign-in no longer says over and over that it isn't connected (#549).
- A calendar server that offers no way to sign in that MailCraft has says so, instead of that the password was refused; a calendar password missing from the system's keychain is said too; and iCloud's contacts are found when only its calendar server is given, and the other way round (#535).
- **Not an email address** under a recipient box, and a message's attachments and encryption line, start where the box does; and **Marked as read** in **File › Options › Mail** has no stray speck under it.
- In the calendar, a screen reader says each event in the day, week, month and **Schedule** views: its title, when it is, its place and whether you haven't answered it yet, and a task as a task. The days of the small months beside it are read by their date, and so are those in the **To-Do Bar**. A day's empty time, and a day of the month, is a button that makes a new event that day, at nine unless you say otherwise, in the calendar whose column or row it is; Tab and Enter do it too. None of them had a name, and Tab stopped at each edge of an event as well.
- An attachment's preview (a text, an Office file or a video) shows in a message opened from a file, waiting in the **Outbox**, or encrypted, where it said there was none.
- A table's caption, and the words of a drawing in a message, are shown in the window as text: they were left out. (#255)
- A table whose cells span rows (a week's schedule, a signature beside a logo) keeps every cell in its column, on screen and printed: the rows beside such a cell had widths of their own, so numbers stood away from their headings (#544).
- Mail, a folder or an account dragged to the top or bottom of the folder pane scrolls it, to reach a folder out of view (#545).
- A Google account signed in with Google syncs the other calendars Google gives it too, those shared with it and subscribed to among them, where only its own was there; one that's missing is ticked on Google's own page (see [Microsoft and Google sign-in](docs/oauth.md)) (#546).
- **Up** and **Down** scroll a long message clicked into, as **Page Up**, **Page Down**, **Home** and **End** do, where they opened another message; one in a window of its own takes them at once, where they did nothing. Until the message is clicked they still go through the message list (#559).
- A calendar, task list or address book its server failed to give once is read again at the next sync: what had changed in it stayed unseen until something else in it did. One that can't be read at all is said once, not again and again.
- Mail that came while MailCraft was closed, or as it closed, is taken as new at the next start: an invitation in it goes in the calendar, and one whose text wasn't downloaded ahead yet is asked for. An invitation still waiting for its text as MailCraft closed was forgotten. An account whose mail isn't kept on this computer looks at its new messages' text for invitations too (#20).
- The portable copy's notifications show again on a computer with a shortcut to MailCraft in the Start menu that doesn't carry its app id (an old installation's, or one made by hand): Windows dropped them without a word (#467).
- What a profile beside a portable copy can't set (a disclaimer, required encryption, a lock) is listed in **File › Info**, where it was left out without a word (#245).
- A message's style sheet for printing, or for a phone's screen (`<style media>`), no longer changes how the message looks in the window; only such rules inside a sheet (`@media`) were left out.
- A message whose style sheet has rules for a table's own rows and cells (`>`) is laid out as its sender meant: the rules were left out, or taken for the tables inside too, and columns, colours and spaces were lost (#578).
- A JMAP account (Fastmail, Stalwart) with more folders than its server gives at once syncs: its folders are read some at a time, where the account said the request was too large and showed none (#580).
- **Mark all as read**, **Empty folder** and changes to selected messages on JMAP accounts respect the server's limit on how many messages can be changed at once.
- A message opened in its own window has its title bar in MailCraft's light or dark from the start, on computers where it stayed black on a light MailCraft until you left the window and came back (#561).
- Undo and Redo in a reply take back the last change wherever it was made, in your text or the original, and have buttons on the toolbar and in the right-click menu (#573, #574)
- The arrow keys go from the text of a reply into the original and back, and deleting the lines above the original leaves no gap (#571)
- An event in two of an account's calendars, such as a holiday list put in several shared ones, shows in each of them; it was left out of all but one (#569)
- Exchange and Microsoft 365: a message's categories are the server's, given in MailCraft or in Outlook, and Outlook's own list of them comes in with its colours; those given in MailCraft before go to the server (#568)
- Mail copied or moved into a folder made a moment before no longer fails now and then as if the folder weren't there (#583).
- A copy of what you send is kept in **Sent Items** for an account that sends through Gmail but gets its mail with POP, or from another server: there was none, as Gmail keeps its own, which such an account never shows (#581).
- Going back from Microsoft's **Need admin approval** no longer says that you cancelled the sign-in, nor that a password is needed: MailCraft says that your organisation's administrator has to approve it first, and the page in the browser leads to what to ask them for (#582).
- One of a thing is no longer said as several ("1 tasks", "Every 1 minutes", "1 messages imported"): in the counts of tasks and notes, saved attachments, settings, and what an import or export came to; nor, in some languages, one unread message or overdue task.
- RSS items with an explicit UTC offset keep their publication time when a trailing comment names another time zone.
- A message with tables one in another by the dozen, written so that they weren't counted, could take minutes to open; it opens at once, its words in lines.
- A message with a drawing in it whose title or style is empty (`<svg><title/>`) shows what comes after the drawing.
- A message has the room its sender leaves between a paragraph and a coloured box or a table over or under it, as in a browser, on screen and printed: the text stood straight against the box, and an empty line beside it was lost.
- Words, tables and boxes in a message are at the left, in the middle or at the right as a browser puts them: rows centred together (`<tbody align="center">`) were at the left, a box in what centres it lost its border and the room in it, a paragraph put at the left or right among centred ones went with them, and a letter's date at the right was at the left.
- A centred or right-hand paragraph that runs over several lines, or has a picture in it, has each of its lines there, as you read it and as you write it: it was at the left. Centred lines, and a quoted message in a reply, are as close together as in the message.
- What's in a message's list but in none of its items is shown, as in a browser: words in a numbered list, a list straight in a list, and terms grouped as web pages group them (`<dl><div>`) were left out of the message. A numbered list keeps the numbers its sender gives it (`<li value>`, `<ol reversed>`), an item that starts with a table has its number, and a line break between items has no bullet.
- A picture behind a box in the original goes out with a reply or a forward however its sender wrote its address: one without quotes around it, or with a space in its name, was missing.
- A title written with kept line breaks (`<h3><pre>`) keeps all its words, and shows no `###`.
- Words a sender hides in a message stay hidden, and words after a hidden paragraph are shown, where tags in the message aren't closed in order. Those hidden with HTML's `hidden` alone were shown in a message without a layout of its own.

### Security

- Signing, decrypting and signing in with an RSA key (OpenPGP, S/MIME and Kerberos sign-in to Exchange) take the same time whatever the key, and so do OpenPGP's P-256 and P-384 keys: before, how long they took could, in principle, give part of the key away to someone able to time it at work many times over (RUSTSEC-2023-0071, RUSTSEC-2026-0387).
- On a Mac, a file opened, saved or dragged out of a message, a note or a feed is marked as downloaded, as Mail and browsers mark theirs: macOS then checks a program before it first runs, one from an archive macOS unpacks too. A message saved as a file is marked as well, on Windows too.
- More kinds of file that could run something are saved, never opened from MailCraft, among them macOS' Terminal settings, shortcuts, configuration profiles and links to other places (`.terminal`, `.shortcut`, `.mobileconfig`, `.webloc`), Office add-ins and query files (`.xlam`, `.ppam`, `.iqy`, `.slk`), remote desktop connections (`.rdp`), Linux app installers (`.flatpakref`) and Java's `.jnlp`.
- A message with a style sheet made to use up the computer's memory is shown in bounds: one of 250 KB could take gigabytes as it was opened.
- A message of up to a couple of hundred kilobytes made to be slow no longer holds MailCraft for seconds as it's opened, or minutes: a style sheet with thousands of rules or selectors, or one with rules that go through elements nested in one another by the dozen, and thousands of elements left open.
- Big messages open sooner: a table of 2,000 rows out of Excel in a third less time, and a log of thousands of lines whose colours are never ended, or a digest whose sections aren't, in an eighth of it. Replies quoted hundreds deep, each in a colour that's never ended, no longer take seconds or more.
- The original quoted in a reply or a forward, and a signature's HTML code, are cleaned of what could run as a browser would read them once it's taken out.
- A video in a message is read, for a frame of it, only once you click it, where showing the message was enough. The click shows the frame, where it said there was no preview, and the file goes to the program that reads it as a video, whatever its name says.
- On Linux, another program signed in as you can no longer cut MailCraft off from notifications, the tray icon and the saved passwords with one malformed message on the desktop's message bus (D-Bus, RUSTSEC-2026-0724).
- The copy of a sent message always gets to **Sent Items**: a big one could be sent and its copy lost, the server taking its time or the connection dropping meanwhile. It's kept on this computer until the server has it, put there again at later syncs, and looked for first so it isn't there twice (#617).
- Cells of a long Excel sheet, received or pasted, are a table: past 1,500 cells they were their text alone. Only the rows in view are drawn, so a long one scrolls as a short one does (#603).
- Blank cells of a table keep their columns: the figures after them were under the wrong heading (#603).
- **Copy** from the right-click menu of a long message, and the selection pasted with a middle click on Linux, take all that's selected: the parts out of view were left out (#603).
- What's typed after pasting a picture into a message goes after it: it went before it (#603).
- What's written after a table in a message is right under it: a table whose last row had many words left a gap as tall as itself (#603).
- A photo whose name says another kind of picture than it is, as those texted from an iPhone come (`image000000.heic` with a JPEG in it), opens without Windows asking whether it's from a trusted source (#614).
- A note open for typing on an Exchange account keeps what's typed as the server's copy comes in: it was lost (#600).
- A message opened again from Drafts, or from the Outbox, has its bullets, numbering, indents, alignment and spaces as they were written, in the cells of its tables too: a list came back as text ("• one"), and was sent so. Underlined words stay underlined, and struck-through ones no longer come back with a mark after each letter. A template put into a message keeps all of these too, and so do a signature and what's written in the original under a reply.
- Spaces in a row, and tabs, in a formatted message show as they were typed to who gets it: they showed as one space.
- A draft keeps its empty lines beside a table or a signature, and one in plain text each space and empty line in it.
- A paragraph set to the left in a centred table cell goes out at the left.
- An original changed in a reply goes out laid out as it came: its cells lost their heights, the room between and inside them, what stood in their middle or at their bottom, and a box its rounded corners. Struck-through words in it no longer get a mark after each letter.
- A message opened again from Drafts is in the typeface and size it was written in, for what's written on in it too.
- The signature in a message opened again from Drafts is known as the signature: it follows **From**, and another one chosen takes its place instead of going in under it.
- A signature taken out of a message no longer changes what's typed after: with a name for a signature, the same name in a sentence became another signature once **From** was changed. What's typed right beside a signature with HTML code is on a line of its own.
- A draft set to plain text still is when it's opened again.
- Text copied from a message has ordinary spaces where the message kept several in a row.

## 0.46.0

*What testers meet with 0.45.*

Thanks to Peter Páleník for reviewing the Slovak translation (#410), and to HPG84 for reviewing the German one again (#474).

### Added

- An account through Microsoft Graph syncs its tasks with Microsoft To Do: each of its lists is a task list in **Tasks**, its own Tasks list the default one (the flagged mail's is left out: the To-Do Bar lists flagged mail itself), and a task made, changed, done or deleted on either side is so on the other; **New task list…** makes one there. An account signed in before asks for To Do once it signs in again (**File › Info › Sign in again…**); until then its mail, calendars and contacts go on as they did. A sign-in refused To Do's permission (an organisation that approved MailCraft before it) is asked again without it, so the mail still signs in (#476).
- **Categories** in the message list's **By Date ⏷** menu arranges the list by the categories of each message, as in Outlook: a heading for each message's categories, A to Z, and the mail with none last, under **No category** (first with **Reverse sort**). A click on the single-line list's **Categories** header does the same (#456).
- In the browser, a site that signs people in itself (an identity provider in front of it) can give a `mailcraft-profile.json` beside the page: an organisation's profile, as the desktop app reads one, with the site's own account in it. Whoever signed in to the site lands in their mailbox, nothing to type, signed in to the JMAP server with the site's own sign-in (its cookies) or a token it gives, and no password (#457).
- The message list says how much the folder holds under its name, read and unread ("1,234 items · 12 unread", its mail on the server included), and how many messages are selected while there are several; the single-line list says it after the name. Pointing at a folder in the folder pane says the same of it. The status bar said it before 0.43 (#441).
- A collapsed folder in the folder pane opens when messages or a folder dragged there are held over it for a second, to drop them into a folder inside it, as in Outlook (#437).
- On a Mac, **File › Close** (⌘W) closes the window in front: a message being written asks first, as its title bar's close does, and the main window closes as its close button does.
- **Show week numbers**, in **File › Options › Calendar**, puts each week's number (ISO 8601) beside it in the calendar's Month view and its small months. Off at first.
- **First day of week**, in **File › Options › Calendar**, starts the calendar's weeks on the day you choose, Sunday as calendars in the USA do, or any other: the Week view, the Month view, the small months, the date boxes' months, a new repeating event's days (its rule says where its weeks start) and the **Work days** row go from it; so do **This week** and **Last week** in the message list and in a search (the CLI's too), and **This week** and **Next week** in the To-Do Bar and the task list's groups by due date. On a day off, the **Work week** shows the coming one when more of its days are in the calendar's week (a Sunday, with weeks from Sunday). Monday at first. A row's week number is the ISO week most of its days are in (#444).
- Your **work time** (**File › Options › Calendar**) is kept in step with the one Outlook set for an Exchange or Microsoft 365 mailbox, which colleagues see when they look for a time to meet: until you set yours here, the first mailbox's is taken and any other keeps its own; once you have, yours is written to each (to one that has none too). After that a change made in Outlook is taken, without going to your other mailboxes, and one made here is written to all of them, never over a change made in Outlook meanwhile, which is taken instead and given to your other mailboxes. Its hours are moved between the mailbox's time zone and this computer's; a mailbox's whose hours would run past midnight here keeps its time zone, which **File › Options › Calendar** shows, with **Use this computer's time zone**.
- **Different hours each day**, in **File › Options › Calendar**, gives each day worked hours of its own (a shorter Friday), as new Outlook's work hours may have: the calendar shades each day's, and the work week and **Next free time** follow them. An Exchange or Microsoft 365 mailbox keeps one set of hours for all its days, so it's given the earliest start and the latest end, as Microsoft 365 gives new Outlook's own.
- Your **work time** is also kept in step with a **Nextcloud** or **Stalwart** calendar server's, each day with its own hours: colleagues looking for a time to meet see you unavailable outside them. As with a mailbox, until you set yours here the first server's is taken; once you have, yours is written to each server, over the hours it had. A change made in Nextcloud's **Availability** settings is taken here; hours taken from an Exchange mailbox keep each day's own within them, so the server still gets each day's. One MailCraft can't hold as a work week (a holiday blocked out in it, or a lunch break) is left as it is.
- **Expand/collapse defaults**, in the message list's **By Date ⏷** menu: each time a folder opens, its groups are as you last left them (as before), all expanded or all collapsed, as in Outlook.
- **Save as Search Folder…** on the Search tab keeps the search on now as a Search Folder, to open again with a click from the folder pane; the dialog opens with the search in it, to name or change (#398).
- **Edit subject**, in a message's ⋯ menu or with the pencil beside the subject in its own window, gives a message you received a subject of your own, to keep your mail in order, as Outlook lets you; **Enter** keeps it, **Esc** leaves it, and **Undo** puts the old one back. The server has it too: Exchange changes it in place, and an IMAP or JMAP server gets a copy with it in the message's place, read, flagged and dated as the message was (tried on Dovecot, Stalwart and grommunio). Microsoft 365 is asked to change it in place, which from 31 December 2026 needs an administrator to allow it; where it isn't allowed, MailCraft says so (not yet tried on a Microsoft 365 account). An encrypted message's subject changes too, and one whose subject was hidden inside shows the one you gave it (#392).
- **Remind me of attachments I mention** (**File › Options › Mail**, on at first): a message whose text says something is attached ("see attached", "im Anhang", "ci-joint" and the like in each of MailCraft's languages) but that has nothing attached asks before it goes, in **Check before sending**, with **Send anyway**. What a reply quotes and a signature don't count (#406).
- A **Quick Step** can forward: **Forward to** in its dialog names who each message goes to, with words to add after the subject if you like, and the step forwards and sends each message it's done to (its files go along, with your signature's text, as plain text) before it marks or moves it, 50 messages at a time at most. With **Undo send** on, **Undo** opens a forward again as it was written; the message it forwarded stays marked forwarded, and moved. A step can forward and do nothing else; an AI agent is asked each time before it runs one (#405).
- On Windows, **Send files from Word, Excel and other programs with MailCraft** (**File › Options › General**, off at first): sending a document as an attachment from Word or Excel, or a file from another program that sends through the computer's mail app, opens a new message in MailCraft with the file attached, for you to send. With the installer, not the portable zip (#409).
- More for keyboard shortcuts of your own (#414): commands that go to the next or previous unread message (on to the next folder too, if you like), open the next or previous folder, collapse or expand the one open, and scroll the message being read, each for a key in `keymap.json` ([how](docs/keyboard.md)).
- **Keyboard shortcuts**, in **File › Options › General**, lists every key and what it does, your own from `keymap.json` first (#414).
- A web address written out in a message (`https://…`, `www.…`), with no link around it, opens with a click, in plain and formatted mail, and a mail address (`zoe@example.org`) starts a message to it. So does a link in a line with Arabic or Hebrew in it, which showed as a link and did nothing.
- **All Inboxes** and **All Sent** can each be taken off Favorites: right-click one and choose **Remove from Favorites**. A right-click on the **Favorites** heading brings it back (#408). What leaves Favorites, a folder too, is named in a notice with **Undo**.
- Meeting mail is marked in the message list with a calendar, as in Outlook: an invitation, a cancellation or a guest's answer, each said by name to a screen reader (#424).
- In Calendar's side pane, a calendar group folds to its heading with the arrow beside it, its calendars shown or hidden as they were, and stays folded from one start to the next (#435).
- **Read receipts**, in **File › Options › Mail**: an account can ask for a read receipt on all its mail, so its new messages, replies and forwards start with **Read receipt** on, each account as you choose (a work one and not a home one). Choosing another account in **From** takes that account's choice, and each message can still turn it off (#418).

### Changed

- Unread mail is seen at a glance in the message list: a dot in the app colour at the start of its row, by the sender, with its sender and subject in Semibold. The thin bar at the row's edge was hard to see, and looked like the selected folder's in the folder pane. The dot is told without its colour and in any font (#413, #475).
- An account added says so ("Account added: team@example.org") and opens its Inbox, where its mail comes in, as it syncs; the window closed and nothing said it had worked, unless it was the first account (#466). Added from **File › Info**, that page shows the new account. One with calendars and contacts only opens the calendar, as before.
- A message's right-click menu starts with a row of icons for **Reply**, **Reply all**, **Forward**, **Archive** and **Delete** (each says its name when pointed at), as Thunderbird's does, and they're no longer in the list under it, which is four lines shorter (#439).
- A change to `keymap.json` takes effect when you come back to MailCraft's window, with no restart (#414).
- A long conversation's list, over the message in the reading pane, folds its middle: the first message and the last three show, with the one open and any unread, and **7 more** where the others are lists them all (**Show fewer** folds them again). Twenty replies filled the pane, with the message far below them (#412).
- In the message list, **Left** collapses the group the message is in and **Right** expands it again (the other way round in Arabic and Hebrew), and **Up** and **Down** stop on a collapsed group's heading, as Outlook's do, where they went past it.
- A data file is named in the folder pane, Favorites and the folder pickers without its file's extension, as Outlook names one: **Local Folders**, where it was *Local Folders.mailcraft* (an Outlook data file *Archive.pst*: **Archive**). **File › Info** still names its file.
- In **All Inboxes**, each message says which account it came to, before its time (its address up to the @, or the whole address when two accounts' addresses start the same, a long one shortened in its middle), where each said "Inbox" (#106).
- With an event, a task, a contact or a person's card open in its window, the main window stays at work beside it, as beside a message's window: an address or a name read there can be copied into the form, and a dialog opened there leaves the form as it was. One item is open at a time: opening another brings the open one forward and says to save or close it first. Changed or deleted meanwhile (an event dragged to another time in the calendar), its Save says so instead of putting back what was there; Save again keeps what its window has (#370).
- **Keep messages light in the dark theme** (**File › Options › General**) keeps the message you write on a light page too, in dark text, as it will be read, in the main window and in a message's own window (#404).
- On Windows, MailCraft's installer no longer closes a program to update a file it has open: opened by hand while MailCraft is running, it lists what's open and goes on with **Continue**, and the new version starts once the old one is closed.
- The Slovak translation reviewed by a native speaker (#410): the strings added since 0.41 use the same words as the rest (*konto*, *údajový súbor*, *hostia*), read right for any number, and no longer assume a gender.
- The German translation reviewed again by a native speaker (#474): *E-Mail* and *Kennwort* throughout, and the names of MailCraft's commands, which an AI agent's question, **File › Options › AI agents** and **Keyboard shortcuts** show, are in German: they were in English.
- The names of MailCraft's commands are in every other interface language too, where they were in English: in **Keyboard shortcuts**, **File › Options › AI agents**, an AI agent's question and what the screen reader says. These translations were made with the help of an AI: a native speaker's corrections are welcome.
- In the folder pane, the row or heading you right-click stays highlighted while its menu is open, so it's plain what the menu is for.
- In the dark theme, a message's pale boxes and highlights (a form's bands, a green or yellow notice) are a dark shade of their own colour, and its light grey parts a dark grey, where pale ones glared and white text on them couldn't be read. Strong colours stay as sent, and black text is as clear as the rest (#419).
- **Open** on a message attached to a message (an `.eml`, or Outlook's `.msg`) shows it in a MailCraft message window, as a message file opened is, where it went to the system's mail app (Apple Mail on a Mac) (#434).
- Pointed at, a row in the message list shows its buttons (**Delete**, **Flag**, **Mark read**) on its first line, the sender's, larger and easier to aim at; its time moves to the subject's line meanwhile (#431).
- A message to many people shows **To** and **Cc** on one line each in the reading pane, as many names as fit and **+32 more**, which unfolds both; **Show fewer** folds them again (#430).
- In the Schedule view, a row is as tall as its events' titles need, up to four lines a box, so a day can be read without pointing at each event; never lower than before (#432).
- The To-Do Bar's **Appointments** lists your own calendars whatever is ticked in Calendar, as Outlook's does: unticking your Calendar there to look at colleagues' emptied it (#433).
- The form of a meeting someone else organised offers only what's yours to change: your answer (which can be changed once given), the reminder, **Show as**, **Private**, the categories and your notes. Its title, time, repeat and place are shown as they are, no longer as fields whose changes stayed in your copy alone (#429).
- A meeting someone else organised opens to read, as in Outlook: its title, one line with when it is (**View series** for one occurrence), your answer with **Change response**, the place and the notes; its guests in a column at the right, the organizer first, then by their answers, each **Required** or **Optional** (under the details in a narrow window); and a toolbar for **Delete**, **Show as**, the reminder, **Private** (which change at once), **Reply**, **Forward** and ⋯ for the rest. **Edit**, or a double-click on the details, opens its form. An event's window first opens wider, for the guests beside the details (#429).
- Your own meeting opens to read too, its toolbar's **Reply all** writing to its guests, and so does an event in a calendar you can't change; **Edit** opens the form. An appointment without guests opens to its form, as before (#429).
- The event form is shorter: its date and both times are on one line (the end's day joins them once it ends on another day), and **Show as**, the reminder and **Private** are on a toolbar over the title, with **Add reminder** in the reminder's list (#429).
- **Paste as plain text** (#464): Ctrl+Shift+V, or the item of that name in the right-click menu of the message you're writing, pastes what was copied as its text alone, written as the text where it goes, without the fonts and colours it had on the web page or in the document it came from. Ctrl+V keeps its look, as before; **Clear formatting** (Ctrl+Space) still takes the look off text already in. Elsewhere, Ctrl+Shift+V is still **Move to a folder**. In the browser, Ctrl+Shift+V is the browser's own paste of the text alone, in any text box.
- Emoji in subjects, the message list and messages (🧿, 🔴, 😀) are drawn in colour, from the computer's own emoji font (Segoe UI Emoji, Apple Color Emoji, Noto Color Emoji), where they were outlines in the text's colour; the browser, and a computer with no colour emoji font, draw them as before (#423).

### Fixed

- **Delete**, **Archive**, **Move to**, **Mark read** and **Flag** in a message's own window are done to that message, wherever the main window is, which stays as it was. With another folder shown there, they were done to the message selected in that folder, and the window closed as if it had been its own. The same for what's clicked in the message itself (pictures shown, a draft's or an **Outbox** message's **Delete**), and a message from another folder no longer shows a draft's buttons while the main window is on **Drafts**. The window closes once its message is gone: **Move to** cancelled, or a **Delete** that asks first answered with **Cancel**, leaves it open. **Forward**, **Delegate** and **Propose new time** on an invitation act on the invitation they were opened on, whatever message is open by then.
- A guest's proposal of a new time for one occurrence of your series is taken with **Accept proposal**: that occurrence moves and its guests are sent it, the series staying as it was. It was offered and then refused, and **Decline proposal** now tells its guest it's for that occurrence (#471).
- Moving your meeting to another time (its start, end or how it repeats) asks its guests to answer again, as Outlook does: their answers go back to none, and the update asks each for one. A change of its title, notes or place alone keeps their answers. One occurrence moved asks again for it alone, and one moved before to a time of its own keeps its answers when the series moves (#470).
- A guest's answer to your meeting is recorded as it arrives (with **Record guests' answers as they arrive** on) also when its mail's text comes down after the mail was listed, as a long answer's does: it waited for **Record the answer**, as a Microsoft 365 guest's answer to a weekly meeting on SOGo did, and an invitation then waited to be put in the calendar (tried on Mailcow's SOGo) (#473).
- On Windows, an update installed as MailCraft closes waits for it to end even where Windows' wait for it fails at once: a tester's portable copy put the update off each time as "still running", and kept the old version. What the wait said is written to `install.log` (#472).
- **Forward meeting** goes by the account the invitation or the calendar's copy is in: a meeting another of your accounts organizes (a team mailbox's, its person invited) was refused as your own, and one forwarded to another of your accounts' addresses as "not yourself". One occurrence of an invitation not answered yet is forwarded too, as Outlook forwards it, and an AI agent's forward that can't be done is refused before you're asked to allow it. Answering such a meeting puts it in the answering account's own calendar: it went in as a copy of the organizing account's, in that account's calendar (#469).
- A message whose subject has a slash in it is printed, saved as a PDF and saved as .eml under its whole subject, the slash as `_`: "Budget 2026/27" was `27.pdf`, only what followed the last slash. So are an event, task or contact printed, and a message attached to another (#468).
- A **Microsoft 365** account reached through Microsoft Graph asks each folder only what changed since its last sync, where every sync, at each start too, read the whole list kept of every folder again: up to a quarter of an hour on a big mailbox, new mail waiting until then. New mail is also looked for between the folders of a long sync, as an Exchange account's is (#460). Sent Items, read three times after each message sent, read its newest thousand messages each time, and a big one said "Updating Sent Items…" long after every message (#463).
- Reply, Reply all and Forward in a message window write the answer in a window of its own, as Outlook does, leaving the main window as it was: they opened the message in the main window and wrote the answer there, in the message list's place with the reading pane off; and a reply popped out into a window of its own gives the main window its message list back (#461).
- A draft saved again before Drafts had shown its last save leaves one copy in Drafts on a **Microsoft 365**, Exchange or JMAP account, as on IMAP, so a reply saved as a draft, opened again and sent no longer leaves a copy of itself behind in Drafts (tried on grommunio) (#462).
- Messages dragged from the list onto a message being written in a window of its own say **Attach** by the pointer there, on another screen too: what the drag says stopped at the main window's edge. Which window they're let go over is also told right when the screens are scaled differently (#438).
- Answering a meeting from a colleague whose calendar is on the same server as yours, as with **mailbox.org**, gets the answer there: the server had put the meeting in your calendar itself, under the name MailCraft gives it, and each sync said "changed on the server meanwhile" while the invitation stayed in the Inbox. The answer now goes into the server's copy, as it does on SOGo (tried on Radicale, not yet on mailbox.org) (#447).
- Mail in a **Zoho Mail** account has its sender confirmed, as other servers' does, so **Always download pictures from** a sender is offered again: Zoho writes what it found out about the sender only in an `ARC-Authentication-Results` header, which is now read when it's the receiving server's (above its `Received`), and every message said the server hadn't confirmed the sender. A result the sender wrote into the message, lower down, no longer outweighs the server's own: one saying a forged address passed had the sender confirmed.
- A colleague's work hours set in a time zone of their own making (Outlook on the web's "Customized Time Zone", on Microsoft 365) are shaded at the right hours in a meeting's **Scheduling Assistant** and the **Schedule** view, summer time included: they were taken for UTC (not yet tried on Microsoft 365).
- On a Mac with macOS 26 or later, Chinese shows again, in names, subjects and messages, where it was blank space: Apple now keeps PingFang's letters in a format MailCraft can't draw, so another of the Mac's fonts is used (#411).
- A link in text the sender gave a colour (a paragraph in black) looks like a link, as in a browser, on screen and printed: it took that colour and looked like the words beside it. A colour the sender gave the link itself stays.
- On an IMAP server without UIDPLUS, the earlier copies of a draft are removed from Drafts, where each save left one marked deleted, crossed out in other mail programs. Where another program keeps mail marked deleted in Drafts, they go when the draft is sent or deleted, so that mail is left alone while you write.
- A MailCraft data folder that was moved keeps the `.mailcraft` copies beside the Outlook data files opened in it: the next time MailCraft starts there, each copy says where the folder is now. They looked free to any other data folder.
- In Arabic and Hebrew, the items of every menu and drop-down list start from the right, where only those that open a submenu did, and so do the File pages: their titles, search box and cards were at the left.
- An on-premises Exchange account behind a proxy that passes the two halves of a sign-in to different Exchange servers is no longer asked for its password, which was right: MailCraft signs in again on a new connection, twice at most, and where the proxy keeps doing it, says that the proxy has to keep each connection's requests on one server, and waits until you ask it to try again; a message sent meanwhile waits in the Outbox until then (#372).
- Adding an account, or saving changed servers, where a server's certificate is made out to its mail service's names (a domain's own `imap.` name, #402): the window looks for the mail service's own servers first and offers **Use your mail service's server**, checked as usual with nothing to trust, as the main window does. Trusting that certificate is offered only where none is found.
- Mail from a Microsoft account whose organisation has turned off sending over SMTP ("SmtpClientAuthentication is disabled", #403) is said to be so, and MailCraft offers **Use Microsoft Graph**, which sends without SMTP, as it does where IMAP is closed. Moving an account to Microsoft Graph keeps the mail waiting in its Outbox, which went before, and sends it through Graph.
- On Windows, resizing the window draws each step once, where it could draw two or three times, and with a screen reader on, less is worked out for it at each frame.
- On Wayland, a window in use that the desktop stopped asking to draw itself no longer stays frozen: it draws again after a second.
- On a Mac, a mouse with smooth scrolling in its own software (Logitech Options+) scrolls without lagging behind, and a free-spinning wheel goes a page at most at a time. No Caps Lock sign shows over the window while you aren't typing in a box.
- On Linux, when the graphics driver is reset while a message is open in its own window, MailCraft keeps what you were writing and closes as it should, where closing that window could crash it.
- On Windows, with one monitor above another, the lower one's maximized window reaches the top of its screen again where the upper one's taskbar hides itself, and at very high scaling (about 400% and up) a maximized window on Windows 10 stays clear of the taskbar.
- Mail in Bengali, Gujarati, Kannada, Lao, Malayalam, Odia, Punjabi (Gurmukhi), Tamil and Telugu shows its letters on a computer with no font for them, where it showed boxes (the desktop app, about 4.5 MB bigger for it).
- On Windows, the list of accounts, the rules and MailCraft's other small files are never taken for missing while MailCraft saves them, as could happen with a very busy disk.
- **Favorites** on the **View** tab shows Favorites expanded: if it had been collapsed, only its heading came back, and the button seemed to do nothing (#408).
- What a form on a website mails you (its questions in coloured bands, each answer under its own, set in a little) is laid out as in a browser: it was shown as text, with rows of lines between a question and its answer (#419).
- A coloured bar in a message (a notice in green or yellow) is drawn as a bar, as in a browser: its colour was behind its words alone.
- A calendar that can't be read the way its account is connected says so in the calendar's side pane, with the way to show it: **Microsoft Graph** for an Outlook.com account read over IMAP, the calendar's secret address (read-only) for Gmail with an app password. It was empty, and nothing said why (#420).
- **Use Microsoft Graph** keeps the account's events, contacts, tasks, notes and subscribed calendars that are on this computer only: they were thrown away.
- A subscribed calendar stays when its account's calendar server is changed: it went from the list.
- A contact with a photo saves to Nextcloud where it was refused (HTTP 415): one first read by MailCraft 0.43 or older, or imported from an older vCard file, was sent with its photo written as vCard 4.0 doesn't allow (#421).
- A contact with a photo and no email address shows the photo in People, where only its form did (#421).
- Changing an account's calendar server, or who signs in to it, takes the old server's tasks away with its calendars and contacts, keeping those changed here and not yet sent on this computer: they stayed until the new server's task lists came, and for good where it has none.
- In an event's window, **Print** and **Delete the series** go on a line of their own over **Save** and the rest when the buttons don't all fit, where in Russian and other long-worded languages they were drawn over them (#426).
- In an event's notes, the scroll bar is at the box's edge, where it sat in the middle of the box (#427).
- In an event's window, **Edit notes** is as tall as the buttons beside it, where it was half their height (#428).
- A meeting's optional guests stay optional: saving your own meeting again, from its form or through Microsoft Graph, made each a required guest (#429).
- A meeting in the calendars of two of your accounts (one organizing it, the other invited) opens as the copy you clicked, and what you change, answer, move or delete there is done to that copy alone: either account's could be opened or changed (#429).
- A table pasted from Excel into a message (its headings at the bottom of their cells, a column or the whole table given less room than its words need) keeps its columns side by side in a wide reading pane, where each of its cells went on a line of its own (#389).
- On Exchange (EWS), an appointment made in Outlook on the web or on a phone comes with the next look for changes (every 30 seconds), and only the calendar is read for it: a change noticed there read every calendar, colleagues' too, and every address book, a minute and more each time, one pass after another. **Send / Receive** while the calendars are being read reads the calendar again too (#388).
- On Exchange (EWS), an invitation you answered leaves the Inbox as soon as Exchange has the answer, where it waited for every calendar to be read, a minute and more (#385).
- A table written in Word keeps its columns, as Outlook shows it: a value Word writes in pieces (an identifier, a file's name) stays on one line where it went a piece to a line, and a table with centred headings in a help desk's notice scrolls sideways where it went one cell to a line (#389).
- On Exchange (EWS), a task unticked in MailCraft is no longer shown done in Outlook for Windows: whether it's done goes with every change, as Outlook reads it (#161).
- The Reminders window is laid out as MailCraft's dialogs are: its reminders, its buttons and the snooze time reach its right edge, where they ended short of it with a strip left empty, and its buttons are a dialog's size.
- **Tab** from a message's subject puts the cursor at the top of its text, where what you type comes before the signature or the quoted message; it went to the end, under them (#436).
- Choosing another signature in a message shows its own picture: a signature whose logo is in its code (`data:`) kept the first one's logo, though its words changed (#440).
- **Start again** on a stopped import looks for its data file before anything is deleted: with the file moved, or its drive away, what had come in was deleted and nothing took its place.
- Moving a Microsoft account to **Microsoft Graph** keeps the private keys of its S/MIME certificates and its OpenPGP keys. Only their public side went with it: the account showed them but couldn't sign, nor open mail encrypted to them, and a key with no copy elsewhere was lost. The drafts kept on this computer until they can go to the server go with it too, as do the changed subjects, the online-only setting, when it looks for mail and the details its signatures use; one draft that can't be written again loses no other, and a message closed while it was being sent, signed or encrypted is open again when it didn't go, after a move or once its account is removed. What waits in the Outbox goes once, from the account as it is after the move, the message being sent at that moment too; and one still open while it's being sent can't be sent again till that's answered. One sent with **Send now** is past **Undo Send**, as is one changed or deleted in the Outbox, and one taken back is saved as a draft on its own again. A move that your organisation's rules refuse, or where something kept on this computer can't be read or is far too large, leaves the account as it was. And an account removed before it ever signed in leaves none of its keys in the keychain, and mail sent while the keychain has no password for its account waits in the Outbox.

### Security

- AI agents are asked about every command but those checked as safe: reading, searching, moving around, how the window looks, and writing in messages they began themselves. Those run without asking only where you let them, with **Always allow** or with **Run safe commands without asking** in **File › Options › AI agents** (it was **Always allow every command**); any other is asked about each time, and one always allowed before is too. The question says a setting as it is and as it would be, the reminders it dismisses and what Undo puts back. As you allow a command, its whole question is worked out again, and asked again where anything in it changed; while you write in the main window, an agent's message stays in a window of its own, never in the place of yours, and Alt+S or Ctrl+Enter in one you haven't changed asks first; and the questions over a message being written (no subject, a check before sending, saving it) close once that message changes or goes (GHSA-j6hp-9m89-5m2c).
- A message saved as a draft, sent and taken back with **Undo** is no longer let go by the next new mail if nothing was changed in it since; nor is one whose account was removed, or a reply sent with nothing added that couldn't go (GHSA-j6hp-9m89-5m2c).
- A question over a message you're writing (no subject, a check before sending, saving it) shows in that message's own window alone, and its answer is for that message; with several open, each window showed it (GHSA-j6hp-9m89-5m2c).
- **Delete permanently**, **Move to folder**, **Snooze** and **Follow up** act on the messages they were opened on, whatever is selected by the time you answer, and close when those leave the list. So a rule's window saves that rule, and **Undo** in **Rules** puts back the one deleted alone; a new time proposed or a meeting passed on is for the account the invitation came to, an invitation to a series is delegated whole when your calendar has only some of its occurrences (on Exchange, once its server has put the series there), an invitation is out of date by the calendar of the account it came to, answering one a guest passed on changes only your answer in the calendar, which keeps the meeting as its organizer has it, with a meeting in two of your calendars the newer one is answered, passed on, or moved by a proposal you accept, a guest's answer or proposal changes the meeting in the calendar of the account that organizes it, when that has it, and nothing where you're a guest of someone else's meeting (its card says why), one changed occurrence keeps the answer you gave it, and a new task list or subscribed calendar for the one shown as you asked (GHSA-j6hp-9m89-5m2c).
- AI agents: the question says whom a meeting's change, an answer to it or a reaction mails, with their addresses; the messages a command of theirs names no longer stay selected in place of yours; a whole number is read one way however it's written, and a fraction refused; and looking for a free time or searching changes no setting of yours (GHSA-j6hp-9m89-5m2c).
- **Alt+S** in a message's own window no longer types an "s" into the message it sends (GHSA-j6hp-9m89-5m2c).
- A message deleted or sent from the **Outbox** leaves the one you selected selected: the message after it took its place, and your next **Delete** was that one's. A message's window, or a question about messages, stays on them when their place in the Outbox or their subject changes. Deleting one occurrence of an event that repeats on listed dates alone takes out that one, not the whole series, and a time the event isn't on is refused (GHSA-j6hp-9m89-5m2c).
- AI agents: **Send now** in the Outbox says each message it sends, to whom and when it was to go, and sends those or asks again; a meeting's change or deletion says the organizer or the guests its calendar's server tells by itself; one occurrence is named as it is, moved or renamed, and a meeting passed on as it goes, with its changed occurrences and from the account it goes from; a recipient who can't be sent encrypted mail, or another account, is said to turn the message's encryption off; once an agent was shown an encrypted message, what it writes in a message that isn't to be encrypted, or begins one with, is asked about until MailCraft closes, and so is an answer to an encrypted message; and a message an agent wrote that you sent and that comes back, refused, is yours (GHSA-j6hp-9m89-5m2c).
- AI agents are asked every time before what always asks (sending, an account's servers or password, deleting for good…), whatever was always allowed: **Always allow** isn't offered there, and **File › Options › AI agents** no longer lists or takes such commands. Checking an account's settings asks first; an agent can't send a message past the check of whom it goes to; making, changing or running a rule is asked about every time too, and so is a Quick Step that moves or deletes mail; a message, a Quick Step or a rule changed in any way after you were asked is asked about again rather than sent or done, a command on the selected messages acts on those selected when you were asked (with none selected, it's refused), one on the message open (an invitation answered, a message saved or its subject edited among them) on that message, with none open it's refused, files added to the folder shown go to that folder, one on the account shown on that account, rules put in place of yours are tied to yours as they were, Send with nothing being written is refused, and turning a message's encryption or signing off, or its encryption from following who can receive it, is asked about; and the question shows what a Send sends (where replies go and when, and whether it's encrypted and signed, too), whom a Quick Step forwards to and each thing it does, what a rule does and whose mail, a rule on the server as it was and whether Outlook's copy of the rules goes, a new order of the rules, the invitation a command answers, the attachment it saves, where on this computer a file goes and which mail folder it empties or deletes (and whether for good), and what a check or a change of an account's settings changes (how each server is encrypted among it, and whether mail stays on a POP server) and each password kept that goes with it, and to which server, where its calendars and contacts sign in and whether the mail password goes there, an address it sends from, a signature and automatic replies (and who outside gets one), whole, a list row's button by its name, whether a delete is for good, a rule that stops the rules after it, what a Quick Step adds to each forward's subject, a certificate trusted by its whole fingerprint, and on a line of its own, whole, every param it doesn't put in words, and every field inside one, every person (each address whole), file and rule, a rule command in place of yours saying which rules are new, changed and gone, its hidden characters shown, and Allow waits a moment each time a question comes up. What an agent's command finds by itself leaves out the accounts kept from agents: an event, a task or a contact by its uid alone, their people, events and tasks listed or exported, a rule for every account (refused), the rules of those accounts when it replaces yours, and their mail when it runs rules now, AutoArchive or Send now in the Outbox, a calendar group or shared calendar opened, or a task list made, with no account named; and a category it renames is renamed in your rules too, not halfway. What an agent names as nothing (`null`, empty) is what's open, selected or shown as it asks, or refused, and a `uid` a command doesn't take is refused, as is an id with spaces around it, or a param a command that asks first doesn't take; changing a signature, or your details in the organisation's signature, is asked about every time, as is anything that reads or writes a file on this computer; so is a setting that changes what MailCraft sends or loads from then on (a safe sender, a meeting room, read receipts, where photos were taken, links' tracking, a signature's web pictures, the signature on every message) or stops pointing something out (notes about tracking, sender addresses, the external tag), and a new meeting's question says the online meeting its invitations get; and a contact with a new address, a lookup of a domain's mail settings, a template saved over another, and a contact, note, task, template or signature deleted are asked about too, naming what changes or goes; it can't load a program into MailCraft (a smart card's module); it can't read or write a file in MailCraft's own data, nor one on a network share; and Export rules leaves out the rules of accounts kept from it, the question listing each rule it writes, as Import key says the attachment and whose key it is. An agent's calendar no longer has colleagues' times through an account kept from it, nor can it change, delete or save a note of one. Its Delete with conversations on names each message of them as it asks, deleting those alone, and a list row's Delete deletes that message alone, asked about when it's for good; and a question naming more messages or keys than it lists says how many more. What the window asks about and names is what the agent's command would find; an agent's Quick Step moves no mail to an account kept from it, and its Run rules now runs only the rules it sees; Mark all as read, Clean up and files added name the folder and account shown as it asks, the question saying each file whole; it can't read or write a data file open as an account, an Outlook file or MailCraft's copy beside it; and its Next folder, Next unread (in All inboxes too), searches and Update folder stay among the accounts it sees. An agent's command that would throw away, replace or empty what you wrote in a message (or take out a file you put in it, or stop drafts being saved as you write) asks first, saying what goes; so does taking a message of yours back out of the Outbox, naming it, and deleting one there, which is for good; replacing or clearing what's in a note, or in any field of a task, contact or event (its time, how it repeats, a picture), showing it before and after; making an account online only; adding a meeting host; and deleting an event (saying when it's the whole series), a Quick Step, a Search Folder, a category, a meeting room or host, a shared mailbox, a certificate trusted, an address, a subscribed calendar, someone's calendar or a calendar group; moving meetings with guests to the server's calendar, which may mail them; starting an import again, saying what goes; changing what a Quick Step does; adding a shared mailbox; turning off the question before deleting for good; changing whom your message goes to or from, where replies go, its read receipt, when it goes or its files, said as it was and as it would be; putting everyone in Bcc, expanding a group or checking its names; picking a name in it, only one Check Names offered; putting messages, a picture, pasted text, a template or a signature into it; and blocking a sender, which isn't done while an account is kept from agents. An agent's Undo and Undo Send, its reminders and the calendars it closes, unsubscribes from or refreshes keep to the accounts it sees. Closing MailCraft asks first when an online-only account holds notes, tasks, events or contacts kept only in MailCraft, which would be lost. A draft no longer makes its recipients people you write to, so a message to or from a lookalike of theirs is still held and pointed out, and a draft copied to an Exchange account stays a draft there (GHSA-j6hp-9m89-5m2c).
- The account's password goes only to its own servers. A calendar and contacts server looked for from the account's address is taken only when it's the account's and asks for the password, and one kept from before that isn't is looked for again; a calendar server sending MailCraft to another server's address (a redirect, an item, a calendar, the user's principal, its scheduling inbox or outbox) no longer has the password sent there, nor does a calendar address typed in that names a server on another site; a calendar or contacts server named by a provider's settings file found through DNS (not the domain's own, nor the ISP database's) is used only on the account's own hosts, and otherwise looked for as above; Exchange's Autodiscover is followed to another address only within the account's domain or to its Microsoft 365 tenant's, and takes an Exchange server on another site than the account's or Microsoft 365's only from a server that asked for the password (one an earlier version found there is looked for again); and a JMAP server's addresses are used only on the site of the address given. A calendar address typed in that sends MailCraft on to another server's says to type that server's address instead, and the contacts still sync; so does a JMAP address that sends MailCraft on to another site that asks for the password, and a calendar server kept that isn't the account's any more, when none is found instead. A mail service's calendars on its own servers under another of its names (iCloud for @me.com and @mac.com, Yahoo for its other domains), and iCloud's and Yahoo's for an address at your own domain, sync as before. Beside the mail server, only a server named for its service (`caldav.`, `dav.`, `calendar.` and the like) is the account's own; one with another name is found from a typed address. Calendars found from a typed address on the site of the server it sent MailCraft on to stay found, rather than being looked for at every sync (GHSA-fqq8-f723-24r4).
- A message to be encrypted no longer has its draft saved on the server as it is when its account's own certificate or OpenPGP key can't be used, or it has none: the message stays open, saying why, and is kept on this computer at once until it's saved encrypted, sent or thrown away (in MailCraft's data folder, unencrypted, as `unsent.json`); as MailCraft closes it's filed in Drafts encrypted as it was last written, and kept on this computer so only when its encryption is refused; when this computer can't keep it either, that's said and the window stays open. The same holds when MailCraft closes because the window can't be drawn any more or keeps failing. Any draft that can't be kept on this computer as MailCraft closes keeps the window open, saying so, the message open again (one held while its save was on the way too); a POP account's message to be encrypted whose encryption fails as MailCraft closes is kept on this computer as it is. What's kept here goes once the message is saved, its encryption turned off or it's written from a POP account, and when its account is removed. It's still kept when the account moves to Microsoft Graph. A save while the account's certificate or key is still being imported says to save again once it's ready. A message whose encryption follows its recipients has its draft encrypted too while it has none yet, and follows them still once it's opened again. Drafts of an account that encrypts that an earlier version kept on this computer as they were, to file in Drafts later, open again as messages being written once this version starts, rather than being filed so: as many as there's room for at each start, and how many still wait is said; and saving again after a close that failed no longer makes a second draft. In the browser, the page asks before it goes while such a message is open (GHSA-8cfv-w723-3rmf).
- An invitation, a cancellation, a guest's answer or a proposed time is about one meeting, as the standard has it: a message that mixes several says so on its card and can't be answered or change the calendar, opened or as it arrives. The meeting its sender is checked against, the one the card shows and the one that's changed are always the same one.
- A signed message's seal stands only for the sender its signature was checked for: a sender named inside, encrypted and signed together included, is confirmed only by a signature checked for them that covers that From, and a layer inside that names someone else no longer shows them under the seal. An OpenPGP key that came with mail (in an Autocrypt header or attached) is no longer trusted until you confirm it: the seal says the key isn't confirmed and shows its fingerprint, with a button confirming it as the sender's key, to use once you've compared it with the one its owner gives you (none for a key made out to other addresses); it still decrypts, and encrypts to them, as before. The keys of people you already have mail from need confirming once. Another key their mail brings later never takes the place of one you confirmed or imported by itself: the seal says so, with a button confirming it in its place. The seal names the key's user ID for the sender's address, and a key is offered to confirm only as the key of the sender shown. A copy of a key you have that their mail brings, confirmed, imported or not, adds to it what its owner signed (its withdrawal too) and takes nothing from it; a key in an Autocrypt header is kept only when it's made out to the address it came from; and a decrypted message's seal follows the keys as they are each time it's shown. Agents can't confirm a key, nor import one, from a file, from a message or your own, nor import or choose your S/MIME certificate, and a keyboard shortcut can't do these either. A key their mail brings beside one you confirmed keeps its withdrawal when a copy without it comes. A key imported from a file is trusted as before, and so is every key imported before this version: one you imported from a message's attachment then is worth checking by its fingerprint, or forgetting. **Import OpenPGP key** on an attachment keeps it for the sender's address alone, unconfirmed as one that came with mail (beside a key you confirmed or imported, it's offered), and a key attached before is theirs once their Autocrypt header brings it. A key kept for someone keeps only what its owner signed, their withdrawals checked first, so their withdrawal of it comes in, and the keys a message brings are read in a moment however many signatures they carry: withdrawals that come in mail are checked within a limit, while a key you import yourself, yours or someone's, or confirm has every one checked, away from the window, the Activity panel saying so while it is, and one you confirm is trusted only once that's done, its seal saying it's being checked meanwhile; and a key of your own you forget doesn't come back with one being imported meanwhile; and an address its owner withdraws from their key, in a copy you import or one their mail brings, is no longer trusted for it. An account added after another was removed no longer takes on the removed one's certificates, keys and confirmed people, nor a key or certificate still being imported for it (GHSA-h8qq-2hj9-h9vg).

## 0.45.0 - 2026-12-05

*What testers meet with 0.44.*

### Added

- **Print preview** in a message's ⋯ menu, and in its window's: the message as it prints, opened in your PDF viewer to look over and print from there, as **Print** did before it went to the system's print dialog, which shows no pages (#323).
- MailCraft opens on a Mac whose graphics have no Metal (such as one from before 2012 under OpenCore Legacy Patcher): its window is drawn with OpenGL there. `MAILCRAFT_RENDERER=gl` draws with OpenGL on any Mac (#373).
- A message's window goes on to the next message in the list, or back to the one before, with the arrows in its toolbar or **Ctrl+.** and **Ctrl+,**, as Outlook's does, staying where it is and as big (#391).
- A distribution group's chip in **To**, **Cc** or **Bcc** has a **+** before its name, as in Outlook: a click puts the group's people in its place, as **Expand group** in its right-click menu does (#321).
- **Customize toolbar**, from a right-click on the ribbon or **File › Options › General**: each module's Home tab has the buttons you choose, in your order. Take a button off (with Undo), add one from those the module can have (another module's **New**, **Send / Receive**, **Mark all as read**…), drag one to its place (or move it up or down), or **Reset toolbar** for its own again. A narrow window fits them as before, and they're kept with your settings (#380).
- **Outlook's offline data files (`.ost`)** open as `.pst` files do, in **File › Open & Export › Open Outlook data file**: the mail of an account that's gone, or of a computer being left, read from the copy Outlook kept, its folders, messages, people and files. Outlook 2013 and later keep theirs in a layout of their own, with bigger pages and compressed blocks, which MailCraft now reads. The file itself is never changed: MailCraft's copy goes beside it. One that Windows Information Protection encrypted is said to be so (#399).
- **Connect**, in **Add an email account**, checks the settings before the account is added, and **Save** in **Account settings** checks servers that changed before they're saved: what's wrong (the server's name, its port, the security or the password) is said under its field while the window is still open, where it was found only once the account was there, to be fixed in Options. A server's own certificate is asked about in the window. Where a server only didn't answer, **Add anyway** (or **Save anyway**) goes on. An account that signs in through the browser isn't checked, nor one in the browser app.

### Changed

- An event, a task, a contact or a person's card opens in a window of its own, as a message does: move it anywhere on the screen and size it, and the next one of its kind opens where the last was. The main window waits behind it, as behind a dialog; a click there brings the window forward (#370).
- A meeting's form lists its guests above its notes, by their answers: the organizer first, then accepted, tentative, declined and no answer yet, each with how many, and each guest with their photo or initials. They were a line of text under the notes (#384).
- Notes has the folder pane as the other modules do, saying how many notes there are, so the modules' buttons stay in their row at its foot rather than moving to a strip on the left; minimize the pane for the strip in every module (#387).
- **Download** in **File › About** updates MailCraft in place, as an automatic update does, with **Update MailCraft by itself** off too: the new version downloads, is checked and offers **Restart to update**, its progress shown there. The setting decides only whether MailCraft looks and downloads by itself. A copy that can't update itself still opens the release's page (#386).

- **Shared mailboxes on a Microsoft 365 account**, as on an Exchange one: **Add shared mailbox…** adds one (in the account's right-click menu and **File › Info › Account settings › Shared mailboxes**), its folders follow the account's as a mailbox of its own, its mail is read there and a reply or new mail with its address goes out of it. Adding the first one signs in again, once, for the permissions of other people's mailboxes (`Mail.ReadWrite.Shared`, `Mail.Send.Shared`).
- A shared mailbox added to an Exchange or Microsoft 365 account that can't be opened (no Full Access to it, or a sign-in to approve) is said under **File › Info › Account settings › Shared mailboxes**, with why in your language: it was only in the log, and the mailbox just never came.
- A short message is kept encoded in the account's `.mailcraft` file, as a longer one is by being compressed: it was kept there as it came, so its text, and any script in it, could be read as-is by a virus scanner or another program going through the file. Files kept before stay as they are until written again.
- On Windows and Linux, a notch of the mouse wheel scrolls three rows, as the system's own lists do (#392): a long folder list, the message list and the reading pane took twice as many notches to get through. A touchpad scrolls as before.

### Fixed

- A mail server whose certificate is made out to other names than the one your account uses, as a domain's own `imap.` name for its mail service's server shows, can be used (#402). Where the ISP database knows your mail service and its certificate is for that service's servers (Google, Outlook.com, GMX, Posteo, Strato, one.com, OVH and others), MailCraft offers **Use your mail service's server**, checked as usual with nothing to trust. Elsewhere it asks whether to trust that certificate, says it's made out to other names, and asks again if it changes. Your organisation's **certificateExceptions** setting turns trusting it off.
- A server whose certificate is made out to other names says which, in plain words, and to use the server name your mail service gives (a domain's own `imap.` name pointing at mailbox.org's server said only `DnsName("*.mailbox.org")`) (#402).
- A server that refuses the secure connection because it offers only older encryption now says what it takes, for its administrator: MailCraft asks it again with the older kinds offered too, and names the version and cipher it chose ("TLS 1.2 with RSA key exchange, which keeps no forward secrecy (TLS_RSA_WITH_AES_256_CBC_SHA)", or DHE with a 1024-bit key). Such a POP server said only that it "may offer" older encryption, while Outlook connected to it.
- Mail from an Exchange or Outlook.com account's data file has its sender and recipients where the file gives their address only as their name: the mail you sent came in with no **From**, and Outlook's own sync messages with no **To**.
- A table copied from a message goes into Excel or another spreadsheet a row to a row and a cell to a cell (every cell came one under another), and a table sent from Google Sheets through Gmail has its columns as wide as it set them (they shrank to their words) (#393).
- An event, task or contact made in MailCraft is stored on the server under its own name (`…@mailcraft.ics`), as Zimbra asks: Zimbra wouldn't take an event named otherwise, so none made in MailCraft reached its calendar (#401).
- A date's month, in a task's **Start date** and **Due date** and the other forms' dates, opens on today's month when the box has no date (it opened on a January far from today), and stays open going from month to month: **Next month** and **Previous month** closed it (#394).
- On Linux Mint 22, Ubuntu 24.04 and other desktops whose interface font is a variable one named by its weights (Ubuntu's own), unread messages, headings and buttons are bold again: since 0.44 took the desktop's font, nothing in the window was (#397).
- A file in a message being written opens with a double-click, or **Open** in its right-click menu, as one in a message read does: one a forward carries over and one attached. A click on it did nothing.
- Send / Receive's progress window goes by itself a few seconds after all is done well, opened from **Show progress** too (it stayed until closed), and not while the pointer is over it; one that failed stays on why. **Esc** puts it away, and a click outside it once nothing is under way.
- A draft opened again from **Drafts** is in the fonts and sizes it was written in, the message's own and a word's own, and goes out in them: it came back in MailCraft's own font (#323).
- An on-premises Exchange account signed in with NTLM behind a proxy such as Envoy no longer asks for its password again just after it starts: a sign-in begun while the account's other connection had a request out could have its answer passed to the wrong connection and refused (#372).
- On a Linux desktop drawn through X11, such as Linux Mint's Cinnamon, text is no longer larger than the desktop's: its text scaling factor was applied twice since 0.44 (#287).
- "… needs its password" is said in the window's language, not in English (#260).
- A message's window opens at the size the last one was made, and stays so: it went back to its first size as it opened (#390). So do a message being written, a message's source and an event, task or contact in its own window.
- In the calendar's Day, Work week and Week, a click on a free half hour makes an event of that half hour, the one lit up, as a drag over it does: it made one an hour long (#381).
- In the Schedule view, a meeting of your own whose first word is too long for its box shows as much of that word as fits, with "…", when that's three letters at least (*Синхр…*): since 0.44 it was a plain block, and a day of Russian titles was mostly blank. A colleague's time taken is still a plain block where no whole word fits (#382).
- In the Schedule view, only events that overlap share their row's height: one overlap made every event of the row half as tall, too low for its title (#383).
- A message laid out in columns shows its lines outside its body too, such as the details of a request (its link, author, due date, subject) a help desk puts before the description it was sent: they were left out (#389).
- A table of values inside another table, such as a help desk's in the column of its notice, keeps its columns in a pane too narrow for its words, scrolled sideways: it went one cell to a line, each as wide as the table (#389).
- A meeting opened again shows every guest in **Invite** as a chip: the last was text, its name and address, on a line of its own; so too after the address book's **OK**, a meeting made from the Schedule view and **Reply with meeting** (#378).
- **Esc** closes a message being written, as closing its window does: at once with nothing written, else asking whether to save it. In the main window it does so while the keyboard is in the message. With people suggested under To, Cc or Bcc, Esc puts them away first and the box keeps the keyboard (#377).
- The line under **To**, **Cc** and **Bcc** runs under the whole field, people's chips included, as **Subject**'s does: it started after the last chip (#379).
- In Russian and other languages with long words, a message's **Send** holds its icon and word, its labels' column is as wide as its longest label (**Bcc**'s ran into its field), and the question for an occurrence of a repeating event shows **Open the series** whole, with **Cancel** beside it rather than over it (#376).
- On an on-premises Exchange account, an appointment made or changed elsewhere (in Outlook on the web, on a phone) shows in the calendar as soon as new mail would, within half a minute: it waited for the next full sync, ten minutes and more (#388). So do contacts, tasks and notes.
- On an on-premises Exchange account, a change to an appointment's notes or **Show as** is no longer refused with "Set action is invalid for property" on a meeting someone else organised: its time zone was sent with it, though its time hadn't changed (#312). A change Exchange still refuses is said each time; a second one to the same appointment was lost with nothing said.
- On an on-premises Exchange account, an invitation accepted in MailCraft goes to **Deleted Items** (or the folder chosen) as **After answering a meeting invitation** says, once Exchange has the answer, though it refused another field of the change: it stayed in the Inbox (#385).
- On Windows, **Restart to update** in a portable copy installs the new version when Windows holds MailCraft's program a moment after it has closed (as it can while it looks the file over): the copy is tried again for half a minute. It was tried once, and the old version reopened.

## 0.44.0 - 2026-12-02

*What testers meet with 0.43.*

Thanks to mbadici for the Romanian translation (#341), and to HPG84 for reviewing the German one (#331).

### Added

- **New data file…** in **File › Open & Export** (#360), as Outlook's New Outlook Data File: an empty data file on this computer, saved where you choose, a mailbox of its own with no server and Deleted Items in it. Mail you move or copy into it is kept there, off the server, and removing the mailbox leaves the file where it is (`account.newDataFile`).
- **A contact's picture** (#307): **Add picture…**, **Change picture…** and **Remove picture** in the contact form. A photo chosen is shrunk to 256 pixels across and saved in the contact, on this computer or in a CardDAV address book, so it shows wherever the person does (`contact.update`'s `photo`). Not offered for an Exchange account's contacts yet. A vCard 4.0 card's photo written with its comma escaped (`base64\,`, as RFC 6350 has it, and as Stalwart and Radicale write photos) is shown now too.
- `OR` and brackets in a search (#300): `from:ana OR subject:plan` finds either, `(from:ana is:unread) OR -(subject:x body:y)` groups and negates terms. `OR` binds closer than the terms around it, as in Gmail (`a b OR c` is a and either b or c); a server is asked what it can be, and what it finds is checked here.
- Categories by name in the message list (#355), in **File › Options › Mail**: **Show category names in the list** writes each category's name in a small label of its colour where its dot was (in the single-line list's Categories column too), as many as there's room for and "+N" for the rest; **Tint messages in their category's colour** puts a tagged message's row on a pale wash of its first category's colour, in the light theme and the dark one (`view.categoryNames`, `view.categoryTint`). A screen reader says a message's categories with it, by name, the names shown or not.
- **Shade every other message** in **File › Options › Mail**: the message list's rows alternate with a light shade, as a table's, in the light theme and the dark one (`view.stripedList`).
- **Put a line above signatures** in **File › Options › Mail** (#354): turned off, a signature goes into new messages, replies and forwards without the `-- ` line over it, as Outlook puts one in (a signature made in HTML code stands alone too); a draft opened again keeps it as it was written. On to start, as before (`options.signatureLine`; an organisation's profile can set it as `signatureLine`).
- Keyboard shortcuts of your own (#348): a `keymap.json` beside MailCraft's account list and settings binds a key, or two keys one after the other (`g i`), to any command by its id, with its params, and `null` takes a key's own command away; every other key keeps MailCraft's shortcut. A key typed in a text box stays typed, and a key never runs what MailCraft asks about first. A file that can't be read, or an entry that can't be used, is said, never a start that fails. How: [keyboard shortcuts of your own](docs/keyboard.md).
- The window follows the system's text size (#306): Windows' **Accessibility › Text size**, GNOME's interface font size and text scaling, and KDE's font size, changes followed while MailCraft runs; **Text size** in **File › Options › General** scales it again. On Linux the window draws in the interface font chosen in GNOME's or KDE's settings, where it can be read (Noto Sans, then DejaVu Sans, as before where it can't). Tried with GNOME's settings through xdg-desktop-portal; not with KDE's.
- The single-line list (**View › Single line**) names its columns over the messages, as Outlook's does (#345): a click on a name arranges the list by it (again, the other way, an arrow saying which), the border between two names is dragged to make a column wider or narrower (a double click puts it back), and a right-click on them chooses the columns shown: Importance, Attachments, From, Subject, Received, Size, Categories and Flag status (**Columns** under **By Date** too). The widths and the columns chosen are kept between runs, and an organisation's profile can set them (`listColumns`). The subject gives way first in a narrow list, then the other columns, Size first. Mail of a Microsoft 365 account through Graph has no size shown: Graph's messages don't say theirs.
- In the single-line list a column is moved by dragging its name to where it should stand, a line showing where it goes, or a place at a time with **Move left** and **Move right** on its name's right-click menu, as in Outlook: the attachments' clip or the flag at the right end, if that's where you want them (#358). The order is kept between runs; **Reset column order** puts them back, and `view.listColumns` takes an `order`.
- A column of checkboxes for the single-line list, as new Outlook's list has (#358): **Checkboxes** in the columns' right-click menu. A row's box ticks its message in or out of the selection without opening anything else, and the box over them selects every message, or none once they all are, half-ticked while some are. Hidden until chosen; `view.listColumns` names it `select`, and `list.selectNone` selects nothing.
- **My templates**, as in Outlook (#327): pieces of text with a title (bank details, directions, a standard answer), put into a message where its cursor is from **My templates** on the message's ribbon (in **More actions** when the message is narrow), formatted as they were made: bold, colours, lists and links, in the text alone when the message goes as plain text. **New template from the selection…** makes one of what's selected; **Edit templates…** renames, changes and deletes them, each formatted in an editor of its own, and **Cancel** there puts them back as they were. They're kept on this computer with MailCraft's settings, without pictures, and `mailcraft-cli` has `templates.list`, `templates.save`, `templates.remove` and `compose.insertTemplate`.
- An organisation's profile can give everyone templates (`templates`: a title, and text or HTML), listed first under **My templates** and put into messages as one's own are, but not changed or deleted there; a domain's profile can add its own (#327, #245).
- A message being written is saved in **Drafts** on its own every 3 minutes while it changes, as Outlook saves items not sent yet, so a computer that loses its power, or MailCraft ended hard, loses a few minutes of it at most (#327). It replaces the copy saved before, as **Save draft** does, and goes on this computer while the account works offline or its server can't be reached, as **Save draft** does. Nothing pops up: the message says when it was saved, beside **Save draft** (*Saved 10:42*), and only a save that couldn't be kept anywhere is said, once. A message being sent isn't saved, nor one in which nothing changed since. How often, or not at all, is set in **File › Options › Mail › Save drafts as you write**, which an organisation can set too. Tried with Dovecot.
- Romanian as an interface language (#341): **File › Options › General › Language › Română**, and a Romanian system picks it. The translation was made with the help of an AI and checked once over: a native speaker's corrections are welcome.
- While an account's automatic replies are being sent, a bar over the panes says so, with when they stop and **Turn off**, as Outlook says it (#330). An Exchange or JMAP account's server is asked once the account is connected; an IMAP account's replies are said once they've been read (**File › Info**) or set, as asking its Sieve server at every start would hold sending up where none answers. **File › Info** says "Ended" for replies past their last day, which the server no longer sends.
- On an IMAP server, automatic replies another program's filters turn on beside MailCraft's (a webmail editing filters MailCraft's include) are said, in **Automatic replies** and **File › Info**: the server sends one at a time, and Pigeonhole then sends neither and runs no rule (#330). Tried on Dovecot, Mailcow and Stalwart.
- Automatic replies can start and stop at a time of day, as Outlook's do (Friday 14:00 to Monday 08:30): **Only between these times** has a time beside each day, empty for the whole day (#330). Times are this computer's, and so are whole days now, on IMAP servers too (they went by the server's clock there); **File › Info** says them as the message list writes dates. On Exchange, JMAP servers, and IMAP servers through Sieve. Tried on grommunio, and on Dovecot, Mailcow and Stalwart, which sent a reply only inside the times.
- In the calendar, an event's edge is dragged to change when it starts or ends without opening it, as in Outlook (#318): its top or bottom in Day, Work week and Week, its left or right in the Schedule view, in quarter hours, with the new times outlined while it's dragged and **Esc** to leave it as it was; one occurrence of a repeating event changes on its own. Events are dragged along their row in the Schedule view too. A colleague's free/busy time, an event in a calendar that can't be changed and a meeting someone else organized aren't dragged. Tried with Radicale, Nextcloud, Stalwart and grommunio's Exchange Web Services.
- On Exchange, a distribution group opened as a colleague's calendar opens its people's calendars, as Outlook does, in a calendar group named after it (or the calendar group it was put in), each free/busy alone where they share no more; a group inside it is counted in. It was refused with "No mailbox with such guid" (#320).
- On Exchange, a distribution group in a message's **To**, **Cc** or **Bcc** shows as one (the people icon on its chip, how many are in it on hover), and **Expand group** on its right-click menu puts its people in its place, as Outlook's **+** does, so some can be taken out before sending; a group inside it can be expanded in turn (#321).
- Tasks are under headings as **Arrange by** puts them, as in Outlook (#325): by due date (Overdue, Today, Tomorrow, This week, Next week, Later, No date), priority, status, category (a task in two under both) or task list, the done ones last under Completed. Each heading says how many tasks it holds, and a click folds them away (its menu folds or shows them all), kept between runs. **Title (A to Z)** and **Last changed** list them without headings, as before.
- Tasks' side pane has Outlook's views of tasks beside **All tasks** and **Active tasks**: **Next 7 days**, **Overdue** and **Completed** (#325).
- Subtasks made in Nextcloud's Tasks, Thunderbird or SOGo show under their task, further in, and their task says how many are done; a task or subtask changed here keeps its place on the server (#325). Tried on Nextcloud 31 and SOGo 5.12 (Mailcow).
- A task made with **Create task** from a message links to it: **Open the message** in the task's form or its right-click menu opens it in its own window, wherever it was filed since (#325). On a CalDAV server the link is kept as the task's `URL`, a `mid:` address (RFC 2392); an Exchange account's tasks don't keep one. Tried on Nextcloud and SOGo.
- **@mentions** while writing, as in Outlook: type **@** and the start of a name in a message's text, and the people To would suggest (your address book, then your organisation's directory) are offered; pick one with the arrow keys and **Enter** or **Tab**, or with a click, and "@" and their name go in the text as a link to their address, and they're added to **To** if they aren't among the message's people (#313).
- **Follow up** while writing, in a message's **Options**, as **Follow Up** flags a message (#297): today, tomorrow, this week, next week, no date, or a day and a reminder of your own (**Custom…**, **Add reminder…**), said on the options row once chosen, and kept with the message when it's saved in **Drafts** and opened again, or taken back out of the **Outbox** (nothing of it is written in the message). Its copy in **Sent** is flagged so once it's there, on the server too (on Exchange, the sent item's own flag, day and reminder, as Outlook sets them), so it's in the To-Do Bar under its day and reminds you when asked; a reply to it from anyone else, in any folder but Junk and Deleted Items, marks it complete. An automatic answer (an out-of-office) isn't a reply. **Sent mail waiting for a reply** in **Search Folders** still lists everything sent that nobody answered. Tried with Dovecot, Stalwart and grommunio's Exchange Web Services.
- A calendar's colour can be chosen from its right-click menu in the Calendar's side pane, as Outlook's **Color**: **Automatic** or one of eight colours, its events drawn in it. The colour is kept on this computer, not written to the server (#337).
- Meeting rooms, as Outlook's **Rooms…** beside a meeting's place (#293): it lists the rooms and equipment your calendar server or Exchange lists (Exchange's from its room lists, as Outlook's Room Finder), and the one you pick is invited as a room, its name put in the place (equipment is invited alone). The room's server books it, accepting or declining the meeting itself, and its answer shows as a guest's; in the Scheduling Assistant it has a row of its own, marked with a pin, and **Next free time** goes around the times it's booked. Tried with Nextcloud 31 (its Calendar Resource Management app), Stalwart 1.2, SOGo 5.12 (Mailcow) and grommunio's room lists. SOGo's rooms aren't listed: one invited by its address is booked the same way, and one booked at that time is turned down in SOGo's words.

- Printing from **Calendar**, **People** and **Tasks**, as in Outlook (#329): the calendar's **Print** prints the days on screen **As shown** (a day, a work week or a week with the hours down its side, each event at its time and as long as it lasts, those that overlap side by side and the all-day ones in a band over the hours, the hours at the right in Arabic and Hebrew; a month a week to a row) or **As a list** of each day's events with their times and places; an event's **Print** prints its details with its guests and their answers; **Print** in People prints everyone listed, a contact's **Print** their details; **Print** in Tasks prints the list as it's shown, a task's **Print** its details. An event's, a task's or a contact's form prints what it holds, saved or not. Each in MailCraft's language, dates as MailCraft writes them.
- **Print** and **Quick print** go to the printer without a PDF viewer where the system offers a way (#329): on Linux, **Print** opens the desktop's print dialog (the print portal, a Flatpak's too) and **Quick print** prints at once on the default printer (CUPS); on a Mac, **Quick print** prints at once on the default printer; on Windows, **Quick print** prints with the print command of your PDF app, where it registers one. Elsewhere the PDF opens in the viewer to print from, as before.
- **Print** and **Save as PDF** lay their pages out on your paper: Letter in the US, Canada, Mexico and the other countries that use it, A4 elsewhere, or the paper your system's default printer or settings say (CUPS on Linux and a Mac, `/etc/papersize`, a Mac's default paper, Windows' region settings) (#329). They were always A4, so a printer with Letter in it scaled every page down.
- A portable copy asking for a password has **Remember on this computer** (#260), off at first: ticked, the password is kept in this computer's system keychain (Credential Manager on Windows), apart from an installed MailCraft's, and the next start here signs in without asking; another computer asks again, as the portable folder still holds no password. A remembered password the server turns down is asked for again with the box ticked; unticked then, or with the account removed, it's taken out of the keychain.
- A contact's form has the parts of a name, as Outlook's Full Name has them (#324): **Prefix**, **First name**, **Middle name**, **Last name** and **Suffix** (a title such as *Dr. med.* before the name, a degree after it, apart from the job title), and a **Nickname**, under **+ Add name details** while they're empty; the full name follows the parts typed while it's what they made. **Department** and **Profession** are beside **Company** and **Job title**; **Web page**s, each Business, Home or Other, and **IM address**es are added one by one; and there's an **Anniversary**. People shows them, and a contact printed prints them. On a CardDAV server they're vCard's `N`, `NICKNAME`, `ORG`'s units, `ROLE`, `URL`, `IMPP` and `ANNIVERSARY`; in a `.pst` file the name's parts and the department are Outlook's own fields.
- OpenDocument attachments (`.odt`, `.ods`, `.odp`) preview in the reading pane as Word, Excel and PowerPoint files do: a text's headings, paragraphs (bold, italic), lists and tables; a spreadsheet's sheets as grids; a presentation's pages as their text, without its speaker notes. An encrypted file has no preview (#292).
- On a Mac, an **Edit** menu in the menu bar: **Undo**, **Redo**, **Cut**, **Copy**, **Paste** and **Select all** do in the text box being typed in, in any of MailCraft's windows, what their keys do.
- A right-click in a text box (the search box, a dialog's fields, a message's subject) offers **Cut**, **Copy**, **Paste** and **Select all**, as the text of a message being written does: with the mouse alone nothing could be pasted there. Paste puts in copied files, text or a picture, as **Ctrl+V** does; a password is never cut or copied.
- HEIC and HEIF photos, as iPhones and Macs send them, show a thumbnail on their attachment card and open in **Preview**, upright: they showed as a file's icon only. A photo larger than a 24-megapixel camera's shows the preview picture it carries.
- A file written into a message's text with uuencode, between `begin 644 name` and `end` lines, as old mail programs and scripts send one (found with #260), is listed with the message's attachments, opened, saved and forwarded as they are, and counted by the paperclip and `has:attachment`; its lines no longer show as text. Tried with Dovecot.

### Changed

- In everything with someone, **Add to their contact…** puts the web addresses their signature gives in their contact's web pages too, as business web pages after those it has, now that the contact form has them (#324); it's offered for a signature that gives a web address alone. It put in their phone numbers only.
- People's side pane says how many contacts it shows in the People layout too, above the A–Z list, as Cards and List did (#363): those in the address book chosen, or in every book, and those the search finds. One is "1 person".
- An Alt code (Alt+0201 for É) is typed as Windows types it, in the code page of the keyboard layout in use, where MailCraft worked it out from tables of its own for the interface's language.
- On Windows, when DirectX 12 offers no graphics card and the processor draws MailCraft's window, `mailcraft.log` names the display drivers Windows has, so whether the card's maker's driver is missing or the card is too old can be told (#168). Drawn that way, MailCraft uses far more of the processor: [known gaps](docs/gaps.md) says how much, and what helps.
- A rule's form names what it looks for **Condition** and what it does **Action** (#341): they were *When mail* and *Then*, which left a choice such as *From contains* half a sentence.
- German says "Sie" throughout (five texts said "du"), answers to invitations use the buttons' words (*Zugesagt*, *Mit Vorbehalt*, *Abgesagt*, where some notices said *angenommen*, *vorläufig* or *abgelehnt*), and attachments are *Anlagen* everywhere (#331).
- Calendars are drawn in the colour their server gives them, as its web page and other apps show them (#337): CalDAV's calendar colour (Apple's `calendar-color`, kept by Nextcloud, SOGo, Stalwart, Radicale and Apple's Calendar) and Exchange Online's. They had colours of MailCraft's own in turn, so most didn't match. A colour too pale for the light theme or too dark for the dark one is deepened or lightened enough to stand out. Tried with Nextcloud, SOGo, Stalwart and Radicale.
- On an IMAP server, automatic replies answer a sender once a week, not every day (Sieve's own default, and SOGo's), answer mail sent to any of the account's addresses (mail to an alias got none), and never answer mailing lists, bulk mail, mail sent automatically or a no-reply address, whatever the server skips by itself (#330); the dialog says so. Tried on Mailcow (mail to an alias answered from the alias, a no-reply sender left unanswered), Dovecot and Stalwart.
- The Schedule view is easier to read with many people in it (#206): its hours fill the view's width when they're fewer than fill it (with **Only work hours**), and a title is shortened only after a whole word, time too short for its first word being a plain block in its colour, its title and time on hover; it was a box with a letter or two of its title (*З…*, *Обуч…*).
- A meeting's **Invite** box shows its guests as **To** shows a message's people: each a chip by name (the address on hover), **×** or **Backspace** to take one out, a double-click to edit one, suggestions while you type, **Ctrl+K** to check names, and the box growing a line as they need. It was one line of addresses separated by ";", cut off when long (#314).
- English spelling as you type checks with SCOWL's American English dictionary, as the other Craft apps do: common misspellings such as *thier*, *untill* and *occured* are marked, where the smaller built-in word list took them as words. SCOWL's notice is on **File › About**, under **Spelling dictionaries**.

### Fixed

- A meeting invitation on an Exchange account (on premises, or Microsoft 365) is in the calendar once, as the server puts it there; MailCraft added a copy of its own beside it (#364).
- A repeating meeting on an Exchange account (on premises, or Microsoft 365) keeps its time of day when summer time starts or ends: MailCraft reads the time zone Exchange gives it, writes the zone with a series made or changed here, and takes the computer's for one that has none. It repeated at the same UTC time, an hour off (#365). Tried with grommunio.
- Calendars and contacts (iCloud, a CalDAV and CardDAV server) can be added for an address whose mail is already in MailCraft, as an Apple ID that is a mail account's address: they were turned away as already added. Their account is named with its server over its calendars and address books (#366). Tried with Mailcow (SOGo).
- In the browser, Ctrl+R replies (⌘R on a Mac), Ctrl+F forwards and Ctrl+E searches, as in the app: the browser no longer reloads the page, losing what was open, or takes those keys.
- Screen readers say whether a drop-down's list is open or closed.
- Shortcut keys in menus are written in the interface's language (Strg+X in German, Ctrl+Maj+1 in French).
- The Windows installer refuses a per-user install (`ALLUSERS=""`) before writing anything: MailCraft installs for everyone on the computer.
- Closing MailCraft after the graphics device stopped (a driver reset) ends it cleanly; it said the window couldn't open.
- An AI agent's picture of the window comes at once while MailCraft sits idle; it waited for the window's next idle frame, up to 20 seconds.
- Screen readers name the Archive dialog's folder, age and unit by the words beside them; they were read by their value alone.
- My templates and a meeting's Rooms list stay open when their scroll bar is clicked; a choice, or a click outside them, closes them.
- Alt+Shift+S no longer sends the message being written, nor Ctrl+Shift+Enter or Ctrl+Alt+Enter one in a window of its own: its keys need their own modifiers alone, as the main window's do.
- A photo taken on a phone shows and prints the right way up: pictures in a message, their previews and a printed message or PDF turn as the camera says; they showed on their side.
- A message whose subject holds a NUL character (`=?utf-8?q?a=00b?=`) no longer stops MailCraft on Linux under X11 as its window opens, nor does a folder or reminder named with one: window titles leave it out, as WordCraft's do.
- A new message in its own window, and a message opened in one, are read by screen readers: their buttons, boxes and text, as the main window's are. They showed a screen reader nothing (storytold's egui gives every window its own accessibility adapter, emilk/egui#8810). Checked with Windows UI Automation.
- A folder's new mail shows as soon as its list is read, before its newest messages are downloaded (#357): a new message showed only once it and the folder's other newest messages, up to 40 of 2 MB each, were downloaded and its unread mail counted, and a first sync showed each folder only after its downloads. A folder with nothing new isn't searched for new mail at each sync either, one less wait on the server per folder. Tried with Dovecot and GreenMail; not with Gmail itself.
- On a server that keeps every folder under INBOX, as cPanel's and Courier's do (`INBOX.Sent`), Sent Items, Deleted Items and your own folders are shown beside the Inbox, no longer inside it, folded away with it (#353). Where not every folder is under it, an IMAP account's settings have **Root folder path**, as Outlook's do (`rootFolder` in `account.update`); new folders at the top go into it. Tried on Dovecot set up as cPanel's is.
- A data file open in another copy of MailCraft, an older or newer one, is no longer set aside as damaged and started again empty: MailCraft says it's open in another copy, as it did for a copy of the same version.
- MailCraft set to start in the notification area comes up when a data file can't be opened as it starts (one held by another program, or damaged), saying so with **Continue** (#260): it waited for **Continue** with its window hidden and no icon in the notification area, and only Task Manager could end it.
- A file whose size is a multiple of three bytes is saved and opened as it was sent when a mail gateway wrote its footer ("Scanned by …") after it in the message (#260): the footer's letters were still added to the end of the file (only a file of another size was saved right in 0.43.0), and Word said the document couldn't be opened. Tried with Dovecot (IMAP and POP3) and Stalwart.
- Typing in a message written in a window of its own no longer draws the main window again with each key, which made fast typing there lag a little on Linux (#287): each window of its own (a message being written, a message opened, its source) is now drawn by itself.
- On Windows, a new mail notification plays the sound chosen for **New Mail Notification** in Windows' sound settings, and a reminder the one chosen for **Calendar Reminder** (#308): Windows played its own sound for them whatever was chosen. **(None)** chosen there makes them silent.
- A message saved more than once while its account works offline, or while its server can't be reached, is one draft in **Drafts** once the account connects (#327): each save was kept as a draft of its own, and all of them were filed. Tried with Dovecot.
- A message saved again a moment after its last save, before **Drafts** was read again, leaves one copy there, as does one saved offline after its copy was on the server (#327): the newer copy was filed beside the one before. Tried with Dovecot.
- An on-premises Exchange account signed in with NTLM behind a proxy that passes requests on over a shared set of its own connections to the server (Envoy, as it's set up by default) no longer keeps asking for its password while it's right (#342). The account's connections signed in at the same moment, one's answer reached the server on the connection another's challenge came on, and the refusal was taken for a wrong password. A connection now signs in with no other request of MailCraft's to that server begun meanwhile; a sign-in whose connection the proxy closed with its challenge starts again on a new one, and one refused with the password the server took earlier is tried once more. A wrong password is still said, once. Tried behind Envoy 1.36 in front of an NTLM server (pyspnego) passing to grommunio; Kerberos still signs in (Samba's domain controller).
- A colleague's photo asked for as an on-premises Exchange account starts comes once it's connected; it said "not connected", and the person went without their photo for hours (#342).
- An empty date box says how to write a day in the window's language (*JJJJ-MM-TT* in German, *ДД.ММ.ГГГГ* in Russian with that order), in every form that has one: it said *YYYY-MM-DD* in English whatever the language (#330). The day in **Don't send before** is written and read in the order **File › Options › Dates** sets, as the other date boxes are: it was always *YYYY-MM-DD*.
- Automatic replies set in Outlook from a day and a time (Friday 14:00 to Monday 08:30), or formatted (bold, links, a signature), keep their times and formatting when they're turned on or off here, or saved with their words unchanged (#330): they became whole days, in plain text. On Exchange, and on a JMAP server; a reply whose words are changed here is saved as plain text, as the dialog now says. Tried on grommunio's Exchange Web Services.
- On Exchange, a change to an appointment made in MailCraft goes as what you changed, as Outlook writes it (#312): every field went, its repeating and times too, which Exchange refused for some ("Set action is invalid for property.", sent again and refused at every start), and a repeating meeting written so lost the occurrences moved or changed in it. A change Exchange still refuses is said once, naming what it refused, and Exchange's copy is kept. Tried on grommunio.
- An event deleted while the sync storing it was still running stays deleted (#317): one just made came back from the server and stayed there, and one just moved came back until a later sync. It's deleted on the server with the next sync. Tried on grommunio (Exchange) and Radicale.
- On Exchange, a meeting you organize shows as yours, accepted, where you're on its guest list (#144), as Outlook puts you there: when the server gave that place no answer, the meeting, a repeating one too, showed as tentative and waiting for your answer. Tried on grommunio.
- The calendar's search results write each day as the message list, the To-Do Bar and the task list do (*Sun Nov 29*, *вс ноя 29* in Russian): they wrote it out as the Day view's heading does (*воскресенье, 29 ноября 2026*).
- The Day and Schedule views' date heading starts with a capital where the language writes a weekday small (*Понедельник, 30 ноября 2026* in Russian), as the message list's headings do (#206).
- On Exchange, new mail comes within about half a minute, in any folder (#145): it took four minutes. The look every two minutes started over at whatever MailCraft did meanwhile (a message opened, a colleague's times asked), counted from the end of the full sync and its calendars rather than from when the Inbox was read, and waited for a full sync of many folders. The server is now asked every 30 seconds which folders changed, and those are read then; the Inbox is read every two minutes besides.
- On Exchange, a new calendar group's people show in seconds while the calendars are being read (#208): a calendar sync begun by a change made here (an event edited, a reminder dismissed, **Update Folder**) held them, and their free/busy times, until it had read every calendar, a minute or two on a big mailbox. A colleague who shares only their free/busy time is asked about once, not twice, and not again at every sync for an hour, so syncs with many colleagues take less time too.
- In **Rules**, an Exchange mailbox's rules made in Outlook can be turned on or off, moved, edited (those MailCraft can say) and deleted, and **New rule on the server…** is beside the account's heading, over its rules (#214): each rule said it could be changed here, but every button was off until a box over them was ticked, and **New rule on the server…** came after the last rule. The first change asks once, as it removes Outlook's own copy of the rules for good, with the rules Outlook keeps turned off or runs only on its computer. Those were never on the server, which is why they weren't listed; the list now says so.
- In **Rules**, an Exchange mailbox's rules made in Outlook *from people or public group* or *sent to people or public group*, or with several words in one condition, can be edited (#214): they were *Made in another program*, with no **Edit**. Several people or words are in the rule's box separated by ";", any of them matching, as in Outlook; a change goes to the server as what was changed, each person kept as Outlook named them. Tried on grommunio.
- In **Rules**, an Exchange mailbox's rule that moves mail to a folder can be edited when the rules were read before MailCraft knew the account's folders (just after adding it), or the folder was made in another program since: it was *Made in another program*, with no **Edit**, until MailCraft was restarted. The folders are listed again first. Tried on grommunio.
- In **Rules**, a rule on an IMAP server that deletes mail or moves it to Archive can be made before MailCraft knows the account's folders (just after adding it): it was refused, saying the account has no Trash (or Archive) folder. Tried on Dovecot.
- On a Mac, scrolling stops at the last rule in **Rules**, as it does in the panes since 0.41 (#338): with a trackpad, or a mouse that scrolls smoothly, the list went on past it, blank space under it while the pointer rested there. The same in every dialog that scrolls, the To-Do Bar, and a table wider than the reading pane.
- The calendar no longer flickers without end between colleagues' free/busy times and none: a meeting's **Scheduling Assistant** asking for the same people on another day took the calendar's answer each time, and the calendar took it back, until MailCraft was restarted. Each keeps its own now (#322).
- In the To-Do Bar's **Appointments**, every title starts at the same place, the times and lengths before them a column as wide as the widest: a title beside a short length ("2 h") started further left than those beside "30 min" (#315).
- A click on the To-Do Bar's line between **Appointments** and **Tasks** leaves nothing behind: it left the line lit and the pointer an up-down arrow wherever it went, until something else was clicked. The arrow shows over the line and while it's dragged; from the keyboard, **Tab** reaches the line and **Up** and **Down** move it (#319).
- The **Reminders** window, now a window of its own over other apps', looks like MailCraft's other windows: its title bar is dark in the dark theme (it was the system's light one), it's as tall as its reminders, to a few rows with the rest scrolling (it was as tall as a dozen with one, empty below its buttons), and it opens where you last left it, not in the middle of the screen (#299).
- On a Mac, MailCraft's window stretched to fill the screen (not full screen) opens again as it was left: it came back 20 points short at the right and bottom, as macOS opens a window that size smaller (#316).
- On a Mac, MailCraft quit in full screen starts in full screen again, as other Mac apps do, and leaving full screen puts the window back where it was before: it came back as an ordinary window the size of the screen.
- A message is shown and printed in the fonts it was written in, where your computer has them: one you wrote in a font, in **Drafts** and **Sent**, and mail from others too. The reading pane and print showed every message in MailCraft's own font, though the message went in yours (#323).
- In **File › Options › Calendar**, the **Work days** go from Monday to Sunday again, from where the language starts its lines: since 0.43 they read Sunday to Monday from the left (#339).
- On the File page, the rail is as wide as its longest name in every language, as far as the window leaves room: in Russian, Options' *Конфиденциальность и безопасность* was cut off at its edge. A name that still doesn't fit ends in "…" and shows whole when pointed at (#340).
- On the File page, the rail scrolls in a short window: with Options open, **About**, **Exit** and Options' last parts were past the window's bottom, out of reach.
- In Arabic and Hebrew, the File page's rail is at the window's right, its icons and names from its right edge, as the folder pane is: it stayed at the left, its names against its left edge.
- On Exchange, one occurrence of a repeating event deleted in MailCraft is deleted on the server too, as Outlook deletes it: it was taken out of MailCraft's copy alone, so Outlook on the web and phones still showed it, and the next sync brought it back. Tried on grommunio.
- On Exchange, accepting, tentatively accepting or declining a meeting (or one occurrence of it) answers it on the server, as Outlook does, and the server sends the organizer your answer: MailCraft mailed the answer itself and left the meeting on the server unanswered, so Outlook on the web, phones and the organizer's tracking still waited for it, and the next sync could undo it. A meeting declined goes from the calendar there too. A meeting Exchange can't answer (one MailCraft put in the calendar from the invitation) is answered by mail as before. Tried on grommunio.
- On Microsoft 365 (Graph), one occurrence of a repeating event deleted in MailCraft is deleted on the server too, as Outlook deletes it, and the server tells the guests of your own meeting, as it does for a whole one: it was taken out of MailCraft's copy alone, so Outlook on the web and phones still showed it, and the next sync brought it back. Occurrences deleted or called off in Outlook aren't shown in MailCraft any more either.
- On Microsoft 365 (Graph), a single occurrence of a repeating event moved or changed in Outlook shows as it is, as on Exchange (#204), and one changed in MailCraft (moved, renamed) is changed on the server: MailCraft kept the series' usual time and details on that day, and sent an occurrence changed here as a new event of its own, so it showed twice, beside the series, there and here.
- On Microsoft 365 (Graph), accepting, tentatively accepting or declining a meeting (or one occurrence of it) answers it on the server, as Outlook does, and the server sends the organizer your answer (none when they asked for none): MailCraft mailed the answer itself and left the meeting on the server unanswered, so Outlook on the web, phones and the organizer's tracking still waited for it, and the next sync could undo it. A meeting declined goes from the calendar there too. A meeting the server can't answer (one MailCraft put in the calendar from the invitation) is answered by mail as before.
- In Arabic and Hebrew, the choices shown as joined buttons go from the right, as the words read: **Theme**'s System, Light and Dark, the calendar's views and the rest went from the left. The **Work days** still go from Monday at the right.
- In Arabic and Hebrew, the calendar runs from the right, as calendars in those languages do: in **Day**, **Work week** and **Week** the hours are at the right and the days go leftward from Monday, in **Month** and the small months (the side pane's, the To-Do Bar's, a date's) Monday is at the right, an event's colour and words start at its right edge, and **Today** and the calendar's headings are at the right. An event dragged goes to the day it's dropped on there. It all stayed as in English.
- In Arabic and Hebrew, arrows back and forward point the way the language reads: the File page's **Back** and **Undo** point right, as do **Reply** and **Reply all**, **Forward** points left, and so do the calendar's **Next**, a month's and **Next free time**, **Previous** pointing right. They pointed as in English.
- In **File › Options › Calendar**, each of the **Work days** shows its whole name when pointed at again, and a screen reader is told it (*Monday*, not *Mon*): since 0.43 they showed only the short names.
- In Arabic and Chinese, the small months' weekdays (the calendar's side pane, the To-Do Bar, a date's) each have a letter of their own, ن ث ر خ ج س ح and 一 二 三 四 五 六 日: every day had the same one, the first of its name (ا, 周 or 週).
- In Arabic and Hebrew, a switch (in **File › Options** and elsewhere) is off with its knob at the right and on with it at the left, as the system's own are: its knob went as in English, at the left for off.
- In Arabic and Hebrew, the calendar's **Schedule** view runs from the right too: the calendars' names and **Only work hours** are at the right, the day's hours go leftward from them, opened on the working day, and a time dragged across, an event dragged along its row or by its edges go where they're dropped there. It ran from the left, as in English.
- In Arabic and Hebrew, the formatting bar of a message being written (and of a signature) starts with its font and size at the right, as the rest of the bar runs: they went rightward from the bar's right end, past it, and were cut off.
- In Arabic and Hebrew, dialogs read from the right, as the window does: their title, words and rows start at their right edge, and their buttons are at their left, the main one first from the right on Windows (last on a Mac and Linux), as those systems mirror their own. They were laid out as in English.
- In Arabic and Hebrew, the event, task, contact and follow-up forms run from the right: each label with its icon at the right edge, the fields after it, **All day** right after the time, and the reminder, repeat, show-as and a series' pattern choices from the right too.
- In Arabic and Hebrew, a meeting's **Scheduling Assistant** runs from the right, as the **Schedule** view does: the names at the right, the hours going leftward from them, and a click moves the meeting to the time under the pointer. It ran from the left, as in English.
- In Arabic and Hebrew, a message's attachments run from the right, the first at the right, each with its picture and name at its right and its **▾** at its left; a message being written has its files the same way, **×** at the left. They were laid out as in English, from the reading pane's left.
- In Arabic and Hebrew, the calendar's, People's and Tasks' **Minimize the folder pane** is at the pane's left, where it meets the rest of the window, as Mail's is: it was at the window's right edge.
- In Arabic and Hebrew, a form's labels are at its right and their values left of them, as the dialog's title: **Folder properties**, **Add an address**, **Edit rule**, **Word count**, **Insert link**, a certificate's details, **Advanced search**, an organization's details and an attachment's header; a table previewed from an attachment has its first column at the right. They were laid out from the left, as in English.
- In Arabic and Hebrew, the lists in **Categories** and **Rules** run from the right, each colour or switch and name at the right and its buttons at the left, with **Import…** and **Export…** at the left end of the row over them; **Select names** has its names at the right and the addresses left of them; **Insert link** and a message's **MailCraft** alert read from the right with their buttons at the left, and **Open a repeating event**'s **Cancel** is at the row's left end. They were laid out as in English.
- In Arabic and Hebrew, a text box's words start at its right, as the system's own boxes do: its hint, the caret of an empty box and what's typed, an address in Latin letters too, in every one-line box (a message's **To**, **Cc** and **Subject** among them) and in the boxes of several lines of forms (an automatic reply, a form's notes, a note). They were at the left, as in English. A message being written keeps each paragraph in its own direction.
- In Arabic and Hebrew, the other messages of a conversation, listed under the one being read, have who sent each at the right and when at the left, as the message list has them: they were as in English.
- In Arabic and Hebrew, **Check names** lists the people a name could be from the right, as **Select names** does: they were at the list's left.
- In Arabic and Hebrew, a sentence of the interface that starts with a word in Latin letters ("MailCraft …", "Ctrl+Enter …") reads from the right, as it's written: it was laid out left to right, read back to front with its full stop at its start.
- In Arabic and Hebrew, **Notes** run from the right, the first note at the right, each with its date at its right and its folded corner and files at its left, their count at the left over them: they ran from the left, as in English.
- **Propose new time**'s **Don't answer** is in every language: it was in English whatever the language.
- A meeting's room stays a room when the meeting is changed in MailCraft (#293): it went to the server as a person, and on Exchange Online as a guest who must attend; an Exchange meeting's rooms are among its guests, where they weren't shown.
- A meeting's form ends at one edge: **Invite…** ran a few points past it, and the notes, **Save** and **Cancel** under it with it (the button's room was worked out from smaller padding than it's drawn with).
- On an IMAP server that had neither, the **Drafts** folder made for a draft saved after **Sent Items** was made for a message sent no longer takes Sent Items out of the folder pane: the account had no Sent folder until its folders were next read from the server. Tried with Dovecot.
- A message marked read just as its folder was being synced stays read, as does any other change made to a message then: the sync could write what the server said before the change over it, and the message showed unread again until the next sync.
- An account that signs in through Microsoft or Google isn't asked to sign in again when a sign-in just renewed is refused partway through reading a folder asked for meanwhile: it's renewed again, as any other refused one is.
- A reply or forward writes who sent the original, to whom and when in the window's language, as Outlook does: *Von:*, *Gesendet:*, *An:*, *Betreff:* in German, the day named in it too. They were in English whatever the language. A reply's signature still goes above the original, and a draft opened again still has its line over it, whichever language its header was written in.
- Mail written by a command MailCraft is started with (`--cmd mail.reply`, a meeting's answer) is in the window's language: it was in English, as the commands ran before the language was set.
- In Arabic and Hebrew, bold text is bold where the interface's font has no Arabic or Hebrew (Windows 11's Segoe UI Variable, the Mac's and Linux's too): headings, unread folders and mail, the selected tab, the main button, a reply's labels and what's written in bold were drawn in regular letters (the interface's font has no Arabic or Hebrew, and the one drawing them gave only its regular face).
- A message marked complete in the To-Do Bar stays off its list while the disk is slow to keep the change: its folder is read again once the change is written, and the window no longer waits up to ten seconds for it then shows the message back.
- **Print** and **Save as PDF** print Hebrew and Arabic from the right, as they're read, a paragraph in them starting at the page's right, and Arabic's letters joined as they're written: their letters came out back to front, each line from the left, Arabic's each on its own (#329). In MailCraft in Arabic or Hebrew, the header's names are at the right, their values left of them.
- A contact from a CardDAV server saved in MailCraft goes back with all it had but what was changed (#324). Lost or changed were: a second job title or note (another language's), the department (`ORG`'s units were run into the company's name), an address's post office box and extended address (run into its street), its label and its place on the map, the language and sorting of a name, company, title or note, which of two lines with one address or number was preferred, a line saying nothing, and emails or numbers past 20 and addresses past 10; a vCard 3.0 card went back as 4.0, with 3.0's lines (a photo's) in it. A number whose types are quoted apart (`TYPE="voice,work",PREF`, as Nextcloud gives a 4.0 card back in 3.0) lost its other types and preference. Tried on Stalwart 1.2.1, Nextcloud 31 and Radicale 3.9.
- Attachments opened in another app, messages printed through the PDF viewer and video attachments written out for their pictures are cleared from the temporary folder when MailCraft closes, as Outlook clears its own (#336): they stayed there (a printed message's PDF always, even from a portable copy), unless MailCraft was portable or kept an account online only. One handed over in the last two minutes stays for its app to open, as does one an app still has open on Windows; they go at a later close, or at a start once they're a day old. A portable copy, or one keeping an account online only, still leaves nothing.
- On Windows, **Open MailCraft** and **Exit** on the notification-area icon's menu work after **Keep MailCraft running when its window is closed** is turned off and on again: they did nothing until MailCraft was started again.
- On a Mac, MailCraft's icon at 16 and 32 pixels on a screen that isn't Retina (a Finder list, a menu) is given as macOS reads it at those sizes: given as a PNG there, as before, macOS could misread it.
- On a Mac, the application menu (**About MailCraft**, **Hide MailCraft**, **Quit MailCraft** and the rest) is in the window's language, and changes with it: it was English.
- On Linux and the BSDs, MailCraft started before the desktop's Wayland compositor is ready (a session KDE restores at sign-in) starts again a second later, three times at most: it ended with "Broken pipe (os error 32)".
- On Linux and the BSDs, a graphics card whose driver has neither Vulkan, OpenGL 3.3 nor OpenGL ES 3.0 (Intel's Ironlake graphics has OpenGL 2.1) draws MailCraft with Mesa's software renderer, on the processor: the window couldn't open, "Failed to create surface for any enabled backend". The log says so.
- **Print** and **Save as PDF** print Hindi, Bengali, Tamil and the other Indic scripts, Thai, Khmer and Myanmar as they're written, their letters joined and vowel signs in their place: they printed a character at a time (क्षत्रिय as क्षत्रयि). An accent typed after its letter (e and U+0301, as macOS writes é) prints on it, not beside it. Text copied from the PDF comes back as it was written.
- On Linux and the BSDs, a screenshot copied with xclip, Flameshot or another program that offers a picture alone pastes into a message: MailCraft asked first for copied files and text, the program answered with the picture, and nothing was left to paste. What the clipboard offers is asked now, and only that read.
- A screen reader says what a message's **To**, **Cc**, **Subject** and text are, in its own window too: Narrator and Orca read each as "edit", nothing more.

## 0.43.0 - 2026-11-28

*A more polished look: the system's own interface font, and what testers met with 0.42.*

### Added

- New mail's notification plays the system's new mail sound, as Outlook's does; it came silent, whatever Windows was set to play. On Windows it's the **New Mail Notification** sound, which Windows' sound settings can change to any sound file; **File › Options › Mail › Play a sound** turns it off (#308).
- **Compose messages in HTML** (**File › Options › Mail**): new messages, replies and forwards go as HTML even with nothing formatted, so a signature your mail server adds (Exchange's, for one) keeps its formatting. Off unless you turn it on; a message set to **Plain text** still goes as text (#305).

### Changed

- The interface is drawn in the system's own font, with a Semibold for what stands out (an unread message, a heading, a name), as the system's own apps are: Segoe UI Variable on Windows 11 (Segoe UI on Windows 10), the Mac's system font where it was Arial, and Noto Sans with its SemiBold on Linux. Letters are drawn at whole pixels, and a shade fuller in the light theme, so text is crisper. What a message or you make bold stays bold.
- Dialogs' buttons are one height and width, in your system's order: on Windows the main button comes first and **Cancel** last, as in Windows' own dialogs; on a Mac and Linux **Cancel** comes first. A button that deletes or removes for good (**Delete**, **Empty**, **Remove**, **Restore**) is red, and **Enter** never presses it; in a question, **Enter** presses the main button. Dialogs have a larger title, a little more room, and a soft shadow.
- The reading pane's header is about a third shorter, so more of the message shows: **Reply**, **Reply all**, **Forward**, **React** and **More actions** are icons at the end of the sender's row, over the date, with **Snooze**, **Print** and **Save** in **More actions**. They were eight bordered buttons on a row of their own, two rows in a narrow pane or in German. **To** and **Cc** sit closer under the name; the dark theme's **Show messages on a light background** is in **More actions**, not a row over the text; a single attachment has no "1 attachment" over it, and the subject no second flag.
- Writing a message takes less room before its text. The ribbon is one row: in the reading pane or a small window, strikethrough, indenting, alignment, **Address book**, **Pictures** and **Signature** are in its **More actions**, with **Check names**, **Date & time** and **Word count**; it was three rows over a reply. **Send** is a button in the app colour at the top of the address rows (a tall white tile before). **Plain text**, importance, **Read receipt**, signing and encryption, **Replies to** and **Delay delivery** are in one **Options** menu; **Pop out** and **Discard** are icons. **From**, **To** and **Cc** are plain labels lined up with **Subject**, and **From** shows only when there's an account to choose.
- The message list is calmer: an unread message is told by the bar at its start and its sender and subject in Semibold (its subject and time were in the app colour too), and a row has two sizes of text, its lines evenly apart. The single-line list gives a narrow sender column the name alone. **By Date**, the list's filters and the search box's **Current Mailbox** open with the app's own small arrow, and the sort is an icon. The folder open is lit once in the folder pane (the Inbox was lit in Favorites and in its account), and unread counts are small badges.
- The search box keeps its place as a search starts (it moved under the pointer as the **Search** tab came), its hint reads "Search mail" (what it understands is on hover), and where a search looks is said only there.
- **File › Options** is in parts, each under **Options** in the rail: **General**, **Mail**, **Calendar**, **Data files**, **Privacy and safety** and **AI agents**, with **Find a setting** over them, which finds a setting by its name or what it does in any part. It was one page of thirteen cards, seven screens and more. Writing messages has a card of its own (it was under **Reading**), and **Classic ribbon** is beside **Hide the ribbon**.
- The ribbon's icons are drawn in the text's own colour, not all in the app colour. A button's drop-down arrow sits against it as one split button (it floated as a button of its own), and a button that opens a menu (**Quick steps**, **Rules**, **Categorize**, **Snooze**, **Filter**, **Reading pane**, **To-Do Bar** and the rest) has a small arrow after its label.
- The status bar along the bottom of the window is gone; its counts were the folder pane's. Work going on in the background has an **Activity** button at the end of the top bar instead, shown while there's something (work going on by itself, such as an account checked, only once it has lasted a moment, so the button doesn't blink with each): a ring round it fills smoothly as **Send / Receive**, a data file's import or compaction, an export, archiving, the search index or an update's download goes, and a dot on it says something needs you. Its panel lists each with how far it has come and what can be done about it (details, stop, sign in, restart to update), and what MailCraft said lately, which a notice shows only for a moment. An account updating has a ring beside its name in the folder pane. What needs you now (signing in again, working offline, **Send / Receive** that failed) is a bar over the panes with the button that helps, until you deal with it or put it away. Exporting and archiving no longer say how far they've come in a notice every few seconds.
- Links read as links, in the app colour: many were drawn as plain text, such as **Subscribe to a calendar…** and the calendar's **n more**.
- The calendar has one of each command on screen: **New event** on the ribbon (the side pane had a second), **Today** and the views over the calendar, in the usual order (the ribbon had the views too, in another order), the view shown lit. Each view has an icon of its own (one stood for all five), as do People's **Cards** and **List** (List had a phone). Tasks, Notes and People have one **New** button too. **Side by side** is on the ribbon (the side pane's checkbox read as a calendar).
- A short event in the day and week views shows its time beside its title ("Team stand-up 09:30 – 10:00"); the time was cut off, the title ending in "…". A segmented choice (the calendar's views, Options' choices) shows the one chosen in the app colour.
- Adding an account and changing one are one form: each label over its field, the fields as wide as the dialog, each server's row ending where they do, and the kind of server picked from the same drop-down. Changing one is **Account settings** (it changes the name and address too, not only the servers). **Sign in with Google** is outlined, leaving **Connect** the one filled button, and "Found the server settings for example.com" says plainly what "Settings found: the ISP database" did. A dialog's text boxes are as tall as its buttons, its scroll bar sits beside what scrolls rather than over it, and a box with **Browse…** after it fills its row.
- Corners come in two sizes, 4 points on controls and 8 on boxes, bars and cards (there were six). Lines are lighter: one line between the panes where there were two, the ribbon with one edge under it instead of four, and a scroll bar that's quiet until the pointer comes near.
- Each icon stands for one thing. A reminder has a bell (it had the clock that also stood for a meeting's length, **Show as** and **Starts**), a meeting's length an hourglass, **Show as** a block of time; **Edit** a pencil, **Save draft** a disk and **Signature** a signature (all three had the **Drafts** pencil); **Bcc** an eye struck through and **New contact** and **Add to contacts** a person with a plus (they had the plain person); **Sort by** and **Arrange by** arrows up and down (they had the lines of **List** beside them), **Open** a window with an arrow and an update's **Download** an arrow down.
- Dates read alike across the window: the reading pane, a follow-up's due day, an invitation, a reminder and when a message will be sent name the day as the message list does ("Sat Nov 28 03:41" beside "Nov 16"; the reading pane said "Sat 2026-11-28 03:41"), with the year when it isn't this one, in the order and clock chosen under **Dates**, and whole when you ask for whole dates in the list.
- The light and dark switch has left the title bar, which keeps **Send / Receive**, **Undo** and settings beside the search box with less of a gap; the theme is under **View › Theme** and in **File › Options › General**.
- Labels are in sentence case, as most of them were: **Save as**, **Save attachments**, **Current mailbox**, **Has attachments**, **Undo send**, **Dismiss all**, a folder's **properties** and the rest that had a capital on every word. Names keep theirs: **Deleted Items**, **Search Folders**, **Quick Steps**, **Scheduling Assistant**.
- The words in a text box sit in its middle (they sat high, every box's spare height under them), and a checkbox whose words run long is level with their first line (it sat lower).
- Text comes in four sizes throughout, 12, 14, 20 and 28 points (there were 22, down to 10): nothing in the window is smaller than 12 points, and headings are one size of each kind.
- The categories MailCraft starts with (Important, Work, Personal, To do, Later) and a calendar called "Calendar" are in the language shown, until you rename them; they stayed English. A checkbox whose words wrap sits beside their first line, and Add account's CalDAV link has a line of its own.
- File › Info puts automatic replies, rules and the mailbox first; S/MIME and OpenPGP are in one **Security** part that opens. Open & Export's rows are named for what they open, with **Open data file…** and **Open message file…** (both were "Open…"), and a greyed **Export…** says why. Adding a blocked or safe sender or a meeting server is the list's last row and says what's wrong under the box (it was a notice in the corner); a meeting room is added in a dialog of its own. The File rail's page is lit inset with a short bar, its groups have lines between them and **Exit** stands apart; **About** is in cards, as the other pages are, and cards' titles are bigger than their rows' names.
- File › Options: when a message is marked as read is one drop-down (it was two choices and a box of seconds), the work week's days are joined toggles, and switches are a little bigger with **On** or **Off** beside them. The custom accent colour is a round swatch like the others, ringed only when it's chosen. Rows have more room, a one-sentence description has no full stop, counts are written as your language writes numbers ("1.000" in German), and a few settings are named for what they do (**Messages kept from each folder**, **Top bar in the panes' colours**, **Keep messages light in the dark theme**, **Use a certificate on this computer**).
- People's list has room: rows 52 points tall with a 32-point picture and a 12-point second line.
- Tasks: **All tasks** and **Active tasks** are rows across the side pane, the one place to hide what's done (the ribbon's **Hide completed** did the same); titles are regular, categories a dot in their colour, and priority a drawn mark.
- Notes: a click picks a note, so **Delete** and **Color** work on it, and a double click writes on it; the side pane, which held only a count, is the strip, the count over the notes.
- The event, task and contact forms: short drop-downs one width; categories picked from **Categorize**, those chosen small chips in a tint of their colour (a row of outlined pills, the loudest thing in the form); **All day** on the Starts row, **+ Add reminder** beside the reminder, **Private** a checkbox. A new contact's form is in groups, with one email and one phone and **+ Add email** / **+ Add phone** for more (three emails and five phones were always there).
- The day and week views have a faint line at each half hour and open on the hour; in dark mode events are a tint of their colour that keeps it (orange came out brown), and a dialog's button that can't be used yet is quiet in both themes.
- A conversation's count in the message list is a small badge after the sender ("Sam Okafor  (2)" read as part of the name), and the reading pane lists its messages plainly under their caption, without a box of their own. The reading pane's subject is on the same line as the list's title, the date sits on the sender's line when there's room, and the follow-up bar reads "Follow up · Due today", without full stops. List avatars are 32 points, as the reading pane's are 40.
- What a search found is tinted in a subject or a list's row, its words keeping their colour (they turned black on solid yellow). In the single-line list the time is a column of its own, so a file's clip and a flag line up down the list, and the date headings are a row's height.
- Spelling leaves your own name and your contacts' alone, and a quoted original's From, Sent and To lines. **To** says "Add recipients", an event's guests "Add guests".
- The To-Do Bar has one **Close**, at its top, for the whole bar (each part had its own), and its scroll bars no longer cover the tasks' circles.
- The signature editor's formatting bar is one row: strikethrough, indenting and alignment are in its **More formatting** menu, a link and pictures icons (it wrapped onto three rows). The default signatures' pickers have their labels over them, and **Formatted** / **HTML code** is the same segmented control as elsewhere.
- A person's dialog starts with them, their name as its title; finding someone else is the search button at its end, which opens its box. Its parts' headings are in the text's colour with **Show all** beside them, **Mail** counts conversations as it lists them (it said 3 over two rows), and someone known by address alone has it once.
- **Move to folder** and **Move folder** list the folders as the folder pane does, each with its icon in a framed list; the top level is named after the account rather than "(Top level)".
- An attachment's text preview has **Open** beside **Close**, and an attached message reads in the body's font rather than monospace.
- Automatic replies' days are picked from a month, or typed in your own date order, as an event's are; they were typed as YYYY-MM-DD.
- Buttons say what they do: **Use this address** in Check names (it was OK), **Not now** when AutoArchive is due (it was Cancel, and the question no longer says "It's been 0 days"). The OpenPGP passphrase and a smart card's module and PIN are labelled over their boxes, with help under them, and **Find certificates** is the smart card dialog's main button.
- Looking for certificates on a card, in Windows or in the Keychain and finding none says so, with what to do instead, rather than an error in red.
- A folder's own AutoArchive file is filled in when its **Properties** open, and when it's empty the dialog says what **Save** waits for; the settings sit under their choice instead of two levels in.
- **Categories** and **Rules** have their buttons over the list and **Close** alone under it. A row's **Edit**, **Delete** and the rest show while it's pointed at (or one of them has the keyboard), a category's keyword (such as `$label1`) shows on hover rather than in a column, and **Rules** with none yet says what a rule is for. The colours to pick for a category have names, for a screen reader and on hover.
- A password's box has a button at its end that shows what's typed and hides it again.
- **Delete all** in a folder, and **Delete folder** on a folder outside Deleted Items, no longer ask first: they move the mail or the folder to Deleted Items at once and say so in the corner with **Undo** (and Ctrl+Z puts it back too). Emptying Deleted Items or Junk Email, and deleting a folder for good, still ask.
- The calendar is roomier: the month view names the month on its first day ("1 December", where a "1" alone was both months'), draws each line between its days once (those between two days were twice as thick as its edges), and its events' text sits clear of their colour strip; the small month's days are taller, with the week or days shown as one band; the **Schedule** view lines up with the header over it, and the side pane's contents are off the window's edge.
- An event's online meeting is a switch under its place, **Online meeting**, with its link beside it; with no meeting rooms set up there's no row. A greyed **Add online meeting** button over the title read as an empty box.
- Dialogs come in three widths (fourteen before, four of them for the same two-line question), and an attachment's text preview and a person's card are at most 720 wide. A field's label is over it in one style everywhere (no more words in the box alone, gone once you type); fields fill their row; what went wrong reads as a sentence in your language ("No access", not "no access").
- The event, task and contact forms open with their title alone (an icon in a coloured circle took room the form needed), and their drop-downs are as tall as their text boxes.

### Fixed

- On Linux, MailCraft opens at the size it was closed at, and maximized if it was (#310). Drawn with Wayland (the Flatpak on a Wayland desktop), neither was kept; under XWayland (KDE Plasma), a window closed maximized opened small.
- On a server with IDLE but no NOTIFY (Zimbra), mail its rules file into folders other than the Inbox shows within two minutes, and the time the account was last updated moves with each check; it showed only at the next full sync, twenty minutes or more apart (#232).
- Mail goes out through a server that writes its replies in a character set other than UTF-8, as one set up in German may ("Grüß Gott"): every message failed with "invalid utf-8 sequence" and stayed in the Outbox (#309).
- A file is saved and opened as it was sent when a mail gateway wrote its footer ("Scanned by …") after it in the message: the footer's letters were added to the end of the file, so a document could fail to open, and a file sent without a type was saved as its encoded text.
- **Check for updates** in a portable copy on Windows offers the portable `.zip` to download; it offered the `.msi`, which installs a second MailCraft in Program Files rather than updating the portable one (#260).
- The reading pane drew two lines, one under the other, between a message's header and its text.
- A message marked read, flagged or complete stays so when another program (an antivirus, the search indexer) holds MailCraft's copy of its folder for a few seconds as it's saved: past a second the change was undone, a message marked complete coming back flagged.
- The File page's **About** read like **Info** beside it: the same word in Dutch and Polish, "Info" beside "Informationen" in German, "Informazioni" beside "Info" in Italian. It's "Über MailCraft", "Over MailCraft", "O programie" and "Informazioni su MailCraft" now, and Italian's Info is "Account".
- The calendar's month view cut the bottom off its events' titles ("Storyboard" read "Storvboard"): each event's box is as tall as a line of its text and a little more, the line in its middle.
- With mail shown by conversation, no row in the list was selected while a conversation's older message was open (picked in the reading pane's conversation): the conversation's row is.
- **Move to folder** and **Copy to folder** work as **Move folder** does: a click picks the folder and **Move** (or **Copy**) takes the mail there; a double click still does it at once. A click moved the mail straight away, and the button was never on.
- A rule or category deleted in **Rules** or **Categories** can be put back: the list says which went, with **Undo**, while the dialog is open. One click on the bin took it for good, and the bin sat close against **Edit**.
- Rules can be put in order: **Move up** and **Move down** beside each rule (they run in the list's order, and only rules on a server could be moved).
- In **AutoArchive** settings, folders with settings of their own follow the ones shown once you choose that and save: **Apply these settings to all folders now** did it at once, with the settings as saved before rather than as shown, and **Cancel** didn't undo it.
- A dialog taller than the window keeps its buttons in sight under the part that scrolls, and stays clear of the window's top and bottom: the whole of it scrolled, and **Add account** with its server settings open had **Connect** and **Cancel** out of sight below.
- A click beside a dialog leaves it open, with what you typed in it: it closed the dialog, a rule or an automatic reply half written lost. **Esc** and the dialog's buttons close it; an attachment's preview and a person's card still close on a click beside them.
- **Cancel** in **Signatures** leaves the account's signatures as they were when it opened: one deleted there, or saved on switching to another, stayed so after Cancel.

### Security
- An encrypted or signed message that names a different sender inside than the one its mail server received it from is shown as from the one its server received it from, and says the address it named inside, unless a signature that holds is by them. Anyone with your certificate or OpenPGP key could otherwise send mail from their own domain shown as from anyone, under the green "Encrypted" line; a key that came inside such a message is no longer kept for the address it named (GHSA-54mx-6wcm-6mjg).

## 0.42.0 - 2026-11-27

*What testers met in their first days with 0.41.*

Thanks to kzoli and kovadam69 for the Hungarian translation and dates written year first (#198).

### Added

- A folder can keep its mail unread in the reading pane (#203), as a shared mailbox's, where unread mail is what nobody has dealt with yet: clear **Mark as read in the reading pane** in its right-click menu, and the folders within it follow. Mail there opened in a window of its own, or marked read by hand, is read as before; **File › Options › Mail** names the folders.
- Updates are signed (#233): MailCraft installs an update only once the release's checksums are signed with the project's own key for that release, so a release's files changed by anyone without that key aren't installed. Thanks to HPG84 for the signing (#298). Versions before this one update to it as before.
- **File › Options › Safety › Show web pictures** offers **Always** (#276): every message's pictures load as it opens, suspicious-looking or not, except in Junk Email and from blocked senders, as Outlook's do with automatic downloads on (**Ask** and **Unless suspicious** as before). Beside it, **Notes about tracking and hidden text** turns off the notes above a message about its tracking pictures, links that report clicks and hidden text.
- The **Reminders** window comes up over other apps' windows (#299), as Outlook's can, without taking the keyboard from the app you're working in: a window of its own, no longer inside MailCraft's, where a reminder waited behind that app. It comes with MailCraft minimized too, and the desktop is told of a reminder as it comes (with MailCraft minimized, or covered on a Mac, both waited for it to be shown again). **File › Options › Calendar › Reminders over other apps' windows** turns it off. Tried on Windows and macOS; not on Linux.
- **New task list…** in Tasks makes a task list on your calendars' server (#294): a server with none (a new Nextcloud account, before its Tasks app was opened) kept MailCraft's tasks on this computer. Tried on Nextcloud and Radicale.
- **Create event** and **Create task** in a message's **More actions** (⋯) (#297): the message's subject and text in a new event that invites no one (**Reply with meeting** invites the people on it), or in a new task, due on the day the message's follow-up flag is due.
- A rule can be for one mailing list (#288): **Mailing list (List-Id) contains** matches the list's id or its name as its `List-Id` says, in MailCraft's own rules and in rules kept on a Sieve server (tried on Dovecot). Rules run again on mail that came before this version don't find its list. Other headers aren't looked at yet ([gap 23](docs/gaps.md#23-rules-on-other-headers)).
- An event moves to another calendar of its account (#279): pick it in the event's **Calendar** box, or `event.update` with `calendar` (id or name). A meeting's guests and organizer aren't told: on the server it's moved, not copied and deleted. Tried on Stalwart and Nextcloud; not between Exchange's calendars yet ([gap 22](docs/gaps.md#22-moving-an-event-to-another-calendar-what-isnt-done-yet)).
- A **Scheduling Assistant** in a meeting's form (#277), as Outlook's: as guests are named their free/busy times are asked of your server (Exchange, or a CalDAV server that schedules: SOGo and Mailcow, Nextcloud, Stalwart), and beside the guests it says how many are free at the meeting's time ("2 of 3 free"). **Next free time** moves the meeting to the next time you and your guests are all free, its length kept; opened, the assistant shows everyone together, you and each guest over the meeting's day, their hours off shaded, and a click on a time moves the meeting there.
- **Snooze** beside a message's Reply, Reply all and Forward (#274), and **Choose a date…** in every Snooze menu: the message comes back on a day and at a time of your own.
- **Archive** can be among the buttons a message in the list shows under the pointer (#274): **File › Options › Reading › Buttons on a message in the list** picks up to four of Delete, Archive, Flag, Mark read or unread and Pin. Delete, Flag and Mark read until you choose.
- **Recipients as chips** in To, Cc and Bcc (#269): each person by name (the address on hover), × to remove them. A click selects one, Ctrl+click adds one and Shift+click those between; with nothing typed, ← and → go along them (Shift+arrow selects more) and Backspace or Delete removes those selected. Dragged, they move to another box or to another place in theirs; a right-click menu moves, copies, edits or removes them. An address that isn't one is outlined in red, a list pasted a person a line becomes a chip each, and a box you aren't writing in shows one line of them and how many more. What's sent is unchanged.
- A message dragged from the list onto a message being written is attached to it, as an `.eml` (#270), as Outlook does; several selected go together. The drag says **Attach** while it's over the message, in the reading pane or a window of its own.
- Tables pasted into a message stay tables (#268): cells copied in Excel, or a table copied from a web page or another message, show in the message as they will be sent (their rows and cells, lines, colours and alignment) and go out as a table, with each row a line of text in the plain text. Backspace after one takes it out; a draft keeps its tables. Its cells can't be edited in MailCraft yet.
- **Text size**, in **File › Options › General** (#267): everything in the window larger or smaller, from 80 % to 200 %, kept for the next time MailCraft starts; **Ctrl** and **+** or **−** change it too, and **Ctrl+0** puts it back. Windows keep their size and place on the screen as it changes.
- **Font size for new messages**, in **File › Options › Mail** (#267), beside the font: new messages, replies and forwards are written in it, and text you set a size on keeps its own. A signature is shown in the font for new messages while you edit it, as it goes in them.
- Accounts signed in with Google sync their calendars and contacts too (#262, #263), in a copy of MailCraft given a Google client of your own ([docs/oauth.md](docs/oauth.md)). One signed in before is told to sign in again, to allow them.
- Everything with one person in one place (#178): **Everything with them…** in someone's card above a message, on their name's right-click menu and in the People pane, and **Find related › Everything with sender…** on a message. It shows the mail you and they have exchanged in every account, by conversation and with the folder each message is in; the files and links in it; the meetings they organise or are invited to; and the others on that mail, each a click away, with an overview of a few of each first. A search narrows every part, and a box at its top finds someone else. Phone numbers in their signature are offered for their contact, never put there by themselves.
- A new account starts with the calendar and contacts servers its provider's settings name (#176), as Thunderbird's autoconfig files can (a Nextcloud's, for one); **Calendar server…** shows the servers MailCraft found by itself, where its fields looked empty.
- Tasks sync with a CalDAV server's task lists (#201): Nextcloud's Tasks, SOGo and Mailcow, Stalwart, Radicale. Made, changed, marked complete or deleted here or on another device, they follow; **Task lists** in the Tasks side pane shows every task or one list's, and the task form has **Task list** where there are several (a new task goes in the list shown). Tasks kept on this computer before go to the server's task list. A change made here to a task changed elsewhere meanwhile gives way to that one, and you're told. A list you may only read is shown, not changed.
- Colleagues' free/busy time from a calendar server that schedules meetings (#242), as from Exchange: an account whose CalDAV server does (Nextcloud, SOGo and Mailcow, Stalwart) has **Open shared calendar…** and **New calendar group…** in the Calendar, and each colleague's busy, tentative and away times show among your events, asked of your server while their calendar is shown. They need to have let you see their free/busy time on that server.
- Rules can run on an IMAP server (#243), as an Exchange account's do: **New rule on the server…** in Rules writes them in Sieve through ManageSieve (Dovecot, Mailcow, Cyrus, Stalwart…), so mail is sorted as it arrives even while MailCraft is closed or your phone reads it first. They're kept beside your automatic replies, and filters you keep elsewhere (a webmail's) run first and are left as they are. When that program makes its own filters the ones that run (SOGo's **Manage everything in SOGo**), Rules and **Automatic replies** say so, with **Run my rules again**; that program's automatic reply shows as its own, and MailCraft won't turn one on beside it (the server would stop both, and every rule with them). **Rules** is on Home, and **File › Info** lists the rules, the server's too. A rule for mail you send stays in MailCraft.
- One occurrence of a repeating event can be changed, moved or answered on its own (#241), as Outlook's "this occurrence": opening one asks **Open this occurrence** or **Open the series**, and dragging one in the calendar moves it alone. It stays part of the series (on CalDAV servers in the series' own item; on Exchange the series' own occurrence), the others as they are. The guests of your meeting are sent that occurrence alone; as a guest, your answer to it goes to the organizer, the series keeping its own.
- Hungarian as an interface language (#198): **File › Options › General › Language › Magyar**, and a Hungarian system picks it.
- Polish as an interface language (#226): **File › Options › General › Language › Polski**, and a Polish system picks it.
- Mark all as read can be undone (#248), as a move, a delete or a flag can: Ctrl+Z, or Undo on the top bar, marks the mail it marked unread again. Unread mail on a server that wasn't on this computer yet, which the server marks read itself, stays read.
- People can be sorted by last name (#244): **Sort by › Last name** on the People ribbon. Names still read as they do (Zoe Park), filed under their last name's letter in the A–Z index; a company's card under its name.
- Dates can be written year first, with dots (2026.10.28), as Hungary writes them (#198): **File › Options › General › Dates**; a date typed in a form is read so, and MailCraft's own 2026-10-28 still is.
- Invitations in the Inbox… in the calendar (#237) finds the meetings waiting for your answer there that your calendar hasn't got (mail from before the account was added here, which nothing took in): still to come, not called off since, not answered already, each in its newest version. Those you tick go into the calendar unanswered, on its server too, with no answer sent.
- Forward on a meeting you're invited to (#234), on its invitation and in its form: the organizer's invitation goes to the people you name, with them among its guests, so their program shows it as a meeting to answer; your own answer stays. Their answer reaches the organizer, whose copy offers to add them. A meeting whose organizer doesn't allow forwarding isn't forwarded.
- Delegate on a meeting you're invited to (#254), on its invitation and in its form, as SOGo's web mail offers: someone else goes in your place, people suggested as you type who (in Forward too). They're sent the organizer's invitation as your delegate, and the organizer your answer naming them; your copy stays in the calendar, shown as free. A series is delegated whole, or the occurrence its form was opened on. As organizer, the guest list says who handed their place to whom, and the delegate's answer is recorded as it arrives. Checked with SOGo (Mailcow, both in MailCraft and in SOGo's web mail), Nextcloud, Stalwart and Radicale. An account with calendars only doesn't delegate: its server would have to tell the one going instead, and Nextcloud and Stalwart don't.
- A meeting's guests are typed as a message's To is (#253): **Invite** in the event form suggests people as you type, Ctrl+K checks the names typed (someone who could be several people is asked about under the box), and **Invite…** opens the address book. The guests of the meetings in your calendars are suggested as people you write with, though no mail went to them (a meeting made in a web calendar, or organized by someone else).
- An organisation's profile (#245): one file, or Group Policy and Intune on Windows, or a configuration profile on macOS, gives everyone the same MailCraft, each setting a default or locked (greyed out, **Set by your organisation**). The look (theme, accent, top bar, language), the organisation's name and logo in **File › About**, the servers of its mail domains (an address and a password are then all an account needs), which ways servers are looked for, accounts of its own domains only, its own Microsoft 365 registration, a signature filled from each person's details (**File › Info**, and Exchange's directory) and a notice under every message sent, encrypted connections only, no certificate trusted by hand, web pictures that never load by themselves, AI agents off, read only or asking before each command, and any other setting. Several institutions in one file, by mail domain. **File › Info** says what it sets and what it couldn't take. `packaging/windows/policy/` has the Group Policy template; see [docs/organisations.md](docs/organisations.md).
- MailCraft updating itself can be turned off, or kept to releases (#207): **File › Options › General › Update MailCraft by itself**.
- AI assistants on this computer can use MailCraft (#255): `mailcraft-cli mcp` is an MCP server for Claude Desktop, Claude Code and other clients, off until **File › Options › AI agents › Let AI agents use MailCraft**. They read the mail, calendar, tasks and people as the open window has them (or the data folder, MailCraft closed), find mail as the search box does, read a message without marking it read, see what the window shows and take a picture of it. With **Let AI agents ask to run commands** on, they run MailCraft's commands, each asked about in a small window of its own (Allow, Always allow, Deny) unless you always allow it. An account can be kept from them, and **File › Info** lists what they read and ran. A command waiting for you brings MailCraft forward with a notification, and says in words what it names (the event and its day, the message, whom to), its params under **Details**. A portable copy's `mailcraft-cli` uses the folder beside it; a command that acts on the selected messages takes their keys; one that asks a server answers with the server's answer. See [docs/mcp.md](docs/mcp.md).
- **Always allow every command**, in **File › Options › AI agents** (#281): an AI agent's commands run without asking, but these, which are still asked about: sending mail or invitations to other people (a message, a reaction, automatic replies, a meeting's invitations, changes or cancellation, an answer to one), adding or changing an account, its servers, password or addresses, the web (a calendar subscribed to, web pictures), certificates, keys and encryption, saving a file or attaching one from disk, and deleting for good. An event with no guests mails nobody, so it runs.
- Propose new time, on a meeting invitation (#238), as Outlook's: the time you'd rather have goes to the organizer, with Tentative or Decline beside it if you like. As organizer, a proposal shows who proposes what, with Accept proposal (the meeting moves, and every guest is sent it) and Decline proposal (the guest is told). An organizer who takes no proposals isn't offered one.
- People's photos show where their initials were (#223): a contact's own photo, as the card in your address book has it, and on on-premises Exchange the photo your organisation has for them, in the message list, above the message, on the contact card and in People. A photo kept at a web address isn't fetched.
- Rules can be for mail you send (#202), as Outlook's can: Applies to › Mail you send in the rule editor. As each message's copy reaches Sent, the rule files it in a folder, archives, categorizes, flags or deletes it; Run now runs it on what's in Sent already. Mail you move into Sent yourself is left alone.
- Check Names, as Outlook's (#211): Ctrl+K in To, Cc or Bcc, or Check Names beside Address Book, puts in the one person a name typed is, from the people you know and the organisation's directory (Exchange, Microsoft 365); a name that could be several people offers them to pick from, and one found nowhere is said. A name the directory is still being asked about is checked again once it answers.
- On an IMAP server that offers NOTIFY (Dovecot, so Mailcow too), mail the server's own rules file into another folder shows as it arrives (#232), not at the next look: only the Inbox was watched. A server without it (Gmail, Exchange…) is looked at as before.
- Guests' answers to your meetings are recorded in the calendar as they arrive (#236), as Outlook records them: Record guests' answers in File › Options (on). One from someone not on the guest list, or to an earlier version, still waits for Record the answer, and an answer's card says when it's recorded (the button said nothing once clicked).
- An event can have several reminders (#224): each comes in turn, so Google's "an hour before and 2 minutes before" reminds twice (only the first reminded), and the event form shows each, with Add reminder and a button to take one away. Not on an Exchange calendar, which keeps one an event, as Outlook does.
- A reminder of an online meeting (Teams, Zoom, Webex, your own rooms…) has Join meeting beside Open Item (#239).
- A calendar group's menu has Add people…, to put more people in it (#209): it had only Delete.
- Picking people for a calendar group or a shared calendar shows them as names, in rows that grow and then scroll, each with its × (#210): the box kept one size and showed names and addresses.
- The Address Book shows people's job titles and departments where the organisation's directory gives them (Exchange, Microsoft 365), as Outlook's does (#213).
- In the calendar's Day, Work week and Week, dragging over the hours makes a new event that long (#212): a click made half an hour's, and a longer one needed its end changed in the form.
- The Schedule view has Only work hours: its time line over the hours anyone shown works, from the earliest start to the latest end, as Outlook's Scheduling Assistant can show (#206).
- On Exchange, a colleague's calendar opened here (on its own, or in a calendar group) is named as the directory names them, in the calendar list and the Schedule view (#222): it was labelled with their address.
- MailCraft can start as you sign in to the computer (#87): **File › Options › General › Start MailCraft when you sign in**, on Windows, Linux and the BSDs, and a Mac. With **Start MailCraft in the notification area** on as well, it starts there, checking for mail with no window coming up. Not offered in a portable copy (it leaves nothing on the computer), nor in the Flatpak or a Snap.

### Fixed

- A message shown in the reading pane is marked read when the wait chosen in **File › Options › Mail** is up (#304): with nothing else going on in the window, it was marked up to 5 seconds later.
- On Linux and the BSDs, typing in a message written in a window of its own keeps up as it does in the reading pane (#287): while a second window is open, each frame waited for the screen's refresh once for every window, so the window typed in showed half the frames it could. Frames now go to the screen without that wait while two or more windows are open, held to the screen's rate once for all of them.
- A right-click in a message's text opens a menu (#302): **Copy** what's selected and **Select all**, in the reading pane and a message's own window. It did nothing; only Ctrl+C copied.
- The Windows installer has a setup window (#301): opened, the `.msi` showed a progress bar for a moment and closed, without a word of MailCraft being installed or where to find it. It now says what it does (installs MailCraft, replaces an older version, or repairs or removes this one) and how it ended, with **Start MailCraft** ticked after an install; a cancelled or failed setup says it changed nothing, and how to see why. MailCraft's updates and `msiexec /qn` install without it, as before.
- A table cell spanning several rows (`rowspan`) stands beside them, as a browser shows it (discussion #275): a signature's logo beside its lines stood above them, with every line but the first under it. An empty cell drawn only as a line along its edge (a signature's divider) is kept too.
- A rule can move mail into a folder of another account, as Outlook's can: picking such a folder made the rule that account's, so the mail it was made for never matched and nothing moved. With more than one account, a rule's **For mail to** says whose mail it's for (a rule made from a message: that message's account). Tried on Dovecot.
- A change to an event, a task or a contact on a calendar server made soon after another (a task changed twice, an invitation answered as MailCraft opened) could be refused as "changed on the server meanwhile", the server's copy kept in its place: a sync that began before the one before it was taken in sent that one's changes again. A sync now waits for the one before (found on Stalwart, testing #294).
- A task's due or start time of day from another program (Nextcloud's Tasks, Thunderbird) shows beside its day, in the task list and its form, and stays when its day is changed here (#294): it went back to the server as the day alone, the time lost.
- The system's file dialogs MailCraft opens (**Save as**, attaching files, importing rules, keys or a data file…) have their titles and kinds of file in MailCraft's language (#292): they were English in a German window ("Save as", "Email message (*.eml)").
- **Print** and **Save as PDF** (#291): printing again while the PDF viewer still had the first printed failed ("being used by another process"): the new one is put beside it and opened. The header is in MailCraft's language, its date written as MailCraft writes dates there; icons and emoji (a calendar, a clock) print with the fonts the window draws them with, where they were empty boxes; the invisible padding some newsletters put in their preview line no longer prints as a row of boxes; a button centred on screen is centred on paper; a small coloured box goes whole on the next page rather than over two; and the PDF says so when pictures from the web weren't loaded.
- MailCraft's commands that take a calendar (`calendar.show`, `calendar.setDefault`, `calendar.moveLocal`, as `event.create` and `calendar.search` already did) take its name as well as its id, in any case (#280), and AI agents' `list_events` gives each event's calendar id: an agent could add an event to a calendar it knew by name, but not show, hide or choose that calendar. A name two calendars share is refused, its id still taken.
- A proposed new time you accepted says so on its message ("Proposal accepted: the meeting is at … now"), where it said the invitation was out of date, and a proposal you answer leaves the Inbox as an answered invitation does (#238).
- The reminder window's buttons no longer overlap in German and other languages, with **Join meeting** on a line of its own; each reminder sounds (the second of two came silent); one minute, hour or day away is said in the singular ("In 1 Minute"); and its hint names the Snooze button as it reads in Arabic, German, French, Italian and Chinese (#239).
- **Forward** on one occurrence of a series (opened with **This occurrence**) sends that occurrence alone, and asks this occurrence or the whole series as **Delegate** does; the whole series went (#234).
- Meeting mail is written in MailCraft's language (#235): invitations, updates, cancellations, answers, proposals and forwards, with their dates, went in English. A changed meeting is sent as **Updated:**, and one occurrence's change names that occurrence. Deleting a meeting you organize asks first: **Send cancellation**, with a message to your guests, or **Delete without sending**. The default categories, if you haven't changed them, take MailCraft's language too.
- On a CalDAV account with more than one calendar and none chosen as the default, the default is the one the server names its default (Stalwart), else the calendar named `default` (Radicale-style set-ups) or SOGo's and Nextcloud's `personal` (#278): it was the first the server listed, so on Stalwart new events, invitations and events moved from this computer went to another calendar.
- Clicking MailCraft's notification of new mail brings MailCraft forward with the newest of that mail open (#273), from a minimized window or the notification area too; it did nothing. On Windows, one clicked later in the notification centre does too, as the installer registers MailCraft's own `mailcraft:` links for it (a portable copy's, while it shows: [gap 21](docs/gaps.md#21-a-portable-copys-notifications-in-the-notification-centre)); on Linux and macOS, a click on it, in the notification list too.
- A mailing list's **Unsubscribe**, above its message, is a link (#272): it opens the list's own page for leaving it when the list gives one (its address otherwise), with the whole address on hover and **Copy link** on a right-click. It was a line of text cut off at the pane's edge.
- A blank line inside a heading of an HTML message (paragraphs apart by an empty line in a large title, as some survey mail has them) shows as a blank line, where it showed `###` (#271).
- A table whose cells share their lines (`border-collapse`), as web pages and pasted tables have them, is drawn with one line between two cells, as a browser draws it, where it was twice as thick as the table's others: in mail read, a reply's original and a pasted table (#268).
- A table cell's italics, and a colour written by its name (yellow, navy, teal…), show as written, in mail read, a reply's original and a pasted table (#268): a total Excel sets in italics was upright, and its yellow headings were white.
- A contact deleted here is deleted on the server only while its contacts are found there, and an event or task only while its calendars are: on a server holding both, where one of them wasn't found (or Google refused it), the deletion was sent anyway. It waits until they're found. Checked on Radicale, Nextcloud, Stalwart and SOGo.
- A calendar or contacts server that wasn't found, or that Google refused, is looked for again a day after it was looked for, where an account syncing more often than once a day never looked again until its servers or password changed. Checked on Radicale, Nextcloud, Stalwart and SOGo.
- A change made on SOGo (Mailcow) to a calendar, contacts or tasks in the very second MailCraft read it is read at the next sync (#201): SOGo's collections say when they last changed, in seconds, and such a change was missed until something else changed there.
- An event or task deleted here that was changed on the server meanwhile comes back, and you're told (#201), where its deletion was tried again at every sync and refused each time.
- An on-premises Exchange account signs in where Exchange's Extended Protection is on (#249), as it is by default since Exchange 2019 CU14: MailCraft's NTLM and Kerberos sign-in now carry the secure connection's binding, and without it Exchange refused them, which MailCraft took for a wrong password and asked for it again and again.
- On a Windows PC with two GPUs, MailCraft draws its window on the one Windows chooses for it (Settings › System › Display › Graphics: the power-saving one unless you chose otherwise), not always the dedicated one (#246). `WGPU_POWER_PREF=high` still asks for the dedicated GPU.
- The message list's Pinned heading is in your language: it showed in English in every language (#198).
- The labels of the event, task and contact forms no longer run into their fields (#198): the labels' column is as wide as the longest label in your language (Hungarian, German, Spanish, Polish, Russian, Slovak and Arabic had some too long for it, and English its Repeats every).
- Compact now gives back what File › Info says can be reclaimed, and the room stays given back (#221): a data file under 4 GB is copied into a new file (compacted in place, its database doubled it again at its next write, so it grew: 1.5 GB became 1.8 GB), and what the card offers is only what compacting gives back for good (it offered room the database fills again at once, then said "Nothing to give back").
- Mail moved to another folder no longer leaves a copy of itself behind in the data file (#221): each move kept the moved messages' old copies for good, in no folder, so the file only grew (2,453 messages moved to Deleted Items and emptied kept their 2 GB). Any account, Exchange, IMAP or a data file kept here.
- A message written in Calibri, or another font with built-in pictures of its letters for some sizes, shows every letter (#166): most of Calibri's letters were drawn in white, whatever the text's colour, and didn't show on the page.
- On Exchange, a repeating meeting you accepted shows as accepted when it was sent to another of your addresses (#144): Exchange's answer was put only on your account's own address, so a meeting sent to an address you added to the account, or to the name you sign in with, kept waiting for your answer and was drawn as one.
- On Exchange, a single occurrence of a repeating meeting moved or cancelled shows as it is (#204): MailCraft kept the series' usual time on that day, and a cancelled occurrence stayed. A moved one is read with its own time, subject and guests, in place of the occurrence it stands for.
- On Exchange, a repeating meeting with every occurrence deleted no longer brings a red notice at each start (#229): Exchange won't give such a series, and MailCraft counted it as an appointment it couldn't read. It has nothing to show, and is left out quietly.
- On Exchange, a task deleted in MailCraft is deleted on the server too (#230): Exchange refused the deletion ("AffectedTaskOccurrences attribute is required for Task items"), the task stayed there, and the refusal came back as a red notice at each start.
- The To-Do Bar's appointments are from your own calendars (#205): a colleague's calendar opened here put their events among yours, a holiday of theirs under Today, and made their days bold in the bar's month. They stay in the Calendar.
- On Exchange, the people of a new calendar group, or a colleague's calendar opened, show in seconds (#208): they were read with the next whole calendar pass, minutes later on a big mailbox, after any pass under way. Their free/busy times are asked at once too, not after a pass.
- On Exchange behind a load balancer, mail an Inbox rule files comes with the next look for new mail, every time (#145): the server's word on which folders changed was kept by one of its servers, and a look that reached another was told it wasn't found; what came meanwhile waited for the next full sync. MailCraft now asks to keep to the server that has it, as Exchange wants.
- Send / Receive's progress shows an Exchange account too (#231): its folders as they're read (n of m) and its Outbox, as an IMAP account's. The window said nothing had been sent or received while the status bar said its folders were being updated.
- A search's heading above the message list is cut short where it's too long, the whole of it on hover (#200): a long query widened the list as far as it goes, and the heading still ran past its edge.
- In Rules, a rule made in another program is cut short before its row's buttons (#214): its note ran under ↑, ↓ and Delete, and past the dialog's edge. The local rules and Categories were the same.
- The read, flag and delete buttons on a message's row act on that message alone (#216): they selected it too, and what was selected and open before was lost.
- The subject above a message can be selected and copied, as its text can (#217).
- Follow Up › Custom… is as tall as its fields, OK and Cancel at its bottom (#220): it opened as tall as the screen, its buttons halfway down. The contact form's buttons were the same.
- In Russian, the message list's weekday headings start with a capital (Понедельник, under Сегодня and Вчера), and a month after its day number takes the form it has there (четверг, 17 декабря 2026); in Slovak too (17. decembra) (#215).
- In the dark theme, a pale highlight behind text stays (#227): Jira's pale pink and green marks of what changed were dropped with the grey boxes, and the old and new values read as one. Grey and white boxes still go.
- An Apple Mail link card (a shared album, a web page) shows its picture and opens its link when clicked, with Open link and Copy link on its menu (#225): only an empty box was drawn. Pictures written into a message's HTML show as those sent with it do, and what a link around a box holds opens it.
- In the To-Do Bar, an appointment's "In N min" sits above its time, and its title keeps all its room (#195): at the row's end it hid the end of the title.
- An invitation's card says how it repeats (Repeats · Every week), and draws the invitation on a line of its own above your events, its name and theirs no longer written over each other (#194).
- The guests of a repeating meeting told that one occurrence is called off are told which, by its date and time (#235): the message read as if the whole series were cancelled.
- On Windows, `mailcraft --help` and `mailcraft --version` print in the console MailCraft was started from (#257), where they printed nothing.
- Where MailCraft's window can't open on Windows Server 2016 or a Windows 10 older than version 1709 without a graphics card to draw with, as over Remote Desktop (#256), the message says that Windows' own software renderer is too old to draw MailCraft there, and no longer suggests the setting that draws with it.
- What **Compact** says it gives back is what it gives back again, and a compacted data file no longer grows at its next write (#259). Data files are kept with redb 4.6.0, which no longer opens a data file damaged in its last save as an empty one.
- What `mailcraft-cli` prints can't drive the terminal: a control character in a subject, a sender's name, a message, a folder's name or a server's error (an escape that recolours, retitles or clears it, a lone carriage return that rewrites a line) is shown as an escape, as `\u{1b}`.
- A damaged system font no longer stops MailCraft as it starts: a font file for its interface, Chinese, Japanese and Korean, or Arabic and Hebrew that's empty, cut short, too large or not a font is passed over for the next.
- On Windows, the Explorer, PowerShell and rundll32 that MailCraft starts (to open a folder, a file or a link, and to install an update) are Windows' own, by their full path: a program of the same name beside a portable MailCraft no longer runs in their place.
- On a Mac, data files kept on a network share (SMB), and Outlook data files exported or changed there, are written: the full flush the Mac asks for is refused there, and every change failed; a plain one is made then.
- The browser version's sample server settings send `Cross-Origin-Opener-Policy: same-origin`, so a page opened from MailCraft can't reach its tab, and Apache's sends `nosniff` as the others did.
- Ctrl+E while typing in the search box selects the search, so what's typed starts a new one, and Rename folder and Edit category open with the name selected, so typing replaces it (it went on the end).
- A double-click counts as the desktop counts one, up to half a second between the clicks: a relaxed double-click on a message was taken for two clicks, and it didn't open.
- Double-clicking a one-letter word in a message you're writing (the "a" in "Take a walk") selects that word alone: it selected the word before it too, and typing replaced both.
- On Windows and on a Mac, a window opens inside the part of the screen the taskbar, the Dock and the menu bar leave free: one whose title bar was under a taskbar along the top comes down below it, and one too big is made as big as that room (it was kept a fixed margin from the screen's edges, too little beside a tall taskbar and more than needed beside one that hides).
- A list or a pane with more than it shows has a thin scroll bar at its edge while the pointer is elsewhere too, beside what it scrolls: it showed only under the pointer, so nothing said there was more.
- The first start after MailCraft updated itself says so in a bar, or, when the update didn't install, that it's offered again (it said nothing either way).
- On Linux and the BSDs the top bar is the window's title bar, as on Windows: it moves the window, and minimize, maximize and close are at its end, with no second bar from the desktop above it. **File › Options › General › Use the system title bar** keeps the desktop's.
- On a Mac, ⌘A, ⌘C, ⌘V, ⌘X and ⌘Z work in a file dialog's fields (a Save As name, an Open dialog's search): MailCraft's menu bar had no Edit menu for them to go through, so ⌘A did nothing there.
- On Windows, MailCraft and its tests no longer load OpenGL, which they don't use, as they start: each start and close is about 65 ms quicker.
- On Windows, an attachment or a note's file opened again while its app still has it open (a document in Word) opens again, its app coming to it (#260): MailCraft said the file was "being used by another process". Another file of the same name, from another message, opens beside it.

## 0.41.0 - 2026-11-20

*What testers met in their first days with 0.40.*

Thanks to Peter Páleník for reviewing the Slovak translation (#133, #137).

### Added

- Send / Receive shows how it goes, as Outlook does for POP and IMAP accounts: at its end, in place of the accounts' "Updating…", the status bar says which message is downloading and how much is left ("Downloading: 10 of 158 (27.6 MB of 210 MB)", "Sending: 1 of 3", an IMAP account's folders one by one), and clicking it, or **Send / Receive › Show progress**, opens a small window you can move anywhere: a line for each account's sending and receiving, how far each has come (what's left on hover), and why any failed. **Cancel all**, or a task's own stop button, stops between two messages, keeping what came; the next Send / Receive goes on from there. With **Open this window when Send / Receive starts** (off, as in Outlook), F9 opens it too, and it closes once all is done well, or stays open when something failed. Exchange, Microsoft 365 and JMAP accounts, which sync on their own all the time, aren't in it.
- An IMAP or POP account's email address can be corrected in **Server settings**, as Outlook lets it be: one mistyped as the account was added was the sender of every message, which the server turned away, and only removing the account changed it.
- An Exchange account's **File › Mailbox settings** shows how much space the mailbox takes and its limit, as Outlook does (#143): it said the server doesn't report how much space is used. With no limit set, it shows the space used.
- An Exchange account's own rules on its server show in **Rules**, under MailCraft's (#139): turned on or off, moved up or down, deleted, and changed where MailCraft can say what they do (a word in the sender, recipients or subject, attachments; moving, deleting, marking read, a category), and new ones made there, which the server runs even while MailCraft is closed. A rule made in another program that does more is kept as it is; Outlook's own copy of the rules is removed only when asked.
- **Undo Send** (#135): in **File › Options › Mail**, a message you send can wait 5 to 30 seconds in the Outbox before it goes, and a bar at the bottom of the window counts down with **Undo**, which opens it again as you wrote it. Off as it starts; closing MailCraft lets a waiting message go at once.
- A conversation shows your own replies from Sent Items (#148), as Outlook's do: in its list in the reading pane, by date with the others, dimmed and with Sent Items' name, a click opening one in its own window. Deleting or moving the conversation in the Inbox leaves them where they are.
- An Exchange or Microsoft 365 colleague's calendar shared for its free/busy time alone, as a company's usually are, or for its subject and place too, opens with **Open shared calendar** (#138, #140): it shows when they're busy, tentative, away or working elsewhere beside your own, with what and where when they share that much, read again every few minutes while the calendar is open. When their times can't be had (they don't share them, or aren't found), it says so beside the calendar's name. It said "not on the server any more".
- **Calendar groups** for an Exchange or Microsoft 365 account (#140), as Outlook's: **New calendar group…** in the calendar's side pane names a group and picks its people from the address book, your organisation's directory among them. Their calendars are listed under the group's name, shown and hidden together by its box; right-click deletes the group. **Open shared calendar** picks from the address book too, several people at once.
- The calendar's **Schedule** view (#141), beside Day, Week and Month: a day's hours across, a row for each calendar shown and one for all of them together on top, to see when several people are free at once. Clicking or dragging across free time on a colleague's row starts a meeting with them invited; on the row of all together, with everyone shown; on your own calendar, an event in it.
- A right-click on a row of the To-Do Bar's task list opens its menu, as Outlook's (#160): **Open**, **Follow up** › Today to Next week, **No date** or **Custom…** (a day picked from a month), **Mark complete**, and **Clear flag** for flagged mail in any folder; a task's **Categorize** and **Delete**.
- **Start in**, in **File › Options › Mail** (#172): MailCraft can start in **All Inboxes**, the folder open when it last closed, or any account's folder, as Outlook's "Start Outlook in this folder"; it always opened the first account's Inbox, which stays the default.
- What a search found is marked in the open message (#173), as Outlook marks it: in its text, formatted or plain, and its subject, and in the list's subjects and lines of text. A word is marked where the search found it, inside a longer one too (`J006965361` in `201124-J006965361-S/N000164396`).
- An on-premises Exchange account's tasks sync both ways with its mailbox's Tasks folder (#161), as Outlook keeps them: those made in Outlook show in **Tasks** and the To-Do Bar, and one made, changed, marked complete or deleted here is so in Outlook too, with its days, status, how far along, priority, reminder, categories and notes. Tasks made here before go up at the next sync.
- An Exchange or Microsoft 365 account's follow-up days are kept on the message, as Outlook keeps them: a day given to a flag in Outlook shows in MailCraft (in the To-Do Bar, under its day), and one given here, changed or taken off shows in Outlook. **Mark complete** is complete in Outlook too on an on-premises Exchange account, and one completed in Outlook shows complete here: it was only unflagged there. They stayed on this computer before.
- A flagged message can remind you, as in Outlook: **Follow up** › **Add reminder…** (or a reminder in **Custom…**), on the ribbon, a message's menu or the To-Do Bar. It comes up in the Reminders window with events and tasks, to snooze, dismiss or open in its own window; **Clear flag** and **Mark complete** take it off. On an Exchange or Microsoft 365 account it's kept on the message, so a reminder set in Outlook reminds here and one dismissed or snoozed here is in Outlook too; an IMAP account's are kept on this computer, and come in from and go out to `.pst` files.
- Spelling is checked as you type (#174), as in Outlook: a misspelled word in a message is underlined in red, and right-clicking it offers suggestions, **Ignore all** and **Add to dictionary**. It's on unless turned off in **File › Options › Mail › Check spelling as you type**. The text is checked in the interface's language: English always, others when a Hunspell dictionary for them is on the computer (Linux's own, the Mac's `~/Library/Spelling`, or LibreOffice's). The original under a reply is left alone.
- **F6** and **Shift+F6** go from pane to pane (#175), as in Outlook: the folders, the message list (on its message), the reading pane, the To-Do Bar and the ribbon, each in turn, so the keyboard and a screen reader get to each pane without going through every control on the way with Tab.
- A screen reader is told what was done where the keyboard isn't (#175): each notice as it comes (a failure at once), a setting switched with its key (**Ctrl+F1**: "Hide the ribbon: on"), and **Ctrl+B**, **Ctrl+I** and **Ctrl+U** while writing ("Bold on", "Bold off").
- With a screen reader, the open message is one text to read by line, word and letter, as Outlook's reading pane is (#175): Tab or **F6** gives it the keyboard, and the arrows, **Home** and **End** (**Ctrl** too) move through it, **Shift** selecting, while the reader reads the line, word or letter reached. It was read a block at a time.
- A **Font** box beside the font size while writing (#166), as Outlook's: any font installed on the computer, for the text selected or typed next, shown in it as you write and sent with the message. Text pasted in another program's font (Calibri, Tahoma) now shows in it too, when the computer has it. Not in the browser, which reaches no fonts of the computer's.
- **Font for new messages**, in **File › Options › Mail** (#166), as Outlook's: new messages, replies and forwards are written in the font chosen, which goes with them even when nothing else in them is formatted. Text you set a font on keeps its own.
- **Clean up old items** (#179), as Outlook's Archive, in **File › Info › Mailbox settings**: an account's mail received before a day, in a folder and the folders in it or in all of them, moves into an Outlook data file on this computer (`archive.pst` or any other), into folders of the same names, and is then deleted from the mailbox, which gets its space back. Mail on the server that isn't kept on this computer is found there and downloaded first, in rounds for a big mailbox; nothing leaves the mailbox before the file has it. The file then shows in the folder list, where its mail can be read, searched and moved back, and Outlook opens it too. Archiving into it again adds to it.
- **AutoArchive** (#180), as Outlook's, in **File › Options › Data files › AutoArchive settings…**: every so many days, asking first unless told not to, each folder's mail older than an age (6 months to start with) is archived to a data file as **Clean up old items** does, or deleted for good. A folder's **Properties** give it settings of its own, or keep it out; **Apply these settings to all folders now** puts every folder back on the default ones. Off as it starts.
- **View › Folder density** (#184): **Spacious** (as it was), **Medium** or **Compact**, for the folder pane's text size, row height and indent a level together. **Compact** shows about one and a half times as many folders in the same height, about as many as Outlook for Mac.
- Folders in an order of your own (#183), as in Outlook: a folder dragged to the top or bottom edge of another goes before or after it (a line shows where), and **Move up** and **Move down** in its menu move it among those beside it. Dropped on another's middle, it goes inside it. **Sort folders A to Z** in the account's menu puts them back in alphabetical order. Special folders keep their places.
- **Work time** (#185), as Outlook's, in **File › Options › Calendar**: the days you work and the hours between, Monday to Friday 08:00 to 17:00 to start with. **Work week** shows those days (Sunday to Thursday, say, or Monday, Wednesday and Friday alone), and the day, week and Schedule views shade the hours outside them. A colleague's calendar opened from Exchange or Microsoft 365 shades their own work hours, in their time zone, as their server gives them with their free/busy time, and the Schedule's row of all together the hours when not everyone works.
- **Next free time** and **Previous free time** on the calendar's ribbon (#186), as Outlook's AutoPick: the next (or earlier) time when everyone whose calendar is shown is free for the **Meeting length** chosen (30 minutes to start with), inside everyone's work hours and days, your own events and colleagues' free/busy times counting, tentative ones too. The calendar goes to it and marks it; a click on it starts a meeting then with them all. Each click finds the next one, from the days shown on, never in the past; someone whose times can't be had counts as free, and it says so.
- A heading of the message list folds away (#189), as Outlook's groups collapse: a click on **Today**, **Last week**, a sender's name or any other heading hides its mail, the heading then saying how much it hides (in the accent when some is unread), and a click again shows it. Its right-click menu, and the list's **By Date ⏷** menu, have **Collapse all groups** and **Expand all groups**. What's folded is kept for each folder and arrangement, after a restart too; new mail under a folded heading stays hidden and is counted, and the arrow keys go over it. **Select All** still selects all of the folder.
- An event dragged in the calendar moves (#192), as in Outlook: in **Day**, **Work week** and **Week** to another time, in quarter hours, and to another day, and in **Month** and along the all-day row to another day, all of it and as long as it was. Where it would go is outlined with its new times while it's dragged, and **Esc** leaves it where it was. A meeting you organize sends its guests the change, as when it's saved in its form. One that repeats, or a meeting someone else organized, is changed in its form as before.
- **Mark all as read** on the Home tab (#197), in the menu beside **Mark read**, as Outlook has it on its Folder tab: the folder open, all of it, whatever a search or the **Focused** and **Other** tabs show of it. On a server holding more of the folder than is kept here, its unread mail there is marked too (on Exchange 2010 and grommunio a page at a time), and the folder's count goes. A folder's own right-click **Mark all as read** marks it where it is, without opening it.
- The line between the To-Do Bar's **Appointments** and **Tasks** is dragged up or down to give either more room (#196), and stays where it's left, a restart too: the appointments had half, always. With the keyboard on it, Up and Down move it.
- The To-Do Bar's appointments say how long each is under its time, **30 min** or **1 h 30 min**, and one starting within the hour how soon, **In 20 min**, counting down (#195), as Outlook for Mac's day list.
- A meeting invitation says how it fits your calendar (#194), as Outlook does on a meeting request: what it clashes with, by name and time, or what it's right before or after, under its time, with a strip of the hours around it showing your events and the invitation outlined among them; a click on one of yours opens it. Your own calendars count, shown or not, not a colleague's; events shown as free don't clash.
- With the **Focused Inbox** on, only new mail that goes to **Focused** is announced (#199), as in Outlook: newsletters and automatic mail coming into **Other** arrive quietly. **File › Options › Inbox and notifications** has **Notify of mail in Other too** to have them announced as well.

### Changed

- The Slovak translation reviewed by a native speaker (#137): the strings added in 0.40 and 0.41 translated or corrected, short day and month names in lowercase as Slovak writes them, and a few sentences reworded.
- The reading pane's header (the subject, who it's from and to, its buttons and attachments) stays at the top while the message's text scrolls under it, as in Outlook, in its own window too (#151); in a pane too short for that, all of it scrolls as before.
- A POP account set up with an existing `.mailcraft` data file keeps its mail in that file, where it is, as Outlook uses an existing `.pst`: it's no longer copied whole into Documents › MailCraft Files first (a big one sat at "Counting items…" for as long as that took), and removing the account leaves the file there. A file that can't be used where it is (open in another program or not closed properly, read-only, or still an account in another MailCraft data folder) is copied in as before, and MailCraft says why.
- A POP account's new mail shows in its Inbox as it downloads, a batch at a time, instead of all at once at the end: a big download's Inbox stayed empty while it came.
- A message the outgoing server turns away for its sender says which address that was ("the server refused the sender, …"): "550 Invalid Sender" alone didn't say which.
- A calendar or contacts address given by hand that holds none now says what the server answered there (#147), as "PROPFIND answered HTTP 403" where it didn't let these credentials look (a provider whose calendar user name isn't the email address, set under **The calendar server has its own user name and password**): it said only that none were found.
- A server that ends the connection as it's being secured is now named, with what's most likely wrong (#153): it may offer only older encryption than MailCraft uses, TLS 1.0 or 1.1 or TLS 1.2 without its newer ciphers, which its administrator can turn on. An Exchange 2013 server that did said only the system's "an existing connection was forcibly closed".
- An Exchange account's look for new mail every two minutes reads every folder the server says changed, not only the Inbox (#145): mail an Inbox rule files into a folder of its own comes within minutes, and mail marked read or unread in another program there changes here as soon, where both waited for the full sync a quarter of an hour on.
- An Exchange account's calendars and contacts no longer hold up its mail while they're read, which takes minutes with colleagues' calendars (#145): new mail is looked at meanwhile, and **Send / Receive** reads the mail before they're done, the status bar saying so, where it waited for them to finish and showed nothing.
- The times in MailCraft's log end in `Z`, saying they're UTC (#145): read beside a clock, they were taken for local.
- A day clicked in the To-Do Bar's month lists that day's events under it, in **Appointments**, and the mail stays on screen (#154): it opened the Calendar, losing your place. Clicking the day again, or today, brings back what's coming up; a double-click opens the Calendar on that day.
- The To-Do Bar's **Appointments** list every event of the coming week, scrolling when they don't fit, and its flagged mail is listed without `RE:` or `FW:` before the subject, as Outlook's (#163): it stopped at 8 events, today's and tomorrow's on a busy calendar.

### Fixed

- An Exchange 2010 account syncs (#149): its first sync failed with "The request failed schema validation", MailCraft asking for its folders together with three that Exchange 2013 brought (Archive, Conversation History and Sync Issues), which Exchange 2010 doesn't know. On a later Exchange they're found as before.
- With the reading pane off, mail chosen in the list, clicked or passed over with the arrow keys, is no longer marked read (#146): it isn't shown, so only opening it in its own window reads it.
- Tables written in Outlook or pasted from Excel keep their rows and columns in a reading pane narrower than they are (#152): their columns narrow, down to their widest words, where every cell went on a line of its own. A table of figures too wide even for that scrolls sideways.
- On a Mac, scrolling stops at the top and end of the folder pane, the message list and the reading pane (#150): a smooth-scrolling mouse or a trackpad pulled them a third of the pane further, leaving it blank, and they stayed there.
- An Exchange meeting you accepted shows as accepted, a recurring one too (#144): the calendar took your answer from the meeting's list of guests, which keeps the one the invitation came with, where Exchange keeps yours apart; some accepted series showed as tentative or not answered.
- An attachment dragged out of a message opened in its own window keeps its name and extension (#120): it was dropped as a file called "attachment", and Save Attachment there suggested that name too.
- In Calendar, People, Tasks and Notes, the ribbon's **Send / Receive** and **View** tabs show their own buttons (#142): Send / Receive as in Mail, View how the module shows what it holds (the calendar's Day to Month, how tasks and notes are arranged, people's views) and the folder pane; both showed Home's. **Update folder** (Shift+F9) there reads the calendars, contacts, tasks and notes again, where it read the mail folder behind them.
- An Exchange account's mail says what it answers (#148): a reply joins its conversation even when only its headers are here, where it stood alone.
- In the dark theme, the segment of a switch under the pointer (File › Options › Theme, Reading pane and the others) no longer looks chosen: it was lighter than the segment that was.
- MailCraft's log no longer fills with the HTML reader's "foster parenting not implemented" (#156): written for each table in a message whose text sits outside its cells, it took most of a tester's log while mail was being indexed, hiding the lines that matter. The HTML readers' warnings, about a message's markup and not MailCraft, are left out; their errors still go in.
- The Search tab stays while the search box is being typed in (#158), and goes with a click elsewhere: clicking into the box took its focus away again as the tab appeared, so the tab went as soon as the pointer left the box, before its buttons could be reached.
- In the calendar's day and week views, overlapping events share the column only among themselves (#155), as in Outlook: every event of a day was as narrow as the most that overlapped anywhere in it, a morning meeting a third of the column for three in the afternoon.
- Mail sends through IONOS's outgoing servers (#165): every message was refused with "503 Bad sequence of commands", the server refusing the second greeting MailCraft sent to see which sign-ins it takes. It's sent only when the first didn't name a password sign-in, and a refusal of it no longer stops the message.
- The message list keeps the width it was dragged to, and the folder pane its own, when MailCraft starts again (#171): both went back to their first sizes. The list above the reading pane keeps its height too.
- With messages grouped by conversation, **Delete** on a conversation deletes all of it in the folder (#170), as Outlook does: it deleted the newest message alone, one press for each. A message picked inside the conversation, in the reading pane, is still deleted by itself, and one **Undo** brings the whole conversation back.
- A Gmail account refused because Google wants an app password (2-Step Verification on) is told so plainly, in your language, with a link to make one (#164): MailCraft passed on Google's English "Application-specific password required" and asked for the same password again. Sending refused the same way says so too, and adding a Gmail account, or one on Google's mail servers, says beforehand that an app password goes in the password box.
- The task form's **Start date**, **Due date** and reminder day have the month to pick a day from beside them, as the event form's dates have (#162), and the date boxes of both forms show and read dates in the order chosen in **File › Options › Dates**: they were always `YYYY-MM-DD`, which is still read.
- On a Mac, a window closed to the Dock (**Keep MailCraft running when its window is closed**) answers again when it's brought back (#169): it came back showing its last picture and took no clicks or keys until MailCraft was quit. A Mac started with its window put away was the same.
- With a screen reader (NVDA, Narrator), the message list is read as you go through it (#175): Up and Down take the keyboard to each message, read with who sent it, its subject, when, and what's marked on it; a click on one does the same, and after **Delete** the next one is read. Nothing was read: the keyboard stayed on the window. The list is one stop for Tab, which goes on to the reading pane: its buttons, its attachments (read by name and size; they were "custom") and the message's text, which is read when it gets the keyboard and couldn't be reached before.
- A drop-down's arrow keys choose, as on Windows (#175): Up and Down pick the choice before or after, Home and End the first and the last, and Alt+Down opens its list on the choice made, where the arrows go through the choices and Enter picks one; the keyboard stays on the drop-down. Up and Down went to the field above or below instead, so in the account form the kind of server (IMAP or POP) could only be changed by finding the keys that open the list. Esc in an open list closes the list, not the window it's in with what was typed there. The account form's **Mail server** and **Sign in with** are read by their names.
- Sending mail uses lettre 0.11.24, which closes six flaws in sending over SMTP (RUSTSEC-2026-0560 to 0565): replies a server sent forged by someone in between when the connection turns encrypted (STARTTLS), a line break alone in a message able to slip in SMTP commands, mail for an address with a quoted name delivered elsewhere, and three ways a hostile server could stop MailCraft or use up its memory.
- OpenPGP: a signed message put together from someone's public key is no longer shown as signed by them (rPGP 0.21.1, GHSA-h834-358q-rx97). Every copy of a public key carries its owner's signature on their name and address, and that signature, lifted out with what it covers as the "message", read as a good signature from them on mail.
- Searching the server for a date alone (`before:2024-01-01`, `after:`, `received:2023`) finds the mail of those days that isn't kept on this computer, on IMAP, Exchange, Microsoft 365 and JMAP accounts: the server was asked without the date, which left nothing to ask. With words too, IMAP and JMAP servers are asked for the days as well.
- Searching the server right after deleting or moving mail no longer finds that mail again: the search could reach the server before the change did.
- A folder dragged onto another folder in the folder pane goes into it (#181): the drop was lost, though the folder under the pointer lit up. A folder dropped on a shared mailbox's top row goes into it too.
- **Move folder** (#182): a click picks where the folder goes and **Move** moves it there, as in Outlook; it moved at once, and **Move** never turned on. A double click still moves it at once. Its list, and **Move to folder**'s, are as wide as the dialog, their scroll bar at the edge rather than in the middle.
- A search ended by opening a folder, or by going to the Calendar, People, Tasks or Notes, leaves the search box empty (#187), as in Outlook: its words stayed, as if the search were still on, and going to another module didn't end it. They're among the recent searches in the box's list.
- The folder pane starts right under the ribbon (#188): its **‹** (Minimize the folder pane) sits at the end of the first row, the Favorites heading or with Favorites hidden the first account, as in Outlook. It had a row of its own, leaving an empty strip above the folders.
- A big message with attachments on an on-premises Exchange server opens at once (#191): its text, asked for ahead of its files with a field Exchange doesn't know, was refused with "The request is invalid.", and that showed in the reading pane in place of the message until it was opened again. Its text comes first again, and from a server that refuses that, the whole message comes instead, never an error.
- On a Mac, a reminder or a new message no longer opens a "Where is use_default?" window to cancel, one for each notification at once (#193): MailCraft told macOS no application to send them as, and the notification library asked the user to find one by that name. They go out as MailCraft's, from its app.

## 0.40.0 - 2026-11-17

*What testers met in their first days with 0.39.*

Thanks to Peter Páleník for the Slovak translation (#124), and to flash7777 for #125–#130.

### Added

- Slovak as an interface language (#121): **File › Options › General › Language › Slovenčina**, and a Slovak system picks it.
- Attachments selected together (Ctrl+click, ⌘-click on a Mac) drag out together (#120), onto a folder to save them there or into another app, as **Save Selected** saves them: only the one under the pointer went.
- Choose how MailCraft signs in to an account's mail servers (#123), under **Server settings** when it's added or changed: **Sign in with**, under each server, Automatic, Password, or NTLM (Secure Password Authentication, as a company's Exchange may ask for it: the password never crosses the network), and for the outgoing server No sign-in. Left on Automatic, a server that offers NTLM and not a password is signed in to with NTLM.
- The message list can leave out its headings, such as Today and Yesterday (#129): **Show in groups** in the menu of how the list is arranged (By Date ⏷), on as before.
- The ribbon can be hidden, for more room for mail (#127): **File › Options › General › Hide the ribbon**, Ctrl+F1, or a double click on one of its tabs. The tabs stay on the top bar: a click on one shows its buttons until you click elsewhere.
- The message list can show a message on one line, as a table's row (#125): the sender, the subject, its markers and the time, so many more fit in the window. **View › Single line**, or **File › Options › Mail › Single-line list**. Its head is one line too: the folder's name, with the filters (All, Unread…) in a menu beside it.

### Changed

- **Add an email account** is shorter and says more: what it works with and where your password goes, at the top; **Server settings** folds away, naming the servers it found; opened, the kind of mail server is picked from a list, with a line saying what each is, and a POP account's copy on the server and data file to start from fold away too, saying what they're set to; an Exchange (Microsoft 365) or Outlook.com account goes on with **Sign in with Microsoft**, its only way in; and an account for calendars and contacts alone is a link under the form, to a form of its own. **Server settings** for an account already added are laid out the same way, each server and how it's signed in to.

### Fixed

- On Linux and the BSDs, attachments drag out of MailCraft on a desktop running Wayland, such as GNOME's or KDE Plasma's (#120): drag one onto a folder in your file manager to save it there. The window opens through XWayland so that they can, but dragging them was still left off there, and nothing happened.
- Newsletters that put a table around each section for Outlook alone, as HubSpot's do, show their text (#122): every section came out empty, and only the background and pictures showed. A title in a quote in a colour of its own no longer starts with `> ##`.
- A table whose rows are inside a form, as a survey in a newsletter has them, shows its rows: it came out empty.
- Mail goes out through an outgoing server that takes it without a sign-in, as a company's own may (#123): MailCraft signed in anyway, and couldn't send. A server that offers only sign-in methods MailCraft doesn't speak is said to, naming them.

## 0.39.0 - 2026-11-16

*What testers met in their first days with 0.38.*

### Added

- A mail server whose certificate no authority vouches for can be trusted, as other mail apps let you (#105): a company's own, or one set up at home. MailCraft asks, showing whom the certificate is for, who issued it, until when, and its fingerprint for whoever runs the server to confirm, and **Trust this certificate** keeps it for that account. Or the certificate file they give you, the server's own or the authority that issues it, is trusted under **File › Info › Server settings… › Trust a certificate file…**, where **Stop trusting** takes one back. Only for the account's mail servers, only a certificate in date and for the server's name, never for a major mail service's servers, and MailCraft asks again if it changes.
- macOS: the Dock icon shows how much unread mail is in the Inboxes, as the window's title does, and nothing once it's all read (#93).
- An account can look for new mail only when you ask (#104): **File › Options › Mail › Checking for new mail › Only when I ask**. It isn't signed in as MailCraft starts nor looks by itself; **Send / Receive** on the account looks (and now looks at that account only: it looked at all of them), Send / Receive for all leaves it out, and sending or opening a message not downloaded yet still works.
- A picture in a message has a menu on a right-click (#110): **Copy picture**, for another app to paste, and **Save picture as…**, for one the message carries or one from the web that's been shown.
- In the dark theme, messages can be shown on a light background, in the colours they were written in (#109): **File › Options › General › Messages on a light background**, or the sun above a message to switch.
- An event's repeat can be set as you need it (#103): every so many days, weeks, months or years, on the weekdays you pick, on a day of the month or its nth weekday (the third Thursday, the last Friday), and ending never, after so many times or on a date. A series from elsewhere opens with its rule to change, unless it says more than the form shows. A small month beside each date picks a day, and the end follows the start, keeping the event's length.
- One of an account's other addresses can be the one new mail is written from (#88): tick **Write new mail from this address** when you add or change it under **File › Info › Other addresses**. A new message then starts from it, with its name and signature, and **From** still offers the others. An answer goes from the address the mail came to, as before, and from the chosen one when the mail came to none of the account's addresses (a list's mail, a hidden copy). For a mailbox that signs in as one address and writes as another, such as a Gmail mailbox with a domain of your own.
- Files can be sent from where they are (#96): **Send to › MailCraft** in Windows' Explorer, **Send with MailCraft** in Dolphin's, Nemo's and PCManFM-Qt's menus for files (from the .deb, .rpm and FreeBSD packages), and on a Mac any file dropped on MailCraft's Dock icon start a new message with them attached, in the MailCraft already open if there is one. `mailcraft --attach FILE…` does the same from a script.
- Ctrl+Enter asks before it sends the message you're writing (#115), so a slip of the keys sends nothing unfinished: **Don't ask again** keeps the answer, and **File › Options › Mail › Ctrl+Enter in a message** sets it to ask first, send, or do nothing. Alt+S and Send send as before.
- MailCraft can start in the notification area (#116): with **File › Options › General › Keep MailCraft running when its window is closed** on, **Start MailCraft in the notification area** starts it there, checking for mail and announcing it with no window coming up (minimized where a window can't be hidden, as on a Mac). Started to open a link or a file, it opens the window.
- MailCraft's icon in the notification area shows how much unread mail the Inboxes have, in its corner (#117), as the window's title does; **Show the unread mail on its icon** turns that off.

### Removed

- Windows 32-bit (x86) builds are no longer released, as the other Craft apps' aren't: 64-bit Windows runs the x64 or ARM64 build. A 32-bit copy already installed keeps working but gets no more updates; install the x64 one to keep up.

### Fixed

- **Print** shows the message as it will print at once, in your PDF viewer, to look over and print from (#97): it asked first where to save a PDF, as Save as PDF does.
- A signature in HTML code with pictures from the web keeps them when you look at it under Formatted and go back (#91): Formatted can't show them, and coming back made the code anew without them. Formatted now says so. While writing, the signature is drawn as it's sent, its web pictures shown when you click Show pictures.
- Enter opens the message selected in the list in a window of its own, as a double-click does, and a draft to go on writing it (#92). It did nothing, on every system.
- A folder named archive inside the Inbox, with folders of its own, shows with them under it (#94): MailCraft takes it for the Archive, as it does on servers that don't mark one, and its folders were drawn among the Inbox's, under the wrong parent.
- A meeting series' first invitation, once the organizer has changed one of its occurrences, says it's out of date (#101). Its answer buttons were still there, and answering it put the series back without the change.
- Declining one changed occurrence of a meeting series works on SOGo (#101): it was refused (HTTP 403) and nothing reached the organizer. The occurrence now keeps your answer instead of being taken out of the organizer's meeting, and isn't shown in your calendar. An answered invitation goes out of the Inbox only once the server has the answer: one it refuses stays to be answered again.
- Your meeting saved again without a change no longer sends the guests an update (#102), nor does a change only you see: its reminder, its categories or how it shows your time. Each update asked the guests to answer again.
- An event moved to another start keeps its length: a half-hour meeting moved became an hour long.
- A recurring meeting moved to another time keeps the occurrences taken out of it out (#100): one deleted came back, for you and the guests, and an occurrence changed on its own stood beside the series' new one that day. Each moves with the series, and the guests' update carries the changed occurrences along.
- Meeting invitations, answers and cancellations sent by MailCraft arrive in Exchange and Outlook as meetings, with buttons to answer (#98), not as a message with an `invite.ics` file: the calendar now goes inline beside the text, with its method and character set, as iMIP (RFC 6047) asks.
- A certificate file (`.p12`, `.pfx`) saved by Thunderbird or Firefox is imported (#89): they write the file another way than OpenSSL and Windows do, and every one was refused as a wrong password, old files and new. What stops an import is now said as what it is: a wrong password, a file locked in a way MailCraft doesn't read, or a file that isn't a certificate file.
- An account with calendars and contacts only is no longer listed in the mail folder pane (#86), where it opened to nothing and several of them filled the pane. Its calendars and contacts are in Calendar and People as before, and the account under **File › Info**. **All Inboxes** and **All Sent** show only when more than one account has mail.
- A signature set out in columns keeps them (#90): a logo, a name and an address side by side went one under the other in a reading pane of the usual width, and the line between them was gone, unless the window was wide. Short lines now wrap a little beside columns that say how wide they are, as in a browser. A signature written as HTML code also shows that way in the message you're writing, where it was its text, one part under another: its columns, colours, lines and pictures, as it's sent. It's one thing in the text there: the cursor passes it, and Backspace after it takes all of it. Pictures it names on the web load when you ask (**Show pictures**, under it), as for a message you read. Change it under **Signature**.
- **Sign in again** says which user name the account signs in with, when that isn't its address (#88): asked for "the password for" the address, it read as signing in with the address.
- In the browser, a picture or subscribed calendar larger than MailCraft takes is no longer downloaded whole before it's refused: reading stops once it passes the limit, or before it starts when the server gives its size. One answering with gigabytes could take the page down.
- In the browser, a backup the browser's storage won't take (full, say) is said to be refused, and the page goes on keeping what you do. It used to say nothing, and nothing done afterwards was kept: it was gone at the next visit.
- Rules, blocked senders and ignored conversations sort a lot of mail at once without holding up the window: **Run Rules Now** on a big Inbox, or the first sync after a long time away, changed each message on its own and asked the server once per message (20,000 messages filed by a rule took over two minutes). Mail they file together is now one change, as when you drag it.
- Mail moved out of a data file or local folder whose copy was filed but which couldn't then be taken out where it was (the disk refused the write) is said to be in both places. It was said to be moved, with an **Undo** that couldn't put it back, or, moved to a server, a bare disk error followed by "moved".
- With **Focused Inbox** on, mail arriving in the Inbox on screen no longer has every folder of every account read again to sort it: the people you write to, as counted in the last ten minutes, sort it, as they do for the sender check.
- Replying to or forwarding a message with a link stuffed with `javascript:` no longer hangs MailCraft: each one was taken out by going over the whole link again (a megabyte of them took five minutes).
- A big folder of a JMAP account (Fastmail, say) syncs without looking each message up in the whole folder: in a folder of 40,000 that was nearly two seconds of every sync, even when nothing had changed, and it grew with the square of the folder's size.
- A calendar invitation or subscribed calendar with a very long list of skipped dates (`EXDATE`) is read at once: each date copied the whole list, so 100,000 of them took 40 seconds.
- An event whose notes are full of web addresses, or of brackets after one, is opened and its meeting link found at once; a crafted invitation's notes could hold MailCraft up for minutes.
- A contact from a CardDAV server that you edit goes back with what MailCraft doesn't show: saving it from **Edit contact**, even with nothing but its job title changed, cleared its last and first names (and dropped a middle name, title and suffix), took the type off its email addresses, and dropped its numbers' other types, which one is preferred and the label beside them (iPhone's "Studio fax", say).
- Exporting into an Outlook data file that's damaged so that a folder is listed inside itself no longer hangs before it starts: each folder is looked through once, as an import does.
- An export to an Outlook data file says so when a folder couldn't be read and its mail isn't in the file; it was left out with nothing said.
- With an Exchange account (EWS or Microsoft 365), a calendar item, contact or note the server refuses to delete (access denied, say) is said not to be deleted and is asked again at the next sync; it was taken for already gone. A contact or note changed here whose old copy the server wouldn't delete is no longer made again beside it, twice over. One whose id the server can't read is said once, not at every sync.
- A big folder of an Exchange account (EWS or Microsoft 365) syncs, and is searched on the server, without looking each message up in the whole folder, as a JMAP account's now does.
- Automatic replies can be read and set for an account that signs in with OAuth on a server with ManageSieve: its sign-in there was encoded twice, and always refused.
- A message with a line longer than 64 KB comes whole from a POP account: the line was broken in two, and a piece of it that was a lone `.` cut the message short there.
- Turning on **Online only** for an account when one of its files can't be read says so and changes nothing; that file was left behind and then deleted with the rest, changes waiting for the server and the Outbox among what could go.
- A move of the data files to another folder that stops, because a file of the same name turned up there meanwhile, leaves that file alone; it was deleted as the move was undone.
- When the list of which data file is each account's (`datafiles.json`) is damaged, each account's data file is found again by its name, and the damaged list kept aside as `datafiles.json.bad`; one that can't be read at all is said, and tried again at the next start. Either was taken for an empty list: accounts showed no mail, and the next mail to come in started a second data file beside the first, which was then forgotten. Two accounts with one address each get their own file back, never the other's.
- A rule with more than the rule editor shows (several conditions, any of which will do, several actions, or one account it's for: one brought in from a file, or made with a command) keeps all of that when you change it in the editor. Saving it, even only to rename it, kept just its first condition and first action, for every account, and a rule moving mail to Junk came back moving it to Archive.
- A contact saved from **Edit contact** keeps the postal addresses the form has no place for (a second home address, say) and the kind of a number or address it shows under Other (a pager, a postal address): the extra addresses were deleted and those kinds dropped.
- **Email** on a contact's card writes to that one person when the name has a comma, as Outlook's "Last, First" names do: the name was split into two recipients there, the first of them not an address, and the message couldn't be sent until it was put right.
- In the browser, a change made while the account is signed out (a flag, a move, a delete) waits with the mail kept in the browser, so it reaches the server once you sign in again even after the page was reloaded or closed. It waited in the page only, and was lost with it: the next sync put the message back as the server still had it.
- In the browser, a message popped out of a folder whose name has "sample" or "webgl" in it (`Samples`, say) opens in your own mailbox: its window opened the sample mailbox instead, and couldn't find the message.
- An update that couldn't be installed (a portable zip that wouldn't unpack, a Mac disk image that wouldn't open, an administrator prompt declined, or MailCraft still running) is offered again at the next check, from the download already made. The download was thrown away, and that version wasn't offered again for a day.
- `mailcraft-cli` takes `--headers` and `--checked` anywhere on the line, says which option was given no value, and says when `--limit` or `--timeout` isn't a number. `source --headers KEY` lost its KEY, an option without its value took the next option for it, and a bad number was quietly replaced by the default.
- In the browser, a file attached or a picture put into a message no longer takes many times its size in memory on the way in: a 25 MB file took about 600 MB.
- A category given twice to an event or task is kept once.
- An account's address changed in its settings, when it signs in with its address, is used at once: the account went on signing in with the old one until MailCraft was started again.
- `account.add` with a data file whose path is refused no longer leaves the account added.
- In All Inboxes, one Undo puts back what was done to mail of several accounts at once (marked read, flagged, categorised, moved or deleted): it took one Undo per account, in no set order.
- Archive or Move on mail of several accounts (All Inboxes) moves nothing when one of them has no such folder, instead of moving some and failing.
- Copying a lot of mail, or moving it from another account, into a folder of a data file or a local account no longer holds up the window: each message was read twice and written on its own, and 5,000 of them took over ten seconds.
- Deleting one changed occurrence of a repeating event from a calendar on Exchange or Microsoft 365 deletes it on the server too: it was taken out here only, and came back.
- A colleague's copy of a meeting in a calendar you may only read is no longer shown beside your own, and doesn't come back at the next sync.
- Moving more than 2,000 messages into an Inbox or Junk on a server no longer has some of them announced as new mail, or filed again by rules, when the server shows them there.
- A dismissed reminder stays dismissed: one for an event that runs for weeks, or for a task whose reminder came long before its due day, came back at once, and snoozing another reminder for days could bring back those dismissed in the last month.
- With a damaged key among your own OpenPGP keys, mail is no longer signed with another key than its address's.
- Writing from another address of an account that has only an OpenPGP key for it, the message bar says whether OpenPGP reaches the recipients: it went by the account's certificate, turned encryption on by itself, and sending then failed. A recipient's certificate withdrawn is taken into account at once, not up to an hour later.
- A message quoted in a reply or forward, and a signature's HTML code, lose every `on…` handler and script link a browser would run: one written without a space before it, after a `>` inside a quoted value, or as `javascript:` hidden behind character references went out as it came. Nor does one inside a tag written to end later than a browser ends it.
- A message whose style sheet is longer than MailCraft reads keeps the part read, instead of losing its colours and sizes.
- A picture written `<img`, a tab, `src=…`, or `src = …`, is blocked or shown with the rest, and an address inside another attribute's text isn't taken for one.
- A recurring event begun long ago still shows: a daily one started more than about 55 years back, or an hourly one more than five, was missing from the calendar, and a calendar of years-old series is drawn much faster.
- An event whose notes hold a long run of `<` brackets opens at once: the app froze for seconds on every frame it was open.
- An event or task holding a huge part MailCraft doesn't read keeps only its first few hundred lines: all of it was saved with the calendar, and an event's read through each time the calendar was drawn. An event's reminder is still found after such a part.
- An Outlook message file saved in a code page rather than Unicode keeps the accents and letters of its attachments' names: they were read as UTF-8 and lost, while its subject read right.
- Clean Up leaves a message with a category another program gave it (`$label7`, shown as a category) where it is: every keyword starting with `$` was taken for a system mark, and such a message could be moved.
- The search box says when part of a search was left out: a size or a yes-or-no it can't read (`larger:abc`, `isread:x`), or words past the 64th and names past a list's 50th. These were dropped without a word, and the search found more than was asked.
- Exporting into an existing data file part of which can't be read back stops and leaves the file as it was, instead of adding contacts, calendar items, notes and tasks a second time.
- Account setup still finds a provider's servers when the computer's first DNS resolver fails: the others weren't asked. Its lookups now carry a random id, so an answer can't be forged by guessing it.
- Signing in with Google or Microsoft no longer fails when the browser opens an extra connection to MailCraft before the redirect.
- Messages with unusual line endings (bare line feeds, or a mix) have their header read correctly when exported to or imported from an Outlook data file, or re-dated.
- Exchange accounts with shared mailboxes or public folders no longer send a request again to every one of them when something isn't found: each folder's requests go where the folder is kept.
- Changes made offline reach the server much faster when many are waiting (a thousand: 7 s instead of 25 s).
- Syncing a very large calendar or address book is faster: the first read of 20,000 items took twice as long, and sending changed events was far slower.
- Drafts kept on this computer while offline take a fraction of the room and time: each is a file of its own, and those kept by an earlier version are moved over the first time.
- A POP account with more than about 130,000 messages left on the server downloads its mail instead of failing every check.
- Checking a POP account that leaves many messages on the server, and moving or deleting many of them, is much faster.
- The first download of a large POP mailbox is many times faster, and one stopped part-way never loses a message or brings one in twice.
- A mail server sending a message date with an impossible year no longer crashes MailCraft; the date is ignored.
- Large Exchange and calendar replies sent in small pieces are no longer refused as too big, and take less memory.
- Exchange accounts with public folders sync faster: the public folder list is read once a sync instead of twice.
- Turning an account's Work online only setting on or off no longer needs twice the account's size in memory.
- Printing or saving as PDF a message with deeply nested tables is faster.
- Removing an account while it searched the server or downloaded a message no longer brings its files back.
- Syncing a very large IMAP folder kept whole is faster on servers without CONDSTORE.
- A message sent from the Outbox is no longer sent again when its files can't be removed, and deleting or editing a queued message that can't be taken out of the Outbox now says so instead of sending it anyway.
- When the disk fails to read MailCraft's cache, folders are no longer emptied or downloaded again, and an import says its folder list couldn't be read.
- A damaged search index is rebuilt straight away over every folder, so search doesn't stay empty or partial.
- A message whose source starts with bytes MailCraft uses inside its data file now reads back correctly, and no longer stops the data file from being compacted.
- A signed message whose certificate is encoded in an unusual but valid way is now trusted when its issuer is, and shows the same fingerprint as other mail programs; one changed after it was signed is no longer accepted.
- Signed mail sends your certificate exactly as your certificate authority issued it, so recipients can check it even when it's encoded unusually.
- A message an Outlook file read again couldn't give is tried again on the next read, instead of being left out for good.
- Flagging or categorising a message in a very large folder no longer rewrites megabytes of the folder's list.
- An attachment opened while its message was still downloading now shows its preview once the file arrives, and previews no longer pile up in memory.
- A POP account's Server settings now warn when its server doesn't use encryption, as adding the account already did.
- When a dialog's OK is refused, MailCraft now says why, even in Select Names.
- In the browser, a reply written in a message's own page now lists your contacts in Select Names.
- Move to and Move folder find a folder by the name they show in your language.
- Select Names adds someone whose address is part of another address, or of a name, already in the field.
- Two video attachments with the same name now each show their own thumbnail.
- An import no longer stops on its own when its account is switched to or from keeping mail online only.
- A Microsoft or Google sign-in service that is busy or failing no longer makes MailCraft ask you to sign in again; it tries again later. A server that takes a renewed sign-in and then refuses it again is asked a few times, then at longer waits.
- Exporting into an existing data file that can't be written to no longer loses track of its own Sent Items, Deleted Items, Drafts and Junk folders.
- Exporting to a large Outlook data file is faster.
- In the task list and the To-Do Bar, due dates are written in the order chosen under Dates, with the weekday.
- On Windows without ffmpeg, video attachments now show their frame on a busy or slow computer too.
- On Windows, changes made while an account syncs no longer briefly disappear from the folder it just synced.
- Text with many unfinished links (`[a](` over and over, pasted or quoted in a reply) no longer slows the message editor down.
- A reminder's event that is changed (renamed or moved) now shows so in the Reminders window at once.
- The folder pane stays fast with thousands of folders.
- People, Tasks and Notes stay fast with thousands of contacts, tasks or notes.
- Picking Bold, a colour or another look with nothing selected no longer takes away Redo or makes the next Undo do nothing.
- Undo no longer uses hundreds of megabytes of memory in a long message.
- The message editor stays quick with a long selection while the ribbon or a menu is in use.
- Writing a long message is smoother: the editor does much less work on each frame.
- In the browser, a password-locked backup is refused, rather than locked with weak randomness, when the browser can't supply secure random numbers.
- Replied and Forwarded marks owed by replies waiting in the Outbox are no longer lost when their file can't be read at start. MailCraft says when it couldn't be read.
- On Linux, a data file whose name differs from an open one only in case is no longer refused as already open.
- A refused edit of a message (an importance other than high, normal or low) no longer changes its recipients or text.
- An Outlook message file over 16 MB opens even without its .msg extension.
- Save all attachments no longer writes over a file when every numbered name is already taken.
- A search from the command line no longer spins while read marks are being saved.
- Dismissing a reminder for an event whose ID contains a "|" now sticks and reaches the server.
- A directory search that failed is tried again after 30 seconds, not 5 minutes.
- Flagging a whole folder at once no longer stalls the window when the To-Do Bar is open.
- Push notifications from a JMAP server that ends its lines with a lone CR are understood.
- Two JMAP folders whose names come out the same no longer swap their mail when the server lists them in another order.
- A picture whose address is written with `&#38;` now loads when pictures are shown.
- A file whose name appears in a picture's description no longer loses its paperclip.
- A message can't set its text's size or typeface with the private characters MailCraft marks text with.
- Pictures and buttons in newsletters' Outlook layouts take the size their style finally sets.
- A page's background is taken out of a quoted message when its style isn't quoted, and `data-bgcolor` is left alone.
- Pictures in pasted HTML are read from `file:` links on this computer only: one naming another computer was read as a path here.
- Video attachments' thumbnails are made a couple at a time instead of all at once, and their frames no longer stay in memory for the whole session.
- On Windows installed outside C:\Windows, the interface and PDFs use Segoe UI again, and Arabic and Hebrew text gets its font.
- `--cmd` with bad JSON says so for the window's own commands too (ui.addAccount and others) instead of opening the dialog empty.
- Started twice at the same moment, MailCraft no longer ends up opening a second window for every later launch.
- Dragging an attachment out on Linux no longer floods the drop target with messages, and works for file names that aren't UTF-8.
- In the browser, turning off "Keep unlocked in this browser" while a password is being sealed no longer leaves it kept.
- `mailcraft-cli --help` now lists `--jmap`, `--cc` and `--timeout`.
- With many web pictures loaded, the pictures of the open message and of the signature being written no longer disappear when others are shown.
- An encrypted message on screen no longer asks for its key again after many other encrypted messages have been opened.
- Reading a message in a very large folder is smoother: the reactions under it are no longer gathered on every frame.
- A picture whose name starts with "signature" is no longer lost from a message when a signature is inserted.
- An appointment from a damaged Outlook data file no longer comes in with a repeat rule calendars can't read; it comes in as a single event.
- Commands on a very large selection (Select All, then Delete, Flag, Mark as Read or Mark Complete) are much faster.
- Blocking a sender when the blocked list is full no longer drops them from Safe Senders, and a move to Junk that fails is now said. Block Sender on several messages says when the list was full for some of them.
- A rules import that fails no longer leaves new categories behind.
- When a server numbers a folder again, its old mail is no longer announced as new or run through rules again.
- Clean Up is faster on folders where much of the mail is unread or flagged.
- Ignoring a conversation when many are already ignored keeps it ignored.
- Automatic replies on a mailbox kept on this computer no longer call it "the sample mailbox", and a failed move or copy names the folder as it's shown.
- Searching the address book is faster with many contacts.
- An event whose repeat rule has a frequency calendars don't define (such as FORTNIGHTLY) now still shows in the calendar, once.
- Setting up an account whose address is typed with a trailing dot now finds the provider's servers.
- Printing a message with a very long word followed by many accent marks no longer hangs.
- Printing a message with huge text and a very long word no longer leaves near-empty pages.
- A link that puts a name and password before its address is counted as a tracker, or not, by its real host.
- A message attached inside a winmail.dat now opens the same way every time, and one with no date of its own no longer shows the time it was opened.
- IMAP messages from servers that send bare line feeds no longer go missing.
- Automatic replies work on servers that have a Sieve script named ok, no or bye.
- A folder change no longer briefly empties the folder pane when the folder list can't be read.
- Folders with millions of messages sync noticeably faster.
- Automatic account setup no longer picks a server that a provider's settings file has commented out.
- Exchange automatic replies containing <, > or & are kept as typed.
- Exchange servers or proxies that name NTLM in lower case can be signed in to.
- In Microsoft 365 accounts, pictures shown in a message's body no longer appear as attachments while the message is still downloading.
- Public folders holding many subfolders now list them all.
- Reminders written in unusual forms by other calendar programs are now found, changed and dismissed.
- Calendar search is faster on large calendars.
- Events with oddly written reminders from other programs can now be saved to the calendar server.
- A message the server refused for good shows the server's reason in the Outbox, and no longer reads as one that will be tried again.
- Sent mail is kept for outgoing servers whose names only end like Gmail's, and Gmail's own server is recognised however its name is written.
- Signing or encrypting a message, and exporting, no longer wait forever when the computer can't start another task.
- Clean Up keeps the message the list shows last: a reply from a computer whose clock is behind now counts as later than the message it quotes.
- Mail deleted in MailCraft from a very large Outlook file no longer comes back at random when the file is read again.
- Moving the data files to a network folder no longer fails when the copy was fine.
- Adding messages that carry many custom properties to an Outlook data file is faster.
- Reading large Outlook data files (importing from one, exporting into one) is faster.
- Importing an Outlook data file with thousands of folders no longer stalls before the first message comes in.
- An attachment whose long name is blank comes in under its short name instead of a name of spaces.
- Messages attached side by side without their own ids no longer come in with the same id.
- PDF previews draw text in bold when the PDF names a bold font it doesn't include.
- The Read / Unread button's tooltip on the Home tab is now shown in your language.
- Clicking a mailto: link in a message now fills in its subject and copies, and decodes characters such as %2E.
- Save all in the browser now says which attachment couldn't be downloaded.
- Accounts with thousands of folders, such as an imported Outlook file, update folder counts and delete folders faster.
- S/MIME mail encrypted with AES-192-GCM can now be read.
- Signed messages are checked faster.
- A setting saved by another version that can't be read no longer resets all the others.
- An event whose guest has a comma in their name can be saved again.
- People's List view names an address book from the server the way the side pane does.
- People's List view highlights the row under the pointer.
- In a small window the month view shows all six weeks.
- Searching a large mailbox for a phrase, and checking long result lists against the text kept, is faster.
- Insert link reads an existing email link's subject and address however the link spells them.
- Long messages open in several windows at once keep their scroll bars steady.
- Newsletters with many centred lines and links draw faster.
- Mail laid out in tables no longer slows down while its web pictures load.
- A message with hundreds of pictures no longer slows down every frame of the reading pane.
- In a very long formatted message, a picture inside a box over a deeply nested table is no longer shown again after the text.
- A meeting whose invitation's id holds an invisible control character is found again on the calendar server.
- An account removed while it was syncing no longer has its folder list come back.
- An account removed while it was connecting or making a change no longer has its files come back.
- On Linux, a MailCraft started by another program packaged as an AppImage (a `mailto:` link clicked in a browser, say) no longer puts its update over that program's AppImage: the program passes on where its own file is, and the updater took it for MailCraft's.
- On a Linux desktop running Wayland without X11's libraries (which the `.deb` and `.rpm` only recommend), MailCraft opens on Wayland instead of failing to start: it asked for XWayland, where it opens by default, without looking for them first. The log names the ones missing.
- On macOS 26, Chinese in the interface and in mail is drawn in PingFang again, which macOS moved: it came out in a Japanese or Korean font. Traditional Chinese takes STHeiti first, as PingFang's first face there is Simplified.
- Chinese, Japanese and Korean words in a subject, a name or a message sit on the same line as the Latin letters and digits beside them, as in a browser: they were centred on it, a little higher or lower.
- In the Flatpak, a screen reader (Orca) reads MailCraft's window, new mail is announced by the desktop's notifications, and the icon in the notification area is there: the sandbox let MailCraft reach none of them.
- An internal error while the window or one of its windows was being drawn (a message, a dialog, a pane) no longer closes MailCraft with what's being written in it: it's said, the dialog it may have come from is put away, and MailCraft goes on. Only a window that fails frame after frame still closes, and keeps what's being written in Drafts first.
- A window that was on a monitor since unplugged opens on screen when another monitor of the same size is left: it opened where no monitor was, out of reach. MailCraft now looks at where the monitors are, not their sizes alone, and brings a window it couldn't be dragged back by its top edge onto the main monitor.
- On Windows, MailCraft started again in the instant the running one sets up to answer launches no longer waits five seconds and opens a second window: a launch that asked too early asks again, and Windows sometimes didn't tell the running MailCraft the first ask was gone, so it waited for it while the second one timed out.
- On Windows, a pen or a finger moves the window by MailCraft's own title bar and resizes it from its edges, and drags a maximized window out restored, under the pen where it took it. It did nothing, and afterwards the mouse couldn't move the window either until MailCraft was restarted. A resize stops at the window's smallest size, as the mouse's does.
- A screen reader says what each drop-down is for: **Font size** while writing, **When mail** and **Then** in a rule, **Show as**, **Reminder** and **Repeat** on an event or task, **Language** and **Dates** in **File › Options**, and the others with them. They were read only by what they showed ("combo box, 15 minutes"), and one showing nothing by nothing at all.
- On Linux, a mail file MailCraft is started with opens in front of the main window: its window opened behind it, as the main window took the focus once it had drawn.
- Typing above a signature with a picture in it no longer makes the text under it jump at every letter (#114).
- Ctrl+A in a reply or forward selects all of it, the original under your text included (#118): it stopped at a paragraph, selecting only your text or the block of the original with the cursor. Copy and Cut take all of it, Delete removes all of it and typing replaces it, and Undo brings it back.
- A right-click on a calendar in the Calendar's list of calendars opens its menu, from its name or anywhere on its row (#119): its name took the click, so **Remove this calendar** for one you subscribed to, **Refresh** and **Use as default calendar** couldn't be reached.
- On a Mac, Control-click opens the right-click menus, as in other Mac apps (#119): it was taken as a plain click, so on a Mac with no second button or two-finger click no menu could be opened. Command-click still adds a message to the selection.

## 0.38.0 - 2026-11-13

*Messages as they look, on paper and from a file.*

### Added

- An account can have other addresses to send from (#81): the aliases and identities a provider gives one mailbox (iCloud, Gmail's "Send mail as", Exchange, Fastmail). Add them under **File › Info › Other addresses**, each with the name shown on its mail, where replies to it go and one of the account's signatures; a JMAP account's are found on its server with **Find on the server**. **From** lists them when you write a message, mail sent to one is answered from it, and the mailbox is still read and kept once. A mail server that refuses the address is said so, with the address. Mail from another address is signed with the certificate or OpenPGP key that names it: import it with **Add another…** under Security, where it's kept beside the account's own and says which address it signs for; with none that names the address, the message isn't signed as someone else.
- Mail can be moved or copied into a folder of another account (#82): from a mail server into an Outlook data file opened in MailCraft, from the file onto a server, or between two servers. Drag it there (hold Ctrl to copy), or pick the folder in **Move to** or the new **Copy to…**, which list every account's folders under the messages' own. It keeps its read mark, flag and categories. A message that isn't downloaded yet is downloaded first, and one that's moved is deleted where it was only once its copy is in the folder. Dropped on another account's folder, mail did nothing.
- In the browser, everything MailCraft keeps can be saved to a backup file and brought back (#83): **File › Open & Export › Back up…** downloads the accounts and their settings, rules, signatures, calendars and contacts, and the downloaded mail when asked, as one file, locked with a password if you give one; **Restore…** (there, and on the welcome page of a browser that has nothing yet) brings it into this browser or another. The browser keeps all of it for the site only, so clearing its data lost it for good. Passwords are never in the file, and nothing goes through a server.

### Fixed

- A mail file opened with MailCraft opens in front: its window came up behind the main window.
- A mail file's pictures from the web can be shown: **Show pictures** loads them for that message, when you ask. They never load by themselves, whatever its sender says, and asking doesn't make its sender one whose pictures always load.
- **Print** and **Save as PDF** show a message as it's laid out on screen: its columns side by side, its backgrounds, lines and buttons, the pictures it carries and those from the web that have been shown, and links that can be clicked. Tables came out as rows of text between lines of dashes, and pictures as their names.
- A shop's notice reads as it was sent (#47): the steps of an order drawn with their dots and lines, words set bold by the box around them (a step's name, a total), what a cell puts at its right standing there, an item's picture at the size its style sheet gives it on a wide screen, a divider no wider than its column, and a faint tint behind a picture.
- Paragraphs stand as far apart as in a browser: an empty line between them was half as tall. Room a box asks for above it (`margin-top`) is kept too: a footer's first line stood against the top of its box.
- A mail file's links say where they go only when their words name another place: with every link's address after it, a message's columns no longer fitted.
- A signed message is checked for the sender it shows. When the signed part carries its own From, that's the one shown, and the signature was checked for the one outside: mail signed by one person read as signed by the one it named inside.
- The certificate kept for someone, to encrypt to, isn't replaced by a lesser one: any signed mail naming them did (one from no authority this computer trusts, or the certificate they had before, when an old message was read again). Certificates are asked about at their authority only when it's one this computer trusts; an OpenPGP key from a message dated years ahead no longer stays in place of every later one.
- A draft kept encrypted is still sent encrypted when it's opened again (it went in the clear unless the account encrypts everything), and opens only once it has been decrypted.
- A signed or encrypted message taken back from the Outbox opens as it was written, to be signed and encrypted again as it goes, at the time it was to go: it opened as the signature's or the encryption's own file, and the message that waited was gone. What was decrypted for one Outbox message is no longer shown for the one that takes its row.
- Looking for an account's calendars and contacts, the mail password goes only to a server of the account's own that asks for it. It went with the first request to every place tried: the address's domain (a web site, for most), a host a DNS answer named, wherever a redirect led. A calendar server at another name than the address's and the mail server's isn't found by itself any more: give its address under **Calendars and contacts**. A sign-in no longer follows a redirect to another site either.
- On Windows a link or a file opens MailCraft with nothing after it read as an option: a `mailto:` link with a `"` in it could run commands as the window opened, point MailCraft at another data folder, or have another file opened.
- What a crash said is no longer written to the log or shown: only where it happened.
- A calendar rule that never matches (`FREQ=DAILY;BYSETPOS=2`: a day has no second day) no longer freezes MailCraft: an invitation or a calendar file with one was gone through to the end of time, and the calendar and its reminders never came back.
- From an Outlook data file, appointments on the last weekday of a month come once a month (not on each of its last five weekdays), those on the 31st fall on the last day of shorter months, and every-other-week ones keep their weeks where Outlook's weeks start on Sunday (`WKST` is read).
- A calendar rule with an end that isn't a date no longer ends an Exchange account's connection at every sync. An Exchange server that closed an idle connection no longer has the password asked for again; nor does a POP mailbox that's busy.
- Folders whose names have a `"` or a `\` in them open, and take mail: they were shown and asked for with the server's escapes still in.
- Mail moved or copied into another account keeps its categories and the day it came; a slow server no longer gets it twice; one that never got an answer can be moved again; and put into another account's Inbox it isn't taken for new mail (a rule filed it straight out again). While it's on its way to a server that's said (#85), and again when it's there.
- **Undo** that can't be done any more (the mail was deleted for good since) is dropped, not kept in the way of every Undo after it. Moving a message to the folder it's in leaves it open.
- A server that fails after signing in is tried less and less often, not every five seconds for good; a connection that got an answer it couldn't read is closed, not used again.
- Automatic replies on a server without them read "Not available: this server doesn't offer automatic replies", without "the server refused:" in the middle.
- From one of an account's other addresses (#81): **Put everyone in Bcc** puts that address in To, not the account's main one; a renamed signature stays the address's; a follow-up to your own mail from it comes from it; and an invitation sent to it is answered from it (answered from the main address, the organizer's program took none of it).
- A meeting answer counts only from the guest it's for: one that named its sender in another part of the meeting set someone else's answer.
- What's being written isn't lost: a message closed while it was being signed opens again when signing fails; removing its account leaves it open, to go from another (with no account left, it's kept as MailCraft closes and is back when it opens); and a draft saved on a server no longer opens a second time while it's still being written.
- A recipient after a name with an unbalanced quote is said to be wrong: it was left out of the message without a word.
- `mailcraft-cli send` says so at once when a message is held to be checked (`--checked` sends it), and waits for one that's signed first (it said "timed out" after the message had gone).
- A message with a megabyte of stray `<` opens at once (it took minutes). A file with a Content-ID (a PDF from some invoicing programs) is listed with the message's files; colours written with spaces (`rgb(34, 34, 34)`), a style rule after `@import`, a picture's address written without quotes and the last of two declarations are read.
- An attached message saved with bare line feeds goes with whole line ends: mail servers refused it.
- Deleting from Deleted Items asks first wherever it's asked from: a row's bin, the menu, a message's own window and the reading pane didn't. Ctrl+Enter sends only the message being written beside the list, asking about an empty subject as its Send button does, and not from another box beside it.
- **Move to folder** names other accounts by their address (each had the same name: yours), and Tab leaves its search box. A rule's **Run it now** runs only once the rule is saved, and what the rule dialog asks for is said in your language.
- File › Info no longer redraws without end with a renewed certificate or key listed, and doesn't offer an expired key for sending.
- The status bar says "1 account disconnected" for one (it read "1 accounts").
- In the browser, **File › Open & Export** offers what works there: **Open a data file** and **Export to Outlook data file** did nothing (a page reads and writes no data files), and are no longer shown. Rules and categories go to a file and back there too: **Export…** downloads the file and **Import…** takes one from the browser's picker, where both buttons did nothing.

## 0.37.0 - 2026-11-12

*Fixes found by testing against real mail servers and awkward real-world mail.*

### Added

- **Keep MailCraft running when its window is closed** (File › Options › General, off unless you turn it on): closing the window puts it away, and MailCraft goes on checking for mail and announcing it. On Windows, and on Linux desktops with a notification area, the window is hidden and MailCraft's icon there opens it again; under Wayland, without a notification area, and on a Mac, the window is minimized instead. Starting MailCraft again brings it back too. **Exit** (the icon's, or the File page's) and a Mac's **Quit** end it (#67).
- **A mail server on this computer with a certificate of its own can be trusted**: a program that connects a mail service to mail apps (a bridge) makes its own certificate, which MailCraft refused. Now it asks, showing the certificate's fingerprint, and **Trust this certificate** keeps it for that account, for receiving and sending. Only for a server on this computer; MailCraft asks again if the certificate changes, and a server anywhere else is checked as before (#77).
- **To-Do Bar** beside the mail (View › To-Do Bar), as Outlook's: a month to go to a day from, what's coming up in your calendars in the next week, and your tasks with the mail flagged in any folder, under when they're due. Type a new task into it, mark one complete, click a flagged message to open it, click a day to open the calendar on it. Each part is shown or closed on its own, and the parts and the bar's width are remembered (#79).
- The Calendar's small months show the days with something on them in bold.

### Fixed

- A message whose text comes in several parts shows all of it: text under an attachment (a note, a mailing list's footer) was left out.
- Text its sender wrapped softly (`format=flowed`) reads in whole paragraphs, not cut at each wrapped line.
- A subject or sender's name written in Latin-1 or another old character set, unencoded, reads as written, not as `caf�`.
- A reply or forward keeps the `[tag]` its subject starts with (`Re: [Ticket#123] Printer`), which a help desk matches answers on.
- Two notifications with the same `[tagged]` subject are no longer shown as one conversation.
- A reply to a message that names only the message it answers keeps the whole conversation together in other mail programs.
- A message can't mark itself as checked: only the result your own mail server put at the top counts, where one written by the sender lower down was believed (and its pictures could load by themselves).
- A draft keeps a recipient whose name has a comma (`"Park, Zoe"`) whole when it's saved.
- Addresses pasted with only a space or a line end between them each get the message: the first was taken for the second's name.
- A folder a server names `R&D-Team` without encoding it shows its whole name, and one it lists with letters outside ASCII is opened by that name, not another.
- A folder with more than about 130,000 messages syncs: the account signed in again and again instead.
- A change to another message, told by the server while new mail is fetched, no longer adds an empty message to the list.
- An answer from an IMAP server that MailCraft's reader can't take (`INTERNALDATE NIL`) no longer stops the account until MailCraft starts again.
- On a server without UIDPLUS, moving or deleting a message no longer removes for good the messages another program had marked as deleted.
- New mail is noticed at once after a message is deleted for good, and after a folder that's gone from the server was opened.
- Sending waits up to ten minutes for a server that checks a message before it answers, instead of sending it a second time after one.
- In the Outbox, the selected message stays selected when one above it is sent: Delete could take the next one, which was then never sent.
- After a delete or a move, the message opened is the next one down as the list shows it, with pinned messages and conversations too.
- A message closed while it's being sent opens again if the server then refuses it: it was in neither Drafts nor the Outbox.
- A rule, a Quick Step and a snoozed message follow a folder that's renamed or moved: the rule's mail stayed in the Inbox, and the snoozed message never came back. Snoozing a message that's already snoozed changes when it comes back.
- Mail you put in the Inbox of an account on a server (dragged there, a delete undone, **Not junk**) isn't taken for mail arriving: a rule could file it straight back, and it was announced as new.
- `larger:2 MB`, with a space before the unit, searches by that size.
- Mail from the first days of this month is under **Earlier this month**, not **Last month**.
- In a small window the message read or written keeps a width it can be read in: the folders and the list give way. At the smallest size it was a strip one word wide.
- A reply written in a narrow reading pane: the ribbon's rows are one under the other (wrapped, they were far apart), and **Save draft** isn't drawn under **Discard**.
- A message in a window of its own: the toolbar's last buttons go without their labels when the window is too narrow, as the ribbon's do. They were cut off at its edge.
- A very long subject is four lines over its message, all of it under the pointer: it filled the reading pane.
- A conversation's messages listed in the reading pane: the first words stop before the time, and a long name before the words.
- Calendar in a narrow window: the days shown are no longer drawn under the **Day**, **Work week**, **Week** and **Month** buttons (those are on the ribbon), and **All day** fits beside the days in every language.
- Tasks and People: a title, a status or an address too long for its column ends in "…". It was cut mid-letter.
- **File › Info** in a narrow window: the page stays inside the window. In French and Russian the names at its side are whole.
- In a narrow message list the sender's name keeps its room: the folder's name and **External** before the time give way.
- An HTML message with text parts after it (a mailing list's footer) or before it shows them too: only the HTML was shown.
- A message with two **From** or two **Subject** lines shows the first of each, as other mail programs do, and is never marked as from a checked sender.
- A date written the old way, `04:07 EST`, is read in that time zone: it was taken for UTC, hours off.
- A message the server took but never answered about (it stopped responding, or the connection dropped) is no longer sent again by itself, which is how mail arrived twice: it comes back saying it may have gone.
- Calendar: events side by side in a narrow day show the start of their title on one line. It was a letter a line.
- People: in a short window the A–Z index shows the letters that have names, all within reach. Its end was under the window's edge.
- A message opened by a command, or from its conversation in the reading pane, is brought into view in the list.
- In Arabic and Hebrew a notice appears in the left corner, clear of what opens from the status bar.
- Mail that arrives while MailCraft is minimized is announced, and counted in the window's title, when it arrives: it waited until the window was opened again (#68).
- **Print** and **Save as PDF** keep a message's formatting: headings, bold, italic, sizes, colours, highlights, underlined links and struck-through text. It printed the plain text (#72). Tables print as rows of text, and pictures as their descriptions.
- In a PDF, the lines a table is drawn with in text are printed with `-`, `|` and `+`: they were empty boxes.
- A logo or a title a message centres (`<center>`, `align`, `text-align`) is centred when the rest of the message flows. Only mail laid out in tables kept what it centred (#74).
- A message forwarded or answered shows the pictures from the web it quotes, when you were shown them reading it: they were empty boxes (#74). Nothing is fetched for it.
- The window's title bar, where the system draws it, is light or dark as MailCraft is set to be (File › Options › Theme): on Linux it followed the system alone (#74).
- An Outlook data file import that was paused or cut off isn't continued on a file that has changed since, even when the change left the file's size and date as they were: MailCraft goes by what the file holds.
- In Arabic and Hebrew what you type in the search box starts at its right edge, and in a narrow window the box is laid out from the right as the rest of the window is.
- In Arabic and Hebrew the People pane is mirrored: pictures and names on the right, the A–Z index on the left, and the list view's columns from the right.
- A new account's calendar and contacts are read as soon as its Inbox is in. They waited for every mail folder, so a big mailbox's calendar stayed empty for as long as its first sync took (#80).
- An Exchange calendar or contacts folder the server won't give says so, with why, and appointments the server fails on are counted: nothing was said, and the calendar just stayed empty (#80).

## 0.36.0 - 2026-11-11

*MailCraft as a project of its own: its own publisher, app id and releases.*

### Changed

- MailCraft is a project of its own: File › About, the installers and the Linux packages name Zinadin Zidan as its publisher, and their help links go to MailCraft's GitHub issues.
- MailCraft's id is `io.github.zidan44.MailCraft` (it was `ai.storyteller.mailcraft`). Updating tidies what the old one left: its notification name and settings on Windows, its preferences and saved window state on macOS, a default mail app chosen on Linux, and its files in an unpacked `.tar.gz`.
- The Flatpak is a new app under the new id. It brings your accounts and settings across from the old one, then says how to remove that (`flatpak uninstall --delete-data ai.storyteller.mailcraft`).
- Releases are published as **MailCraft vX.Y.Z**; test builds are still published for trying out what's next.
- A mail file you open (File › Open & Export, or Open with) shows in the same window as a message double-clicked in a folder, which you can move and resize. It still loads nothing from the web, isn't added to a folder and leaves no trace once closed, and a link whose words name another address says where it really goes (#56).

### Fixed

- The Flatpak can add an account on a desktop with a Documents folder: it couldn't write the data files it keeps in Documents › MailCraft Files.
- MailCraft's window shows and works while the system asks whether MailCraft may read its passwords (macOS does after an update), instead of staying blank until that's answered.

## 0.35.0 - 2026-11-10

*Mail built from templates reads as it was designed, a mail file opens from inside MailCraft, calendars and contacts sync with no email account, and each account checks for mail as often as you choose.*

### Fixed

- Mail built from templates is no longer said to hide its text: a preview line's invisible padding isn't words, and `font-size: 0` on a column hides nothing when the text inside sets its own size (#47).
- A heading written in boxes of its own no longer shows `##` before its text, and a price no longer shows `^{$}`: raised and lowered text (`<sup>`, `<sub>`) sits above and below its line (#47).
- Newsletters and notifications built with MJML and similar templates are laid out however deeply their tables nest, with no more text tables of box-drawing lines in a monospace font; lines around cells and tables, dividers and spacers are drawn, and heading cells are bold and centred (#47).
- A row's shares no longer push out what's beside them: a progress step's dot stays between its bars and a logo beside a cell of 100% stays beside it. A picture held back keeps the size it says, so an icon's description no longer runs a letter to a line (#47).
- A box drawn around text or a picture keeps its colour, corners and lines, whatever its width: a progress step's round dot, or a note in a coloured card (#47).
- Text in a message is drawn at the size its sender set, so fine print is small and a price or title large (#47).
- On a POP account, a message you send shows in Sent Items at once, and a saved draft in Drafts, instead of after MailCraft starts again (#57).
- A message you send just before starting another no longer stays "still being sent" for good, and closing MailCraft no longer warns about it.
- New contacts and events have somewhere to go when the calendar server has only address books or calendars you can't change (a Nextcloud user who never opened its web page): they stay on this computer instead of being refused (#61).
- Calendars and contacts sync with a server that takes Digest sign-in only, as Baïkal does unless set otherwise: every request was refused as if the password were wrong (#61).
- A calendar or address book you may not read no longer keeps the others from syncing, nor asks for your password again: it's kept as it is, and named (#61).
- On FreeBSD, a new account isn't started from a data file another account has open, as elsewhere: it was copied while it was being written.

### Added

- File › Options › Safety can show web pictures as a message opens, unless it looks suspicious: in Junk, from a blocked sender, or from a sender your mail server couldn't confirm. Off at first; a picture's server can see your IP address and when you opened the message.
- File › Open & Export opens a saved `.eml` or Outlook `.msg` file to look at as plain text, without adding it to a folder (#56). Opening one shows who else it went to, what's attached and where a link really goes.
- File › Options sets how often each account looks for new mail: automatically, as before, or every 5, 10, 15, 30 or 60 minutes (#58).
- Add account can add calendars and contacts only, with no email, from any CalDAV and CardDAV server (Nextcloud, Baïkal, SOGo, Radicale and others): give its address, your user name and an app password, and they sync both ways. A server that schedules meetings sends their invitations (#61).

## 0.34.0 - 2026-11-08

*One coloured title bar on Windows, dates written your way, and drafts never lost on their way to the server.*

### Added
- On Windows, MailCraft's top bar is the window's title bar, in its colour, as Outlook's is: its mark, the tabs and the search box share the top of the window with the window's own buttons, the bar's free space moves the window (a double-click maximizes it, and it snaps to the screen's edges), and the window resizes from its edges. **File › Options › Use the system title bar** brings the system's back, from the next start (#22).
- Drafts shows how many drafts it holds, in brackets (`Drafts [2]`), and a message whose reply or forward was begun and left in Drafts is marked with a red **[Draft]** before its sender in the list, as in Outlook (#52).
- **File › Options › General** chooses how dates are written (2026-10-28, 28/10/2026, 10/28/2026 or 28.10.2026), a 24-hour or 12-hour clock (`1:53 PM`), and whether the message list gives every message its whole date and time instead of the time today and the day this week (#46).
- Key tips on the ribbon, as Outlook's: Alt (or F10) shows a letter on each tab and on the search box, a tab's letters show its buttons', and a button's press it (Alt, H, R, P replies; Alt, J, S opens Send / Receive; Alt, Q goes to the search box). Escape goes back a letter, and a character typed with an Alt code shows none.
- The boxes you type a time into (an event's start and end, a task's reminder, Delay delivery) show it on the 12-hour clock when File › Options sets one, and take `1:30 PM`, `1pm`, `12 AM` or each language's own way of writing it, as well as `13:30`.
- A newsletter's buttons are drawn as buttons, with their round corners, and Outlook's at the size its copy gives them; columns that set no width are as wide as what they hold, as in a browser.

### Changed
- Outlook data files (`.pst`) are read and written by MailCraft's own code, written from Microsoft's published specification, in place of a third-party library. Files import as before, and those MailCraft makes or adds to open in Outlook.

### Fixed
- On Windows, maximizing and restoring MailCraft are smooth: they animate as any window's do, the taskbar no longer blinks and the window no longer flashes a blurred picture of itself.
- On Windows, all text in MailCraft is sharp again: the window's own title bar had the picture squeezed by one row of pixels, which softened every line from top to bottom. A stray black line along the top of the window is gone too.
- Removing an account while its `.pst` import was still writing could leave a new account added with the same id writing into the removed account's kept data file. The two now never share a file.
- Sending greets the server with this computer's own address (`EHLO [192.168.1.20]`, as Thunderbird does) instead of `[127.0.0.1]`, which some providers' spam filters took as a reason to drop the message after accepting it (#50).
- A reply or forward being written in the reading pane makes way for the message you select next, kept in Drafts, as Outlook does; the pane went on showing it while the other message was only selected in the list. One with nothing written in it just closes, and one in a window of its own stays open (#51). A reply or forward left as MailCraft made it, or a draft opened again and left unchanged, counts as nothing written: it leaves nothing new in Drafts, and closing it asks nothing, as in Outlook.
- A message closed with its changes saved (**Yes** to "Want to save your changes?"), or made way for in the reading pane, is held until its draft is safely in Drafts on the server or kept on this computer; if neither can keep it, the message opens again in a window with the reason, instead of being lost (#53).
- Messages sent from two MailCraft windows or computers started in the same second no longer share a Message-ID, which could make a mail service drop one of them as a copy of the other.
- A folder's unread count no longer jumps back up after a draft is saved: the folder list the server account refreshed then brought back the counts from before the mail you had just read reached the server.
- A draft or a sent copy filed in a Drafts or Sent folder deleted on the server (by another program) makes the folder again and goes in it, and one renamed there is found again under its new name. It was refused, and a draft kept on this computer was refused again at every connection.
- The ribbon's labels of commands you can't use yet (Delete, Archive… with no message selected), and the classic ribbon's group captions, read clearly: their grey was too faint to read comfortably on the ribbon (3.2:1), and is now as dark as text must be (4.5:1), still lighter than the commands you can use (#45).
- Newsletters lay out much as desktop Outlook shows them (#47): MailCraft reads the copy a newsletter gives Outlook (`<!--[if mso]>`, with its buttons and banner pictures), so columns built for other programs come out as Outlook's table; boxes side by side in a cell sit in a row when they fit; a row's cells are as tall as its tallest, their colours filling it, with what's in them at the top, middle or bottom as they say, and a height they ask for kept as the least; cells that each take a share of a table fill it as a browser shares it out; and the page's own colour no longer shows as a grey highlight behind every word.
- A folder of an Outlook data file being imported shows in the folder pane as soon as it's in, even when it's finished just after another: one finished within half a second of the last one shown (the Inbox, just after Deleted Items) waited for the next folder, or the import's end.
- Renaming or deleting a folder while MailCraft is still getting the mail of the folders before it no longer says "the server refused: no such mailbox".
- A folder renamed twice while offline keeps the mail already on this computer once the renames reach the server; it was downloaded again, and the name in between said "no such mailbox".
- A table's footer row (`<tfoot>`, as an invoice's total often is) shows at the end of its table, as a browser shows it: it was left out of the message and its text, and came first in a table laid out in columns.
- A draft saved just as MailCraft closed, or as the connection was lost, is in Drafts once after the next connection also on a server that adds a header to what it keeps. On a server without UIDPLUS, the copy a save replaces is marked deleted instead of the folder being expunged, so mail another program marked deleted in Drafts no longer goes with it.
- A forward's draft from a folder whose name has accented or non-Latin letters (`Entwürfe`) remembers the message it forwards when it's opened again.
- A message nesting tables by the thousand, as broken or hostile mail can, opens at once instead of after minutes: past what any mail nests, it's read as its words and links.

## 0.33.0 - 2026-11-05

*Replies as they came, and fixes shared with the other Craft apps.*

### Added
- Open a draft from Drafts to carry on writing it (**Edit**, or a double-click), as it was saved: its recipients and Bcc, formatting, signature, pictures, files and the original under a reply. Sending it marks the message it answers.
- Releases for FreeBSD on 64-bit ARM (aarch64).
- MailCraft updates itself however it was installed on Linux and FreeBSD: a `.deb` or `.rpm` through the system's package tool (after your password), a `.tar.gz` in place, and a Flatpak through your software installer, as the `.msi`, portable `.zip`, `.dmg` and `.AppImage` already did.
- MailCraft's releases (`v0.33.0`), not only its test builds, can be published, and they update themselves to the next release. A test build updates to the next test build or release, whichever is newer.

### Changed
- **File › Info › Mailbox settings** gives the data file's location, its Outlook copy and the clean-up each a row of their own.
- The **Open Outlook data file** dialog shows the file on a card with its size and contents, and a bar of the room its copy takes.
- **File › Options › Language** lists English first, then the other languages by their own names, accents set aside.
- The ribbon's tabs share the top bar with the search box, so the window gives one row less to its chrome; the app's name, which the title bar already shows, has gone from it. Send / Receive, Undo, dark mode and settings sit at the bar's end. In a narrow window the search box has a row of its own (#22).

### Fixed
- A server whose certificate comes from your organisation's own CA, as an on-premises Exchange often does, connects once that CA is in the system's certificate store (Windows, the macOS Keychain, the Linux bundle), for receiving and sending, instead of failing with "UnknownIssuer". Certificates Windows lists as untrusted stay refused, whether the server or a CA above it, and the password never reaches such a server (#37).
- Blocks of a newsletter stacked one on another touch, as in Outlook: each table keeps its own spacing and each block its padding, and a pale tint on a pale page still shows (#41).
- A block whose background is a gradient shows the colour Outlook shows for it (#41).
- The plain text of mail laid out in tables has no box-drawing lines around each table, and its preview keeps one block's words apart from the next's (#41).
- Reply, Reply all and Forward keep the original as it came, as Outlook does: mail laid out in columns shows under your text as the reading pane shows it, you change its words where they stand (typing, the ribbon and the shortcuts work in it), and it goes out with its own formatting and pictures.
- The message list's filters stay on one line in a narrow pane. Those that don't fit go into a **⋯** menu beside **By Date**.
- On the File page, a row's buttons and pickers never cover its text, and the page fits a narrow window instead of being cut off.
- The **Export to Outlook data file** card says calendars go inside the `.pst` file too.
- The View tab folds its buttons to icons in a narrow window, as Home does, instead of scrolling sideways.
- A message taken back out of the Outbox to change keeps its formatting, its pictures in place and, for a reply, the original under it as it was.
- Saving a draft again replaces its copy in Drafts on the server instead of adding another, and a server without a Drafts folder gets one.
- Sent from Drafts, a draft no longer leaves the list saying there's one more on the server.
- When the graphics driver resets (after sleep, say), MailCraft keeps every message being written in Drafts and closes, instead of freezing or crashing.
- Esc in a field on the File page leaves the field; the next Esc leaves the File page.
- A text file attached inline and named only by its file name, as Apple Mail sends one, is listed with the message's files, where it can be opened and saved, instead of being run into the message's text.
- A file whose base64 has a stray character in it opens as the file instead of as its encoded text, and a message whose own text has one shows that text instead of turning into a file.
- A file's name written in several pieces (RFC 2231) in a character set other than UTF-8 reads right instead of with `�`, and a message whose text has its boundary in the middle of a line is no longer cut short there.
- On Windows, MailCraft started from Task Scheduler or a remote shell opens in the window already running, not a second one.
- A file a program hands over unquoted, its path split at the spaces, still opens.
- The windows of messages being written, opened or shown as source carry MailCraft's icon on Wayland.
- On Linux, starting MailCraft no longer leaves a busy cursor, and the light or dark setting is followed even when the desktop changes it during start-up or doesn't answer.
- Screen readers can't close MailCraft by losing track of the focused control.
- Test builds install an update only once MailCraft has ended, and never one whose checksum file lists it twice with different sums.
- On a Mac, files MailCraft saves in a folder on a network share no longer fail to save.
- A picture opened again from a message no longer makes Photos ask "Is this file from a trusted source?": the "from the internet" mark an earlier version left on its copy is removed.
- Searching for a phrase whose words repeat ("the the") finds it after a word joined by a dot ("you.the the the"), where the text was checked.

### Security
- An Outlook data file's link to a device (`NUL`, `COM1`) or to a hidden file stream is kept as text, never read.

## 0.32.0 - 2026-11-04

*Pictures open without asking.*

### Added
- A local task list (**Tasks**, Ctrl+4) with due days, status, priority, reminders and repeats. A task with a due day shows in the calendar on that day.
- Tasks round-trip through `.pst` files and go into calendar files (`.ics`) as to-dos.
- Select and copy a message's text across links, tables and quotes. Ctrl+A selects the whole message, Shift with the arrow keys crosses lines, and a drag at the edge scrolls.
- `.pst` export keeps every item kind Outlook stores: flags, categories, pins, signed and encrypted mail, reports, attached messages, contacts, notes, tasks and calendars.
- Export adds to `.pst` files Outlook made, in its Unicode and older ANSI formats, and replaces items changed since the last export.
- `.pst` import brings in Rich Text bodies, mail in any code page, attached messages, linked files, RSS feeds, recalls, sharing invitations, meetings and the files on notes.
- **Mark complete** keeps a follow-up done, with a tick and the day it was done, through servers and `.pst` files.
- Search finds a word whatever its accents, and takes dates in `received:`, `sent:`, `date:`, `after:` and `before:`, including ranges such as `2024-01-01..2024-03-31`.
- Before an import, MailCraft shows what the `.pst` file holds and the room its copy needs. During it, a progress bar shows the time left.
- Pause, stop or continue an import. An import cut off by a crash or by closing MailCraft goes on where it stopped.
- **Compact now** in **File › Info › Mailbox settings**. MailCraft also compacts data files when left idle, and on close if you turn that on in **File › Options › Data files**.
- Turkish as an interface language (#34).
- Drop Outlook message files (`.msg`) or `.eml` files on MailCraft to put them in the folder open, as read mail, with their files and attached messages. A `.msg` opened from the desktop shows like an `.eml` (#38).
- React to a message with an emoji (**React**, beside **Forward**). The reaction goes to everyone the message went to (RFC 9078), and the reactions others send show under the message (#39).
- OpenPGP beside S/MIME: import your secret key file in **File › Info › Security** (its passphrase isn't kept; the key stays in the system keychain). Older keys stay to decrypt old mail (#36).
- PGP/MIME and inline PGP mail is decrypted for showing, and the reading pane says who signed it and whether the signature holds (#36).
- People's OpenPGP keys come from their mail's `Autocrypt:` header and attached keys, or from a key file you import. Your own key goes out with your mail, so answers can be encrypted (#36).
- Sign and encrypt with OpenPGP as PGP/MIME, to yourself too so Sent Items stays readable. With both a certificate and a key, the message uses the one every recipient can receive, or the one you pick (#36).
- The message you're writing says whether every recipient can receive it encrypted, and names those who can't (#6).
- **Encrypt when every recipient can receive it** in **File › Info › Security** turns encryption on by itself while that's so. It's off unless you turn it on (#6).

### Changed
- Opened or saved pictures and plain text files no longer carry Windows' "from the internet" mark, so Photos doesn't ask whether to trust them. Office files, PDFs, web pages, archives and programs keep the mark.
- Double-clicking an attachment only opens it. The reading pane keeps showing the message.
- Plain text moves from the link above a message to **File › Options › Reading** and to each message's **⋯** menu.
- Search runs in the background over an index that keeps up as mail changes. Typing never waits.
- Imports read on every core.
- An opened `.pst` file's copy (`.mailcraft`) goes beside it, instead of in Documents.
- Mail from a `.pst` file is listed by when it arrived, not when it was sent.
- Mail from a `.pst` file joins conversations by Outlook's conversation index when its ids don't place it.
- MailCraft reads and writes `.pst` files with one crate, from the fork [ZIDAN44/outlook-pst-rs](https://github.com/ZIDAN44/outlook-pst-rs).

### Fixed
- Big folders scroll, and long messages with many pictures open, without stutter.
- The window opens at once, even while a data file is checked. Data files reopen at once after a crash.
- Search results appear as soon as typing pauses.
- Pictures shown in a message's body keep their file names when sent or imported.
- Text attachments are saved and forwarded exactly as they came, in their own character set.
- The paperclip shows only on mail with real files, not on mail whose only pictures are in the body.
- Bounces and read receipts from a `.pst` file stay reports.
- A drive that fills during an import pauses it, instead of failing every message after.
- A sign-in that fails to save leaves no stray entries in Windows Credential Manager.
- Two MailCraft windows, or the CLI beside the app, can't overwrite each other's mail folders.
- Opening a message no longer waits for a folder, or the calendars, to finish syncing: the account's second connection brings it (#24).
- On IMAP accounts, a big message with attachments shows its text at once, its files listed; they download after (#24).
- Centred columns sized in points or ems, as Outlook and email tools write them, keep their width instead of filling the window (#41).
- A title centred in such a column stays centred and keeps its size, as Outlook shows it (#41).
- A reminder dismissed or snoozed in MailCraft is dismissed or snoozed on the server too, so Outlook doesn't show it again (Exchange, Microsoft 365, and CalDAV calendars) (#40).
- A reminder dismissed in another calendar program that says so in the event (RFC 9074) isn't shown again in MailCraft (#40).

### Security
- MailCraft never writes into an opened `.pst` file. Changes go into its own copy beside it, which belongs to one data folder.
- Mail goes only from an account that can send. With only a data file open, the message form offers **Add an account**.
- A `.pst` attachment that links to a file is read only from this computer's drives, never from the network or the web.
- A server's answer with lists nested a thousand deep can no longer crash MailCraft.

## 0.31.0 - 2026-10-31

*Signatures and meetings.*

### Added
- Several named signatures. Each account picks one for new messages and one for replies and forwards (#11).
- The **Signature** menu in a message lists the signatures and swaps the one in use (#11).
- Select several messages with Shift and the arrow, Home, End, Page Up and Page Down keys (#26).
- The right-click menu acts on every selected message, and the reading pane says how many are selected (#26).
- **View › Message source** shows a message as it came, headers and all. `mailcraft-cli source` does the same (#27).
- Keywords that other mail programs set show as categories. **Categorize › All categories…** lists them (#28).
- The category list exports to a file and imports back (#28).
- The message list can show a sender's address after the name: always, for strangers only, or never (#29).
- An optional External tag for senders outside your organisation's domains (#29).
- Each account's default calendar can be chosen (#30).
- **File › Options › Mail › After answering a meeting invitation**: leave it, move it to Deleted Items, or move it to a folder (#31).
- **Private**, **Show time only** and **Show as** in the event form (#32).
- Search in the Calendar finds events across every calendar shown, offline, with the mail search's syntax (#33).
- Keep your own BigBlueButton, Jitsi or OpenTalk rooms in **File › Options › Online meetings**. **Add online meeting** puts a room's link into an event (#25).
- **Join meeting** opens the meeting link of an event you received (#25).

### Changed
- Changing **From** while writing swaps an unchanged signature for the new account's (#11).
- A new category gets the same IMAP keyword Thunderbird gives a tag of that name, so both programs share it (#28).
- An invitation that arrives before the account's server calendars are found waits, then goes to the server (#30).
- An accepted invitation shows as busy, not tentative (#32).
- On servers that send invitations themselves (SOGo, Stalwart), guests get one invitation, not two.
- Signature settings saved by 0.31 aren't read by 0.30, which then shows no signature.

### Fixed
- In Calendar, People and Notes, the message list's keys don't act on hidden messages (#26).
- Shift+click selects the rows as they appear, pinned messages included (#26).
- Searching the server for a category finds it (#28).
- A folder that can't keep keywords says so, instead of dropping the category silently (#28).
- A new event goes to the account's default calendar, and two syncs in a row send it once (#30).
- One event that SOGo refuses doesn't stop the whole calendar sync.

### Security
- A sender whose name matches someone you know, from an address that isn't theirs, is warned of in the reading pane and marked in the list (#29).

## 0.30.0 - 2026-10-30

*Sent folder and centred mail.*

### Added
- Paste files copied in any file manager (#10).
- Signatures written as HTML code (#11).
- Alt+numpad character codes on Windows (#23).

### Fixed
- Sent mail goes to the folder the server marks as Sent (`\Sent`, RFC 6154) (#19).
- Fixed-width HTML mail keeps its column width (#10).
- Exchange messages show their text before the attachments finish loading (#24).
- A signature's table keeps its columns, so a photo stays beside the name (#11).
- The Flatpak attaches files dropped or pasted from anywhere in the home folder.
- A saved web-page signature finds its pictures in a folder with an accent in its name.

## 0.29.0 - 2026-10-29

*Pictures and pasted files.*

Thanks to Remo Laubacher for #12–#16.

### Added
- Pictures in a message being written show at the size they are sent. Resize them by the corner handle or the right-click menu (#10).
- Drop files on the main window to start a message with them attached (#10).
- Paste files copied in a file manager to attach them. On Windows, use the right-click **Paste** (#10).
- Signatures with pictures, from a file or pasted: up to 10 pictures of up to 1 MB each (#11).
- A formatting bar in the signature editor (#11).
- A signature copied from Word or Outlook brings its logo when pasted (#11).
- Replies and forwards can open in a window of their own (**File › Options › Mail**) (#11).
- **View › Favorites** hides Favorites from the folder pane (#11).
- `winmail.dat` attachments (Outlook's Rich Text mail) open: their files, pictures and formatted text show like any other message's (#18).
- Meeting invitations go on the calendar as tentative when they arrive, here and on the CalDAV server. **File › Options** turns it off (#20).

### Changed
- Exporting to an existing `.pst` file adds to it and skips messages it already has (#18).
- With the Unread filter on, an opened message stays in the list until you pick another (#13).
- Replies and forwards carry the original message's pictures (#10).

### Fixed
- The search box's text sits centred (#12).
- Pictures in HTML mail show at the sizes the message sets (#10).
- Attachments with no name or extension get the extension their type has, so the system can open them (#11).
- Servers without a Sent folder, or with one named in another language, get a copy of sent mail (#19).
- Closing MailCraft while a message is still sending asks first.
- `mailcraft-cli send` waits for its own message and for its copy in Sent.
- `mailcraft-cli` says when the app has the same data open, instead of showing empty folders.
- Mail in Shift_JIS, GBK, Big5 and EUC-KR shows its text.
- A message without a date shows the time the server received it, not 1 January 1970.
- Attachments open and drag out where `$XDG_RUNTIME_DIR` is missing, as on WSL (#14).
- A signature's pictures get a new Content-ID in every message (#16).

## 0.28.0 - 2026-10-28

*Web calendars.*

Some fixes are ported from the sibling Craft apps, with their authors credited.

### Added
- **Subscribe to a calendar…** takes an iCal or `webcal://` link. The calendar shows read-only and refreshes by itself (#7).
- Right-click a subscribed calendar to refresh or remove it (#7).

### Changed
- People found in Exchange's directory show their full name, not their alias (#9).
- A contact saved without a name takes the name the directory gives (#9).

### Fixed
- Events in read-only calendars can't be deleted.
- A subscribed calendar refreshes after the clock is set back.
- On Windows, a pinned MailCraft keeps its icon after an update. A pin that already lost it needs pinning again once.
- On macOS, the open and save panels follow the interface language.
- On Linux, the deb and rpm packages recommend `libxkbcommon-x11`, which the window needs under X11 and XWayland.
- Release builds always include the fallback fonts for Arabic, Hebrew, Chinese, Japanese, Korean and Thai.

## 0.27.0 - 2026-10-27

*Mirrored right-to-left.*

### Added
- In Arabic and Hebrew the panes are mirrored: icons on the right, counts and times on the left, scroll bars on the left.
- A Hebrew or Arabic paragraph being written starts at the right edge.
- Arabic and Hebrew mail can be selected and copied with the pointer.
- Screen readers name every button, toggle, folder and message row.
- **File › Options › Accent colour** offers eight colours and a picker for any other (#8).
- A **Plain top bar** option draws the top bar in the panes' colours (#8).
- A User-Agent of your own for each Exchange account, for servers that let in only mail programs they know (#9).
- **Select Names** searches the Global Address List, and To and Cc suggest names from it (#9).
- Exchange Online accounts search their organisation's directory, after a one-time sign-in that allows it (#9).
- Exchange servers that accept only Kerberos sign in.
- Simplified Chinese in the browser. The page fetches the font only when it needs it.
- **File › Info › Security › Keep unlocked in this browser** keeps the certificates' password sealed in the browser.

### Changed
- Long names are cut to one line with "…" instead of wrapping.
- The ribbon's buttons sit on a card with an edge. Menus and dialogs have a firmer edge and a soft shadow (#8).
- In dark mode the top bar is a deep shade with white text (#8).

### Fixed
- Closing from the taskbar or Dock while minimized asks before a message being written is lost. On macOS, ⌘Q asks too.
- Latin words inside Hebrew or Arabic text read in the right order, and the caret and word deletion work there.
- The message editor no longer crashes on a cursor past the end of the text.
- A data file that OneDrive or an antivirus holds for a moment is written again instead of failing.
- The System theme follows a Linux or BSD desktop's dark or light setting.
- Ctrl+V pastes a picture.
- A picture in a message sits where it is in the text.
- Each ribbon tab keeps its own scroll place, and file dialogs open where the last one was left.
- A calendar the Exchange server refuses doesn't keep the address books from updating.
- The RPM installs on openSUSE.
- Hebrew and Korean draw in the browser.
- A JMAP account the server made with no sending identity can send.
- A user name with a line break or tab in it is refused, instead of never signing in.
- A sample mailbox from an older build no longer stays on "Loading folders…".

## 0.26.0 - 2026-10-25

*Classic ribbon.*

### Added
- **View › Classic ribbon** shows big icons with their names underneath, in named groups (#8).
- **File › Info › Account settings › Calendar server…** takes CalDAV and CardDAV addresses with their own user name and password (#7).

### Changed
- Importing a renewed certificate keeps the old one to read mail sent to it. The newer one signs and encrypts (#6).
- **File › Info › Security** lists older certificates with **Use for sending** and **Remove** (#6).
- Calendar discovery follows RFC 6764 fully, so calendars such as Posteo's are found (#7).
- Dark mode sets panes, borders and fields further apart, and light mode's faintest text is easier to read (#8).

### Fixed
- Encrypted mail for a certificate MailCraft doesn't have says so, instead of trying every key.
- Signed mail stays valid through servers that strip `X-Mailer`, such as Postfix.

### Security
- Removing an account removes its certificate keys and calendar password from the system keychain.
- Calendar servers over plain http are allowed only on this computer.

## 0.25.0 - 2026-10-25

*Updates that finish.*

### Added
- A bar says when a test build's update is ready: **Restart now** or **Later**. A system notification says so when MailCraft isn't in front.
- The status bar shows the update download's progress.
- Closing MailCraft asks whether to install a downloaded update.
- An interrupted update download resumes, in this run or the next.

### Changed
- On Windows, the bar and the close question say that Windows asks for an administrator.
- An AppImage in a folder you can't write to is left alone, and macOS finds Craft apps in `~/Applications` too. See [how test builds update](docs/updates.md).

## 0.24.0 - 2026-10-24

*S/MIME.*

### Security
- Import a `.p12` or `.pfx` certificate in **File › Info › Security**. Its private key stays in the system keychain (#6).
- Sign and encrypt outgoing mail, by default or per message (#6).
- Signed mail says who signed it and whether to trust it. If a check fails, it says which.
- Encrypted mail is decrypted in memory only, and shows its attachments, previews and invitations.
- Replies to encrypted mail are encrypted.
- The message list marks signed mail with a seal and encrypted mail with a padlock.
- EC certificates sign, encrypt and decrypt.
- Use keys on smart cards (PKCS #11), in the macOS Keychain or in the Windows certificate store, including keys that can't be exported.
- S/MIME works in the browser, with the `.p12` file unlocked by its password.
- The subject, sender and recipients are signed and encrypted too (RFC 9788). An encrypted message's subject reads `[...]` in transit.
- Decrypted mail loads nothing from the web, and only a message protected as a whole counts as signed or encrypted.
- An optional revocation check of the signer's certificate, in **File › Options › Safety**, off by default.

## 0.23.0 - 2026-10-24

*Mail that can't fool you.*

### Added
- `mailto:` links, and `.eml`, `.ics` and `.vcf` files, open in MailCraft. The installers offer it as the mail app.
- `is:awaiting` finds mail you sent 2 to 30 days ago that nobody answered. A Search Folder and a Search tab toggle offer it.
- Repeat rules such as "the last weekday" and "Friday the 13th".

### Changed
- An event keeps its time zone and repeats at the same local time across daylight saving.

### Fixed
- Answering an update to one occurrence changes that occurrence, not the whole series.
- An expired sign-in token renews itself before MailCraft asks you to sign in again.
- Mail that arrives just after a sync shows at once, not up to ten minutes later.
- A message the SMTP server refuses with a mention of "authenticated" can be sent again.
- Ctrl+Q marks a message as read without closing MailCraft.
- Files dropped from the desktop onto a message are attached.
- Search results from several folders say which folder each is in.
- The 32-bit Windows build opens its window.
- `--help` prints the options.

### Security
- Photo location is taken out of JPEG and PNG attachments when you send. **File › Options › Safety** can keep it.
- A red bar warns of a sender whose domain imitates one you deal with, or whose name shows a different address.
- **Check before sending** holds mail to a look-alike domain, or mail that shows eight or more unrelated people each other's addresses.
- Tracking pictures never load, and a message says how many trackers it carries.
- Links open without redirect wrappers and tracking tags. **File › Options › Safety** can open them as they are.
- HTML mail that hides 25 words or more says so and shows the hidden text.
- Invitation updates and cancellations apply only when they come from the organizer.
- A hardening review: MailCraft doesn't open attachments that run code, marks saved attachments as downloaded on Windows, cleans unsafe file names and keeps message pictures off your own network.

## 0.22.0 - 2026-10-22

*Everyday tools.*

### Added
- Event reminders, from None to 2 weeks, with a Reminders window (Dismiss, Snooze, Open Item) and a desktop notification.
- **Block sender**, **Never block sender** and **Never block sender's domain**, with both lists in **File › Options**.
- **Clean up conversation** and **Clean up folder** move messages that a later reply quotes in full to Deleted Items. Undo brings them back.
- Search Folders: saved searches in the folder pane.
- `larger:` and `smaller:` in search, and several addresses in `from:` and `to:`.
- Quick Steps, from the ribbon or Ctrl+Shift+1 to 9.
- The Work Week view.
- **Insert date & time** and **Word count** while writing.
- The search box's scope menu (Current Folder, Subfolders, Current Mailbox, All Mailboxes), recent searches and Advanced search.
- Write several messages at once, each in its own window.
- Hovers, selections and panes move smoothly. **Play animations** in **File › Options** turns this off.
- Test builds update themselves: they download the next test build, check it and install it on close. Signed releases don't.

### Changed
- Searching the server goes newest first, shows results as they come and stops when you clear the box (#4).
- The ribbon is one height on every tab, and drops labels from its end when the window is narrow.

### Fixed
- **Show more** works on servers with QRESYNC, such as Dovecot (#4).
- Settings are saved every few seconds, so a crash doesn't lose them.
- Closing MailCraft with messages being written asks to save them.
- Changes made with `mailcraft-cli run` reach the server at the next `sync`.
- The CLI doesn't crash when its output is closed.
- Ctrl+Shift+digit shortcuts work with Shift and AZERTY keyboards.
- Notifications from a portable copy show MailCraft's name when an installed copy is on the computer.

## 0.21.0 - 2026-10-21

*One MailCraft at a time.*

### Added
- Starting MailCraft again brings the running copy to the front instead of opening a second window on the same data. A different data folder runs its own copy.
- **Show more** at the end of a folder's list brings in older mail beyond what is kept on this computer (#4).
- **Search the server** at the end of a search finds mail that isn't downloaded, for IMAP, Exchange, Microsoft 365 and JMAP accounts, and in the browser (#4).

### Changed
- Shared mailboxes are listed as mailboxes of their own, in the folder pane and the calendar. Drag them, or use **Move up** and **Move down**, as with accounts (#1).
- Exchange invitations show their notes as the invitation does, with each link under its words and long addresses shortened. **Edit notes** opens the text box (#1).
- Every dialog fits inside the window and scrolls when it has more (#1).
- **Online only** explains what is sent straight away and what stays on the server (#4).
- Closing with unsent mail or unsaved changes on an online-only account asks first (#4).
- A portable copy asks for each account's password once, when MailCraft starts (#4).
- **File › Options** says where the account list and settings are kept (#4).
- In a narrow reading pane, the date moves under the sender and the header's buttons wrap.
- An account shows as online once its mail is synced. Calendars and contacts follow.
- Connecting tries IPv6 and IPv4 in turn, so a missing route doesn't hold up the account.

### Fixed
- JMAP folders keep as much mail as you chose, not just one request's worth.
- Flag changes, moves and deletes made during a sync show at once and survive quitting.
- Exchange Online mail fetched in batches isn't downloaded again on the next sync, and server search results stay.
- Moving one message window no longer pulls the others to the same place.
- Exchange appointments that share an ID are no longer merged into one.
- An Exchange birthday saved without a year shows as a day and month.
- Hidden Exchange folders stay hidden.

### Security
- What you type into **Search the server** can't change the query sent to the server.

## 0.20.0 - 2026-10-20

*A window on every Windows PC.*

### Added
- **Online only**, per account: none of its mail is written to this computer, and a message downloads when you open it (#4).
- Portable mode: a `portable.txt` or `MailCraft.portable` file beside the app keeps all settings and data in a `MailCraftData` folder there, and nothing in the registry (#4).
- With several accounts, the calendar lists each account's calendars under its address, in its colour and with the name the server gives them (#1).
- A shared mailbox's calendar shows with the mailbox (#1).
- **Join meeting** opens a meeting's Teams, Zoom, Meet or Webex link, and the links in its notes are listed to open (#1).
- **Check for updates** in **File › About** finds the newest build and offers its installer. Nothing installs by itself.

### Fixed
- The window opens on Windows PCs without a graphics card. MailCraft uses DirectX 12, picks a real GPU first and falls back to Windows' software renderer (WARP).
- A window that can't open shows a message with the reason and where the log is.
- A Microsoft 365 sign-in is kept in Windows Credential Manager, however long its token (#5).
- A meeting shown in two calendars opens (#1).
- A window saved maximized opens once, maximized, without flickering.
- Windows return to the screen when their monitor is gone, and shrink to fit a smaller screen.
- Moving a window to a monitor with another scale, and typing with an input method (Korean, for example), work as expected.
- On Linux, MailCraft draws on the desktop's GPU, opens through XWayland when it can so attachments drag in and out, and never freezes on a hung clipboard.
- Intel Macs and graphics cards with lower limits start normally.
- Odd command-line arguments, a broken error stream and quitting on macOS no longer crash the app.
- MailCraft is sharp on high-DPI Windows monitors.
- The Windows installer says MailCraft needs Windows 10 or later.

### Security
- Files handed to other apps (an opened attachment, video frames) go in a folder of your own, not a shared temporary folder.

## 0.19.0 - 2026-10-20

*Shared mailboxes of their own, and SMTP's own sign-in.*

### Added
- The outgoing server can have its own user name and password, kept in the system keychain (#3).
- A shared mailbox's menu has **Send / Receive**, **New folder**, **Remove** and **Add shared mailbox** (#1).

### Changed
- A shared mailbox appears after the account's folders as a mailbox of its own, with its Inbox, Drafts and Sent Items in their usual places (#1).
- Exchange's special folders keep the names the server gives them, such as "Postvak IN" (#1).
- The conversation above a message shows only while **View › Conversations** is on (#1).

## 0.18.0 - 2026-10-19

*Shared mailboxes and the contact card.*

### Added
- Exchange shared mailboxes. Those Autodiscover names open by themselves, and you can add others in **File › Info › Account settings › Shared mailboxes** (#1).
- A contact card: click a name in a message's header to send mail, add or edit the contact, or copy the address (#1).

### Changed
- Removing an account keeps its data file on disk. The **Remove** dialog names the file, and adding the address again starts a new one.

### Fixed
- Enter submits the password, shared calendar and shared mailbox dialogs.

## 0.17.0 - 2026-10-19

*Copy and paste, and public folder contacts.*

### Fixed
- Copy and paste work in every box, including formatted signatures pasted from Word (#1).
- An organisation's shared address books and calendars in Exchange public folders show (#1).

## 0.16.0 - 2026-10-19

*Contacts as Outlook keeps them.*

### Added
- Contacts keep each phone number's kind, separate business, home and other addresses, and a birthday, across vCard, Exchange, Microsoft 365 and `.pst` files (#1).
- The contact form has three email fields, a field per number and one address at a time (#1).
- People lists each account's address books and the shared ones. Click one to show it alone (#1).
- Signatures keep the font sizes and typefaces of pasted text (#1).
- A log file, `mailcraft.log`, in the data folder. It never holds message text or passwords.
- Export and import rules from **Open & Export** and the **Rules** dialog.
- The **Rules** dialog shows one rule per line, with a find box and **Run all**.
- Select several attachments with Ctrl+A or Ctrl+click and save them together.

### Changed
- Sending and automatic replies use a second connection, so they never wait behind a sync (#1).
- Backspace after a recipient removes the whole address.
- Address suggestions are as wide as the longest one, and a click anywhere on a row picks it.
- **File › Options** is laid out as cards of settings with switches.
- **Export** has one list of accounts and one **Export…** button. The file is named after the account's address.
- **Print** asks where to save the PDF, then opens it.
- New mail no longer keeps the Windows taskbar button highlighted.
- Large `.pst` files import and export much faster, use less memory and take less disk space.
- Big folders stay quick to move, delete and mark read in, and repeated searches of a large mailbox are fast.

### Fixed
- Another person's Exchange calendar is editable when its events allow it (#1).
- Public folders on Exchange 2013 and later list and sync their mail. A server that won't list them says why (#1).
- French text never reads "de Anna" (#1).
- One bad message no longer stops the rest of a folder downloading on Exchange and Microsoft 365.
- Replied and Forwarded marks are set when the reply is delivered, not when it is queued.
- A search like `from: anna` (with a space) works.
- Deleting a contact asks first.
- vCard 2.1 values in quoted-printable show decoded.
- On Gmail, permanently deleting a message in a label folder removes it.
- The To and Cc of a reply end with `; `, so typing adds a new address.
- Clicking an address suggestion keeps the cursor in the box.
- Ctrl+A in a message's text selects only that text.

## 0.15.0 - 2026-10-18

*What testers asked for, again.*

### Added
- Text pasted from Outlook, Word or a web page keeps its bold, italics, colours and links (#1).
- The signature editor is a full message editor. Signatures keep their formatting in new messages, replies and **Insert signature** (#1).

### Changed
- Side by side shows each calendar in its own pane, under a heading in its colour with × to hide it. Clicking in a pane adds the event to that calendar (#1).
- **Select Names** opens with the address book you chose under "Always open with this address book" (#1).

### Fixed
- Another person's Exchange calendar opens editable when you are its editor (#1).
- Public folder contacts and calendars on Exchange 2013 and later can be read. One that still can't says why (#1).
- Long names and addresses in **Select Names** end with "…" instead of overflowing (#1).

## 0.14.0 - 2026-10-17

*What testers asked for.*

### Added
- Choose how much mail each folder keeps: the newest 1,000, 5,000, 20,000 or all, with 40 to 1,000 downloaded ahead (#1).
- Choose when mail is marked read: when shown, when you move to another message, or only when opened in its own window (#1).
- **Insert signature** and **Signatures…** on the **Message** ribbon (#1).
- The search box searches People and Notes when you are there (#1).
- Calendar events show in their category's colour. Categories sync with Exchange, Microsoft 365 and CalDAV (#1).
- Tick calendars to show or hide them, view them side by side in Day and Week, and see up to six months in the side pane (#1).
- People's List view lets you choose columns and sort by any of them (#1).
- An organisation's shared contacts and calendars in Exchange public folders, read-only (#1).
- Exchange automatic replies can send a different reply outside the organisation (#1).
- Notes arrange by title, colour or last change (#1).
- **Open folder** opens it in the file manager (#1).

### Fixed
- A Hotmail account added with a password switches to **Sign in with Microsoft** from the status bar and keeps its mail (#1).
- "User is authenticated but not connected" says what to do. **Use Microsoft Graph** moves the account off IMAP (#1).
- Automatic replies on an account that can't connect no longer leave it at "Connecting…" (#1).
- Generated HTML mail keeps its pictures, style sheet colours, headings, column widths and stripes (#2).
- Typing in search stays quick on a big mailbox (#1).
- Exchange folders sync past the first 1,000 messages (#1).

## 0.13.0 - 2026-10-17

*The open gaps, again.*

### Added
- Outlook.com, Hotmail and Live accounts sign in with Microsoft in test builds.
- Edit another person's calendar when its owner made you an editor. Calendars you can't edit say "read-only".
- HTML mail shows background pictures behind tables, cells and boxes, held back like other web pictures.
- HTML boxes placed with `position: absolute` sit over the box that holds them.
- Importing a `.pst` file brings in its notes, with their colours and times.
- Right-click Arabic or Hebrew text to copy the line, or the whole message.
- Move accounts up and down from their right-click menu, or drag them.
- A POP account can start from a `.mailcraft` file.
- **File › Open a data file** opens a `.mailcraft` file as a mailbox of its own, without changing the file.

### Changed
- MailCraft opens on the first account's Inbox. All Inboxes stays in Favorites.
- The status bar sums up all accounts ("All folders are up to date", "2 accounts disconnected"). Hover to see each account.
- The folder pane remembers which of Favorites, accounts and folders you collapsed.

### Fixed
- Text in HTML mail takes its cell's or table's colour, so white text on a dark band stays white.

## 0.12.0 - 2026-10-17

*Microsoft sign-in that works.*

### Changed
- Accounts that sign in through the browser say **Sign in again**, not **Password needed**, and the link opens the sign-in.
- An account the server refuses stops with the reason until the next **Send / Receive**.
- Each Microsoft sign-in asks for the permissions it needs. An SMTP refusal says whether the sign-in covered sending.

### Fixed
- On Windows, **Sign in with Microsoft** opens the sign-in page, and links in mail open.
- Sent Items shows the sent copy a few seconds after sending on Exchange and Microsoft 365.
- Small dialogs open at their own size, with their buttons in place.
- Opening People no longer widens the folder pane everywhere.

## 0.11.0 - 2026-10-17

*Notes, previews and Exchange beyond the mailbox.*

### Added
- Click an attachment to preview it in the reading pane: pictures, PDF pages, text, attached mail, and Word, Excel and PowerPoint files (#1).
- Notes (Ctrl+5): coloured sticky notes, kept in an Exchange mailbox or on this computer (#1).
- People in three layouts: a list with an a–z index, business cards and a phone list (#1).
- Open another person's Exchange calendar by address, read-only (#1).
- Public folders on on-premises Exchange (#1).
- A Dutch interface.

### Changed
- Adding an Outlook.com or Hotmail account says it needs Microsoft sign-in instead of asking for a password again and again (#1).

### Fixed
- The list's filter tabs no longer run into **By Date** in long-worded languages (#1).
- The status bar no longer counts mail while People or Calendar is open (#1).

## 0.10.0 - 2026-10-16

*Windows, folders and rules as Outlook keeps them.*

### Added
- The main window reopens where it was and at its size, maximized if it was. Message and compose windows open where the last one was.
- Run a new rule at once on the mail already in the Inbox, or use **Run now** in the rules list.
- Attachments as small chips with a thumbnail, name and size. Double-click opens one; ▾ or right-click offers **Preview**, **Open**, **Save As** and **Save All Attachments**.
- Notifications for new mail that rules filed into folders.
- A **Search** tab while searching: where to look, **From**, **Sent To**, **Subject**, **Has Attachments**, **Unread**, **Categorized**, **Flagged**, **Important** and **Close Search**.
- **Follow Up**: flag for today, tomorrow, this week, next week or no date, **Mark complete** and **Clear flag**. The reading pane shows when it's due, in red once overdue.
- The reading pane shows when mail came with high or low importance.
- **Delay delivery** holds a message in the Outbox until its time, while MailCraft is running.
- **Replies to** sets a Reply-To address while writing.
- **Quick print**, **Ignore** and **Find related** on a message; **Reply with meeting** and **Forward as attachment** under the reading pane's **⋯**.
- **Delete all…** and **Properties…** on a folder; **Open file location** and **Account settings…** on an account.
- Rows, buttons, tabs, calendar events and colour swatches light up under the pointer.

### Changed
- **New folder** in the account menu starts in the folder that is open.

### Fixed
- A folder made in the Inbox shows under the Inbox.
- **Open** on an attachment opens it, and on Windows apps such as Acrobat accept the file.
- A message window's attachments act on its own message.
- Japanese, Korean and Chinese show in the language menu and in mail whatever the interface language.
- "Pin", "Unpin" and "Always move to Focused/Other" are translated.

## 0.9.0 - 2026-10-15

*Outlook's everyday commands.*

### Added
- Choose how long POP mail stays on the server: kept, removed after a number of days (14 for new accounts), or removed once deleted from Deleted Items.
- **View › Arrange by** (date, sender, recipient, subject, size, flag, attachments) and **Reverse sort**, with headings.
- A **Send / Receive** tab with **Send all** and **Work offline**, which is kept across starts.
- Undo (Ctrl+Z) for moves, deletes, flags and categories.
- **Filter** by categorized, important, or to or Cc me.
- **Ignore** a conversation, under **Delete**.
- **New items** for an event or a contact.
- A folder pane that minimizes.
- **File › Save As**, **Save Attachments**, **Print** and **Exit**.
- High and Low importance and read receipts when writing. The list shows incoming mail's importance.

### Fixed
- A draft that can't be saved while offline is kept and saved when the account connects.
- Grouped list headings are spaced as headings, not messages.
- The ribbon keeps its last buttons in a narrow window.

## 0.8.0 - 2026-10-15

*POP and Outlook's own data files.*

### Added
- POP accounts (RFC 1939, over SSL/TLS or STARTTLS). New mail downloads once into folders on this computer and leaves a copy on the server unless you choose otherwise.
- **Use an existing data file**: a new POP account can start from an old `.pst` file.
- Each account keeps its mail in one data file (`.mailcraft`) in **Documents\MailCraft Files**. An opened `.pst` file gets one too.
- **File › Options › Data files** shows the data files' folder and moves it.
- Each account's mailbox settings show its data file and save a copy as a `.pst` file.

### Changed
- Mail kept by earlier versions moves into the data files by itself.

### Fixed
- A `.pst` file that Outlook has open says so.
- Opening an `.ost` file (Outlook's offline copy of a server account) explains what it is.
- Importing a `.pst` file skips the RSS Feeds folder and an empty Outbox.

## 0.7.0 - 2026-10-15

*The open gaps closed.*

### Added
- HTML mail laid out with CSS (flexbox, grids, inline-block, floats) keeps its columns.
- On-premises Exchange calendars and contacts, both ways, through Exchange Web Services (EWS).
- Autodiscover finds the Exchange server from the email address.
- In Arabic and Hebrew the window mirrors, with folders on the right and the reading pane on the left.
- Right-to-left paragraphs line up on the right while you write.
- Importing a `.pst` file brings tasks with a due date into the calendar.
- Exporting to `.pst` also writes the calendar and contacts beside it as `.ics` and `.vcf` files.

## 0.6.0 - 2026-10-15

*Outlook's reach.*

### Added
- New mail can open in a window of its own, and replies pop out.
- A tall **Send** button beside **From**, **To** and **Cc**. **To** and **Cc** open the address book (**Select Names**).
- Formatting from the **Message** ribbon or keyboard shortcuts: font size, bold, italic, underline, strikethrough, colours, lists, alignment, indent, links, pictures and undo.
- Replies keep the original message under a rule, with its own formatting.
- "Want to save your changes?" when closing an unsaved message.
- Exchange Online calendars and contacts, both ways, through Microsoft Graph.
- On-premises Exchange accounts through Exchange Web Services (EWS), signed in with NTLMv2 (Windows sign-in) or Basic: folders, sync, drafts, sending and automatic replies.
- Importing a `.pst` file brings in contacts and calendar items, recurrences included.
- Export any account's mail to a new `.pst` file.
- Newsletters laid out with tables keep their columns, widths, coloured cells and centring.
- Arabic and Hebrew: right-to-left text in mail and the interface reads in order, joined and aligned right, with a fallback font when needed.
- In the browser: push, and a cache kept between visits.
- Video previews without ffmpeg, from the system's own thumbnailer.
- Drag attachments out on Linux and the BSDs under X11.

## 0.5.0 - 2026-10-15

*Beyond mail.*

### Added
- Open a message in its own window with a double-click or **Open in new window**.
- The **File** page: account information, server settings, automatic replies, space used, emptying Deleted Items and Junk, rules, **Options** and **About**.
- A calendar with day, week and month views, recurring events and time zones, synced with CalDAV.
- Contacts, synced with CardDAV.
- Meeting invitations by mail: accept, tentative, decline, and invite guests.
- **File › Open & Export** opens a `.pst` file as a mailbox on this computer.
- Exchange Online accounts through Microsoft Graph: folders, sync, drafts, sending and automatic replies.
- A web build: the same window in the browser for JMAP accounts, with a `?sample` mailbox.

## 0.4.0 - 2026-10-15

*Media and Craft integration.*

### Added
- Attachment previews: text, attached mail, a PDF's first page and video frames (through ffmpeg).
- Open an attachment in the Craft app for its file type, or **Save all**.
- Drag attachments out to other apps on Windows and macOS.
- **Print** (through a PDF), **Save as PDF** and **Save as `.eml`**.
- Ten interface languages besides English: Spanish, French, German, Brazilian Portuguese, Italian, Russian, Japanese, Korean, and Simplified and Traditional Chinese. MailCraft follows the system or your choice in **Options**.
- JMAP accounts (RFC 8620/8621), with push.
- HTML mail keeps its colours and tables, adjusted for contrast.

## 0.3.0 - 2026-10-15

*Modern sign-in.*

### Added
- Sign in to Gmail and Microsoft 365 through the browser (OAuth 2.0 with PKCE), for IMAP and SMTP.
- Account settings found from the email domain (autoconfig, the Mozilla ISPDB, MX and SRV records).
- Faster folder opening on servers with QRESYNC, which sends deletions and flag changes as the folder opens.

## 0.2.0 - 2026-10-15

*Daily driver.*

### Added
- Create, rename, move and delete folders, and choose your favourites.
- An Outbox: mail that can't go out waits and sends on reconnect. A server's refusal stays with its error.
- Recipient suggestions from mail you have seen.
- Desktop notifications for new mail, and the unread count in the window title.
- Colour categories, pinning, snooze, inbox rules and Focused/Other.
- HTML mail shown formatted. Pictures from the web load only when you ask, remembered per sender.
- Rich-text writing with inline pictures, sent as HTML with a plain-text copy.

## 0.1.0 - 2026-10-15

*Read and send.*

### Added
- IMAP and SMTP accounts, with passwords in the system keychain.
- A unified inbox.
- A local cache that fetches only what changed, gets new mail as it arrives, and sends offline changes when you reconnect.
- A message list grouped by date, with conversations, filters, multi-select and drag to a folder.
- A reading pane on the right, at the bottom or off, with the conversation and picture previews.
- Reply, Reply all and Forward, with quoting and signatures.
- Drafts.
- Delete, archive, junk, move, flag and mark read.
- Offline search, with field operators such as `from:`.
- Dark mode.
- A command-line client.
- A sample mailbox.
- Packages for Windows, macOS and Linux.
