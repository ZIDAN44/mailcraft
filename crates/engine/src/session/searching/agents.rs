//! Search for AI agents (issue #255, their `search_mail`): the query as the search box reads it, over
//! the folders' lists, each account's index and the text of the messages downloaded, apart from
//! the search box's own search: the window's list, selection, reading pane and search stay as they
//! are. It's done away from the window's thread ([`AgentSearch::run`]), on what was taken of the
//! session as it began: a message's summary settles what it can, the index what's asked of its
//! words, and what neither can is read from its text, the newest first. What it found is kept
//! for the next pages of it, and for the rest of its texts when its time ran out before them.

use std::sync::Arc;

use mailcraft_model::search::{Doc, DocText, IndexDoc, Problem, SummaryText, TextField, TextSource, Tri};
use mailcraft_model::summary::SharedSummary;

use super::folded::TextOf;
use super::look_up::{Asked, Terms, asked};
use super::matching::{Candidate, Index, NoText, Unindexed, Verdict, Verifying, classify};
use super::run::asks_files;
use super::*;

/// How long what a search found is kept for its next page, in seconds: a message's text can come
/// meanwhile without its folder's list changing.
const KEPT_SECS: i64 = 300;

/// What a search for agents found, so far.
#[derive(Clone, Default)]
pub(crate) struct AgentFound {
    /// The newest first.
    pub(crate) hits: Vec<SharedSummary>,
    /// Messages whose text was looked in.
    pub(crate) texts_read: usize,
    /// Those whose text wasn't, its time run out: the newest first.
    pub(crate) left: Vec<SharedSummary>,
    /// Those whose text isn't on this computer: their summary alone was looked in.
    pub(crate) not_downloaded: usize,
    /// Folders (account, path) whose list couldn't be read.
    pub(crate) unread: Vec<(String, String)>,
    /// Those there was no time for yet.
    pub(crate) late: Vec<(String, String)>,
    /// What of the query couldn't be read, and was left out of it.
    pub(crate) not_understood: Vec<String>,
    /// The mail waiting for a reply, where the query asks.
    awaited: HashSet<MessageKey>,
    /// Working that out, there not having been time for all of it, and the folders left (account,
    /// path, whether it's a Sent one): nothing is searched before it's known.
    awaiting: Option<(AwaitingScan, Vec<(String, String, bool)>)>,
}

impl AgentFound {
    /// Whether there was no time for all of it: asked again, it goes on.
    pub(crate) fn unfinished(&self) -> bool {
        self.left_over() != (0, 0, 0)
    }

    /// How much there was no time for, what's done first before the rest: the less, the further
    /// it got.
    fn left_over(&self) -> (usize, usize, usize) {
        (self.awaiting.as_ref().map_or(0, |(_, folders)| folders.len()), self.late.len(), self.left.len())
    }
}

/// What a search was of: the same again is answered from what it found.
#[derive(Clone, PartialEq)]
struct Of {
    query: Query,
    folders: Vec<(String, String)>,
    /// The cached mail as it was.
    changes: u64,
    /// The accounts agents see: which mail waits for a reply goes by theirs alone, and not by
    /// one removed since.
    accounts: Vec<String>,
}

/// The last search for agents.
pub(crate) struct KeptSearch {
    of: Of,
    at: i64,
    found: Arc<AgentFound>,
}

/// A search for agents to run, on any thread.
pub(crate) struct AgentSearch {
    store: Option<Store>,
    of: Of,
    at: i64,
    asked: Asked,
    folders: Vec<FolderAside>,
    /// Working out which mail waits for a reply, and the folders it's worked out from.
    awaiting: Option<(AwaitingScan, Vec<(FolderAside, bool)>)>,
    found: AgentFound,
}

/// What [`AgentSearch::run`] found, to be kept.
pub(crate) struct AgentSearched {
    of: Of,
    at: i64,
    found: AgentFound,
}

impl Session {
    /// An agent's query, read as the search box reads it, and what of it was left out, in words;
    /// one with nothing left to look for is refused: it isn't everything there is.
    pub(crate) fn agent_query(&self, query: &str) -> Result<(Query, Vec<String>), String> {
        let query = self.query_of(query);
        let left_out: Vec<String> = query.problems.iter().map(said).collect();
        if query.is_empty() {
            return Err(format!("nothing in it can be searched for: {}", left_out.join("; ")));
        }
        Ok((query, left_out))
    }

    /// Search `folders` (account, path) for `query`, as the search box does: what it found, when
    /// that was asked just before and all of it was looked in, else the search to run. Only the
    /// `first` page goes on with what there wasn't time for: a text found late can belong before
    /// the page asked for, which would give some twice and never that one.
    pub(crate) fn agent_search_begin(
        &mut self,
        query: &str,
        folders: Vec<(String, String)>,
        first: bool,
    ) -> Result<Result<Arc<AgentFound>, AgentSearch>, String> {
        let (query, not_understood) = self.agent_query(query)?;
        let accounts = self.accounts.iter().map(|a| a.config.id.clone()).filter(|a| self.agent_sees(a)).collect();
        let (of, now) = (Of { query, folders, changes: self.search_state.changes, accounts }, self.clock.now);
        // (Left where it is until there's more: one that goes on can be given up, and another
        // page asked for meanwhile.)
        let kept = self.search_state.agents.as_ref().filter(|k| k.of == of && now.saturating_sub(k.at) < KEPT_SECS).map(|k| k.found.clone());
        let asked = asked(&of.query);
        let search = |of, at, folders, awaiting, found| AgentSearch { store: self.store.clone(), of, at, asked, folders, awaiting, found };
        if let Some(kept) = kept {
            if !first || !kept.unfinished() {
                return Ok(Ok(kept));
            }
            // On from where its time ran out.
            let mut found = AgentFound::clone(&kept);
            let awaiting = found.awaiting.take().map(|(scan, folders)| (scan, self.with_sent(folders)));
            let mut by_folder: Vec<((String, String), Vec<SharedSummary>)> = of.folders.iter().map(|at| (at.clone(), Vec::new())).collect();
            let place: HashMap<&(String, String), usize> = of.folders.iter().enumerate().map(|(i, at)| (at, i)).collect();
            for m in std::mem::take(&mut found.left) {
                let at = (m.key.account.clone(), m.key.folder.clone());
                if let Some((_, list)) = place.get(&at).and_then(|i| by_folder.get_mut(*i)) {
                    list.push(m);
                }
            }
            let left = by_folder.into_iter().filter(|(_, l)| !l.is_empty()).map(|((a, f), list)| FolderAside::of(a, f, list));
            let folders = left.chain(self.folders_aside(std::mem::take(&mut found.late))).collect();
            // Kept from now on: one that takes many goes would never come to its end.
            return Ok(Err(search(of, now, folders, awaiting, found)));
        }
        let awaiting = query_awaits(&of.query).then(|| {
            let mut scan = AwaitingScan::new(self);
            // Of an account kept from agents, not even an answer that came to it tells anything.
            let folders = std::mem::take(&mut scan.folders).into_iter().filter(|(a, ..)| self.agent_sees(a) && !self.compaction.exclusive(a));
            (scan, self.with_sent(folders))
        });
        let folders = self.folders_aside(of.folders.iter().cloned());
        Ok(Err(search(of, now, folders, awaiting, AgentFound { not_understood, ..Default::default() })))
    }

    /// Folders for reading elsewhere, each with whether it's a Sent one.
    fn with_sent(&self, folders: impl IntoIterator<Item = (String, String, bool)>) -> Vec<(FolderAside, bool)> {
        let (at, sent): (Vec<_>, Vec<_>) = folders.into_iter().map(|(a, f, sent)| ((a, f), sent)).unzip();
        self.folders_aside(at).into_iter().zip(sent).collect()
    }

    /// Keep what a search for agents found, for its next page: but where another of the same got
    /// further meanwhile, whose pages are given.
    pub(crate) fn agent_search_end(&mut self, searched: AgentSearched) -> Arc<AgentFound> {
        let further =
            |k: &&KeptSearch| k.of == searched.of && searched.at.saturating_sub(k.at) < KEPT_SECS && k.found.left_over() < searched.found.left_over();
        if let Some(kept) = self.search_state.agents.as_ref().filter(further) {
            return kept.found.clone();
        }
        let found = Arc::new(searched.found);
        self.search_state.agents = Some(KeptSearch { of: searched.of, at: searched.at, found: found.clone() });
        found
    }
}

/// The newest first, those of one time in an order of their own: the next page starts where this
/// one ends, however each was found.
pub(crate) fn newest_first(list: &mut [SharedSummary]) {
    list.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.key.cmp(&a.key)));
}

/// What a query left out, in words.
fn said(p: &Problem) -> String {
    match p {
        Problem::Date(term) => format!("`{term}` isn't a date"),
        Problem::Value(term) => format!("`{term}` doesn't say how much, or yes or no"),
        Problem::TooLong => "too many terms: those past the most a search takes".into(),
    }
}

/// An account's index, and the words looked up in it.
struct Opened {
    reader: Reader,
    terms: Option<Terms>,
}

/// Whether a query asks which mail waits for a reply (`is:awaiting`), which takes every folder.
pub(crate) fn query_awaits(query: &Query) -> bool {
    query.clauses.iter().any(|c| asks_awaiting(&c.term))
}

impl AgentSearch {
    /// Search, reading texts for as long as `go_on` says.
    pub(crate) fn run(mut self, go_on: &dyn Fn() -> bool) -> AgentSearched {
        let mut found = std::mem::take(&mut self.found);
        if let Some((mut scan, folders)) = self.awaiting.take() {
            let mut left = Vec::new();
            for (mut folder, sent) in folders {
                if folder.to_read() && !go_on() {
                    left.push((folder.account, folder.folder, sent));
                    continue;
                }
                for m in folder.list(self.store.as_ref()).unwrap_or_default() {
                    scan.take(&m, sent);
                }
            }
            if !left.is_empty() {
                found.late = self.folders.into_iter().map(|f| (f.account, f.folder)).collect();
                found.awaiting = Some((scan, left));
                return AgentSearched { of: self.of, at: self.at, found };
            }
            found.awaited = scan.finish();
        }
        let mut to_read: Vec<SharedSummary> = Vec::new();
        let mut folders = std::mem::take(&mut self.folders).into_iter().peekable();
        while let Some(first) = folders.next() {
            // An account's folders together: its index is opened once.
            let mut index = if go_on() { self.open(&first.account) } else { None };
            let mut check = Vec::new();
            let mut next = Some(first);
            while let Some(mut folder) = next.take() {
                if folder.to_read() && !go_on() {
                    found.late.push((folder.account.clone(), folder.folder.clone()));
                    next = folders.next_if(|f| f.account == folder.account);
                    continue;
                }
                match folder.list(self.store.as_ref()) {
                    Some(list) => self.weigh(&folder.folder, list, index.as_ref(), &mut found, &mut check, &mut to_read),
                    None => found.unread.push((folder.account.clone(), folder.folder.clone())),
                }
                next = folders.next_if(|f| f.account == folder.account);
            }
            if let Some(index) = index.as_mut() {
                self.check(check, index, go_on, &mut found, &mut to_read);
            }
        }
        newest_first(&mut to_read);
        for m in to_read {
            if go_on() {
                self.read(m, &mut found);
            } else {
                found.left.push(m);
            }
        }
        newest_first(&mut found.left);
        newest_first(&mut found.hits);
        AgentSearched { of: self.of, at: self.at, found }
    }

    /// `account`'s index with the query's words looked up in it; `None` where it has none, or
    /// one that can't be read: its messages' own texts are read then.
    fn open(&self, account: &str) -> Option<Opened> {
        let query = &self.of.query;
        let needs_text = query.needs_text();
        if !needs_text && !asks_files(query) {
            return None;
        }
        let store = self.store.as_ref()?;
        let opened = Reader::open(store, account).and_then(|reader| {
            let Some(mut reader) = reader else { return Ok(None) };
            let terms = needs_text.then(|| Terms::looked_up(&self.asked, &mut reader, store, account)).transpose()?;
            Ok(Some(Opened { reader, terms }))
        });
        opened.unwrap_or_else(|e| {
            log::warn!("{account}: the search index couldn't be read: {e}");
            None
        })
    }

    /// A folder's messages weighed by their summaries and the index: found, or to be checked in
    /// the text the index keeps (`check`), or read (`to_read`).
    fn weigh(
        &self,
        folder: &str,
        list: Vec<SharedSummary>,
        index: Option<&Opened>,
        found: &mut AgentFound,
        check: &mut Vec<Candidate>,
        to_read: &mut Vec<SharedSummary>,
    ) {
        let query = &self.of.query;
        let index = index.map(|o| Index::of(&o.reader, o.terms.as_ref(), folder));
        let needs_text = query.needs_text();
        for m in list.into_iter().filter(|m| !m.flags.deleted) {
            let (st, awaiting) = (SummaryText::for_query(&m, query), found.awaited.contains(&m.key));
            let verdict = classify(query, &m, &st, awaiting, index, None);
            // Settled by more than its summary.
            let by_text =
                || needs_text && query.eval(&Doc { summary: &m, summary_text: &st, awaiting, files: None, text: &Unindexed }) == Tri::Unknown;
            match verdict {
                Verdict::Yes | Verdict::No => {
                    if by_text() {
                        let none = index.is_some_and(|i| i.no_source(&m));
                        *(if none { &mut found.not_downloaded } else { &mut found.texts_read }) += 1;
                    }
                    if verdict == Verdict::Yes {
                        found.hits.push(m);
                    }
                }
                Verdict::Verify(doc) => check.push(Candidate { fi: 0, m, doc: Some(doc), awaiting, at: None }),
                Verdict::Missing | Verdict::CutShort => to_read.push(m),
            }
        }
    }

    /// The messages only the text the index keeps can settle, checked in it.
    fn check(
        &self,
        mut check: Vec<Candidate>,
        index: &mut Opened,
        go_on: &dyn Fn() -> bool,
        found: &mut AgentFound,
        to_read: &mut Vec<SharedSummary>,
    ) {
        let query = &self.of.query;
        // In the docs' order each page of texts is read once.
        check.sort_by_key(|c| c.doc);
        for c in check {
            if !go_on() {
                found.left.push(c.m);
                continue;
            }
            let known = c.doc.and_then(|doc| Some((doc, index.reader.info(doc)?)));
            let (Some((doc, info)), Some(store)) = (known, self.store.as_ref()) else {
                to_read.push(c.m);
                continue;
            };
            let st = SummaryText::for_query(&c.m, query);
            let mut checking = Verifying::new(query, c, st, TextOf { epoch: index.reader.epoch(), doc }, info, None);
            let answers = loop {
                if let Some(answers) = checking.step(&mut index.reader, store) {
                    break answers;
                }
            };
            let Verifying { c, st, .. } = checking;
            match classify(query, &c.m, &st, c.awaiting, None, Some(&answers)) {
                Verdict::Yes => {
                    found.texts_read += 1;
                    found.hits.push(c.m);
                }
                Verdict::No => found.texts_read += 1,
                _ => to_read.push(c.m),
            }
        }
    }

    /// A message looked in as it was sent: it isn't indexed, or only in part.
    fn read(&self, m: SharedSummary, found: &mut AgentFound) {
        let query = &self.of.query;
        let (st, awaiting) = (SummaryText::for_query(&m, query), found.awaited.contains(&m.key));
        let matches = |files: Option<bool>, text: &dyn TextSource| query.matches(&Doc { summary: &m, summary_text: &st, awaiting, files, text });
        let is = match self.store.as_ref().and_then(|s| s.read_body(&m.key)) {
            Some(raw) => {
                found.texts_read += 1;
                let (files, names, texts) = read_of(&raw);
                matches(Some(files), &Texts { names: names.read(), texts: texts.iter().map(IndexDoc::read).collect() })
            }
            None => {
                found.not_downloaded += 1;
                matches(None, &NoText)
            }
        };
        if is {
            found.hits.push(m);
        }
    }
}

/// A message read for agents' search, as the search box's index has it: whether it has files,
/// their names (some unread only when there are too many) and its text, with its own text whole
/// beside that when the index left something out.
fn read_of(raw: &[u8]) -> (bool, IndexDoc, Vec<IndexDoc>) {
    let mut index = mailcraft_mime::index_doc(raw);
    let names = IndexDoc { names: std::mem::take(&mut index.names), truncated: index.parts_cut, ..Default::default() };
    let whole = index.truncated.then(|| mailcraft_mime::parse(raw)).flatten().map(|p| IndexDoc {
        text: p.text,
        // What was left out may be of a message attached to it, which isn't read further: a word
        // not found is then not known to be missing. One in a digest may not say it's a message.
        truncated: p.attachments.iter().any(|a| a.mime.starts_with("message/") || a.mime == "application/octet-stream"),
        ..Default::default()
    });
    (index.files > 0, names, std::iter::once(index).chain(whole).collect())
}

/// What [`read_of`] gave. Each text is looked in on its own, so a phrase doesn't run from one
/// into the other: found in any, else what the last one says.
struct Texts<'a> {
    names: DocText<'a>,
    texts: Vec<DocText<'a>>,
}

impl Texts<'_> {
    fn look(&self, field: TextField, ask: impl Fn(&DocText<'_>) -> Tri) -> Tri {
        if field == TextField::Names {
            return ask(&self.names);
        }
        let mut said = Tri::Unknown;
        for text in &self.texts {
            said = ask(text);
            if said == Tri::Yes {
                break;
            }
        }
        said
    }
}

impl TextSource for Texts<'_> {
    fn word(&self, field: TextField, prefix: &str) -> Tri {
        self.look(field, |t| t.word(field, prefix))
    }

    fn phrase(&self, field: TextField, phrase: &[String], raw: &str) -> Tri {
        self.look(field, |t| t.phrase(field, phrase, raw))
    }
}
