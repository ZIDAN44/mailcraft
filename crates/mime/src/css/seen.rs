//! A message's styles as they're read for the text an AI agent gets (issue #255): what hides words
//! from its reader is found however it's written, with CSS's escapes and comments, by an attribute
//! (`[title=x]`) and by an element's place (`:nth-child(2)`, `.a + .b`; [`super::asks`]), as the
//! window's flowing text and browsers read it; and a rule that could hide something but isn't
//! read is told of, when it's for something the message has ([`Sheet::unsure`]): a rule within a
//! rule and `@supports`, which mail programs differ on, `:has()`, `:lang()`. The layout reads
//! them its own way ([`super::declarations`]).

use std::collections::HashSet;

use super::asks::{STEPS_MAX, Test};
use super::{Compound, Decl, El, Sheet, declaration, selector};

/// A condition on an element's attributes: `[name]`, or `[name=value]` with the character before
/// its `=` (a space: none), and whether capitals make no difference (`[name=value i]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Condition {
    pub(super) name: String,
    value: Option<(char, String)>,
    any_case: bool,
}

/// Whether declarations could hide the words of what they're for.
pub(crate) type Hides = fn(&[Decl]) -> bool;

/// The names a rule that isn't read needs a message's elements to have (`tag`, `.class`, `#id`):
/// with one it has nowhere, the rule hides nothing.
pub(super) type Needs = Vec<String>;

/// Where a selector's conditions stand in it as it's read, by their number; and what a character
/// written as an escape stands as, so that it's part of a name (`.a\:b`) and not syntax.
const PLACE: u32 = 0xF_0000;
const ESCAPED: u32 = 0xF_1000;
const ESCAPED_MAX: u32 = 0xE000;
/// The most conditions a sheet's rules have between them: each is told for every element.
const CONDITIONS_MAX: usize = 64;
/// The most rules not read that are kept.
const UNREAD_MAX: usize = 500;

/// What a character of a selector stands for, past itself.
pub(super) enum Named {
    Condition(usize),
    Char(char),
}

pub(super) fn named(c: char) -> Option<Named> {
    let n = u32::from(c);
    if let Some(n) = n.checked_sub(ESCAPED) {
        return char::from_u32(n).map(Named::Char);
    }
    n.checked_sub(PLACE).and_then(|n| usize::try_from(n).ok()).map(Named::Condition)
}

pub(super) fn in_name(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_'
}

/// `text` with its escapes read (`d\69splay`, `\:`): one of a name's characters as itself, any
/// other standing for itself ([`named`]). `None` when it can't be.
fn unescaped(text: &str) -> Option<String> {
    if text.chars().any(|c| u32::from(c) >= PLACE) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut code = None;
        for _ in 0..6 {
            let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) else { break };
            code = Some(code.unwrap_or(0u32) * 16 + d);
            chars.next();
        }
        let c = match code {
            Some(n) => {
                chars.next_if(|c| c.is_whitespace());
                char::from_u32(n).filter(|c| *c != '\0')?
            }
            None => chars.next()?,
        };
        let n = u32::from(c);
        out.push(if in_name(c) { c } else { char::from_u32(ESCAPED + Some(n).filter(|n| *n < ESCAPED_MAX)?)? });
    }
    Some(out)
}

/// How far what starts `rest` goes on as one piece, whatever's in it: an escape, or a string (to
/// its quote, or the end of its line).
fn piece(rest: &str) -> Option<usize> {
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    match first {
        '\\' => Some(chars.next().map_or(1, |(i, c)| i + c.len_utf8())),
        '"' | '\'' => {
            let mut escaped = false;
            for (i, c) in chars {
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '\n' => return Some(i),
                    c if c == first => return Some(i + 1),
                    _ => {}
                }
            }
            Some(rest.len())
        }
        _ => None,
    }
}

/// `css` without its comments: not what looks like one in a string or an address
/// (`url(https://x.example/*/a.png)`).
pub(super) fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(c) = rest.chars().next() {
        let len = if let Some(len) = piece(rest) {
            len
        } else if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.find("*/").and_then(|e| comment.get(e + 2..)).unwrap_or("");
            continue;
        } else if rest.get(..4).is_some_and(|u| u.eq_ignore_ascii_case("url(")) {
            // One in quotes is a string, come to next.
            let bare = !rest.get(4..).unwrap_or("").trim_start().starts_with(['"', '\'']);
            if bare { rest.find(')').map_or(rest.len(), |e| e + 1) } else { 4 }
        } else {
            c.len_utf8()
        };
        out.push_str(rest.get(..len).unwrap_or(""));
        rest = rest.get(len..).unwrap_or("");
    }
    out
}

/// A declaration block's declarations, as [`super::declarations`] gives them, read as CSS has it:
/// parted at a `;` that's in no string and no brackets, and their escapes read once they are (one
/// can't part them, nor end a name). One that has any other character for an escape isn't a word
/// CSS knows (`display: none\9`).
pub(crate) fn declarations(block: &str) -> Vec<Decl> {
    let block = without_comments(block);
    let mut found = Vec::new();
    let (mut start, mut at, mut inside) = (0usize, 0usize, 0usize);
    let mut take = |text: &str, whole: bool| {
        let read = |t: &str| unescaped(t).filter(|t| !t.chars().any(|c| u32::from(c) >= PLACE));
        // Brackets left open take all that follows with them.
        let Some((k, v)) = text.split_once(':').filter(|_| whole) else { return };
        found.extend(read(k).zip(read(v)).and_then(|(k, v)| declaration(&k, &v)));
    };
    while let Some(rest) = block.get(at..).filter(|r| !r.is_empty()) {
        let c = rest.chars().next().unwrap_or(' ');
        let len = piece(rest).unwrap_or(c.len_utf8());
        match c {
            '(' => inside += 1,
            ')' => inside = inside.saturating_sub(1),
            ';' if inside == 0 => {
                take(block.get(start..at).unwrap_or(""), true);
                start = at + 1;
            }
            _ => {}
        }
        at += len;
    }
    take(block.get(start..).unwrap_or(""), inside == 0);
    found
}

/// The selectors of a list: parted at a `,` that's in no string and no brackets.
pub(super) fn listed(list: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let (mut start, mut at, mut inside) = (0usize, 0usize, 0usize);
    while let Some(rest) = list.get(at..).filter(|r| !r.is_empty()) {
        let c = rest.chars().next().unwrap_or(' ');
        match c {
            '(' | '[' => inside += 1,
            ')' | ']' => inside = inside.saturating_sub(1),
            ',' if inside == 0 => {
                found.push(list.get(start..at).unwrap_or(""));
                start = at + 1;
            }
            _ => {}
        }
        at += piece(rest).unwrap_or(c.len_utf8());
    }
    found.push(list.get(start..).unwrap_or(""));
    found
}

impl Condition {
    /// `[name="value"]`, without its brackets.
    pub(super) fn read(text: &str) -> Option<Condition> {
        // (Escaped characters stand for themselves in a value.)
        let plain = |t: &str| t.chars().map(|c| if let Some(Named::Char(c)) = named(c) { c } else { c }).collect::<String>();
        let word = |n: &str| !n.is_empty() && n.chars().all(|c| in_name(c) || matches!(named(c), Some(Named::Char(_))));
        let Some((name, value)) = text.split_once('=') else {
            let name = text.trim();
            return word(name).then(|| Condition { name: plain(name), value: None, any_case: false });
        };
        let op = name.chars().next_back().filter(|c| "~|^$*".contains(*c)).unwrap_or(' ');
        let name = name.strip_suffix(op).unwrap_or(name).trim();
        let value = value.trim();
        // A letter after it says whether capitals make a difference.
        let (value, any_case) = match value.char_indices().next_back() {
            Some((i, c @ ('i' | 'I' | 's' | 'S'))) if value.get(..i).is_some_and(|v| v.ends_with(['"', '\'']) || v.trim_end() != v) => {
                (value.get(..i)?.trim_end(), c.eq_ignore_ascii_case(&'i'))
            }
            _ => (value, false),
        };
        let quoted = ['"', '\''].iter().find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q));
        // One unquoted is a word.
        let value = quoted.or_else(|| word(value).then_some(value)).filter(|v| !v.contains(['"', '\'']))?;
        word(name).then(|| Condition { name: plain(name), value: Some((op, plain(value))), any_case })
    }

    pub(super) fn met(&self, has: &str) -> bool {
        let Some((op, v)) = &self.value else { return true };
        let (lower, small) = if self.any_case { (has.to_ascii_lowercase(), v.to_ascii_lowercase()) } else { Default::default() };
        let (has, v) = if self.any_case { (lower.as_str(), &small) } else { (has, v) };
        match op {
            // Nothing is in, or starts or ends with, no value.
            '~' | '^' | '$' | '*' if v.is_empty() => false,
            '~' => has.split_whitespace().any(|w| w == v),
            '|' => has.strip_prefix(v.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('-')),
            '^' => has.starts_with(v.as_str()),
            '$' => has.ends_with(v.as_str()),
            '*' => has.contains(v.as_str()),
            _ => has == v,
        }
    }
}

/// A selector outside its brackets.
fn outside(sel: &str) -> String {
    let mut inside = 0usize;
    let mut out = String::with_capacity(sel.len());
    for c in sel.chars() {
        match c {
            '[' | '(' => inside += 1,
            ']' | ')' => {
                inside = inside.saturating_sub(1);
                out.push(' ');
            }
            c if inside == 0 => out.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    out
}

/// The names in a selector ([`outside`] its brackets), without its pseudo-classes'.
fn needs(sel: &str) -> Needs {
    let mut names: Needs = Vec::new();
    let mut name = String::new();
    for c in sel.chars().chain([' ']) {
        match named(c) {
            Some(Named::Char(c)) => name.push(c),
            _ if in_name(c) => name.push(c),
            _ => {
                if !matches!(name.as_str(), "" | "." | "#") && !name.starts_with(':') {
                    names.push(std::mem::take(&mut name));
                }
                name.clear();
                if matches!(c, '.' | '#' | ':') {
                    name.push(c);
                }
            }
        }
    }
    names
}

impl Sheet {
    /// As [`Sheet::parse`], for the text an AI agent reads: conditions on attributes read too, and
    /// what isn't read that could hide something (as `hides` says) kept for [`Sheet::unsure`].
    pub(crate) fn parse_all(css: &str, hides: Hides) -> Sheet {
        Sheet::parsed(css, Some(hides))
    }

    pub(crate) fn reads_all(&self) -> bool {
        self.all.is_some()
    }

    /// The declarations of an element's own `style`, as this sheet's are read.
    pub(crate) fn own(&self, style: &str) -> Vec<Decl> {
        if self.reads_all() { declarations(style) } else { super::declarations(style) }
    }

    /// A selector with all it asks read, or `None` when it uses what still isn't supported.
    pub(super) fn selector_all(&mut self, text: &str) -> Option<Vec<Compound>> {
        let text = unescaped(text)?;
        self.selector_in(&text, 0)
    }

    /// [`Sheet::selector_all`] once its escapes are read, `nested` selectors deep.
    pub(super) fn selector_in(&mut self, text: &str, nested: usize) -> Option<Vec<Compound>> {
        let mut plain = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(i) = rest.find(['[', ':']) {
            plain.push_str(rest.get(..i)?);
            let inside = rest.get(i + 1..)?;
            let mut asks = Vec::new();
            rest = if rest.get(i..)?.starts_with('[') {
                let end = inside.find(']')?;
                asks.push(self.attribute(inside.get(..end)?)?);
                inside.get(end + 1..)?
            } else {
                self.pseudo(inside, &mut asks, nested)?
            };
            for n in asks {
                plain.push(char::from_u32(PLACE + u32::try_from(n).ok()?)?);
            }
        }
        plain.push_str(rest);
        selector(&plain, true)
    }

    /// The place of `test` among the sheet's: each is there once.
    pub(super) fn asks(&mut self, test: Test) -> Option<usize> {
        let n = self.conditions.iter().position(|t| *t == test).unwrap_or(self.conditions.len());
        if n >= CONDITIONS_MAX {
            return None;
        }
        if n == self.conditions.len() {
            self.conditions.push(test);
        }
        Some(n)
    }

    /// A rule whose selector isn't read; `hides`: it could hide something.
    pub(super) fn leave_rule(&mut self, sel: &str, hides: bool) {
        if !(self.reads_all() && hides) || self.unread.len() > UNREAD_MAX {
            return;
        }
        let sel = unescaped(sel).map(|s| outside(&s)).unwrap_or_default();
        // One for what the pointer is over, or for words of its own before or after an element,
        // hides nothing of the message as it's read.
        if [":hover", ":active", ":focus", ":before", ":after", ":visited"].iter().any(|p| sel.contains(p)) {
            return;
        }
        self.unread.push(if self.unread.len() < UNREAD_MAX { needs(&sel) } else { Needs::new() });
    }

    /// A block that isn't read: one of rules within a rule, or for what a program can do
    /// (`@supports`). Not one for another screen, for paper, a font or Word's lists.
    pub(super) fn leave_block(&mut self, head: &str, body: &str) {
        let head = head.to_ascii_lowercase();
        let known = ["@media", "@font-face", "@page", "@keyframes", "@list", "@-"].iter().any(|k| head.starts_with(k));
        if !known && self.all.is_some_and(|hides| body.split(['{', '}']).any(|part| hides(&declarations(part)))) {
            self.leave_rest();
        }
    }

    /// Something after this isn't read at all.
    pub(super) fn leave_rest(&mut self) {
        if self.reads_all() && self.unread.last().is_none_or(|n| !n.is_empty()) {
            self.unread.push(Needs::new());
        }
    }

    /// Whether a rule could hide `e`, or something for being in it or after it: told by its tag,
    /// classes and id alone.
    pub(crate) fn may_hide_in(&self, e: &El) -> bool {
        let steps = self.steps.get().saturating_add(self.hiding.len());
        self.steps.set(steps);
        steps >= STEPS_MAX || self.hiding.iter().any(|p| p.matches(e))
    }

    /// Whether a rule that wasn't read could hide something of a message with these `names`: its
    /// elements' tags, `.class`es and `#id`s, in lower case. Told once its rules are applied: some
    /// can have cost too much to follow; and with its elements not nested as they should be
    /// (`tidy`), a browser may count them otherwise than they're counted here.
    pub(crate) fn unsure(&self, names: &HashSet<String>, tidy: bool) -> bool {
        let by_nesting = self.shows_over || !self.set_by_nesting.is_disjoint(&self.set_to_hide);
        self.steps.get() >= STEPS_MAX || (by_nesting && !tidy) || self.unread.iter().any(|n| n.iter().all(|n| names.contains(n)))
    }
}
