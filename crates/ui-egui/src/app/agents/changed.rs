//! What an agent's question says of what the user set up or keeps, changed or let go of
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-sixth review): events moved to a server that may
//! mail their guests, an import started again, calendars subscribed to or open and their groups,
//! a Quick Step as it is and as it would be, whom a message goes to written again, and each
//! field of an event, a task or a contact.

use mailcraft_engine::cmd::Replaced;
use serde_json::Value;

use super::shown::{people, shown, whole};
use crate::*;

impl MailApp {
    /// Events moved from this computer to a calendar on the account's server: which calendar,
    /// and each meeting among them with whom it may mail.
    pub(super) fn described_move_local(&self, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let Ok(m) = s.local_move(text("account"), text("calendar")) else { return Vec::new() };
        let mut out = vec![tf!("Events moved to the server's calendar “{name}”: {n}", name = whole(&m.calendar.name), n = m.uids.len())];
        for (name, start, guests) in s.local_move_meetings(&m) {
            let when = crate::i18n::date(&mailcraft_engine::model::dates::full_time(start, &s.clock));
            out.push(tf!("Event: “{name}”, {when}", name = shown(&name), when = when));
            out.push(tf!("The server may mail its guests an invitation: {who}", who = people(&guests.join("; "))));
        }
        out
    }

    /// An import started again: what's in the account now goes, and the file read.
    pub(super) fn described_restart(&self, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let account = text("account").map(str::to_string).or_else(|| s.account_for("account.").map(|a| a.config.id.clone())).unwrap_or_default();
        let mut out = vec![
            tl!("Everything in this account now is deleted: its mail, contacts, calendar, notes and tasks, with what was changed since they came in")
                .to_string(),
        ];
        if let Ok(path) = s.restart_source(&account, text("path")) {
            out.push(tf!("Read again from: {path}", path = whole(&path)));
        }
        out
    }

    /// A calendar subscribed to (its link whole, its hidden characters marked), someone's
    /// calendar, or a group of them, closed.
    pub(super) fn described_calendar_gone(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let mut out = match command {
            "calendar.unsubscribe" => text("calendar")
                .and_then(|c| s.subscribed_calendar(c))
                .map(|(account, _, name, link)| {
                    // The account it's in, whichever is shown.
                    let email = s.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
                    vec![
                        tf!("{name}: {value}", name = tl!("Calendar"), value = whole(&name)),
                        tf!("Link: {link}", link = whole(&link)),
                        tf!("Account: {email}", email = whole(&email)),
                    ]
                })
                .unwrap_or_default(),
            "calendar.closeShared" => vec![tf!("{name}: {value}", name = tl!("Calendar"), value = whole(text("email").unwrap_or_default()))],
            _ => {
                let account = text("account").map(str::to_string).or_else(|| s.current_account().map(|a| a.config.id.clone())).unwrap_or_default();
                let name = text("name").unwrap_or_default();
                let group = s.calendar_groups(&account).into_iter().map(|(g, _)| g).find(|g| g.name.eq_ignore_ascii_case(name.trim()));
                let members = group.map(|g| people(&g.members.join("; "))).unwrap_or_default();
                vec![tf!("Calendar group: “{name}”, {who}", name = whole(name), who = members)]
            }
        };
        out.push(tl!("Deleted for good: it can't be undone").to_string());
        out
    }

    /// A news feed followed or left, by its address, and the page of an item opened: each whole,
    /// for a site hears of whoever reads it.
    pub(super) fn described_feed(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let feed = |f: &mailcraft_engine::model::feed::FeedSubscription| {
            let name = mailcraft_engine::model::utf7::decode(&f.folder);
            [tf!("{name}: {value}", name = tl!("News feed"), value = whole(&name)), tf!("Link: {link}", link = whole(&f.url))]
        };
        match command {
            "feed.add" => vec![tf!("Link: {link}", link = whole(text("url").unwrap_or_default()))],
            "feed.choose" => {
                let of = text("feed").and_then(|f| s.feed_named(f).ok()).into_iter().flat_map(feed);
                of.chain([tf!("Now: {text}", text = whole(text("url").unwrap_or_default()))]).collect()
            }
            "feed.signIn" => {
                let of = text("feed").and_then(|f| s.feed_named(f).ok());
                let mut out: Vec<String> = of.into_iter().flat_map(feed).collect();
                out.push(tf!("Signs in as: {user}", user = whole(text("user").unwrap_or_default())));
                // (Said only where there's one, or it would be shown itself as left out.)
                if let Some(f) = of.filter(|_| text("password").is_some_and(|p| !p.is_empty())) {
                    out.push(tf!("A new password goes to {server}", server = whole(mailcraft_engine::model::feed::host_of(&f.url))));
                }
                if of.is_some_and(|f| !f.url.starts_with("https://")) {
                    out.push(tl!("This feed's address isn't encrypted (http): anyone on the way can read your password.").to_string());
                }
                out
            }
            // From where, and whether it's opened then.
            "feed.saveFile" => {
                let key = text("key").and_then(MessageKey::from_id).or_else(|| s.reading.as_ref().map(|r| r.key.clone()));
                let at = params.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
                let file = key.zip(at).and_then(|(k, i)| s.feed_files(&k).into_iter().nth(i));
                file.into_iter().map(|f| tf!("Link: {link}", link = whole(&f.url))).collect()
            }
            "feed.openPage" => {
                let page = text("key").and_then(MessageKey::from_id).and_then(|k| s.feed_page(&k)).unwrap_or_default();
                vec![tf!("Link: {link}", link = whole(&page))]
            }
            "feed.remove" => {
                let mut out: Vec<String> = if params.get("all").and_then(Value::as_bool) == Some(true) {
                    s.feeds().iter().flat_map(feed).collect()
                } else {
                    text("feed").and_then(|f| s.feed_named(f).ok()).into_iter().flat_map(feed).collect()
                };
                out.push(tl!("Deleted for good: it can't be undone").to_string());
                out
            }
            _ => Vec::new(),
        }
    }

    /// A Quick Step edited: what it does as it is, then as it would.
    pub(super) fn described_quick_edit(&self, params: &Value) -> Vec<String> {
        let Some((was, now)) = self.session.as_agent().quick_step_edited(params) else {
            return self.described_quick_step("quickStep.edit", params);
        };
        let was = self.quick_step_lines(&was).into_iter().map(|l| tf!("Was: {text}", text = l));
        let now = self.quick_step_lines(&now).into_iter().map(|l| tf!("Now: {text}", text = l));
        was.chain(now).collect()
    }

    /// What a Quick Step is called and does, a line each.
    fn quick_step_lines(&self, q: &mailcraft_engine::QuickStep) -> Vec<String> {
        let mut out = vec![tf!("Quick Step: “{name}”", name = whole(&q.name))];
        if let Some(f) = &q.forward {
            out.push(tf!("Forwards each message to: {who}", who = people(&f.to)));
            if !f.add_to_subject.trim().is_empty() {
                out.push(tf!("Added to each forward's subject: {words}", words = whole(&f.add_to_subject)));
            }
        }
        if !q.actions.is_empty() {
            out.push(tf!("Actions: {actions}", actions = whole(&crate::dialogs::describe_actions(&self.session, &q.actions))));
        }
        out
    }

    /// Whom the message being written goes to, where `command` writes it again: each box that
    /// changes as it is and as it would be, or, where none does, each as it is.
    pub(super) fn described_recipients(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let Some(c) = s.compose.as_ref() else { return Vec::new() };
        let line = |i: usize, v: &str| {
            let who = if v.trim().is_empty() { tl!("None").to_string() } else { people(v) };
            match i {
                0 => tf!("To: {who}", who = who),
                1 => tf!("Cc: {names}", names = who),
                _ => tf!("Bcc: {names}", names = who),
            }
        };
        let now = [&c.to, &c.cc, &c.bcc];
        let after = s.recipients_after(command, params).unwrap_or_else(|| now.map(String::clone));
        let pairs = || now.into_iter().zip(&after).enumerate();
        let mut out: Vec<String> = pairs()
            .filter(|(_, (was, new))| was != new)
            .flat_map(|(i, (was, new))| [tf!("Was: {text}", text = line(i, was)), tf!("Now: {text}", text = line(i, new))])
            .collect();
        if out.is_empty() {
            out.extend(pairs().filter(|(_, (was, _))| !was.trim().is_empty()).map(|(i, (was, _))| line(i, was)));
        }
        // Whose servers the names typed go to (found in the twenty-seventh review: every
        // organisation's here, not the message's alone, never said).
        if command == "compose.checkNames" {
            let emails: Vec<String> = s.directory_accounts().iter().filter_map(|a| s.account(a)).map(|a| whole(&a.config.email)).collect();
            if !emails.is_empty() {
                out.push(tf!("Asks the directory of {emails} for the names typed", emails = emails.join(", ")));
            }
            out.extend(s.ldap_books().iter().filter_map(|(book, _)| s.ldap_directory(book.strip_prefix("directory:")?)).map(|d| {
                // Its other servers, where the user allowed some, too.
                let servers: Vec<String> = std::iter::once(&d.server).chain(&d.others).map(|o| whole(&o.host)).collect();
                tf!("Asks the directory {name} at {server} for the names typed", name = whole(&d.name), server = servers.join(", "))
            }));
        }
        out
    }

    /// A field of an event, a task or a contact changed: what the user wrote said as that, any
    /// other as it was and as it would be, after its name.
    pub(super) fn described_field(command: &str, r: &Replaced) -> Vec<String> {
        let task = matches!(command, "task.update" | "task.regroup");
        let prose = matches!(r.field.as_str(), "text" | "summary" | "location" | "description" | "notes" | "note") || (r.field == "title" && task);
        if prose {
            return Self::replaced(&r.was, &r.now).to_vec();
        }
        let name = match r.field.as_str() {
            "start" if task => tl!("Start date"),
            "start" => tl!("Starts"),
            "end" => tl!("Ends"),
            "due" => tl!("Due date"),
            "all_day" => tl!("All day"),
            "rrule" => tl!("Repeats"),
            "reminder" | "VALARM" => tl!("Reminder"),
            "attendees" => tl!("Guests"),
            "categories" | "CATEGORIES" => tl!("Categories"),
            "status" => tl!("Status"),
            "priority" => tl!("Priority"),
            "CLASS" => tl!("Privacy"),
            "TRANSP" | "X-MICROSOFT-CDO-BUSYSTATUS" => tl!("Show as"),
            "calendar" => tl!("Calendar"),
            "name" => tl!("Name"),
            "given" => tl!("First name"),
            "family" => tl!("Last name"),
            "emails" => tl!("Email"),
            "phones" => tl!("Phone"),
            "org" => tl!("Company"),
            "department" => tl!("Department"),
            "title" => tl!("Job title"),
            "addresses" => tl!("Address"),
            "birthday" => tl!("Birthday"),
            "ANNIVERSARY" | "X-ANNIVERSARY" => tl!("Anniversary"),
            "NICKNAME" => tl!("Nickname"),
            "ROLE" => tl!("Profession"),
            "URL" => tl!("Web page"),
            "IMPP" => tl!("IM address"),
            "PHOTO" => tl!("Picture"),
            other => other,
        };
        let value = |v: &str| {
            if v.trim().is_empty() {
                return tl!("None").to_string();
            }
            match r.field.as_str() {
                "start" | "end" | "due" | "completed" | "reminder" | "exdates" | "rdates" => crate::i18n::date(v),
                "VALARM" => {
                    let minutes: Option<Vec<i64>> = v.split(", ").map(|m| m.parse().ok()).collect();
                    let said = |l: Vec<i64>| l.into_iter().map(|m| crate::pim_dialogs::reminder_label(Some(m))).collect::<Vec<_>>().join(", ");
                    minutes.map_or_else(|| whole(v), said)
                }
                // A picture: how big, not its bytes.
                "PHOTO" => widgets::human_bytes((v.len() as u64).saturating_mul(3) / 4),
                _ => whole(v),
            }
        };
        let line = |v: &str| tf!("{name}: {value}", name = whole(name), value = value(v));
        vec![tf!("Was: {text}", text = line(&r.was)), tf!("Now: {text}", text = line(&r.now))]
    }
}
