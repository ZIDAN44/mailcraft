//! Dialogs: each kind made with what it needs (a new event, a folder's properties, a rule from a
//! sender…), and what kind it is (an alert, over a message being written, closed by a click
//! beside it).

use super::*;

impl Dialog {
    pub fn add_account() -> Dialog {
        Dialog::AddAccount(Box::default())
    }

    /// The address book for the message being written; a double-click adds to `field`.
    pub fn select_names(c: &mailcraft_engine::Compose, field: Recipients) -> Dialog {
        Dialog::SelectNames(Box::new(NamesForm {
            target: field,
            to: c.to.clone(),
            cc: c.cc.clone(),
            bcc: c.bcc.clone(),
            stale: true,
            ..Default::default()
        }))
    }

    /// The address book for calendars (issue #140): people whose calendars open (`what` typed so
    /// far), or a new calendar group of them.
    pub fn names_for(purpose: NamesFor, what: &str) -> Dialog {
        Dialog::SelectNames(Box::new(NamesForm { purpose, to: what.trim().to_string(), stale: true, ..Default::default() }))
    }

    /// Tie it to what's at hand as it opens, where it's about that: the messages selected, the
    /// account on screen. Its answer is done to those, whatever is selected or shown by then
    /// (GHSA-j6hp-9m89-5m2c, found in the twenty-eighth review: an AI agent's command selected
    /// other messages behind Delete permanently, and those were deleted).
    pub(crate) fn opened_on(&mut self, s: &Session) {
        match self {
            Dialog::MoveTo { keys: keys @ None, window, .. } => {
                *window = s.window_acted_on().is_some();
                *keys = Some(if *window { s.window_acted_on().cloned().into_iter().collect() } else { s.still_listed(&s.selection) });
            }
            Dialog::NewTaskList { account: account @ None, .. } => *account = s.new_task_list_account(),
            Dialog::SubscribeCalendar { account: account @ None, .. } => *account = s.current_account().map(|a| a.config.id.clone()),
            Dialog::AddAccount(f) => f.take_preset(s),
            _ => {}
        }
    }

    /// The messages it was opened on, for a dialog about some in the list.
    fn messages(&mut self) -> Option<&mut Vec<MessageKey>> {
        match self {
            Dialog::ConfirmDelete { keys, one: None, .. } | Dialog::MoveTo { keys: Some(keys), .. } => Some(keys),
            Dialog::Snooze(f) => Some(&mut f.keys),
            Dialog::FollowUp(f) => f.target.messages(),
            _ => None,
        }
        .filter(|keys| !keys.is_empty())
    }

    /// The messages it's about by the keys they have now, where those changed (found in
    /// GHSA-j6hp-9m89-5m2c's twenty-ninth review: the dialog closed, or left that one out).
    /// Whether some are still there, or it isn't about any.
    pub(crate) fn follows(&mut self, moved: &std::collections::HashMap<MessageKey, Option<MessageKey>>) -> bool {
        let now = |k: &MessageKey| moved.get(k).cloned().unwrap_or_else(|| Some(k.clone()));
        match self {
            Dialog::ConfirmDelete { one: Some(key), .. } => return now(key).map(|k| *key = k).is_some(),
            // The invitation it was opened on: gone, the meeting is the calendar's.
            Dialog::PassMeeting(f) => f.message = f.message.as_ref().and_then(now),
            Dialog::Propose(f) => f.message = f.message.as_ref().and_then(now),
            Dialog::FollowUp(f) => {
                if let crate::pim_dialogs::follow_up::FollowUpTarget::Todo(key) = &mut f.target {
                    return MessageKey::from_id(key).is_none_or(|k| now(&k).map(|k| *key = k.to_id()).is_some());
                }
            }
            _ => {}
        }
        let Some(keys) = self.messages() else { return true };
        *keys = keys.iter().filter_map(now).collect();
        !keys.is_empty()
    }

    /// Whether it was opened on the message of a window of its own, wherever the list is.
    pub(crate) fn on_a_window(&self) -> bool {
        matches!(self, Dialog::ConfirmDelete { window: true, .. } | Dialog::MoveTo { window: true, .. })
    }

    /// Drop the messages it was opened on that aren't in the list any more. Whether some still
    /// are, or it isn't about any.
    pub(crate) fn keeps_to_listed(&mut self, s: &mut Session) -> bool {
        // A message's own window's: there while its folder has it, listed or not, and in memory
        // or not (found in GHSA-j6hp-9m89-5m2c's thirtieth review: let go of, its dialog closed).
        match self {
            Dialog::ConfirmDelete { window: true, one: Some(key), .. } => return !s.gone_from_folder(key),
            Dialog::MoveTo { window: true, keys: Some(keys), .. } => return keys.iter().any(|k| !s.gone_from_folder(k)),
            _ => {}
        }
        let Some(keys) = self.messages() else { return true };
        let still = s.still_listed(keys);
        if still.is_empty() {
            return false;
        }
        *keys = still;
        // What it says of them, of those still there.
        match self {
            Dialog::ConfirmDelete { count, keys, .. } => *count = s.with_conversations(keys).len(),
            Dialog::Snooze(f) => f.subject = crate::pim_dialogs::subject_of(s, &f.keys),
            Dialog::FollowUp(f) => f.name_messages(s),
            _ => {}
        }
        true
    }

    /// A question that must be answered before going on, or a warning: read as an alert.
    pub fn is_alert(&self) -> bool {
        self.about_closing()
            || matches!(
                self,
                Dialog::ConfirmDelete { .. }
                    | Dialog::ConfirmDeleteContact { .. }
                    | Dialog::ConfirmEmpty { .. }
                    | Dialog::DeleteFolder { .. }
                    | Dialog::RemoveAccount { .. }
                    | Dialog::RemoveFeeds { .. }
                    | Dialog::StopImport { .. }
                    | Dialog::MailboxClosed { .. }
                    | Dialog::TrustCertificate { .. }
                    | Dialog::EmptySubject
                    | Dialog::CtrlEnter { .. }
                    | Dialog::SaveChanges
                    | Dialog::SendCheck(_)
            )
    }

    /// One only to look at, put away by a click beside it as well; any other keeps what's in it
    /// until Escape or one of its buttons.
    pub fn closes_on_a_click_beside(&self) -> bool {
        matches!(self, Dialog::Preview { .. } | Dialog::Person(_) | Dialog::Keys(_))
    }

    /// A question asked as MailCraft closes.
    pub fn about_closing(&self) -> bool {
        matches!(
            self,
            Dialog::SaveOnClose(_)
                | Dialog::LostOnClose { .. }
                | Dialog::UpdateOnClose(_)
                | Dialog::ImportOnClose { .. }
                | Dialog::CompactOnClose { .. }
                | Dialog::Compacting { closing: true, .. }
        )
    }

    /// Dialogs that belong to the message being written (shown in its window when it has one).
    pub fn for_compose(&self) -> bool {
        // The address book for a meeting's guests (issue #253) is the meeting form's, which isn't
        // a message's: it shows, and gives the form back, where the form was. One for calendars
        // is no message's either.
        matches!(self, Dialog::SelectNames(f) if f.purpose == NamesFor::Message)
            || matches!(
                self,
                Dialog::CheckNames(_)
                    | Dialog::SaveChanges
                    | Dialog::EmptySubject
                    | Dialog::CtrlEnter { .. }
                    | Dialog::SendCheck(_)
                    | Dialog::WordCount(..)
            )
            || matches!(self, Dialog::Signature(f) if f.insert)
            || matches!(self, Dialog::Templates(_))
            || matches!(self, Dialog::FollowUp(f) if f.target == crate::pim_dialogs::follow_up::FollowUpTarget::Compose)
    }

    /// A question whether to send or close the message being written, as it is: answered, it's
    /// done to what's in it.
    pub fn asks_about_the_message(&self) -> bool {
        matches!(self, Dialog::SaveChanges | Dialog::EmptySubject | Dialog::CtrlEnter { .. } | Dialog::SendCheck(_))
    }

    /// The add-account dialog with the address filled in (servers guessed from it).
    pub fn add_account_with(email: &str, advanced: bool) -> Dialog {
        let mut f = AccountForm { email: email.trim().to_string(), advanced, ..Default::default() };
        if !f.email.is_empty() {
            f.guess();
        }
        Dialog::AddAccount(Box::new(f))
    }

    /// A CalDAV and CardDAV server beside the accounts there are (issue #558), the user's address
    /// and name filled in.
    pub fn add_address_book(s: &Session) -> Dialog {
        let me = s.current_account().map(|a| &a.config);
        let (email, name) = me.map(|c| (c.email.clone(), c.name.clone())).unwrap_or_default();
        Dialog::AddAccount(Box::new(AccountForm { email, name, calendar_only: true, ..Default::default() }))
    }

    /// An item opened (an event, a task, a contact, a person) rather than a question: shown in a
    /// window of its own where there are windows (issue #370), as a message opened is. Its kind,
    /// under which the window's place is kept for the next one of that kind.
    pub fn window_kind(&self) -> Option<&'static str> {
        match self {
            Dialog::Event(_) => Some("event"),
            Dialog::Task(_) => Some("task"),
            Dialog::Contact(_) => Some("contact"),
            Dialog::Person(_) => Some("person"),
            _ => None,
        }
    }

    /// Whether `other` is the same item as this one ([`Dialog::window_kind`]): the same event,
    /// task or contact, as saved; a person by their address. A new one is never another's.
    pub fn same_item(&self, other: &Dialog) -> bool {
        let same = |a: &Option<String>, b: &Option<String>| a.is_some() && a == b;
        match (self, other) {
            (Dialog::Event(a), Dialog::Event(b)) => same(&a.uid, &b.uid),
            (Dialog::Task(a), Dialog::Task(b)) => same(&a.uid, &b.uid),
            (Dialog::Contact(a), Dialog::Contact(b)) => same(&a.uid, &b.uid),
            (Dialog::Person(a), Dialog::Person(b)) => a.all.email.eq_ignore_ascii_case(&b.all.email),
            _ => false,
        }
    }

    /// The title of an item's window of its own ([`Dialog::window_kind`]): its name and what it
    /// is, or the form's heading while it has none.
    pub fn window_title(&self) -> String {
        let named = |name: &str, with: fn(&str) -> String, heading: &str| {
            let name = name.trim();
            if name.is_empty() { tl!(heading).to_string() } else { with(name) }
        };
        match self {
            Dialog::Event(f) => named(&f.summary, |n| tf!("{name} – Event", name = n), if f.uid.is_some() { "Event" } else { "New event" }),
            Dialog::Task(f) => named(&f.title, |n| tf!("{name} – Task", name = n), if f.uid.is_some() { "Task" } else { "New task" }),
            Dialog::Contact(f) => named(&f.name, |n| tf!("{name} – Contact", name = n), if f.uid.is_some() { "Edit contact" } else { "New contact" }),
            Dialog::Person(f) => {
                if f.all.name.trim().is_empty() {
                    f.all.email.clone()
                } else {
                    f.all.name.trim().to_string()
                }
            }
            _ => String::new(),
        }
    }

    pub fn move_to() -> Dialog {
        Dialog::MoveTo { keys: None, filter: String::new(), copy: false, window: false, chosen: None }
    }

    pub fn copy_to() -> Dialog {
        Dialog::MoveTo { keys: None, filter: String::new(), copy: true, window: false, chosen: None }
    }

    /// A new event (at a time, or the next hour).
    pub fn new_event(s: &Session, at: Option<i64>) -> Dialog {
        Dialog::Event(Box::new(crate::pim_dialogs::EventForm::new(s, at)))
    }

    /// A meeting about a message, as Outlook's Reply with Meeting: its subject, its sender and
    /// the others it went to as guests (not the user), and its text as the description.
    pub fn meeting_from(s: &Session, p: &mailcraft_engine::mime::Parsed) -> Dialog {
        let mut f = crate::pim_dialogs::EventForm::new(s, None);
        f.summary = p.subject.clone();
        let mine = |e: &str| s.accounts.iter().any(|a| a.config.email.eq_ignore_ascii_case(e.trim()));
        let mut guests: Vec<mailcraft_engine::model::EmailAddress> = Vec::new();
        for a in std::iter::once(&p.from).chain(&p.to).chain(&p.cc) {
            if !a.email.trim().is_empty() && !mine(&a.email) && !guests.iter().any(|g| g.email.eq_ignore_ascii_case(&a.email)) {
                guests.push(a.clone());
            }
        }
        f.guests = mailcraft_engine::model::addr::format_field(&guests);
        f.description = p.text.chars().take(4000).collect();
        Dialog::Event(Box::new(f))
    }

    /// An event from a message, inviting no one (issue #297: Reply with meeting invites the people
    /// on it): its subject the event's, its text the notes, as Outlook's message made into an
    /// appointment.
    pub fn event_from(s: &Session, p: &mailcraft_engine::mime::Parsed) -> Dialog {
        let mut f = crate::pim_dialogs::EventForm::new(s, None);
        f.summary = p.subject.clone();
        f.description = p.text.chars().take(4000).collect();
        Dialog::Event(Box::new(f))
    }

    /// A task from a message (issue #297): its subject the task's title, its text the notes, due
    /// on the day its follow-up flag is due, when it has one.
    pub fn task_from(s: &Session, p: &mailcraft_engine::mime::Parsed, m: Option<&mailcraft_engine::model::Summary>) -> Dialog {
        let due = m.and_then(|m| s.follow_up_due(m)).map(|day| day.saturating_mul(86_400));
        let mut d = Dialog::new_task(s, due);
        if let Dialog::Task(f) = &mut d {
            f.title = p.subject.clone();
            f.notes = p.text.chars().take(4000).collect();
            // Linked to the message (issue #325), where the task list keeps the link.
            f.message = m.map(|m| m.message_id.clone()).unwrap_or_default();
        }
        d
    }

    /// A folder's Properties, from what this computer keeps of it.
    pub fn folder_properties(s: &Session, f: &mailcraft_engine::model::Folder) -> Dialog {
        let kept = s.store.as_ref().and_then(|st| st.load_folder(&f.account, &f.path).ok()).unwrap_or_default();
        let total = if kept.messages.is_empty() { f.total as usize } else { kept.messages.len() };
        let unread = if kept.messages.is_empty() { f.unread as usize } else { kept.messages.iter().filter(|m| !m.flags.seen).count() };
        let email = s.account(&f.account).map(|a| crate::feeds::heading(a).unwrap_or_else(|| a.config.email.clone())).unwrap_or_default();
        Dialog::FolderProperties {
            name: crate::i18n::folder(f),
            location: {
                let decoded = mailcraft_engine::model::utf7::decode(&f.path);
                match f.delimiter {
                    Some(d) => decoded.split(d).collect::<Vec<_>>().join(" › "),
                    None => decoded,
                }
            },
            account: email,
            total,
            unread,
            size: kept.messages.iter().map(|m| u64::from(m.size)).sum(),
            count: super::FolderCount::of(s, f),
            archive: FolderArchiveForm::new(s, &f.account, &f.path, &s.prefs.auto_archive.rule.path).map(Box::new),
        }
    }

    /// An event, opened at one of its occurrences: a series as a whole.
    pub fn open_event(s: &Session, uid: &str, occurrence: i64) -> Option<Dialog> {
        Dialog::open_event_in(s, None, uid, occurrence)
    }

    /// `account`'s copy of an event (two of the user's accounts may each have one, issue #429).
    pub fn open_event_in(s: &Session, account: Option<&str>, uid: &str, occurrence: i64) -> Option<Dialog> {
        crate::pim_dialogs::EventForm::open(s, account, uid, occurrence).map(|f| Dialog::Event(Box::new(f)))
    }

    /// An event's occurrence clicked or opened in the calendar: one that repeats asks whether
    /// that occurrence alone is opened or the series (issue #241); another opens.
    /// `account`'s copy, the one shown (empty: the first account's with it).
    pub fn open_item(s: &Session, account: &str, uid: &str, occurrence: i64) -> Option<Dialog> {
        let named = Some(account).filter(|a| !a.is_empty());
        let (account, stored) = s.find_event_in(named, uid)?;
        let e = &stored.event;
        if e.rrule.is_some() || !e.rdates.is_empty() {
            let summary = s.occurrence_event_in(Some(account), uid, occurrence).map_or_else(|| e.summary.clone(), |o| o.summary);
            return Some(Dialog::OpenRecurring { account: account.to_string(), uid: uid.to_string(), occurrence, summary });
        }
        Dialog::open_event_in(s, Some(account), uid, occurrence)
    }

    /// [`Dialog::open_item`] for the copy shown in `calendar`, one of those it's in (issue #569).
    pub(crate) fn open_shown(s: &Session, account: &str, calendar: &str, uid: &str, occurrence: i64) -> Option<Action> {
        if s.is_other_copy(account, calendar, uid) {
            let [account, calendar, uid] = [account, calendar, uid].map(str::to_string);
            return Some(Action::OpenCopy { account, calendar, uid, occurrence });
        }
        Dialog::open_item(s, account, uid, occurrence).map(Action::Dialog)
    }

    /// One occurrence of a repeating event, opened on its own (issue #241), `account`'s copy.
    pub fn open_occurrence(s: &Session, account: Option<&str>, uid: &str, occurrence: i64) -> Option<Dialog> {
        crate::pim_dialogs::EventForm::open_occurrence(s, account, uid, occurrence).map(|f| Dialog::Event(Box::new(f)))
    }

    /// The signature editor for the first account (`--cmd ui.signature`).
    pub fn signature(s: &Session) -> Option<Dialog> {
        let account = s.mail_accounts().next()?.config.id.clone();
        Some(Dialog::Signature(Box::new(SignatureForm::new(s, &account, false))))
    }

    /// A new task, due on `due` (a day) when given.
    pub fn new_task(s: &Session, due: Option<i64>) -> Dialog {
        Dialog::Task(Box::new(crate::pim_dialogs::TaskForm::new(s, due)))
    }

    /// A task, to edit.
    pub fn open_task(s: &Session, uid: &str) -> Option<Dialog> {
        crate::pim_dialogs::TaskForm::open(s, uid).map(|f| Dialog::Task(Box::new(f)))
    }

    /// Everything with the person at `email` (issue #178).
    pub fn person(s: &mut Session, email: &str) -> Dialog {
        Dialog::Person(Box::new(PersonForm::new(s, email)))
    }

    /// Customize toolbar, on `module`'s (issue #380).
    pub fn customize_toolbar(module: mailcraft_engine::Module) -> Dialog {
        Dialog::Toolbar(Box::new(ToolbarForm { module }))
    }

    /// Every key in force and what it does (issue #414).
    pub(crate) fn keys(reg: &mailcraft_engine::Registry, map: &crate::app::keys::keymap::Keymap) -> Dialog {
        Dialog::Keys(Box::new(KeyList::new(reg, map)))
    }

    pub fn new_contact() -> Dialog {
        Dialog::Contact(Box::default())
    }

    pub fn edit_contact(c: &mailcraft_engine::model::vcard::Card) -> Dialog {
        Dialog::Contact(Box::new(crate::pim_dialogs::ContactForm::edit(c)))
    }

    /// A new contact for someone in a message, their name and address filled in.
    pub fn contact_from(a: &mailcraft_engine::model::EmailAddress) -> Dialog {
        Dialog::Contact(Box::new(crate::pim_dialogs::ContactForm::from_address(a)))
    }

    pub fn edit_account(a: &AccountConfig) -> Dialog {
        let mut f = EditForm {
            account: a.id.clone(),
            email: a.email.clone(),
            name: a.name.clone(),
            username: a.username.clone(),
            jmap: a.jmap.is_some(),
            jmap_url: a.jmap.clone().unwrap_or_default(),
            ews: a.ews.clone(),
            user_agent: a.user_agent.clone().unwrap_or_default(),
            pop: a.pop.as_ref().map(|p| (p.host.clone(), p.port.to_string(), p.security)),
            pop_keep: PopKeep::of(a),
            imap_host: a.imap.host.clone(),
            imap_port: a.imap.port.to_string(),
            imap_security: a.imap.security,
            root_folder: a.root_folder.clone().unwrap_or_default(),
            smtp_host: a.smtp.host.clone(),
            smtp_port: a.smtp.port.to_string(),
            smtp_security: a.smtp.security,
            smtp_sign_in: SmtpSignIn::of(a),
            sign_in: SignInMethods::of(a),
            oauth: a.oauth.is_some(),
            online_only: a.online_only,
            error: None,
            check: Check::default(),
            original: serde_json::Value::Null,
        };
        // What its servers are, to check only what's changed before it's saved.
        f.original = f.server_params();
        Dialog::EditAccount(Box::new(f))
    }

    /// Automatic replies; `exchange`: the server keeps a reply for outside the organisation too.
    /// Their moments are shown as days and times on `clock` (issue #330).
    pub fn vacation(
        account: &str,
        v: &mailcraft_engine::model::job::Vacation,
        exchange: bool,
        clock: &mailcraft_engine::model::dates::Clock,
    ) -> Dialog {
        let (from, from_time) = mailbox::shown_end(v.starts.as_deref(), v.from.as_deref(), false, clock);
        let (until, until_time) = mailbox::shown_end(v.ends.as_deref(), v.until.as_deref(), true, clock);
        Dialog::Vacation(Box::new(VacationForm {
            account: account.to_string(),
            enabled: v.enabled,
            subject: v.subject.clone(),
            text: v.text.clone(),
            dated: !from.is_empty() || !until.is_empty(),
            from,
            from_time,
            until,
            until_time,
            exchange,
            split: v.external.is_some(),
            external: v.external.clone().unwrap_or_default(),
            outside: Outside::from_code(&v.outside),
            sent_by: v.sent_by.clone(),
            instead: v.instead.clone(),
            also: v.also.clone(),
            formatted: v.formatted,
            sieve: false,
            error: None,
        }))
    }

    /// Its password asked for; `remember`, a portable copy keeps it on this computer (issue #260):
    /// the box starts ticked.
    pub fn password(a: &AccountConfig, remember: bool) -> Dialog {
        // The user name it signs in with, when that isn't its address (issue #88).
        let user = if a.username.trim().is_empty() || a.username.trim().eq_ignore_ascii_case(a.email.trim()) {
            String::new()
        } else {
            a.username.trim().to_string()
        };
        Dialog::Password { account: a.id.clone(), email: a.email.clone(), user, password: String::new(), remember, browser: false }
    }

    /// Show a refused submit's error on the dialog's own error line. False when it has none
    /// (Select Names, a question): the caller says it some other way.
    pub fn set_error(&mut self, e: String) -> bool {
        match self {
            // Refused before anything was checked: nothing is being checked.
            Dialog::AddAccount(f) => {
                f.error = Some(e);
                f.check.refused();
            }
            Dialog::FolderName { error, .. }
            | Dialog::RenameAccount { error, .. }
            | Dialog::MoveFolder { error, .. }
            | Dialog::CopyFolder { error, .. }
            | Dialog::DeleteFolder { error, .. }
            | Dialog::NewCategory { error, .. }
            | Dialog::NewTaskList { error, .. } => *error = Some(e),
            Dialog::EditRule(f) => f.error = Some(e),
            Dialog::SearchFolder(f) => f.error = Some(e),
            Dialog::QuickStep(f) => f.error = Some(e),
            Dialog::EditAccount(f) => {
                f.error = Some(e);
                f.check.refused();
            }
            Dialog::Event(f) => f.error = Some(e),
            Dialog::Task(f) => f.error = Some(e),
            Dialog::Contact(f) => f.error = Some(e),
            Dialog::Vacation(f) => f.error = Some(e),
            Dialog::Archive(f) => f.error = Some(e),
            Dialog::AutoArchive(f) => f.error = Some(e),
            Dialog::Dav(f) => f.error = Some(e),
            Dialog::Address(f) => f.error = Some(e),
            Dialog::Directory(f) => f.refused(e),
            Dialog::SelectNames(f) if f.purpose != NamesFor::Message => f.error = Some(e),
            Dialog::OpenSharedCalendar { error, .. }
            | Dialog::SubscribeCalendar { error, .. }
            | Dialog::AddRoom { error, .. }
            | Dialog::AddFeed { error, .. }
            | Dialog::ChooseFeed { error, .. }
            | Dialog::SignInFeed { error, .. }
            | Dialog::AddSharedMailbox { error, .. } => *error = Some(e),
            _ => return false,
        }
        true
    }

    /// A new rule for the items of the feed `feed`, called `name`: what a rule can do with one,
    /// marking it read to begin with.
    pub fn rule_for_feed(feed: &str, name: &str, feeds: &str) -> Dialog {
        let mut d = Dialog::rule_from(name, Some(feeds));
        if let Dialog::EditRule(f) = &mut d {
            f.name = tf!("Items of {feed}", feed = name);
            (f.test, f.text) = (RuleTest::Feed, feed.to_string());
            f.action = RuleDo::MarkRead;
        }
        d
    }

    /// A new rule for mail like this (from its sender, into Archive), for `account`'s mail (the
    /// message's; `None`: every account's).
    pub fn rule_from(sender: &str, account: Option<&str>) -> Dialog {
        Dialog::EditRule(Box::new(RuleForm {
            index: None,
            name: tf!("Mail from {sender}", sender = sender),
            test: RuleTest::From,
            text: sender.to_string(),
            action: RuleDo::Archive,
            target: String::new(),
            account: None,
            scope: account.map(str::to_string),
            stop: false,
            run_now: true,
            sent: false,
            error: None,
            original: None,
            server: None,
        }))
    }

    /// The preview of an attachment, from `attachment.preview`'s answer.
    pub fn preview(v: &serde_json::Value, clock: &mailcraft_engine::model::dates::Clock) -> Dialog {
        let get = |k: &str| v.get(k).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let mut header = Vec::new();
        if get("kind") == "message" {
            for (label, field) in [(tl!("From"), "from"), (tl!("To"), "to"), (tl!("Cc"), "cc")] {
                let value = get(field);
                if !value.is_empty() {
                    header.push((label.to_string(), value));
                }
            }
            if let Some(d) = v.get("date").and_then(serde_json::Value::as_i64).filter(|d| *d > 0) {
                header.push((tl!("Date").to_string(), crate::i18n::date(&mailcraft_engine::model::dates::full_time(d, clock))));
            }
            let files: Vec<&str> =
                v.get("attachments").and_then(serde_json::Value::as_array).map_or_else(Vec::new, |l| l.iter().filter_map(|f| f.as_str()).collect());
            if !files.is_empty() {
                const SHOWN: usize = 20;
                let mut named = files.iter().take(SHOWN).copied().collect::<Vec<_>>().join(", ");
                if files.len() > SHOWN {
                    named = format!("{named}, {}", tf!("and {n} more", n = files.len() - SHOWN));
                }
                header.push((tl!("Attachments").to_string(), named));
            }
        }
        let mut text = get("text");
        if v.get("truncated").and_then(serde_json::Value::as_bool).unwrap_or(false) {
            text.push_str("\n… ");
            text.push_str(tl!("(the rest isn't shown: open the file to see it all)"));
        }
        let title = if get("kind") == "message" && !get("subject").is_empty() { get("subject") } else { get("name") };
        let warning = v.get("warning").and_then(|w| serde_json::from_value(w.clone()).ok());
        Dialog::Preview { title, header, text, warning, open: None }
    }

    pub fn new_folder(account: &str, parent: Option<&str>) -> Dialog {
        Dialog::FolderName { account: account.into(), parent: parent.map(str::to_string), rename: None, name: String::new(), error: None }
    }

    pub fn rename_account(c: &mailcraft_engine::model::AccountConfig) -> Dialog {
        Dialog::RenameAccount { account: c.id.clone(), name: c.account_name.clone(), error: None }
    }

    pub fn rename_folder(f: &Folder) -> Dialog {
        Dialog::FolderName { account: f.account.clone(), parent: None, rename: Some(f.path.clone()), name: f.display_name(), error: None }
    }

    pub fn move_folder(f: &Folder) -> Dialog {
        Dialog::MoveFolder { account: f.account.clone(), folder: f.path.clone(), filter: String::new(), chosen: None, error: None }
    }

    /// A folder, or (`None`) all of an account's, to copy into another account.
    pub fn copy_folder(account: &str, folder: Option<&str>) -> Dialog {
        Dialog::CopyFolder { account: account.into(), folder: folder.map(Into::into), filter: String::new(), chosen: None, error: None }
    }

    /// Delete a folder for good, asked first ([`folder_goes_for_good`]).
    pub fn delete_folder(f: &Folder) -> Dialog {
        Dialog::DeleteFolder { account: f.account.clone(), folder: f.path.clone(), name: f.display_name(), error: None }
    }
}
