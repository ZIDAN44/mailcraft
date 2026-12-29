//! The elements open where a pass over a message's tags is, and how much there is to go through
//! for them: a browser, and the text converter as it, goes through those open at each tag and
//! each run of text, so elements left open by the ten thousand (`<b>x<b>x…`, all of 100 KB) took
//! as long as their number squared.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// What's open, each element with something of its own; found by its name without looking
/// through the others.
#[derive(Debug)]
pub(super) struct Open<T> {
    names: HashMap<String, usize>,
    /// Where those of each name are in `open`.
    at: Vec<Vec<usize>>,
    open: Vec<(usize, T)>,
}

impl<T> Default for Open<T> {
    fn default() -> Open<T> {
        Open { names: HashMap::new(), at: Vec::new(), open: Vec::new() }
    }
}

impl<T> Open<T> {
    pub(super) fn len(&self) -> usize {
        self.open.len()
    }

    /// Where the innermost `name` is.
    pub(super) fn last(&self, name: &str) -> Option<usize> {
        self.names.get(name).and_then(|n| self.at.get(*n)).and_then(|at| at.last()).copied()
    }

    /// The innermost of all.
    pub(super) fn innermost(&mut self) -> Option<&mut T> {
        self.open.last_mut().map(|(_, of)| of)
    }

    /// Whether the innermost of all is a `name`.
    pub(super) fn is_in(&self, name: &str) -> bool {
        self.last(name).is_some_and(|at| at + 1 == self.len())
    }

    fn last_of(&self, those: &[&str]) -> Option<usize> {
        those.iter().filter_map(|n| self.last(n)).max()
    }

    pub(super) fn push(&mut self, name: &str, of: T) {
        let n = match self.names.get(name) {
            Some(n) => *n,
            None => {
                self.names.insert(name.to_string(), self.at.len());
                self.at.push(Vec::new());
                self.at.len() - 1
            }
        };
        if let Some(at) = self.at.get_mut(n) {
            at.push(self.open.len());
        }
        self.open.push((n, of));
    }

    /// Ends the innermost, if it's further in than `than`.
    pub(super) fn pop(&mut self, than: usize) -> Option<T> {
        let (n, of) = if self.len() > than { self.open.pop() } else { None }?;
        // (One ended on its own isn't among those of its name.)
        if let Some(at) = self.at.get_mut(n).filter(|at| at.last() == Some(&self.open.len())) {
            at.pop();
        }
        Some(of)
    }

    /// Ends the innermost `name` alone, those in it left open; what it has, to say so in.
    fn end_alone(&mut self, name: &str) -> Option<&mut T> {
        let at = self.names.get(name).and_then(|n| self.at.get_mut(*n)).and_then(Vec::pop)?;
        self.open.get_mut(at).map(|(_, of)| of)
    }
}

/// Elements that say how words look: one left open goes on past the end of what it's in.
const LOOKS: &[&str] = &["a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u"];
/// The parts of a table, and what's in one: nothing in it ends what's around it.
const CELLS: &[&str] = &["td", "th", "caption"];
const PARTS: &[&str] = &["table", "tbody", "thead", "tfoot", "tr"];
/// Elements that aren't ended by the end of one around them that isn't a box.
const BOXES: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "button",
    "center",
    "dd",
    "details",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h",
    "head",
    "header",
    "hgroup",
    "html",
    "li",
    "listing",
    "main",
    "marquee",
    "menu",
    "nav",
    "object",
    "ol",
    "p",
    "pre",
    "section",
    "select",
    "summary",
    "template",
    "ul",
];
/// What a paragraph isn't ended by, though it's a box.
const IN_PARAGRAPHS: &[&str] = &["body", "button", "head", "html", "marquee", "object", "select", "template"];
/// Reopening one is making it again.
const AGAIN: usize = 16;

/// Which of [`LOOKS`] an element is, and all its tag says (its hash).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Looks {
    name: usize,
    says: u64,
}

/// An element open.
struct Element {
    /// How it says words look: `None` for one that says nothing of it.
    looks: Option<Looks>,
    /// Ended, with elements still open in it.
    ended: bool,
    /// How many were to be opened again when this one, a cell, began.
    again: usize,
}

/// How much there is to go through at a message's tags, as they come.
#[derive(Default)]
pub(super) struct Work {
    open: Open<Element>,
    ended: usize,
    /// Where the cells and tables open are, and the boxes and they: nothing outside the
    /// innermost is looked for.
    cells: Vec<usize>,
    boxes: Vec<usize>,
    /// Those that say how words look whose box ended before them: opened again in the next.
    again: Vec<Looks>,
    /// All of it so far.
    pub(super) done: usize,
}

impl Work {
    /// One more tag (`written` as it is), of an element `name`.
    pub(super) fn tag(&mut self, name: &str, end: bool, written: &str) {
        let name = if matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") { "h" } else { name };
        let here = self.cells.last().and_then(|at| self.open.open.get(*at)).map_or(0, |(_, e)| e.again);
        let again = self.again.len().saturating_sub(here);
        let through = (self.open.len() - self.ended).saturating_add(again.saturating_mul(AGAIN));
        self.done = self.done.saturating_add(through);
        if crate::html::void(name) {
            return;
        }
        if end { self.end(name, here) } else { self.start(name, written) }
    }

    fn start(&mut self, name: &str, written: &str) {
        let cell = self.cells.last().copied();
        // What it ends that's left open: the nearest of `of`, in the same cell.
        let nearest = |open: &Open<Element>, of: &[&str]| open.last_of(of).filter(|at| cell.is_none_or(|c| c < *at));
        let looks = LOOKS.iter().position(|l| *l == name);
        let celled = CELLS.contains(&name) || name == "table";
        let boxed = looks.is_none() && (celled || PARTS.contains(&name) || BOXES.contains(&name));
        match name {
            _ if looks.is_some() || !boxed => {
                if matches!(name, "a" | "nobr") && nearest(&self.open, &[name]).is_some() {
                    self.end_alone(name);
                } else if name == "option" && self.open.is_in(name) {
                    self.close(self.open.len() - 1, false);
                }
            }
            _ if name != "table" && (celled || PARTS.contains(&name)) => {
                if let Some(table) = self.open.last("table") {
                    let into = match name {
                        "tr" => self.open.last_of(&["tbody", "thead", "tfoot"]),
                        "td" | "th" => self.open.last("tr"),
                        _ => None,
                    };
                    self.close(into.unwrap_or(table).max(table) + 1, true);
                }
            }
            "li" => {
                let item = nearest(&self.open, &["li"]).filter(|at| nearest(&self.open, &["ul", "ol", "menu"]).is_none_or(|l| l < *at));
                item.into_iter().for_each(|at| self.close(at, false));
            }
            "dd" | "dt" => {
                let item = nearest(&self.open, &["dd", "dt"]).filter(|at| nearest(&self.open, &["dl"]).is_none_or(|l| l < *at));
                item.into_iter().for_each(|at| self.close(at, false));
            }
            _ => {}
        }
        if boxed
            && (name == "table" || !(celled || PARTS.contains(&name)))
            && !IN_PARAGRAPHS.contains(&name)
            && let Some(at) = nearest(&self.open, &["p"])
        {
            self.close(at, false);
        }
        if celled {
            self.cells.push(self.open.len());
        }
        if boxed {
            self.boxes.push(self.open.len());
        }
        let looks = looks.map(|name| {
            let mut says = DefaultHasher::new();
            written.hash(&mut says);
            Looks { name, says: says.finish() }
        });
        self.open.push(name, Element { looks, ended: false, again: self.again.len() });
    }

    fn end(&mut self, name: &str, here: usize) {
        let parts = PARTS.contains(&name) || CELLS.contains(&name);
        // (Only the table around a part of one keeps it from being ended.)
        let cell = if parts { self.open.last("table").filter(|_| name != "table") } else { self.cells.last().copied() };
        let at = self.open.last(name).filter(|at| cell.is_none_or(|c| c < *at));
        match at {
            Some(_) if LOOKS.contains(&name) => self.end_alone(name),
            Some(at) if parts || BOXES.contains(&name) => self.close(at, parts),
            Some(at) if self.boxes.last().is_none_or(|b| *b < at) => self.close(at, false),
            Some(_) => {}
            // One that would have been opened again.
            None => {
                let those = self.again.get(here..).unwrap_or_default();
                self.done = self.done.saturating_add(those.len());
                if let Some(i) = those.iter().rposition(|l| LOOKS.get(l.name) == Some(&name)) {
                    self.again.remove(here + i);
                }
            }
        }
    }

    fn end_alone(&mut self, name: &str) {
        if let Some(e) = self.open.end_alone(name) {
            e.ended = true;
            self.ended += 1;
        }
        while self.open.open.last().is_some_and(|(_, e)| e.ended) {
            self.pop(self.open.len() - 1);
        }
    }

    fn pop(&mut self, than: usize) -> Option<Element> {
        let e = self.open.pop(than)?;
        self.ended -= usize::from(e.ended);
        for those in [&mut self.cells, &mut self.boxes] {
            if those.last() == Some(&self.open.len()) {
                those.pop();
            }
        }
        Some(e)
    }

    /// Ends the elements from `at` in. `cells`: with a cell's end, nothing in it goes on.
    fn close(&mut self, at: usize, cells: bool) {
        let mut gone = Vec::new();
        let mut before = self.again.len();
        while let Some(e) = self.pop(at) {
            before = before.min(e.again);
            if let Some(looks) = e.looks.filter(|_| !e.ended && !cells) {
                gone.push(looks);
            }
        }
        if cells {
            self.again.truncate(before);
        }
        for one in gone.into_iter().rev() {
            // (No more than three alike are opened again.)
            self.done = self.done.saturating_add(self.again.len() / 8);
            if self.again.iter().filter(|a| **a == one).count() < 3 {
                self.again.push(one);
            }
        }
    }
}
