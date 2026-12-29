//! A message's style sheets as they're read for the text an AI agent gets (issue #255): what
//! hides words from its reader is found however it's written, as browsers read it: with CSS's
//! escapes and comments, by an attribute (`[title=x]`) and by an element's place
//! (`:nth-child(2)`, `.a + .b`; [`super::asks`]), in a sheet or an `@media` for the screen. What
//! can hide or show something and can't be told is told of, when it's for something the message
//! has ([`Sheet::unsure`]): a rule within a rule and `@supports`, which mail programs differ on,
//! `:has()`, a window's height. The layout reads sheets its own way ([`Sheet::parse`]).

use std::collections::HashSet;
use std::sync::Arc;

use super::hiding::{Block, block};
use super::media::{Is, screen};
use super::selectors::Not;
use super::tokens::{Part, Tok, Tokens};
use super::{Compound, Decl, El, MAX_CSS, MAX_RULES, Sheet, cut};

/// Whether declarations could hide the words of what they're for.
pub(crate) type Hides = fn(&[Decl]) -> bool;

/// A rule that isn't read.
#[derive(Debug)]
pub(super) struct Unread {
    /// The names it needs a message's elements to have (`tag`, `.class`, `#id`): with one it has
    /// nowhere, the rule is for nothing.
    needs: Vec<String>,
    /// It could hide something, not only show it.
    hides: bool,
}

/// What a rule's declarations could do.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Does {
    /// Hide something, or show it.
    hides: bool,
    shows: bool,
    /// Move it (`animation`).
    moves: bool,
}

/// The most rules not read that are kept.
const UNREAD_MAX: usize = 500;
/// Blocks within blocks, at most.
const NESTED_MAX: usize = 16;

/// Whether declarations could show words something else hides.
fn could_show(decls: &[Decl]) -> bool {
    decls.iter().any(|d| {
        !matches!(d.prop.as_str(), "line-height" | "color" | "-webkit-text-fill-color" | "animation" | "zoom" | "float" | "flex")
            && !d.prop.starts_with("padding")
            && !d.prop.starts_with("margin")
    })
}

/// The names in a selector outside its brackets, without its pseudo-classes'.
fn needs(sel: Part<'_>) -> Vec<String> {
    let mut names = Vec::new();
    let mut i = sel.from;
    let mut before: Option<&Tok> = None;
    while let Some(tok) = sel.get(i) {
        match tok {
            Tok::Hash(id, _) => names.push(format!("#{}", id.to_ascii_lowercase())),
            Tok::Ident(n) => match before {
                Some(Tok::Delim('.')) => names.push(format!(".{}", n.to_ascii_lowercase())),
                Some(Tok::Colon) => {}
                _ => names.push(n.to_ascii_lowercase()),
            },
            _ => {}
        }
        before = Some(tok);
        i = sel.after(i);
    }
    names
}

impl Sheet {
    /// The rules of a message's style `sheets`, each with whether it's for the screen, as
    /// [`Sheet::parse`], for the text an AI agent reads: read as browsers read them, and what
    /// isn't read that could hide something (as `hides` says) or show it kept for
    /// [`Sheet::unsure`].
    pub(crate) fn parse_all(sheets: &[(String, Is)], hides: Hides) -> Sheet {
        let mut sheet = Sheet { all: Some(hides), ..Sheet::default() };
        let mut left = MAX_CSS;
        for (css, is) in sheets {
            let read = cut(css, left);
            left = left.saturating_sub(read.len());
            if *is == Is::No {
                continue;
            }
            // (Each on its own: what one leaves open ends with it.)
            sheet.rules_in(Tokens::read(read).whole(), *is == Is::Yes, 0);
            if read.len() < css.len() {
                sheet.leave_rest();
            }
        }
        sheet
    }

    pub(crate) fn reads_all(&self) -> bool {
        self.all.is_some()
    }

    fn hides(&self, decls: &[Decl]) -> bool {
        self.all.is_some_and(|hides| hides(decls))
    }

    /// The rules in `css`; `sure`: they count.
    fn rules_in(&mut self, css: Part<'_>, sure: bool, nested: usize) {
        let mut i = css.from;
        while let Some(tok) = css.get(i) {
            if self.rules.len() >= MAX_RULES || nested > NESTED_MAX {
                self.leave_rest();
                return;
            }
            match tok {
                Tok::Space | Tok::Mark => i += 1,
                Tok::At(name) => {
                    let end = css.find(i + 1, |t| matches!(t, Tok::Semi | Tok::Open('{')));
                    // A sheet in the message itself. (One elsewhere is never asked for, here or in the
                    // window.)
                    if name == "import" && css.part(i + 1, end.unwrap_or(css.to)).in_data() {
                        self.leave_rest();
                    }
                    let Some(end) = end else { return };
                    if css.get(end) != Some(&Tok::Semi) {
                        self.at_rule(name, css.part(i + 1, end), css.inside(end), sure && css.closed(end), nested);
                    }
                    i = css.after(end);
                }
                _ => {
                    let Some(open) = css.find(i, |t| *t == Tok::Open('{')) else { return };
                    // What nothing closes (`'Arial; display: none }`) holds all that follows, and
                    // the window reads on.
                    if !css.closed(open) && css.part(open, css.to).text().to_ascii_lowercase().contains("none") {
                        self.leave_rest();
                    }
                    // (One nothing closes is no rule to the window, and one to browsers.)
                    self.rule(css.part(i, open), css.inside(open), sure && css.closed(open));
                    i = css.after(open);
                }
            }
        }
    }

    fn at_rule(&mut self, name: &str, head: Part<'_>, body: Part<'_>, sure: bool, nested: usize) {
        match name {
            "media" => match screen(head) {
                Is::No => {}
                is => self.rules_in(body, sure && is == Is::Yes, nested + 1),
            },
            // For what a program can do, or by how the page is laid out: mail programs differ.
            "supports" | "layer" | "container" | "scope" => self.rules_in(body, false, nested + 1),
            "keyframes" | "-webkit-keyframes" => {
                let decls = declared(body, 0);
                self.moving |= self.hides(&decls) || could_show(&decls);
            }
            // A font, paper, Word's lists, what no browser knows.
            _ => {}
        }
    }

    /// The rule `body` for what `head` lists.
    fn rule(&mut self, head: Part<'_>, body: Part<'_>, sure: bool) {
        let Block { decls, rules } = block(body);
        if !rules.is_empty() {
            // Rules within it, for something in what it's for or beside that.
            let inner: Vec<Decl> = rules.iter().flat_map(|r| declared(*r, 0)).collect();
            self.leave(Vec::new(), &inner);
        }
        if decls.is_empty() {
            return;
        }
        // One with rules in it is none to the window.
        let sure = sure && rules.is_empty();
        let list = head.listed();
        let mut read = Vec::with_capacity(list.len());
        let mut most = None;
        for sel in &list {
            // (Past one that makes the whole rule nothing, none need be read.)
            let one = if most == Some(Not::Css) { Err(Not::Css) } else { self.selector(*sel, 0) };
            most = most.max(one.as_ref().err().copied());
            read.push(one);
        }
        let decls: Arc<[Decl]> = decls.into();
        for (sel, one) in list.iter().zip(read) {
            if self.rules.len() >= MAX_RULES {
                self.leave_rest();
                return;
            }
            match (most, one) {
                // The window doesn't leave out the rest of a rule for it.
                (Some(Not::Css), _) => {
                    if let Some(parts) = super::selector(sel.text()) {
                        self.add_read(parts, decls.clone(), true);
                    }
                }
                (_, Ok(parts)) => self.add_read(parts, decls.clone(), !sure || most == Some(Not::Known)),
                (_, Err(_)) => self.leave(needs(*sel), &decls),
            }
        }
    }

    fn add_read(&mut self, parts: Vec<Compound>, decls: Arc<[Decl]>, doubted: bool) {
        let hides = self.hides(&decls);
        let beside = self.beside(&parts);
        self.asks_beside |= beside;
        // (One that hides what's in something is told by what's crossed: `may_hide_in`.)
        if beside || (parts.len() > 1 && !hides) {
            self.set_by_nesting.extend(decls.iter().map(|d| d.prop.clone()));
            // (Over an element's own `style`, which can hide it.)
            self.shows_over |= decls.iter().any(|d| d.important && matches!(d.prop.as_str(), "display" | "visibility" | "opacity" | "font-size"));
        }
        if hides {
            self.set_to_hide.extend(decls.iter().map(|d| d.prop.clone()));
            self.hiding.extend(parts.iter().map(|p| Compound { conditions: 0, ..p.clone() }));
        }
        let does = Does { hides, shows: could_show(&decls), moves: decls.iter().any(|d| d.prop == "animation") };
        self.add(parts, decls, doubted);
        if let Some(rule) = self.rules.last_mut() {
            rule.does = does;
        }
    }

    /// Of the rules for an element, those that count; the others are noted.
    pub(super) fn counted<'r>(&self, mut rules: Vec<&'r super::Rule>) -> Vec<&'r super::Rule> {
        if self.reads_all() {
            rules.retain(|r| {
                if r.doubted {
                    let (hides, shows) = self.doubts.get();
                    self.doubts.set((hides || r.does.hides, shows || r.does.shows));
                }
                !r.doubted
            });
            if self.moving && rules.iter().any(|r| r.does.moves) {
                self.moved.set(true);
            }
        }
        rules
    }

    /// Notes what an element's own `style` has to do with the sheet: it can be moved.
    pub(crate) fn note_own(&self, style: &str) {
        if self.moving && super::hiding_declarations(style).iter().any(|d| d.prop == "animation") {
            self.moved.set(true);
        }
        if super::hides_in_window(style) {
            self.doubts.set((true, self.doubts.get().1));
        }
    }

    /// A rule that isn't read, setting `decls` for what has the names it `needs`.
    fn leave(&mut self, needs: Vec<String>, decls: &[Decl]) {
        let hides = self.hides(decls);
        if self.unread.len() > UNREAD_MAX || !(hides || could_show(decls)) {
            return;
        }
        let needs = if self.unread.len() < UNREAD_MAX { needs } else { Vec::new() };
        self.unread.push(Unread { needs, hides: hides || self.unread.len() == UNREAD_MAX });
    }

    /// Something after this isn't read at all.
    fn leave_rest(&mut self) {
        if self.unread.last().is_none_or(|n| !(n.needs.is_empty() && n.hides)) {
            self.unread.push(Unread { needs: Vec::new(), hides: true });
        }
    }

    /// Whether a rule could hide `e`, or something for being in it or after it: told by its tag,
    /// classes and id alone.
    pub(crate) fn may_hide_in(&self, e: &El) -> bool {
        self.hiding.iter().any(|p| !self.work.take(p.cost(e)) || p.matches(e))
    }

    /// Whether a rule that wasn't read could hide something of a message with these `names`: its
    /// elements' tags, `.class`es and `#id`s, in lower case; or, with something `hidden`, show it.
    /// Told once its rules are applied: some can have cost too much to follow; and with its
    /// elements not nested as they should be (`tidy`), a browser may count them otherwise than
    /// they're counted here.
    pub(crate) fn unsure(&self, names: &HashSet<String>, tidy: bool, hidden: bool) -> bool {
        let by_nesting = self.shows_over || !self.set_by_nesting.is_disjoint(&self.set_to_hide);
        let (hides, shows) = self.doubts.get();
        self.work.over()
            || (by_nesting && !tidy)
            || hides
            || (shows && hidden)
            || self.moved.get()
            || self.unread.iter().any(|u| (u.hides || hidden) && u.needs.iter().all(|n| names.contains(n)))
    }
}

/// Every declaration in `body`, those of the rules in it too.
fn declared(body: Part<'_>, nested: usize) -> Vec<Decl> {
    let Block { mut decls, rules } = block(body);
    if nested < NESTED_MAX {
        decls.extend(rules.into_iter().flat_map(|r| declared(r, nested + 1)));
    }
    decls
}
