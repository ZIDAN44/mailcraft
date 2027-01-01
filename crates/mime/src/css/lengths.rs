//! How long a CSS length is, however it's written: in any unit, or worked out (`calc()`,
//! `clamp()`). For the text an AI agent reads ([`super::seen`], issue #255): text sized `clamp(…)`
//! or `3vw` in a box of `font-size: 0` can be seen, and was taken for hidden with it.

use super::SCREEN;
use super::tokens::{Part, Tok};

/// How high the screen is taken to be, for lengths told by it.
const SCREEN_HIGH: f32 = 768.0;
/// Sums within sums, at most.
const NESTED_MAX: usize = 16;
/// Longer than this is as good as this.
const FAR: f32 = 1e6;

/// What a value comes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Length {
    Px(f32),
    /// It's a length, and how long can't be told here (`var(--x)`).
    Unknown,
    /// CSS knows no such length: the declaration counts for nothing.
    Wrong,
}

/// What lengths are told by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct By {
    /// The size of the text, for `em`.
    pub(crate) em: f32,
    /// What a share (`%`) is of.
    pub(crate) whole: f32,
}

/// Pixels in one of `unit`.
fn unit(unit: &str, by: By) -> Option<f32> {
    Some(match unit {
        "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        "em" | "ic" => by.em,
        "ex" | "ch" | "cap" => by.em / 2.0,
        "lh" => by.em * 1.2,
        "rem" | "ric" => 16.0,
        "rex" | "rch" | "rcap" => 8.0,
        "rlh" => 19.2,
        "%" => by.whole / 100.0,
        "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" | "vmax" | "svmax" | "lvmax" | "dvmax" | "cqw" | "cqi" | "cqmax" => {
            SCREEN / 100.0
        }
        "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" | "vmin" | "svmin" | "lvmin" | "dvmin" | "cqh" | "cqb" | "cqmin" => {
            SCREEN_HIGH / 100.0
        }
        _ => return None,
    })
}

/// Functions a value can be whose answer isn't worked out.
fn untold(name: &str) -> bool {
    matches!(
        name,
        "var"
            | "env"
            | "attr"
            | "if"
            | "abs"
            | "sign"
            | "round"
            | "mod"
            | "rem"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "pow"
            | "sqrt"
            | "hypot"
            | "log"
            | "exp"
            | "calc-size"
            | "anchor"
            | "anchor-size"
            | "random"
            | "progress"
    )
}

/// How long `value` says something is; a bare number is one of pixels when `bare`, as it is on
/// pages that don't say they follow the standard, and in MailCraft's window.
pub(super) fn length(value: Part<'_>, by: By, bare: bool) -> Length {
    let value = value.trimmed();
    match value.only() {
        Some(Tok::Num(n, u)) if u.is_empty() => {
            if bare || *n == 0.0 {
                Length::Px(*n)
            } else {
                Length::Wrong
            }
        }
        Some(Tok::Num(n, u)) => unit(u, by).map_or(Length::Wrong, |px| Length::Px((n * px).clamp(-FAR, FAR))),
        Some(Tok::Function(_)) => match (Sum { by }).function(value, 0) {
            Ok(Num { n, length: true }) => Length::Px(n.clamp(-FAR, FAR)),
            Ok(_) | Err(Length::Wrong) => Length::Wrong,
            Err(_) => Length::Unknown,
        },
        _ => Length::Wrong,
    }
}

/// A number, or a share of one (`40%`), worked out.
pub(super) fn number(value: Part<'_>) -> Length {
    let value = value.trimmed();
    match value.only() {
        Some(Tok::Num(n, u)) if u.is_empty() => Length::Px(*n),
        Some(Tok::Num(n, u)) if u == "%" => Length::Px(n / 100.0),
        // (A share in it is of one.)
        Some(Tok::Function(_)) => match (Sum { by: By { em: 0.0, whole: 1.0 } }).function(value, 0) {
            Ok(n) => Length::Px(n.n),
            Err(l) => l,
        },
        _ => Length::Wrong,
    }
}

#[derive(Clone, Copy)]
struct Num {
    n: f32,
    length: bool,
}

/// A sum being worked out; its errors are [`Length::Unknown`] and [`Length::Wrong`].
struct Sum {
    by: By,
}

impl Sum {
    /// The function `f` is.
    fn function(&self, f: Part<'_>, nested: usize) -> Result<Num, Length> {
        let Some(Tok::Function(name)) = f.get(f.from) else { return Err(Length::Wrong) };
        if untold(name) || nested > NESTED_MAX {
            return Err(Length::Unknown);
        }
        let inside = f.inside(f.from);
        if name == "calc" || name == "-webkit-calc" {
            return self.sum(inside, nested + 1);
        }
        if !matches!(name.as_str(), "min" | "max" | "clamp") {
            return Err(Length::Wrong);
        }
        let parts = inside.listed();
        // (`none`: no bound there.)
        let bound = |at: usize| name == "clamp" && at != 1 && parts.get(at).and_then(Part::word).is_some_and(|w| w == "none");
        let each = parts.iter().enumerate().map(|(at, p)| if bound(at) { Ok(None) } else { self.sum(*p, nested + 1).map(Some) });
        let all: Vec<Option<Num>> = each.collect::<Result<_, _>>()?;
        let first = all.iter().flatten().next().copied().ok_or(Length::Wrong)?;
        if all.iter().flatten().any(|n| n.length != first.length) {
            return Err(Length::Wrong);
        }
        let n = match (name.as_str(), all.as_slice()) {
            ("clamp", [least, Some(n), most]) => {
                let n = most.map_or(n.n, |m| n.n.min(m.n));
                least.map_or(n, |l| n.max(l.n))
            }
            ("clamp", _) => return Err(Length::Wrong),
            ("min", all) => all.iter().flatten().map(|n| n.n).fold(f32::INFINITY, f32::min),
            (_, all) => all.iter().flatten().map(|n| n.n).fold(f32::NEG_INFINITY, f32::max),
        };
        Ok(Num { n, ..first })
    }

    /// `a + b - c`, with white space around each sign.
    fn sum(&self, of: Part<'_>, nested: usize) -> Result<Num, Length> {
        let of = of.trimmed();
        let mut total: Option<Num> = None;
        let (mut from, mut sign) = (of.from, 1.0);
        loop {
            let next = of.find(from, |t| matches!(t, Tok::Delim('+' | '-')));
            let part = self.product(of.part(from, next.unwrap_or(of.to)), nested)?;
            total = Some(match total {
                None => part,
                Some(t) if t.length == part.length => Num { n: t.n + sign * part.n, ..t },
                Some(_) => return Err(Length::Wrong),
            });
            let Some(at) = next else { return total.ok_or(Length::Wrong) };
            let spaced = |i: Option<usize>| i.and_then(|i| of.get(i)) == Some(&Tok::Space);
            if !spaced(at.checked_sub(1)) || !spaced(Some(at + 1)) {
                return Err(Length::Wrong);
            }
            sign = if of.get(at) == Some(&Tok::Delim('-')) { -1.0 } else { 1.0 };
            from = at + 1;
        }
    }

    fn product(&self, of: Part<'_>, nested: usize) -> Result<Num, Length> {
        let of = of.trimmed();
        let mut total: Option<Num> = None;
        let (mut from, mut over) = (of.from, false);
        loop {
            let next = of.find(from, |t| matches!(t, Tok::Delim('*' | '/')));
            let part = self.one(of.part(from, next.unwrap_or(of.to)), nested)?;
            total = Some(match total {
                None => part,
                Some(t) if over && !part.length => Num { n: t.n / part.n, ..t },
                Some(t) if !over && !(t.length && part.length) => Num { n: t.n * part.n, length: t.length || part.length },
                Some(_) => return Err(Length::Wrong),
            });
            // (Over nothing, or no number at all.)
            if total.is_some_and(|t| !t.n.is_finite()) {
                return Err(Length::Unknown);
            }
            let Some(at) = next else { return total.ok_or(Length::Wrong) };
            over = of.get(at) == Some(&Tok::Delim('/'));
            from = at + 1;
        }
    }

    fn one(&self, of: Part<'_>, nested: usize) -> Result<Num, Length> {
        let of = of.trimmed();
        match of.only() {
            Some(Tok::Num(n, u)) if u.is_empty() => Ok(Num { n: *n, length: false }),
            Some(Tok::Num(n, u)) => unit(u, self.by).map(|px| Num { n: n * px, length: true }).ok_or(Length::Wrong),
            Some(Tok::Function(_)) => self.function(of, nested),
            Some(Tok::Open('(')) if nested > NESTED_MAX => Err(Length::Unknown),
            Some(Tok::Open('(')) => self.sum(of.inside(of.from), nested + 1),
            // `pi`, `infinity`.
            Some(Tok::Ident(_)) => Err(Length::Unknown),
            _ => Err(Length::Wrong),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::tokens::Tokens;

    #[test]
    fn lengths_are_worked_out() {
        let of = |v: &str| length(Tokens::read(v).whole(), By { em: 10.0, whole: 200.0 }, false);
        for (value, px) in [
            ("12px", 12.0),
            ("0", 0.0),
            ("1.5em", 15.0),
            ("50%", 100.0),
            ("3VW", 30.72),
            ("calc(1px + 2 * 3px)", 7.0),
            ("calc((1em - 4px)/2)", 3.0),
            ("clamp(12px, 3vw, 20px)", 20.0),
            ("clamp(none, 3px, 2px)", 2.0),
            ("min(1px, 2em)", 1.0),
            ("max(1px, calc(1em + 1px))", 11.0),
            ("-9999px", -9999.0),
        ] {
            assert_eq!(of(value), Length::Px(px), "{value}");
        }
        for value in ["var(--x)", "calc(1px + var(--x, 2px))", "calc(1px / 0)", "calc(1px * infinity)", "round(1px, 2px)"] {
            assert_eq!(of(value), Length::Unknown, "{value}");
        }
        for value in ["12", "bogus", "1px 2px", "", "12zz", "calc(1px+2px)", "calc(2)", "calc()", "clamp(1px)", "min()", "calc(1px * 1px)", "url(x)"]
        {
            assert_eq!(of(value), Length::Wrong, "{value}");
        }
        assert_eq!(length(Tokens::read("12").whole(), By { em: 1.0, whole: 1.0 }, true), Length::Px(12.0));
        let deep = format!("calc{}1px", "(".repeat(100_000));
        assert_eq!(of(&deep), Length::Unknown);
        assert_eq!((number(Tokens::read("5%").whole()), number(Tokens::read("x").whole())), (Length::Px(0.05), Length::Wrong));
    }
}
