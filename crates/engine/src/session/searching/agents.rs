//! Search for AI agents (issue #255, their `search_mail`): the query as the search box reads it, over
//! the folders' lists and the text of the messages downloaded, apart from the search box's own
//! search: the window's list, selection, reading pane and search stay as they are. What a
//! message's summary settles is settled from it; what needs its words is read from its text, the
//! newest first, as many as [`TEXTS_READ`].

use std::cmp::Reverse;

use mailcraft_model::search::{Doc, DocText, IndexDoc, SummaryText, TextField, TextSource, Tri};
use mailcraft_model::summary::SharedSummary;

use super::*;

/// The most messages whose text one search reads: in the open window, it reads them on the
/// window's own thread.
pub(crate) const TEXTS_READ: usize = 1_000;

/// What a search for agents found.
pub(crate) struct AgentFound {
    /// The newest first.
    pub hits: Vec<SharedSummary>,
    /// Messages whose text settled it (and those it would have, past [`TEXTS_READ`]).
    pub texts_read: usize,
    pub texts_left: usize,
}

impl Session {
    /// Search `folders` (account, path) for `query`, as the search box does.
    pub(crate) fn agent_search_in(&mut self, query: &str, folders: &[(String, String)]) -> AgentFound {
        let q = self.query_of(query);
        let mut hits: Vec<SharedSummary> = Vec::new();
        let mut unsure: Vec<SharedSummary> = Vec::new();
        for (a, f) in folders {
            for m in self.folder_state(a, f).messages.iter().filter(|m| !m.flags.deleted) {
                let st = SummaryText::for_query(m, &q);
                match q.eval(&Doc { summary: m, summary_text: &st, awaiting: false, files: None, text: &matching::Unindexed }) {
                    Tri::Yes => hits.push(m.clone()),
                    Tri::Unknown => unsure.push(m.clone()),
                    Tri::No => {}
                }
            }
        }
        unsure.sort_by_key(|m| Reverse(m.date));
        let texts_left = unsure.len().saturating_sub(TEXTS_READ);
        let mut texts_read = 0;
        for m in unsure.into_iter().take(TEXTS_READ) {
            let Some(raw) = self.body_raw(&m.key) else { continue };
            let (names, texts) = read_of(&raw);
            let texts = Texts { names: names.read(), texts: texts.iter().map(IndexDoc::read).collect() };
            texts_read += 1;
            let st = SummaryText::for_query(&m, &q);
            if q.matches(&Doc { summary: &m, summary_text: &st, awaiting: false, files: None, text: &texts }) {
                hits.push(m);
            }
        }
        hits.sort_by_key(|m| Reverse(m.date));
        AgentFound { hits, texts_read, texts_left }
    }
}

/// A message read for agents' search, as the search box's index has it: its files' names (some
/// unread only when there are too many) and its text, with its own text whole beside that when
/// the index left something out.
fn read_of(raw: &[u8]) -> (IndexDoc, Vec<IndexDoc>) {
    let mut index = mailcraft_mime::index_doc(raw);
    let names = IndexDoc { names: std::mem::take(&mut index.names), truncated: index.parts_cut, ..Default::default() };
    let whole = index.truncated.then(|| mailcraft_mime::parse(raw)).flatten().map(|p| IndexDoc {
        text: p.text,
        // What was left out may be of a message attached to it (one in a digest is told by the
        // name the index gives it), which isn't read further: a word not found is then not known
        // to be missing.
        truncated: p.attachments.iter().any(|a| a.mime.starts_with("message/")) || names.names.iter().any(|n| n.ends_with(".eml")),
        ..Default::default()
    });
    (names, std::iter::once(index).chain(whole).collect())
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
