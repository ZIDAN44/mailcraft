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

    /// How many `name` there are.
    fn count(&self, name: &str) -> usize {
        self.names.get(name).and_then(|n| self.at.get(*n)).map_or(0, Vec::len)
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
/// What looks go neither into nor past, as a cell.
const APART: &[&str] = &["applet", "marquee", "object", "template"];
/// What the end tag of a look started outside doesn't reach out of (it does nothing there), though
/// the look goes on into it and past it.
const BOUNDS: &[&str] = &["select", "foreignobject", "desc", "mi", "mo", "mn", "ms", "mtext", "annotation-xml"];
/// Elements that aren't ended by the end of one around them that isn't a box.
const BOXES: &[&str] = &[
    "address",
    "applet",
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
const IN_PARAGRAPHS: &[&str] = &["applet", "body", "button", "head", "html", "marquee", "object", "select", "template"];
/// What goes on at a message's tags takes, in nanoseconds, as measured (`too_deep`'s limit is one
/// of them): what's plain is left alone, however much of it there is (a log of two thousand lines
/// that each leave a `<span>` open), and what a browser too is slow at isn't.
///
/// At each tag, for each element open: a box; one that says how its words look; any other.
const BOX: usize = 10;
const STYLED: usize = 7;
const PLAIN: usize = 2;
/// Where one that says how words look starts, for each of those going on: it's looked for among
/// them.
const LISTED: usize = 130;
/// One opened again, and a `<font>`.
pub(super) const AGAIN: usize = 7_000;
const AGAIN_FONT: usize = 2_400;
/// A byte of text, for each element it's struck out by: the converter puts a mark on every letter
/// for each, and on the marks before it.
pub(super) const STRUCK: usize = 2_500;
/// A line of words, for each quote or list it's in and each element that says how it looks: the
/// converter writes it again for each it's in, with all that's said of it.
pub(super) const QUOTED: usize = 7;
pub(super) const QUOTES: &[&str] = &["blockquote", "ul", "ol", "dd"];
/// Those alike that go on at most.
const ALIKE: usize = 3;

/// Which of [`LOOKS`] an element is, and all its tag says (its hash).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Looks {
    name: usize,
    says: u64,
    plain: bool,
}

/// Whether the tag `written`, of an element `name`, says how its words look.
pub(super) fn styled(name: &str, written: &str) -> bool {
    let says = |what: &[u8]| written.as_bytes().windows(what.len()).any(|w| w.eq_ignore_ascii_case(what));
    !matches!(name, "font" | "a" | "nobr" | "small" | "big" | "tt") && LOOKS.contains(&name) || says(b"style") || says(b"color") || says(b"href")
}

/// An element open.
struct Element {
    /// How it says words look: `None` for one that says nothing of it.
    looks: Option<Looks>,
    /// What it takes at each tag in it ([`BOX`]).
    takes: usize,
    /// It says how the words in it look.
    styled: bool,
    /// Ended, with elements still open in it.
    ended: bool,
    /// A cell, or [`APART`]: nothing in it goes on past it, and nothing goes on into it.
    cell: bool,
}

/// Those that say how words look in one cell, or outside any, that go on until they're ended.
#[derive(Default)]
struct List {
    /// How many there are of each, of which no more than [`ALIKE`] count.
    alike: HashMap<Looks, usize>,
    len: usize,
    /// Those whose box ended before them: opened again where words or an element come next.
    again: Vec<Looks>,
}

impl List {
    fn add(&mut self, one: Looks) {
        let n = self.alike.entry(one).or_default();
        self.len += usize::from(*n < ALIKE);
        *n += 1;
    }

    fn remove(&mut self, one: Looks) {
        if let Some(n) = self.alike.get_mut(&one).filter(|n| **n > 0) {
            *n -= 1;
            self.len = self.len.saturating_sub(usize::from(*n < ALIKE));
        }
    }

    /// Ends the last `name` that would have been opened again; whether there was one.
    fn end(&mut self, name: &str) -> bool {
        let Some(i) = self.again.iter().rposition(|l| LOOKS.get(l.name) == Some(&name)) else { return false };
        let one = self.again.remove(i);
        self.remove(one);
        true
    }
}

/// How much there is to go through at a message's tags, as they come.
#[derive(Default)]
pub(super) struct Work {
    open: Open<Element>,
    /// What all of them that aren't ended take at a tag.
    takes: usize,
    /// How many of those say how the words in them look.
    styled: usize,
    /// Where the cells and tables open are, and the boxes and they: nothing outside the
    /// innermost is looked for.
    cells: Vec<usize>,
    boxes: Vec<usize>,
    /// Outside any cell, and in each open.
    outside: List,
    within: Vec<List>,
    /// All of it so far.
    pub(super) done: usize,
}

impl Work {
    fn list(&mut self) -> &mut List {
        self.within.last_mut().unwrap_or(&mut self.outside)
    }

    fn does(&mut self, each: usize, times: usize) {
        self.done = self.done.saturating_add(each.saturating_mul(times));
    }

    /// So many bytes of text come.
    pub(super) fn text(&mut self, long: usize) {
        if long > 0 && !PARTS.iter().any(|p| self.open.is_in(p)) {
            self.open_again();
        }
        self.does(STRUCK.saturating_mul(self.open.count("s") + self.open.count("del")), long);
    }

    /// Those are words, on a line of their own.
    pub(super) fn line(&mut self) {
        let quotes: usize = QUOTES.iter().map(|q| self.open.count(q)).sum();
        self.does(QUOTED.saturating_mul(quotes), self.styled);
    }

    /// One more tag (`written` as it is), of an element `name`.
    pub(super) fn tag(&mut self, name: &str, end: bool, written: &str) {
        let name = if matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") { "h" } else { name };
        self.does(1, self.takes);
        match end {
            _ if crate::html::void(name) => {}
            true => self.end(name),
            false => self.start(name, written),
        }
    }

    /// Those that go on are opened again.
    fn open_again(&mut self) {
        let those = std::mem::take(&mut self.list().again);
        for one in those {
            let name = LOOKS.get(one.name).copied().unwrap_or_default();
            self.does(if name == "font" { AGAIN_FONT } else { AGAIN }, 1);
            let takes = if one.plain { PLAIN } else { STYLED };
            self.push(name, Element { looks: Some(one), takes, styled: !one.plain, ended: false, cell: false });
        }
    }

    fn push(&mut self, name: &str, e: Element) {
        self.takes = self.takes.saturating_add(e.takes);
        self.styled = self.styled.saturating_add(usize::from(e.styled));
        self.open.push(name, e);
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
                // (One in it that's to be opened again too.)
                if matches!(name, "a" | "nobr") && !self.list().end(name) && nearest(&self.open, &[name]).is_some() {
                    self.end_alone(name);
                } else if name == "option" && self.open.is_in(name) {
                    self.close(self.open.len() - 1);
                }
                self.open_again();
            }
            _ if name != "table" && (celled || PARTS.contains(&name)) => {
                if let Some(table) = self.open.last("table") {
                    let into = match name {
                        "tr" => self.open.last_of(&["tbody", "thead", "tfoot"]),
                        "td" | "th" => self.open.last("tr"),
                        _ => None,
                    };
                    self.close(into.unwrap_or(table).max(table) + 1);
                }
            }
            "li" => {
                let item = nearest(&self.open, &["li"]).filter(|at| nearest(&self.open, &["ul", "ol", "menu"]).is_none_or(|l| l < *at));
                item.into_iter().for_each(|at| self.close(at));
            }
            "dd" | "dt" => {
                let item = nearest(&self.open, &["dd", "dt"]).filter(|at| nearest(&self.open, &["dl"]).is_none_or(|l| l < *at));
                item.into_iter().for_each(|at| self.close(at));
            }
            _ => {}
        }
        if boxed
            && (name == "table" || !(celled || PARTS.contains(&name)))
            && !IN_PARAGRAPHS.contains(&name)
            && let Some(at) = nearest(&self.open, &["p"])
        {
            self.close(at);
        }
        let apart = APART.contains(&name);
        if celled || apart {
            self.cells.push(self.open.len());
        }
        if boxed {
            self.boxes.push(self.open.len());
        }
        let styled = styled(name, written);
        let plain = !boxed && !styled;
        let looks = looks.map(|name| {
            let mut says = DefaultHasher::new();
            written.hash(&mut says);
            Looks { name, says: says.finish(), plain }
        });
        if let Some(one) = looks {
            let had = self.list().len;
            self.does(LISTED, had);
            self.list().add(one);
        }
        let cell = CELLS.contains(&name) || apart;
        if cell {
            self.within.push(List::default());
        }
        let takes = if boxed {
            BOX
        } else if plain {
            PLAIN
        } else {
            STYLED
        };
        self.push(name, Element { looks, takes, styled, ended: false, cell });
    }

    fn end(&mut self, name: &str) {
        let parts = PARTS.contains(&name) || CELLS.contains(&name);
        // (Only the table around a part of one keeps it from being ended.)
        let cell = if parts { self.open.last("table").filter(|_| name != "table") } else { self.cells.last().copied() };
        let at = self.open.last(name).filter(|at| cell.is_none_or(|c| c < *at || c == *at && APART.contains(&name)));
        match at {
            Some(at) if LOOKS.contains(&name) && self.open.last_of(BOUNDS).is_some_and(|b| at < b) => {}
            Some(_) if LOOKS.contains(&name) => self.end_alone(name),
            Some(at) if parts || BOXES.contains(&name) => self.close(at),
            Some(at) if self.boxes.last().is_none_or(|b| *b < at) => self.close(at),
            Some(_) => {}
            // One that would have been opened again.
            None => {
                let those = self.list().again.len();
                self.does(1, those);
                self.list().end(name);
            }
        }
    }

    fn end_alone(&mut self, name: &str) {
        if let Some(e) = self.open.end_alone(name) {
            e.ended = true;
            self.takes = self.takes.saturating_sub(e.takes);
            self.styled = self.styled.saturating_sub(usize::from(e.styled));
            if let Some(one) = e.looks {
                self.list().remove(one);
            }
        }
        while self.open.open.last().is_some_and(|(_, e)| e.ended) {
            self.pop(self.open.len() - 1);
        }
    }

    fn pop(&mut self, than: usize) -> Option<Element> {
        let e = self.open.pop(than)?;
        if !e.ended {
            self.takes = self.takes.saturating_sub(e.takes);
            self.styled = self.styled.saturating_sub(usize::from(e.styled));
        }
        for those in [&mut self.cells, &mut self.boxes] {
            if those.last() == Some(&self.open.len()) {
                those.pop();
            }
        }
        if e.cell {
            self.within.pop();
        }
        Some(e)
    }

    /// Ends the elements from `at` in: those in it that say how words look go on, but for a
    /// cell's.
    fn close(&mut self, at: usize) {
        let mut gone = Vec::new();
        while let Some(e) = self.pop(at) {
            if e.cell {
                gone.clear();
            }
            gone.extend(e.looks.filter(|_| !e.ended));
        }
        for one in gone.into_iter().rev() {
            let those = self.list().again.len();
            self.does(1, those);
            let again = &mut self.list().again;
            if again.iter().filter(|a| **a == one).count() < ALIKE {
                again.push(one);
            }
        }
    }
}
