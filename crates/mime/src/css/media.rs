//! Whether a style sheet's `@media`, or a `<style media>`, is for the screen a message is read
//! on, for the text an AI agent reads ([`super::seen`], issue #255): for it, not for it, or what
//! can't be told here (how high the window is, what the reader set their system to).

use super::SCREEN;
use super::lengths::{By, Length, length, number};
use super::tokens::{Part, Tok, Tokens};

/// How wide the window is, from the least to the most.
type Wide = (f32, f32);
/// On a desktop: from what a message is laid out for here to a large screen's.
const DESKTOP: Wide = (SCREEN, 2560.0);

/// Conditions within conditions, at most.
const NESTED_MAX: usize = 16;

/// Whether something is so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Is {
    No,
    Unsure,
    Yes,
}

impl Is {
    fn not(self) -> Is {
        match self {
            Is::No => Is::Yes,
            Is::Unsure => Is::Unsure,
            Is::Yes => Is::No,
        }
    }

    fn so(yes: bool) -> Is {
        if yes { Is::Yes } else { Is::No }
    }
}

/// Whether what a `media` attribute lists has the screen in it: with nothing in it, it does.
pub(crate) fn for_screen(media: &str) -> Is {
    screen(Tokens::read(media).whole())
}

/// The same for MailCraft's own window, laid out as wide as it is.
pub(crate) fn for_window(media: &str) -> Is {
    listed(Tokens::read(media).whole(), (SCREEN, SCREEN))
}

/// Whether one of the media `list` names is the screen, however wide a desktop's usually is.
pub(super) fn screen(list: Part<'_>) -> Is {
    listed(list, DESKTOP)
}

fn listed(list: Part<'_>, wide: Wide) -> Is {
    if list.trimmed().is_empty() {
        return Is::Yes;
    }
    // (One CSS can't read is for nothing.)
    list.listed().into_iter().map(|q| query(q, wide).unwrap_or(Is::No)).max().unwrap_or(Is::Yes)
}

/// `not print and (color)`, or a condition alone.
fn query(q: Part<'_>, wide: Wide) -> Option<Is> {
    let words = q.words();
    let word = |at: usize| words.get(at).and_then(|i| q.part(*i, i + 1).word());
    let first = word(0);
    let sign = first.as_deref().filter(|w| matches!(*w, "not" | "only")).filter(|_| word(1).is_some());
    let medium = usize::from(sign.is_some());
    let Some(name) = word(medium).filter(|w| w != "not") else { return condition(q, wide, 0) };
    let medium_is = Is::so(matches!(name.as_str(), "screen" | "all"));
    let is = match words.get(medium + 1) {
        None => medium_is,
        Some(_) if word(medium + 1).as_deref() != Some("and") => return None,
        Some(_) => medium_is.min(condition(q.part(*words.get(medium + 2)?, q.to), wide, 0)?),
    };
    Some(if sign == Some("not") { is.not() } else { is })
}

/// `(a) and (b)`, `(a) or (b)`, `not (a)`.
fn condition(c: Part<'_>, wide: Wide, nested: usize) -> Option<Is> {
    if nested > NESTED_MAX {
        return Some(Is::Unsure);
    }
    let words = c.words();
    let word = |at: usize| words.get(at).and_then(|i| c.part(*i, i + 1).word());
    let one = |at: usize| {
        let i = *words.get(at)?;
        match c.get(i)? {
            Tok::Open('(') => in_brackets(c.inside(i), wide, nested),
            Tok::Function(_) => Some(Is::Unsure),
            _ => None,
        }
    };
    if word(0).as_deref() == Some("not") {
        return if words.len() == 2 { one(1).map(Is::not) } else { None };
    }
    let mut is = one(0)?;
    let joined = word(1);
    for at in (1..words.len()).step_by(2) {
        if word(at) != joined {
            return None;
        }
        is = match joined.as_deref()? {
            "and" => is.min(one(at + 1)?),
            "or" => is.max(one(at + 1)?),
            _ => return None,
        };
    }
    Some(is)
}

fn in_brackets(inside: Part<'_>, wide: Wide, nested: usize) -> Option<Is> {
    let inside = inside.trimmed();
    match inside.get(inside.from)? {
        Tok::Open('(') => condition(inside, wide, nested + 1),
        Tok::Ident(w) if w.eq_ignore_ascii_case("not") => condition(inside, wide, nested + 1),
        _ => Some(feature(inside, wide)),
    }
}

/// How something is to be beside a value.
#[derive(Clone, Copy)]
enum Beside {
    Least,
    Most,
    Over,
    Under,
    Same,
}

/// `min-width: 600px`, `width >= 600px`, `400px < width <= 700px`, `color`.
fn feature(f: Part<'_>, wide: Wide) -> Is {
    let compared = |name: &str, beside, value| compared(name, beside, value, wide);
    if let Some(at) = f.find(f.from, |t| *t == Tok::Colon) {
        let Some(name) = f.part(f.from, at).word() else { return Is::No };
        let value = f.part(at + 1, f.to).trimmed();
        let bare = name.strip_prefix("-webkit-").unwrap_or(&name);
        return match (bare.strip_prefix("min-"), bare.strip_prefix("max-")) {
            (Some(of), _) => compared(of, Beside::Least, value),
            (_, Some(of)) => compared(of, Beside::Most, value),
            _ => compared(bare, Beside::Same, value),
        };
    }
    // What's between the signs: one or two of them, the feature's name on one side of each.
    let mut parts: Vec<Part<'_>> = Vec::new();
    let mut signs: Vec<Beside> = Vec::new();
    let mut from = f.from;
    while let Some(at) = f.find(from, |t| matches!(t, Tok::Delim('<' | '>' | '='))) {
        parts.push(f.part(from, at).trimmed());
        let with = f.get(at + 1) == Some(&Tok::Delim('='));
        signs.push(match (f.get(at), with) {
            (Some(Tok::Delim('<')), true) => Beside::Most,
            (Some(Tok::Delim('<')), false) => Beside::Under,
            (Some(Tok::Delim('>')), true) => Beside::Least,
            (Some(Tok::Delim('>')), false) => Beside::Over,
            _ => Beside::Same,
        });
        from = at + 1 + usize::from(with);
    }
    parts.push(f.part(from, f.to).trimmed());
    let turned = |s: Beside| match s {
        Beside::Least => Beside::Most,
        Beside::Most => Beside::Least,
        Beside::Over => Beside::Under,
        Beside::Under => Beside::Over,
        Beside::Same => Beside::Same,
    };
    match (parts.as_slice(), signs.as_slice()) {
        ([name], []) => name.word().map_or(Is::No, |n| alone(&n)),
        ([a, b], [sign]) => match (a.word(), b.word()) {
            (Some(name), _) => compared(&name, *sign, *b),
            (_, Some(name)) => compared(&name, turned(*sign), *a),
            _ => Is::No,
        },
        ([a, name, b], [one, other]) => name.word().map_or(Is::No, |n| compared(&n, turned(*one), *a).min(compared(&n, *other, *b))),
        _ => Is::No,
    }
}

/// A feature named alone: whether the screen has any of it.
fn alone(name: &str) -> Is {
    match name {
        "width"
        | "height"
        | "device-width"
        | "device-height"
        | "aspect-ratio"
        | "color"
        | "hover"
        | "any-hover"
        | "pointer"
        | "any-pointer"
        | "resolution"
        | "orientation"
        | "-webkit-device-pixel-ratio" => Is::Yes,
        "monochrome" | "grid" => Is::No,
        name => told_elsewhere(name),
    }
}

/// One this doesn't tell: another program's own, which browsers don't know, is for nothing.
fn told_elsewhere(name: &str) -> Is {
    if name.starts_with("-ms-") || name.starts_with("-moz-") || name.starts_with("mso-") { Is::No } else { Is::Unsure }
}

fn compared(name: &str, beside: Beside, value: Part<'_>, wide: Wide) -> Is {
    let is = |mine: f32, n: Length| match n {
        Length::Px(n) => Is::so(match beside {
            Beside::Least => mine >= n,
            Beside::Most => mine <= n,
            Beside::Over => mine > n,
            Beside::Under => mine < n,
            Beside::Same => (mine - n).abs() < 0.01,
        }),
        Length::Unknown => Is::Unsure,
        Length::Wrong => Is::No,
    };
    // The same from one end to the other, or not to be told.
    let between = |(least, most): (f32, f32), n: Length| {
        let within = matches!(n, Length::Px(n) if n > least && n < most) && matches!(beside, Beside::Same);
        if !within && is(least, n) == is(most, n) { is(least, n) } else { Is::Unsure }
    };
    let long = || length(value, By { em: 16.0, whole: 0.0 }, false);
    let word = value.word();
    match name {
        "width" => between(wide, long()),
        // From the window's own width up to a large screen's.
        "device-width" => between((SCREEN, SCREEN * 4.0), long()),
        // As sharp as the first screens, or up to four times that.
        "device-pixel-ratio" => between((1.0, 4.0), number(value)),
        // Dark colours aren't what a message is laid out with here.
        "prefers-color-scheme" => match word.as_deref() {
            Some("dark") => Is::No,
            _ => Is::Unsure,
        },
        "hover" | "any-hover" => Is::so(word.as_deref() == Some("hover")),
        "pointer" | "any-pointer" => Is::so(word.as_deref() == Some("fine")),
        "grid" | "monochrome" => is(0.0, number(value)),
        name => told_elsewhere(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_are_told_as_browsers_tell_them() {
        for (media, is) in [
            ("", Is::Yes),
            ("all", Is::Yes),
            ("screen", Is::Yes),
            ("SCREEN, print", Is::Yes),
            ("print", Is::No),
            ("not print", Is::Yes),
            ("not screen", Is::No),
            ("only screen and (max-width:480px)", Is::No),
            ("screen and (min-width: 600px) and (max-width: 3000px)", Is::Yes),
            ("(min-width:1em)", Is::Yes),
            ("(min-width:200em)", Is::No),
            ("(width>1px)", Is::Yes),
            ("(400px <= width < 1000px)", Is::No),
            // As wide as some desktops' windows, and not as others'.
            ("(min-width:1025px)", Is::Unsure),
            ("(max-width:1200px)", Is::Unsure),
            ("(width:1200px)", Is::Unsure),
            ("(width:700px)", Is::No),
            ("(min-width:3000px)", Is::No),
            ("(3000px > width)", Is::Yes),
            ("not (width > 1px)", Is::No),
            ("not all and (max-width:480px)", Is::Yes),
            ("((min-width:1px) or (max-width:1px)) and (color)", Is::Yes),
            ("(min-width:1px) and (max-width:1px) or (color)", Is::No),
            ("(min-width:calc(1px + 1em))", Is::Yes),
            ("(prefers-color-scheme:dark)", Is::No),
            ("(-ms-high-contrast:none)", Is::No),
            ("(-webkit-min-device-pixel-ratio:0)", Is::Yes),
            ("(-webkit-min-device-pixel-ratio:2)", Is::Unsure),
            ("screen and (orientation:landscape)", Is::Unsure),
            ("(min-height:100px)", Is::Unsure),
            ("(max-device-width:480px)", Is::No),
            ("(min-device-width:320px)", Is::Yes),
            ("handheld", Is::No),
            ("screen (color)", Is::No),
            ("(min-width)", Is::Unsure),
            ("&", Is::No),
        ] {
            assert_eq!(for_screen(media), is, "{media}");
        }
        // The window here is as wide as it is.
        assert_eq!(["(min-width:1025px)", "(max-width:1200px)", "print"].map(for_window), [Is::No, Is::Yes, Is::No]);
        assert_eq!(for_screen(&"(".repeat(100_000)), Is::Unsure);
    }
}
