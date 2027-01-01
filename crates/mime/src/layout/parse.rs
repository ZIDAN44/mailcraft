//! Reading a message's HTML into the layout's small tree: html5ever's tokenizer, with what a
//! browser closes on its own (a cell ends at the next, a row at the next row); sizes, depth and
//! counts capped.

use std::cell::{Cell, RefCell};

use html5ever::TokenizerResult;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::{BufferQueue, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};

use super::settled::Nesting;
use super::*;

/// Elements that never have content.
pub(crate) fn void(tag: &str) -> bool {
    crate::html::void(tag)
}

/// Elements a `<head>` holds (as HTML has them, and Office's settings: `<xml>`, `<o:…>`); any other
/// ends one left open ([`Sink::close_head`]).
fn in_head(tag: &str) -> bool {
    matches!(tag, "meta" | "link" | "style" | "script" | "title" | "base" | "noscript" | "template" | "basefont" | "bgsound" | "xml" | "head")
        || tag.contains(':')
}

/// Builds the tree from tokens.
struct Sink {
    stack: RefCell<Vec<Node>>,
    nodes: Cell<usize>,
    /// The tables Outlook's own copy leaves open are marked ([`crate::html::OUTLOOK_TABLE`]).
    marks: bool,
    /// Just past [`crate::html::OUTLOOK_MARK`]: the next token is the table it marks.
    marked: Cell<bool>,
    /// The tree reads otherwise than the HTML would ([`Tree::reshaped`]).
    reshaped: Cell<bool>,
    /// Whether a browser would nest the elements as they are here.
    nesting: Nesting,
    /// More elements than are read ([`MAX_NODES`]), or nested deeper ([`MAX_OPEN`]).
    capped: Cell<bool>,
    /// The page is one read as old ones were ([`blocks::lined::quirks`]).
    quirks: bool,
    /// Once capped, the rest isn't read: the tree isn't used ([`parse_as`]).
    stop: bool,
}

/// A message's HTML read into the tree ([`parse_as`]).
pub(super) struct Tree {
    pub(super) root: Node,
    /// What's written from the tree reads otherwise than the HTML it came from: `<plaintext>`, or
    /// Outlook's marks in text.
    pub(super) reshaped: bool,
    /// Its elements are nested as a browser has them ([`Nesting`]).
    pub(super) tidy: bool,
}

/// What a paragraph outside isn't ended from: one in it is its own.
const HOLDS_ITS_OWN: &[&str] = &["td", "th", "table", "caption", "button", "object", "applet", "marquee", "template"];

/// What nothing outside is ended from.
const HOLDS_ANY: &[&str] = &["td", "th", "table", "caption", "object", "applet", "marquee", "template"];

/// Whether a paragraph is open just here, as a browser reads it: a box in one ended it there.
fn in_paragraph(stack: &[Node]) -> bool {
    let in_it = |n: &&Node| n.tag == "p" || !(HOLDS_ITS_OWN.contains(&n.tag.as_str()) || settled::ends_paragraph(&n.tag));
    stack.iter().rev().take_while(in_it).any(|n| n.tag == "p")
}

/// Whether `tag` is a part of a table with none open: no tag to a browser, its end tag neither.
fn stray_row(tag: &str, stack: &[Node]) -> bool {
    matches!(tag, "td" | "th" | "tr" | "tbody" | "thead" | "tfoot") && !stack.iter().any(|n| n.tag == "table")
}

/// Whether what's open hides what's in it.
fn hides(stack: &[Node]) -> bool {
    stack.iter().any(|n| *n.hides.get_or_init(|| n.hidden()))
}

impl Sink {
    fn close_to(&self, stack: &mut Vec<Node>, depth: usize) {
        while stack.len() > depth.max(1) {
            if let Some(n) = stack.pop()
                && let Some(parent) = stack.last_mut()
            {
                parent.kids.push(Kid::El(n));
            }
        }
    }

    /// Close the open elements down to (and including) the nearest `tag`, stopping at `stop`.
    /// `ended`: by an end tag, of an element that should be open.
    fn close(&self, stack: &mut Vec<Node>, tags: &[&str], stop: &[&str], ended: bool) {
        let found = stack.iter().rposition(|n| tags.contains(&n.tag.as_str()));
        let barrier = stack.iter().rposition(|n| stop.contains(&n.tag.as_str()));
        if let Some(i) = found
            && barrier.is_none_or(|b| b < i)
        {
            self.nesting.ended(stack.get_mut(i..).unwrap_or_default());
            self.close_to(stack, i);
        } else if ended {
            self.nesting.not_ended(stack, found);
        }
    }

    /// Whether `tag` ends a paragraph in `stack` where something hides what's in it, as a browser
    /// reads it (an old page's table stays in it). Something around the paragraph too: left open, the
    /// paragraph kept that from ending, and all the rest of a message was hidden with its preheader.
    fn ends_hidden(&self, stack: &[Node], tag: &str) -> bool {
        settled::ends_paragraph(tag) && (tag != "table" || !self.quirks) && in_paragraph(stack) && hides(stack)
    }

    /// Ends the paragraph that's open: what was open in it that says how words look goes on after
    /// it, as a browser has it, hidden if it was.
    fn end_paragraph(&self, stack: &mut Vec<Node>) {
        /// Each kept at most so many times, and so many in all.
        const SAME: usize = 3;
        const MOST: usize = 8;
        let goes_on =
            |tag: &str| matches!(tag, "a" | "b" | "big" | "code" | "em" | "font" | "i" | "nobr" | "s" | "small" | "strike" | "strong" | "tt" | "u");
        let last = |tags: &[&str]| stack.iter().rposition(|n| tags.contains(&n.tag.as_str()));
        let Some(p) = last(&["p"]).filter(|p| last(HOLDS_ITS_OWN).is_none_or(|s| s < *p)) else { return };
        let mut on: Vec<Node> = Vec::new();
        for n in stack.iter().skip(p + 1).rev().filter(|n| goes_on(&n.tag)) {
            if (on.len() < MOST || n.hidden()) && on.iter().filter(|o| o.tag == n.tag && o.attrs == n.attrs).count() < SAME {
                on.push(Node { tag: n.tag.clone(), attrs: n.attrs.clone(), crossed: true, ..Default::default() });
            }
        }
        self.close(stack, &["p"], HOLDS_ITS_OWN, false);
        if stack.len().saturating_add(on.len()) < MAX_OPEN {
            self.nodes.set(self.nodes.get().saturating_add(on.len()));
            stack.extend(on.into_iter().rev());
        }
    }

    /// Content put straight in a table or a row, outside a cell, goes in a cell of its own, in a
    /// row of its own when it isn't in one: the open table part is read for rows and cells only,
    /// and it was left out (#122: a newsletter's column of boxes in a table its Outlook copy
    /// opens around them, every section an empty cell). A browser moves such content before the
    /// table; Outlook draws it where it is, as here. The cell ends with the next row or cell, or
    /// the table, as a written one does.
    fn cell_for_stray(&self, stack: &mut Vec<Node>) {
        let implied: &[&str] = match stack.last().map(|n| n.tag.as_str()) {
            Some("table" | "tbody" | "thead" | "tfoot") => &["tr", "td"],
            Some("tr") => &["td"],
            _ => &[],
        };
        if !implied.is_empty() {
            self.nesting.moved_out(stack);
        }
        for tag in implied {
            if stack.len() >= MAX_OPEN {
                return;
            }
            self.nodes.set(self.nodes.get().saturating_add(1));
            stack.push(Node { tag: (*tag).into(), ..Default::default() });
        }
    }

    /// A `<head>` left open ends at what isn't a head's: a tag ([`in_head`]) or words straight in
    /// it (#389: a help desk's lines before the description's `<body>` were read as the head's,
    /// and hidden with it). Only one open just there: words in its `<title>` or `<style>` are
    /// theirs.
    fn close_head(&self, stack: &mut Vec<Node>) {
        if stack.len() > 1 && stack.last().is_some_and(|n| n.tag == "head") {
            self.close_to(stack, stack.len() - 1);
        }
    }

    /// An attribute's value, without Outlook's marks when they're read ([`unmarked`]).
    fn unmarked<'a>(&self, value: &'a str) -> std::borrow::Cow<'a, str> {
        let mark = crate::html::OUTLOOK_MARK;
        match self.marks && value.contains(mark) {
            true => {
                self.reshaped.set(true);
                std::borrow::Cow::Owned(value.replace(mark, ""))
            }
            false => std::borrow::Cow::Borrowed(value),
        }
    }

    /// A cap is reached: when the tree is read no further, the rest is read as text, left out.
    fn capped(&self) -> TokenSinkResult<()> {
        self.capped.set(true);
        match self.stop {
            true => TokenSinkResult::Plaintext,
            false => TokenSinkResult::Continue,
        }
    }
}

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        if self.stop && self.capped.get() {
            return TokenSinkResult::Continue;
        }
        let mut stack = self.stack.borrow_mut();
        // Whether this token follows Outlook's mark (an error read in the table's tag aside).
        let marked = match token {
            Token::ParseError(_) => false,
            _ => self.marked.replace(false),
        };
        match token {
            Token::TagToken(tag) => {
                let name = tag.name.to_string().to_ascii_lowercase();
                match tag.kind {
                    TagKind::StartTag => {
                        self.nodes.set(self.nodes.get().saturating_add(1));
                        if self.nodes.get() > MAX_NODES {
                            return self.capped();
                        }
                        // What isn't a head's ends a head left open, as a browser reads it.
                        if !in_head(&name) {
                            self.close_head(&mut stack);
                        }
                        // (In what's hidden it ended that.)
                        let stray = stray_row(&name, &stack);
                        if stray && hides(&stack) {
                            return TokenSinkResult::Continue;
                        }
                        // What a new cell, row or table part implies: the open one ends.
                        match name.as_str() {
                            "td" | "th" => self.close(&mut stack, &["td", "th"], &["tr", "table"], false),
                            "tr" => self.close(&mut stack, &["tr"], &["table"], false),
                            "tbody" | "thead" | "tfoot" => self.close(&mut stack, &["tbody", "thead", "tfoot"], &["table"], false),
                            // (One in a box in a paragraph ended that, and the box with it.)
                            "p" if in_paragraph(&stack) => self.end_paragraph(&mut stack),
                            // (One that hides what's in it hid the next, and all after it.)
                            "button" => self.close(&mut stack, &["button"], HOLDS_ANY, false),
                            // (One in a term of a hidden one's ends nothing: it ended that, and was seen.)
                            "li" if hides(&stack) => {
                                let stop = ["td", "th", "table", "ul", "ol", "div", "dl", "dt", "dd", "blockquote", "center"];
                                self.close(&mut stack, &["li"], &stop, false);
                            }
                            "li" => self.close(&mut stack, &["li"], &["td", "th", "table", "ul", "ol", "div"], false),
                            // (A box ends a paragraph: one that hides what's in it hid the box too.)
                            _ if self.ends_hidden(&stack, &name) => self.end_paragraph(&mut stack),
                            _ => {}
                        }
                        let crossed = self.nesting.starts(&mut stack, &name, tag.self_closing);
                        // What a table may hold outside its cells, as a browser leaves it there;
                        // anything else is content, put in a cell ([`Sink::cell_for_stray`]).
                        let in_table = matches!(
                            name.as_str(),
                            "tr" | "td"
                                | "th"
                                | "tbody"
                                | "thead"
                                | "tfoot"
                                | "caption"
                                | "colgroup"
                                | "col"
                                | "style"
                                | "script"
                                | "template"
                                | "form"
                        ) || (name == "input"
                            && tag.attrs.iter().any(|a| &*a.name.local == "type" && a.value.eq_ignore_ascii_case("hidden")));
                        if !in_table {
                            self.cell_for_stray(&mut stack);
                        } else if matches!(name.as_str(), "td" | "th")
                            && matches!(stack.last().map(|n| n.tag.as_str()), Some("table" | "tbody" | "thead" | "tfoot"))
                            && stack.len() < MAX_OPEN
                        {
                            // A cell with no row: in one, as a browser reads it.
                            self.nodes.set(self.nodes.get().saturating_add(1));
                            stack.push(Node { tag: "tr".into(), ..Default::default() });
                        }
                        let outlooks = self.marks && marked && name == "table";
                        let mut attrs: Vec<(String, String)> = tag
                            .attrs
                            .iter()
                            .map(|a| (a.name.local.to_string().to_ascii_lowercase(), self.unmarked(&a.value).into_owned()))
                            // Only MailCraft marks Outlook's tables.
                            .filter(|(k, _)| k != crate::html::OUTLOOK_TABLE)
                            .collect();
                        if outlooks {
                            attrs.push((crate::html::OUTLOOK_TABLE.to_string(), String::new()));
                        }
                        let mut node = Node { tag: name.clone(), attrs, crossed, ..Default::default() };
                        // (Nor does one hide what's after it.)
                        if stray && node.hidden() {
                            node = Node { tag: name.clone(), crossed, ..Default::default() };
                        }
                        if void(&name) || tag.self_closing {
                            if let Some(parent) = stack.last_mut() {
                                parent.kids.push(Kid::El(node));
                            }
                        } else if stack.len() < MAX_OPEN {
                            stack.push(node);
                        } else if self.stop {
                            return self.capped();
                        } else {
                            self.capped.set(true);
                        }
                        // Written as ended in a drawing, it is, and has none.
                        if tag.self_closing && stack.iter().any(|n| matches!(n.tag.as_str(), "svg" | "math")) {
                            return TokenSinkResult::Continue;
                        }
                        // Their content is text, not markup: up to their closing tag, or all the
                        // rest for `<plaintext>`, which nothing closes.
                        return match name.as_str() {
                            "style" | "title" | "textarea" | "xmp" | "iframe" | "noembed" | "noframes" => {
                                TokenSinkResult::RawData(html5ever::tokenizer::states::RawKind::Rawtext)
                            }
                            "script" => TokenSinkResult::RawData(html5ever::tokenizer::states::RawKind::ScriptData),
                            "plaintext" => {
                                self.reshaped.set(true);
                                TokenSinkResult::Plaintext
                            }
                            _ => TokenSinkResult::Continue,
                        };
                    }
                    TagKind::EndTag => {
                        if stray_row(&name, &stack) && hides(&stack) {
                            return TokenSinkResult::Continue;
                        }
                        let stop: &[&str] = match name.as_str() {
                            "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" => &["table"],
                            "table" => &[],
                            // (A list's item isn't ended from a list in it.)
                            "li" => &["td", "th", "table", "ul", "ol"],
                            // (Across a box it ends nothing: one that hides what's in it, outside,
                            // was ended by the end of another inside.)
                            "span" | "sup" | "sub" | "ins" | "del" | "cite" | "q" | "label" | "abbr" | "mark" | "kbd" | "samp" | "var" => {
                                &["td", "th", "table", "div", "p", "li", "ul", "ol", "blockquote", "center"]
                            }
                            _ => &["td", "th", "table"],
                        };
                        self.close(&mut stack, &[name.as_str()], stop, true);
                    }
                }
            }
            Token::CommentToken(c) if self.marks => {
                let mark = crate::html::OUTLOOK_MARK.strip_prefix("<!--").and_then(|m| m.strip_suffix("-->"));
                self.marked.set(mark == Some(&*c));
            }
            Token::CharacterTokens(t) => {
                // Words outside a table's cells too; the spaces between its tags stay where they are.
                if !t.trim().is_empty() {
                    self.close_head(&mut stack);
                    self.cell_for_stray(&mut stack);
                }
                if let Some(top) = stack.last_mut() {
                    match top.kids.last_mut() {
                        Some(Kid::Text(s)) => s.push_str(&t),
                        _ => top.kids.push(Kid::Text(t.to_string())),
                    }
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

/// `html` read into the tree, as far as it's read: past [`MAX_NODES`] elements, or [`MAX_OPEN`]
/// deep, the elements are left out (their text is still read).
pub(super) fn parse(html: &str) -> Node {
    build(html, false, false).0.root
}

/// [`parse`], the tables in Outlook's own copy marked or not (`marks`); `None` when it reaches a
/// cap, and the rest isn't read: a tree that leaves elements out isn't written out again (found
/// in review: the paragraphs past the elements read ran together, and the tables past those
/// nested ever deeper were read a cell to a line).
pub(super) fn parse_as(html: &str, marks: bool) -> Option<Tree> {
    let (tree, capped) = build(html, marks, true);
    (!capped).then_some(tree)
}

/// The tree, and whether it reached a cap (`stop`: the rest isn't read then).
fn build(html: &str, marks: bool, stop: bool) -> (Tree, bool) {
    let sink = Sink {
        stack: RefCell::new(vec![Node { tag: "#root".into(), ..Default::default() }]),
        nodes: Cell::new(0),
        marks,
        marked: Cell::new(false),
        reshaped: Cell::new(false),
        nesting: Nesting::default(),
        capped: Cell::new(false),
        quirks: blocks::lined::quirks(html),
        stop,
    };
    let tok = Tokenizer::new(sink, TokenizerOpts::default());
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from(html));
    while let TokenizerResult::Script(()) = tok.feed(&queue) {}
    tok.end();
    let mut stack = tok.sink.stack.take();
    tok.sink.close_to(&mut stack, 1);
    let mut root = stack.pop().unwrap_or_default();
    let unmarked = marks && unmarked(&mut root);
    (Tree { root, reshaped: tok.sink.reshaped.get() || unmarked, tidy: tok.sink.nesting.tidy() }, tok.sink.capped.get())
}

/// Outlook's marks ([`crate::html::OUTLOOK_MARK`]) in the tree's text: a conditional comment's
/// copy put where what's written is text (a text box's, `<plaintext>`'s), which would show them
/// as words (found in review: a text box showed `<!--mso-->`). Left out, as they are from
/// attributes ([`Sink::unmarked`]). Whether there were any.
fn unmarked(root: &mut Node) -> bool {
    let mark = crate::html::OUTLOOK_MARK;
    let mut any = false;
    let mut todo: Vec<&mut Node> = vec![root];
    while let Some(n) = todo.pop() {
        for k in n.kids.iter_mut() {
            match k {
                Kid::Text(t) if t.contains(mark) => {
                    *t = t.replace(mark, "");
                    any = true;
                }
                Kid::El(e) => todo.push(e),
                Kid::Text(_) => {}
            }
        }
    }
    any
}
