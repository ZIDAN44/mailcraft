//! Selectors read as browsers read them, for the text an AI agent reads ([`super::seen`], issue
//! #255): by an attribute (`[title=x]`), an element's place (`:nth-child(2)`), other selectors
//! (`:not(.a)`). One CSS doesn't know drops its whole rule there; one it knows and that isn't
//! followed here (`:has()`, `:lang()`) is told of.

use super::asks::{Kind, NESTED_MAX, Test, Weight};
use super::tokens::{Part, Tok};
use super::{Compound, Joined, Sheet};

/// Parts of one selector, at most.
const PARTS_MAX: usize = 32;

/// Why a selector isn't read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Not {
    /// It's CSS, and isn't followed here.
    Followed,
    /// Some browsers know it, or none: its whole rule may count for nothing.
    Known,
    /// It's no CSS: its whole rule counts for nothing.
    Css,
}

type Read<T> = Result<T, Not>;

/// A condition on an element's attributes: `[name]`, or `[name=value]` with the character before
/// its `=` (a space: none), and whether capitals make no difference (`[name=value i]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Condition {
    pub(super) name: String,
    value: Option<(char, String)>,
    any_case: bool,
}

/// Attributes whose values HTML has no capitals make a difference in.
fn any_case(name: &str) -> bool {
    matches!(
        name,
        "align"
            | "alink"
            | "axis"
            | "bgcolor"
            | "charset"
            | "clear"
            | "color"
            | "compact"
            | "dir"
            | "direction"
            | "disabled"
            | "face"
            | "frame"
            | "hreflang"
            | "http-equiv"
            | "lang"
            | "language"
            | "link"
            | "media"
            | "method"
            | "nowrap"
            | "noshade"
            | "rel"
            | "rev"
            | "rules"
            | "scope"
            | "shape"
            | "target"
            | "text"
            | "type"
            | "valign"
            | "vlink"
    )
}

impl Condition {
    /// `name="value"`, what's in its brackets.
    fn read(inside: Part<'_>) -> Read<Condition> {
        let words = inside.words();
        let tok = |at: usize| words.get(at).and_then(|i| inside.get(*i));
        let Some(Tok::Ident(name)) = tok(0) else { return Err(Not::Css) };
        let name = name.to_ascii_lowercase();
        let (op, at) = match (tok(1), tok(2)) {
            (None, _) => return Ok(Condition { name, value: None, any_case: false }),
            (Some(Tok::Delim('=')), _) => (' ', 2),
            // (Written as one: `~ =` is none.)
            (Some(Tok::Delim(c @ ('~' | '|' | '^' | '$' | '*'))), Some(Tok::Delim('='))) if words.get(1).map(|i| i + 1) == words.get(2).copied() => {
                (*c, 3)
            }
            // In a namespace.
            (Some(Tok::Delim('|')), _) => return Err(Not::Followed),
            _ => return Err(Not::Css),
        };
        let Some(Tok::Ident(value) | Tok::Str(value)) = tok(at) else { return Err(Not::Css) };
        let any_case = match tok(at + 1) {
            None => any_case(&name),
            Some(Tok::Ident(i)) if i.eq_ignore_ascii_case("i") => true,
            Some(Tok::Ident(s)) if s.eq_ignore_ascii_case("s") => false,
            _ => return Err(Not::Css),
        };
        if words.len() > at + 2 {
            return Err(Not::Css);
        }
        Ok(Condition { name, value: Some((op, value.clone())), any_case })
    }

    pub(super) fn met(&self, has: &str) -> bool {
        let Some((op, v)) = &self.value else { return true };
        let (lower, small) = if self.any_case { (has.to_ascii_lowercase(), v.to_ascii_lowercase()) } else { Default::default() };
        let (has, v) = if self.any_case { (lower.as_str(), &small) } else { (has, v) };
        match op {
            // Nothing is in, or starts or ends with, no value.
            '~' | '^' | '$' | '*' if v.is_empty() => false,
            '~' => has.split_ascii_whitespace().any(|w| w == v),
            '|' => has.strip_prefix(v.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('-')),
            '^' => has.starts_with(v.as_str()),
            '$' => has.ends_with(v.as_str()),
            '*' => has.contains(v.as_str()),
            _ => has == v,
        }
    }
}

/// `2n + 1`, `odd`, `3`: `a` and `b` of `an + b`, told by its tokens, as CSS tells them: comments
/// and escapes in it are none (`n/**/+/**/2`, `\6e`), and numbers past what's counted are as good
/// as the last that is.
fn an_plus_b(of: Part<'_>) -> Option<(i32, i32)> {
    let of = of.trimmed();
    let toks: Vec<(&Tok, &str)> = (of.from..of.to).filter_map(|i| of.get(i).map(|t| (t, of.part(i, i + 1).text()))).collect();
    // Whole numbers alone: no point in them, nor an `e`.
    let whole = |n: f32, text: &str| {
        let digits = text.trim_start_matches(['+', '-']);
        let digits = digits.get(..digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len()))?;
        let rest = text.trim_start_matches(['+', '-']).get(digits.len()..)?;
        let exact = !digits.is_empty() && !rest.starts_with('.') && !rest.starts_with(['e', 'E']);
        // (Read again: a number of the tokens' has seven digits.)
        exact.then(|| digits.parse::<i32>().unwrap_or(i32::MAX) * if n.is_sign_negative() { -1 } else { 1 })
    };
    let signed = |text: &str| text.starts_with(['+', '-']);
    // What follows the `n`: nothing, or a sign and digits, together or apart.
    let after = |rest: &[(&Tok, &str)]| -> Option<i32> {
        let rest: Vec<&(&Tok, &str)> = rest.iter().filter(|(t, _)| **t != Tok::Space).collect();
        match rest.as_slice() {
            [] => Some(0),
            [(Tok::Num(n, u), text)] if u.is_empty() && signed(text) => whole(*n, text),
            [(Tok::Delim(sign @ ('+' | '-')), _), (Tok::Num(n, u), text)] if u.is_empty() && !signed(text) => {
                whole(*n, text).map(|n| if *sign == '-' { -n } else { n })
            }
            _ => None,
        }
    };
    // The `n` and what's in one name with it: `n`, `n-` (its number follows), `n-3`.
    let named = |a: i32, name: &str, rest: &[(&Tok, &str)]| -> Option<(i32, i32)> {
        let tail = name.strip_prefix('n')?;
        if tail.is_empty() {
            return Some((a, after(rest)?));
        }
        let digits = tail.strip_prefix('-')?;
        if digits.is_empty() {
            let rest: Vec<&(&Tok, &str)> = rest.iter().filter(|(t, _)| **t != Tok::Space).collect();
            return match rest.as_slice() {
                [(Tok::Num(n, u), text)] if u.is_empty() && !signed(text) => Some((a, -whole(*n, text)?)),
                _ => None,
            };
        }
        let known = rest.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
        known.then(|| (a, -digits.parse::<i32>().unwrap_or(i32::MAX)))
    };
    let (first, rest) = toks.split_first()?;
    match first {
        (Tok::Num(n, u), text) if u.is_empty() => rest.is_empty().then(|| whole(*n, text)).flatten().map(|b| (0, b)),
        (Tok::Num(n, u), text) => named(whole(*n, text)?, u, rest),
        // (`+n`, nothing between them.)
        (Tok::Delim('+'), _) => match rest.split_first()? {
            ((Tok::Ident(w), _), rest) if !w.starts_with('-') => named(1, &w.to_ascii_lowercase(), rest),
            _ => None,
        },
        (Tok::Ident(w), _) => match w.to_ascii_lowercase().as_str() {
            "odd" if rest.is_empty() => Some((2, 1)),
            "even" if rest.is_empty() => Some((2, 0)),
            w => match w.strip_prefix('-') {
                Some(w) => named(-1, w, rest),
                None => named(1, w, rest),
            },
        },
        _ => None,
    }
}

/// Pseudo-classes CSS has that aren't followed here.
fn known_class(name: &str) -> bool {
    matches!(
        name,
        "has"
            | "lang"
            | "dir"
            | "checked"
            | "disabled"
            | "enabled"
            | "required"
            | "optional"
            | "valid"
            | "invalid"
            | "user-valid"
            | "user-invalid"
            | "in-range"
            | "out-of-range"
            | "read-only"
            | "read-write"
            | "placeholder-shown"
            | "default"
            | "indeterminate"
            | "defined"
            | "fullscreen"
            | "modal"
            | "open"
            | "popover-open"
            | "autofill"
            | "-webkit-autofill"
            | "-webkit-any"
            | "host"
            | "nth-last-child"
    )
}

/// One pseudo-class or pseudo-element, and what follows it.
struct Pseudo {
    kinds: Vec<Kind>,
    /// It counts for nothing in how heavy its selector is (`:where`).
    weightless: bool,
    after: usize,
}

impl Sheet {
    /// The selector `text` is, or why it isn't read; `nested` selectors deep.
    pub(super) fn selector(&mut self, text: Part<'_>, nested: usize) -> Read<Vec<Compound>> {
        let mut parts: Vec<Compound> = Vec::new();
        let mut me: Option<Compound> = None;
        let mut joined = Joined::Within;
        let mut i = text.from;
        // White space before this: the next one is another element, if no sign says how.
        let mut apart = false;
        while let Some(tok) = text.get(i) {
            let (at, next) = (i, text.after(i));
            let sign = match tok {
                Tok::Space => {
                    apart = true;
                    i = next;
                    continue;
                }
                Tok::Delim('>') => Some(Joined::Child),
                Tok::Delim('+') => Some(Joined::Next),
                Tok::Delim('~') => Some(Joined::After),
                _ => None,
            };
            if (sign.is_some() || apart)
                && let Some(done) = me.take()
            {
                parts.push(done);
            }
            if let Some(sign) = sign {
                // One between two parts: `> a` and `a > > b` say nothing.
                if parts.is_empty() || joined != Joined::Within {
                    return Err(Not::Css);
                }
                (joined, apart, i) = (sign, false, next);
                continue;
            }
            if parts.len() >= PARTS_MAX {
                return Err(Not::Followed);
            }
            apart = false;
            let first = me.is_none();
            let c = me.get_or_insert_with(|| Compound { joined: std::mem::take(&mut joined), ..Default::default() });
            i = next;
            match tok {
                Tok::Ident(tag) if first => c.tag = Some(tag.to_ascii_lowercase()),
                Tok::Delim('*') if first => {}
                Tok::Delim('.') => {
                    let Some(Tok::Ident(class)) = text.get(next) else { return Err(Not::Css) };
                    let class = class.to_ascii_lowercase();
                    match c.classes.contains(&class) {
                        true => c.more = heavier(c.more, (0, 1, 0)),
                        false => c.classes.push(class),
                    }
                    i = next + 1;
                }
                Tok::Hash(id, true) => {
                    let id = id.to_ascii_lowercase();
                    match &c.id {
                        None => c.id = Some(id),
                        Some(had) if *had == id => c.more = heavier(c.more, (1, 0, 0)),
                        // Two at once: nothing has.
                        Some(_) => return Err(Not::Followed),
                    }
                }
                Tok::Open('[') => {
                    let test = Test::of(Kind::Attribute(Condition::read(text.inside(at))?));
                    self.asks(c, test)?;
                }
                Tok::Colon => {
                    let pseudo = self.pseudo(text, next, nested)?;
                    i = pseudo.after;
                    for kind in pseudo.kinds {
                        let mut test = Test::of(kind);
                        self.weigh(&mut test, pseudo.weightless);
                        self.asks(c, test)?;
                    }
                }
                // In a namespace, or in the rule around this one.
                Tok::Delim('|' | '&') => return Err(Not::Followed),
                _ => return Err(Not::Css),
            }
        }
        parts.extend(me);
        if parts.is_empty() || joined != Joined::Within { Err(Not::Css) } else { Ok(parts) }
    }

    /// The pseudo-class or pseudo-element at `at`, past its `:`.
    fn pseudo(&mut self, text: Part<'_>, at: usize, nested: usize) -> Read<Pseudo> {
        let after = text.after(at);
        let one = |kinds: Vec<Kind>| Ok(Pseudo { kinds, weightless: false, after });
        let nth = |a, b, last, of_type| Kind::Nth { a, b, last, of_type };
        let (name, inside) = match text.get(at) {
            Some(Tok::Colon) => {
                let after = text.after(at + 1);
                let name = match text.get(at + 1) {
                    Some(Tok::Ident(n) | Tok::Function(n)) => n.to_ascii_lowercase(),
                    _ => return Err(Not::Css),
                };
                return element(&name, nested).map(|kinds| Pseudo { kinds, weightless: false, after });
            }
            Some(Tok::Ident(n)) => (n.to_ascii_lowercase(), None),
            Some(Tok::Function(n)) => (n.clone(), Some(text.inside(at))),
            _ => return Err(Not::Css),
        };
        match (name.as_str(), inside) {
            ("first-child", None) => one(vec![nth(0, 1, false, false)]),
            ("last-child", None) => one(vec![nth(0, 1, true, false)]),
            ("only-child", None) => one(vec![nth(0, 1, false, false), nth(0, 1, true, false)]),
            ("first-of-type", None) => one(vec![nth(0, 1, false, true)]),
            ("last-of-type", None) => one(vec![nth(0, 1, true, true)]),
            ("only-of-type", None) => one(vec![nth(0, 1, false, true), nth(0, 1, true, true)]),
            ("nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type", Some(which)) => {
                let (last, of_type) = (name.contains("last"), name.contains("type"));
                let of = which.find(which.from, |t| matches!(t, Tok::Ident(o) if o.eq_ignore_ascii_case("of")));
                let (a, b) = an_plus_b(which.part(which.from, of.unwrap_or(which.to))).ok_or(Not::Css)?;
                match of {
                    None => one(vec![nth(a, b, last, of_type)]),
                    Some(_) if of_type => Err(Not::Css),
                    Some(_) if last => Err(Not::Followed),
                    Some(at) => {
                        let of = self.list(which.part(at + 1, which.to), nested, false)?;
                        one(vec![Kind::NthOf { a, b, of }])
                    }
                }
            }
            ("empty", None) => one(vec![Kind::Empty]),
            ("root" | "scope", None) => one(vec![Kind::Root]),
            ("is" | "where", Some(of)) => {
                let of = self.list(of, nested, true)?;
                Ok(Pseudo { kinds: vec![Kind::Any { of, not: false }], weightless: name == "where", after })
            }
            ("not", Some(of)) => one(vec![Kind::Any { of: self.list(of, nested, false)?, not: true }]),
            ("link" | "any-link" | "-webkit-any-link", None) => one(vec![Kind::Link]),
            ("hover" | "active" | "focus" | "focus-within" | "focus-visible" | "visited" | "target" | "target-within", None) => {
                one(vec![Kind::Never])
            }
            ("before" | "after" | "first-line" | "first-letter", None) => {
                element(&name, nested).map(|kinds| Pseudo { kinds, weightless: false, after })
            }
            (name, _) if known_class(name) => Err(Not::Followed),
            _ => Err(Not::Known),
        }
    }

    /// The selectors of a list in a pseudo-class; one CSS doesn't know left out when that's how
    /// it's read (`forgiving`: `:is()`).
    fn list(&mut self, list: Part<'_>, nested: usize, forgiving: bool) -> Read<Vec<Vec<Compound>>> {
        if nested >= NESTED_MAX {
            return Err(Not::Followed);
        }
        let mut found = Vec::new();
        for one in list.listed() {
            match self.selector(one, nested + 1) {
                Ok(s) => found.push(s),
                Err(Not::Css) if forgiving => {}
                Err(not) => return Err(not),
            }
        }
        Ok(found)
    }

    /// How heavy a condition with selectors in it is: as the heaviest of them.
    fn weigh(&self, test: &mut Test, weightless: bool) {
        if let Kind::Any { of, .. } | Kind::NthOf { of, .. } = &test.kind {
            let most: Weight = of.iter().map(|s| self.weight(s)).max().unwrap_or_default();
            let one = u16::from(matches!(test.kind, Kind::NthOf { .. }));
            test.beside = test.beside || of.iter().any(|s| self.beside(s));
            test.weight = if weightless { (0, 0, 0) } else { heavier(most, (0, one, 0)) };
        }
    }

    /// `c` asks for `test`: each is there once for the sheet, and once for each part of a
    /// selector, however often it's written.
    fn asks(&mut self, c: &mut Compound, test: Test) -> Read<()> {
        let n = self.conditions.iter().position(|t| *t == test).unwrap_or(self.conditions.len());
        let Some(bit) = u32::try_from(n).ok().and_then(|n| 1u64.checked_shl(n)) else { return Err(Not::Followed) };
        if c.conditions & bit != 0 {
            c.more = heavier(c.more, test.weight);
        }
        c.conditions |= bit;
        if n == self.conditions.len() {
            self.conditions.push(test);
        }
        Ok(())
    }
}

pub(super) fn heavier(a: Weight, b: Weight) -> Weight {
    (a.0.saturating_add(b.0), a.1.saturating_add(b.1), a.2.saturating_add(b.2))
}

/// A pseudo-element: what's drawn beside an element's words is none of the message's.
fn element(name: &str, nested: usize) -> Read<Vec<Kind>> {
    match name {
        _ if nested > 0 => Err(Not::Css),
        "before"
        | "after"
        | "marker"
        | "placeholder"
        | "selection"
        | "backdrop"
        | "file-selector-button"
        | "cue"
        | "spelling-error"
        | "grammar-error"
        | "target-text"
        | "highlight" => Ok(vec![Kind::Never]),
        name if name.starts_with("-webkit-") => Ok(vec![Kind::Never]),
        "first-line" | "first-letter" | "details-content" | "part" | "slotted" => Err(Not::Followed),
        _ => Err(Not::Known),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_counted_as_css_counts_them() {
        for (text, want) in [
            ("2", Some((0, 2))),
            ("+3", Some((0, 3))),
            ("odd", Some((2, 1))),
            (" EVEN ", Some((2, 0))),
            ("n", Some((1, 0))),
            ("-n + 3", Some((-1, 3))),
            ("2n+1", Some((2, 1))),
            ("2n +1", Some((2, 1))),
            ("-2n-1", Some((-2, -1))),
            ("+n", Some((1, 0))),
            ("", None),
            ("x", None),
            ("2n1", None),
            ("2n 1", None),
            ("1 2", None),
            ("+ 3", None),
            ("2 n", None),
            ("2n + -1", None),
            ("+-2", None),
            ("1.5", None),
            ("1e2", None),
            ("2.0n", None),
            ("n2", None),
            ("2/**/n", None),
            ("n-", None),
            // As the tokens are, whatever is between them or however they're written.
            ("n/**/+/**/2", Some((1, 2))),
            ("\\6e", Some((1, 0))),
            ("e\\76 en", Some((2, 0))),
            ("2\\6e +1", Some((2, 1))),
            ("n-3", Some((1, -3))),
            ("n- 3", Some((1, -3))),
            ("-n-/**/3", Some((-1, -3))),
            ("+ n", None),
            ("99999999999", Some((0, i32::MAX))),
            ("-n+99999999999", Some((-1, i32::MAX))),
        ] {
            assert_eq!(an_plus_b(super::super::tokens::Tokens::read(text).whole()), want, "{text}");
        }
    }
}
