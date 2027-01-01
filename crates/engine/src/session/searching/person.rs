//! Everything exchanged with one person (issue #178): the mail between the user and them in
//! every account (by conversation), the files of it, the links in it, the meetings with them,
//! the people on that mail with them, and the details their signature gives. Gathered from what
//! is on this computer (the folders' lists, the bodies downloaded, the calendars), nothing asked
//! of a server; narrowed by a search in each part.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mailcraft_model::FolderRole;
use mailcraft_model::pim::signature::{FoundDetails, signature_details};
use mailcraft_model::pim::vcard::Card;
use mailcraft_model::search::{Doc, IndexDoc, Query, SummaryText, Tri};
use mailcraft_model::summary::{MessageKey, SharedSummary};

use super::*;

/// The most messages gathered (the newest).
const MESSAGES_MAX: usize = 5_000;
/// The newest messages whose bodies are read for files, links and the signature.
const BODIES_MAX: usize = 300;
/// The most files, links, meetings and people kept.
const FILES_MAX: usize = 1_000;
const LINKS_MAX: usize = 1_000;
const MEETINGS_MAX: usize = 500;
const PEOPLE_MAX: usize = 200;
/// The most files and links counted for an agent.
const COUNTED_MAX: usize = 100_000;
/// The newest messages of theirs looked at for a signature.
const SIGNATURES_LOOKED: usize = 10;
/// The most characters of each message's text kept for the search within it.
const TEXT_KEPT: usize = 32_000;
/// The most bytes of their texts together: no more messages are read past it.
const TEXTS_KEPT: usize = 64 << 20;

/// A conversation with them: its messages, the newest first.
#[derive(Clone, Debug)]
pub struct PersonThread {
    pub subject: String,
    pub latest: i64,
    pub messages: Vec<SharedSummary>,
}

/// A file of a message between the user and them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonFile {
    pub name: String,
    pub size: usize,
    pub key: MessageKey,
    /// Its place among the message's attachments.
    pub index: usize,
    pub date: i64,
    /// They sent it (else the user, or someone else on the mail).
    pub from_them: bool,
}

/// A web address in a message between the user and them (the newest it's in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonLink {
    pub url: String,
    pub key: MessageKey,
    pub date: i64,
}

/// A meeting they organise or are a guest of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonMeeting {
    pub account: String,
    pub uid: String,
    pub summary: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// They organise it.
    pub theirs: bool,
}

/// Someone else on the mail between the user and them: how often.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPeer {
    pub name: String,
    pub email: String,
    pub count: usize,
}

/// Everything exchanged with one person ([`Session::person_activity`]).
#[derive(Clone, Debug, Default)]
pub struct PersonActivity {
    /// The address asked about, lower-case.
    pub email: String,
    /// Their name: their contact's, else the newest one their mail gives.
    pub name: String,
    /// Their addresses: their contact's, else the one asked about.
    pub addresses: Vec<String>,
    /// Their contact (account, uid), when they have one.
    pub contact: Option<(String, String)>,
    pub threads: Vec<PersonThread>,
    pub files: Vec<PersonFile>,
    pub links: Vec<PersonLink>,
    pub meetings: Vec<PersonMeeting>,
    pub people: Vec<PersonPeer>,
    /// What their signature gives that their contact doesn't have.
    pub found: FoundDetails,
    /// Messages whose bodies aren't on this computer, among those read for files and links.
    pub not_downloaded: usize,
    /// Messages, the oldest, whose bodies weren't read: files and links in them aren't known.
    pub not_read: usize,
    /// More messages than are gathered: the oldest left out.
    pub cut_short: bool,
    /// The folders (account, path) whose mail couldn't be read.
    pub unread: Vec<(String, String)>,
    /// Those there was no time for.
    pub late: Vec<(String, String)>,
    /// The text of the messages read and their files' names, for the search within them.
    pub texts: Arc<HashMap<MessageKey, IndexDoc>>,
}

impl PersonActivity {
    /// How many messages it holds.
    pub fn message_count(&self) -> usize {
        self.threads.iter().map(|t| t.messages.len()).sum()
    }

    /// What a search narrows it to (issue #178: refined within the results): the mail by the
    /// search's own terms (`subject:`, `from:`, `received:`, words), a word its summary doesn't
    /// settle looked for in its text where that was read; the files by `attachment:` when it's
    /// asked; the rest by words in their names, addresses or titles. `q` is the query as the
    /// user's ([`Session::person_query`]).
    pub fn refined(&self, query: &str, q: &Query) -> PersonActivity {
        let query = query.trim();
        if query.is_empty() {
            return self.clone();
        }
        let words: Vec<String> =
            mailcraft_model::search::fold_all(query).split(' ').filter(|w| !w.is_empty() && !w.contains(':')).map(str::to_string).collect();
        let has = |text: &str| {
            let t = mailcraft_model::search::fold_all(text);
            words.iter().all(|w| t.contains(w.as_str()))
        };
        let mail = |m: &SharedSummary| {
            let st = SummaryText::of(m);
            match q.eval(&Doc { summary: m, summary_text: &st, awaiting: false, files: None, text: &matching::Unindexed }) {
                Tri::Unknown => self
                    .texts
                    .get(&m.key)
                    .is_some_and(|text| q.matches(&Doc { summary: m, summary_text: &st, awaiting: false, files: None, text: &text.read() })),
                found => found == Tri::Yes,
            }
        };
        let mut out = PersonActivity { threads: Vec::new(), ..self.clone() };
        for t in &self.threads {
            let messages: Vec<SharedSummary> = t.messages.iter().filter(|m| mail(m)).cloned().collect();
            if !messages.is_empty() {
                out.threads.push(PersonThread { subject: t.subject.clone(), latest: t.latest, messages });
            }
        }
        let by_name = Query { clauses: q.clauses.iter().filter(|c| c.term.asks_names()).cloned().collect(), ..Default::default() };
        if by_name.is_empty() {
            out.files.retain(|f| has(&f.name));
        } else {
            let mail: HashMap<&MessageKey, &SharedSummary> = self.threads.iter().flat_map(|t| &t.messages).map(|m| (&m.key, m)).collect();
            out.files.retain(|f| mail.get(&f.key).is_some_and(|m| is_named(&by_name, &f.name, m)));
        }
        out.links.retain(|l| has(&l.url));
        out.meetings.retain(|m| has(&m.summary));
        out.people.retain(|p| has(&format!("{} {}", p.name, p.email)));
        out
    }
}

/// Whether a file of this name, in the message `m`, is one `q` (its `attachment:` terms) asks for.
fn is_named(q: &Query, name: &str, m: &SharedSummary) -> bool {
    let text = IndexDoc { names: vec![name.to_string()], ..Default::default() };
    q.matches(&Doc { summary: m, summary_text: &SummaryText::for_query(m, q), awaiting: false, files: None, text: &text })
}

impl Session {
    /// A search within everything with someone, read as the search box reads it: a category by
    /// its name, dates where the user is (a category was never found, and a day was UTC's).
    pub fn person_query(&self, query: &str) -> Query {
        self.query_of(query)
    }

    /// Everything exchanged with the person at `email` (issue #178): the mail between the user
    /// and them in every account (sent or received, in any folder but Junk and Deleted Items,
    /// once each), by conversation, the newest first; the files and links of the newest of it
    /// that are on this computer; the meetings they organise or are asked to; the others on
    /// that mail; and what their signature gives.
    pub fn person_activity(&mut self, email: &str) -> PersonActivity {
        self.person_had(email).run(&|| true)
    }

    /// [`Session::person_activity`]'s work, every folder's list had already.
    pub(crate) fn person_had(&mut self, email: &str) -> PersonWork {
        let mut work = self.person_beginning(email, &|_| true, false);
        // Each folder's list as the cache gives it, kept there for the next person looked at, and
        // their mail alone taken of it right away: the cache may let go of it for the next one.
        // Never read past the cache: one whose read marks are being written, or whose data file
        // is being compacted, isn't there, and reading it here would hold the window until it is.
        // Those there already are taken first: the cache may let go of one to read another, and
        // such a one couldn't be read again.
        let mut folders: Vec<(usize, (String, String))> = self.person_folders(&|_| true).into_iter().enumerate().collect();
        folders.sort_by_key(|(_, at)| !self.cache.contains_key(at));
        let (mut read, mut unread) = (Vec::new(), Vec::new());
        for (n, (account, folder)) in folders {
            let list = &self.folder_state(&account, &folder).messages;
            let theirs = list.iter().filter(|m| is_with(&work.out.addresses, m)).cloned().collect();
            if self.cache.contains_key(&(account.clone(), folder.clone())) {
                read.push((n, FolderAside::of(account, folder, theirs)));
            } else {
                unread.push((n, (account, folder)));
            }
        }
        // In their own order again.
        read.sort_by_key(|(n, _)| *n);
        unread.sort_by_key(|(n, _)| *n);
        work.folders = read.into_iter().map(|(_, f)| f).collect();
        work.out.unread = unread.into_iter().map(|(_, at)| at).collect();
        work
    }

    /// The folders their mail is looked for in: Inbox and Sent first, so a message in several
    /// folders (Gmail's labels) is kept where it's met in them.
    fn person_folders(&self, keep: &dyn Fn(&str) -> bool) -> Vec<(String, String)> {
        let mut folders: Vec<(String, String, u8)> = self
            .accounts
            .iter()
            .filter(|a| keep(&a.config.id))
            .flat_map(|a| {
                a.folders.iter().filter(|f| f.selectable && !matches!(f.role, FolderRole::Junk | FolderRole::Trash)).map(|f| {
                    let rank = match f.role {
                        FolderRole::Inbox => 0,
                        FolderRole::Sent => 1,
                        _ => 2,
                    };
                    (a.config.id.clone(), f.path.clone(), rank)
                })
            })
            .collect();
        folders.sort_by_key(|f| f.2);
        folders.into_iter().map(|(a, f, _)| (a, f)).collect()
    }

    /// [`Session::person_activity`] from the accounts `keep` says alone: their mail and meetings,
    /// the rest as if there were no others (AI agents', with accounts kept from them). What it
    /// takes of the session, the mail still to be read: every message's body there's time for,
    /// not the newest alone, without what each hides from its reader. A folder's list waits for
    /// its read marks being written: for a thread of its own, never the window's.
    pub(crate) fn person_work(&self, email: &str, keep: &dyn Fn(&str) -> bool) -> PersonWork {
        let folders = self.folders_aside(self.person_folders(keep));
        PersonWork { folders, ..self.person_beginning(email, keep, true) }
    }

    /// What gathering their mail starts from, no folder given yet.
    fn person_beginning(&self, email: &str, keep: &dyn Fn(&str) -> bool, for_agent: bool) -> PersonWork {
        let email = email.trim().to_lowercase();
        let mut out = PersonActivity { email: email.clone(), ..Default::default() };
        if !email.contains('@') {
            return PersonWork { out, contact: None, mine: HashSet::new(), folders: Vec::new(), store: None, for_agent };
        }
        // Their contact: their name and their other addresses.
        let contact = self.contact_in(&email, keep).cloned();
        let mut theirs: Vec<String> =
            contact.iter().flat_map(|c| c.emails.iter().map(|e| e.value.trim().to_lowercase())).filter(|e| e.contains('@')).collect();
        if !theirs.contains(&email) {
            theirs.insert(0, email);
        }
        out.contact = contact.as_ref().and_then(|c| {
            self.pim.iter().find(|(a, p)| keep(a) && p.cards.iter().any(|x| x.card.uid == c.uid)).map(|(a, _)| (a.clone(), c.uid.clone()))
        });
        let mine: HashSet<String> = self
            .accounts
            .iter()
            .flat_map(|a| a.config.addresses().chain([a.config.username.as_str()]))
            .map(|e| e.trim().to_lowercase())
            .filter(|e| e.contains('@'))
            .collect();
        out.addresses = theirs;
        self.person_meetings(&mut out, keep);
        if !for_agent {
            out.meetings.truncate(MEETINGS_MAX);
        }
        PersonWork { out, contact, mine, folders: Vec::new(), store: self.store.clone(), for_agent }
    }

    /// Meetings they organise or are asked to, in every account `keep` says, once each.
    fn person_meetings(&self, out: &mut PersonActivity, keep: &dyn Fn(&str) -> bool) {
        let mut uids: HashSet<String> = HashSet::new();
        for (account, p) in self.pim.iter().filter(|(a, _)| keep(a)) {
            for e in &p.events {
                let ev = &e.event;
                let organises = ev.organizer.as_ref().is_some_and(|o| is_one_of(&out.addresses, &o.email));
                if !organises && !ev.attendees.iter().any(|a| is_one_of(&out.addresses, &a.email)) {
                    continue;
                }
                if ev.recurrence_id.is_none() && uids.insert(ev.uid.clone()) {
                    out.meetings.push(PersonMeeting {
                        account: account.clone(),
                        uid: ev.uid.clone(),
                        summary: ev.summary.clone(),
                        start: ev.start,
                        end: ev.end,
                        all_day: ev.all_day,
                        theirs: organises,
                    });
                }
            }
        }
        out.meetings.sort_by_key(|m| std::cmp::Reverse(m.start));
    }
}

/// Whether `email` is among `addresses` (lower-case).
fn is_one_of(addresses: &[String], email: &str) -> bool {
    let email = email.trim().to_lowercase();
    addresses.contains(&email)
}

/// Whether a message is from or to one of `addresses` (lower-case).
fn is_with(addresses: &[String], m: &SharedSummary) -> bool {
    is_one_of(addresses, &m.from.email) || m.to.iter().chain(&m.cc).any(|r| is_one_of(addresses, &r.email))
}

/// Gathering what was exchanged with a person: the mail to read, on any thread, and what the
/// session gave ([`Session::person_work`]).
pub(crate) struct PersonWork {
    /// Their addresses, their contact and the meetings, had already.
    out: PersonActivity,
    contact: Option<Card>,
    /// The user's own addresses, lower-case.
    mine: HashSet<String>,
    folders: Vec<FolderAside>,
    store: Option<Store>,
    for_agent: bool,
}

impl PersonWork {
    /// Whether a folder's list is still to be read.
    #[cfg(test)]
    pub(crate) fn reads_lists(&self) -> bool {
        self.folders.iter().any(FolderAside::to_read)
    }

    /// Read it: every folder's list, then the newest messages' bodies for as long as `go_on` says.
    pub(crate) fn run(self, go_on: &dyn Fn() -> bool) -> PersonActivity {
        let PersonWork { mut out, contact, mine, folders, store, for_agent } = self;
        if out.addresses.is_empty() {
            return out;
        }
        let theirs: HashSet<String> = out.addresses.iter().cloned().collect();
        let is_them = |e: &str| theirs.contains(e.trim().to_lowercase().as_str());

        // Their mail.
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut mail: Vec<SharedSummary> = Vec::new();
        for mut folder in folders {
            if folder.to_read() && !go_on() {
                out.late.push((folder.account, folder.folder));
                continue;
            }
            let Some(list) = folder.list(store.as_ref()) else {
                out.unread.push((folder.account.clone(), folder.folder.clone()));
                continue;
            };
            for m in list {
                if (is_them(&m.from.email) || m.to.iter().chain(&m.cc).any(|r| is_them(&r.email)))
                    && (m.message_id.is_empty() || seen_ids.insert(m.message_id.clone()))
                {
                    mail.push(m);
                }
            }
        }
        mail.sort_by_key(|m| std::cmp::Reverse(m.when()));
        if mail.len() > MESSAGES_MAX {
            mail.truncate(MESSAGES_MAX);
            out.cut_short = true;
        }

        // Their name: their contact's, else the newest their mail gives.
        out.name = contact.as_ref().map(|c| c.display()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
            mail.iter()
                .flat_map(|m| std::iter::once(&m.from).chain(&m.to).chain(&m.cc))
                .find(|a| is_them(&a.email) && !a.name.trim().is_empty())
                .map(|a| a.name.trim().to_string())
                .unwrap_or_else(|| out.email.clone())
        });

        // By conversation, the newest first.
        for t in mailcraft_model::thread::threads(&mail) {
            let mut messages: Vec<SharedSummary> = t.messages.iter().filter_map(|i| mail.get(*i)).cloned().collect();
            messages.sort_by_key(|m| std::cmp::Reverse(m.when()));
            let subject = messages.first().map(|m| mailcraft_model::thread::base_subject(&m.subject).to_string()).unwrap_or_default();
            out.threads.push(PersonThread { subject, latest: messages.first().map_or(t.latest, |m| m.when()), messages });
        }
        out.threads.sort_by_key(|t| std::cmp::Reverse(t.latest));

        // The others on it.
        let mut peers: HashMap<String, PersonPeer> = HashMap::new();
        for m in &mail {
            for a in std::iter::once(&m.from).chain(&m.to).chain(&m.cc) {
                let e = a.email.trim().to_lowercase();
                if !e.contains('@') || is_them(&e) || mine.contains(&e) {
                    continue;
                }
                let p = peers.entry(e.clone()).or_insert_with(|| PersonPeer { name: String::new(), email: e, count: 0 });
                p.count += 1;
                if p.name.is_empty() && !a.name.trim().is_empty() {
                    p.name = a.name.trim().to_string();
                }
            }
        }
        out.people = peers.into_values().collect();
        out.people.sort_by(|a, b| {
            b.count.cmp(&a.count).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.email.cmp(&b.email))
        });
        if !for_agent {
            out.people.truncate(PEOPLE_MAX);
        }

        // The files and links of the newest messages on this computer, their text, and their
        // signature.
        let mut texts: HashMap<MessageKey, IndexDoc> = HashMap::new();
        let mut links: HashSet<String> = HashSet::new();
        let (mut signatures, mut kept) = (0, 0usize);
        // An agent's list is cut as it's answered, saying how many more there are.
        let (files_max, links_max) = if for_agent { (COUNTED_MAX, COUNTED_MAX) } else { (FILES_MAX, LINKS_MAX) };
        for (n, m) in mail.iter().enumerate() {
            if (n >= BODIES_MAX && !for_agent) || kept >= TEXTS_KEPT || !go_on() {
                out.not_read = mail.len().saturating_sub(n);
                break;
            }
            let Some(raw) = store.as_ref().and_then(|s| s.read_body(&m.key)) else {
                out.not_downloaded += 1;
                continue;
            };
            // An agent's without what a message hides from its reader.
            let read = if for_agent {
                mailcraft_mime::parse_seen(&raw).map(|(p, seen)| mailcraft_mime::Parsed { text: seen.text, ..p })
            } else {
                mailcraft_mime::parse(&raw)
            };
            let Some(parsed) = read else { continue };
            let from_them = is_them(&m.from.email);
            for a in parsed.attachments.iter().filter(|a| !a.inline) {
                if out.files.len() < files_max {
                    out.files.push(PersonFile { name: a.name.clone(), size: a.size, key: m.key.clone(), index: a.index, date: m.when(), from_them });
                }
            }
            for url in mailcraft_model::pim::ical::links_in(&parsed.text) {
                if out.links.len() < links_max && links.insert(url.to_lowercase()) {
                    out.links.push(PersonLink { url, key: m.key.clone(), date: m.when() });
                }
            }
            if from_them && out.found.is_empty() && signatures < SIGNATURES_LOOKED {
                signatures += 1;
                out.found = signature_details(&parsed.text, &out.name);
            }
            let text: String = match parsed.text.char_indices().nth(TEXT_KEPT) {
                Some((i, _)) => parsed.text.get(..i).unwrap_or_default().to_string(),
                None => parsed.text.clone(),
            };
            kept = kept.saturating_add(text.len());
            // Its files by the names they're listed by, and those the search box knows: a forwarded
            // message's files too. Not a picture the text shows.
            let mut names = mailcraft_mime::index_doc(&raw).names;
            names.extend(parsed.attachments.iter().filter(|a| !a.inline).map(|a| a.name.clone()));
            texts.insert(m.key.clone(), IndexDoc { text, names, ..Default::default() });
        }
        out.texts = Arc::new(texts);
        // What the contact has already isn't offered again.
        if let Some(c) = &contact {
            let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
            let known: HashSet<String> = c.phones.iter().map(|p| digits(&p.value)).collect();
            out.found.phones.retain(|p| !known.contains(&digits(p)));
            // Its web addresses are among the lines kept as written (`URL;TYPE=work:https://…`).
            let urls: Vec<String> = c
                .extra
                .iter()
                .filter(|l| l.get(..3).is_some_and(|n| n.eq_ignore_ascii_case("url")))
                .map(|l| l.split_once(':').map_or("", |(_, v)| v).trim().to_lowercase())
                .filter(|u| !u.is_empty())
                .collect();
            out.found.websites.retain(|w| !urls.iter().any(|u| u.contains(&w.to_lowercase()) || w.to_lowercase().contains(u.as_str())));
        }
        out
    }
}
