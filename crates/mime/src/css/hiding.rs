//! The declarations that can hide words or show them, read as browsers read them, for the text an
//! AI agent reads ([`super::seen`], issue #255) and what a message is told to hide
//! ([`crate::html::hidden`]). Each comes as the property it sets (`font: 0/0 a` as its size,
//! `inset` as its four sides), and one CSS knows no such value of doesn't come at all: it doesn't
//! take the place of the one before it (`display: none; display: bogus`).

use super::Decl;
use super::lengths::{By, Length, length, number};
use super::tokens::{Part, Tok, Tokens};

/// Every property told here, for `all`.
const EVERY: &[&str] = &[
    "display",
    "visibility",
    "opacity",
    "font-size",
    "text-indent",
    "overflow-x",
    "overflow-y",
    "height",
    "min-height",
    "max-height",
    "width",
    "min-width",
    "max-width",
    "table-layout",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "position",
    "top",
    "right",
    "bottom",
    "left",
    "float",
    "flex",
    "clip",
    "clip-path",
    "transform",
    "scale",
    "translate",
    "filter",
    "mask",
    "content-visibility",
    "line-height",
    "color",
    "-webkit-text-fill-color",
    "zoom",
    "animation",
];

/// What any other property that could hide words comes as ([`super::harmless`]): `set`.
const OTHER: &str = "x-other";

/// The properties `name` sets, of those told here.
fn sets(name: &str) -> &'static [&'static str] {
    match name {
        "all" => EVERY,
        "font" => &["font-size", "line-height"],
        "overflow" => &["overflow-x", "overflow-y"],
        "overflow-inline" => &["overflow-x"],
        "overflow-block" => &["overflow-y"],
        "padding" => &["padding-top", "padding-right", "padding-bottom", "padding-left"],
        "padding-block" => &["padding-top", "padding-bottom"],
        "padding-inline" => &["padding-left", "padding-right"],
        "padding-block-start" => &["padding-top"],
        "padding-block-end" => &["padding-bottom"],
        "padding-inline-start" | "-webkit-padding-start" | "-moz-padding-start" => &["padding-left"],
        "padding-inline-end" | "-webkit-padding-end" | "-moz-padding-end" => &["padding-right"],
        "margin" => &["margin-top", "margin-right", "margin-bottom", "margin-left"],
        "margin-block" => &["margin-top", "margin-bottom"],
        "margin-block-start" | "-webkit-margin-before" => &["margin-top"],
        "margin-block-end" | "-webkit-margin-after" => &["margin-bottom"],
        "margin-inline" => &["margin-left", "margin-right"],
        "margin-inline-start" | "-webkit-margin-start" | "-moz-margin-start" => &["margin-left"],
        "margin-inline-end" | "-webkit-margin-end" | "-moz-margin-end" => &["margin-right"],
        "inset" => &["top", "right", "bottom", "left"],
        "inset-block" => &["top", "bottom"],
        "inset-inline" => &["left", "right"],
        "inset-block-start" => &["top"],
        "inset-block-end" => &["bottom"],
        "inset-inline-start" => &["left"],
        "inset-inline-end" => &["right"],
        "block-size" => &["height"],
        "min-block-size" => &["min-height"],
        "max-block-size" => &["max-height"],
        "inline-size" => &["width"],
        "min-inline-size" => &["min-width"],
        "max-inline-size" => &["max-width"],
        "-webkit-opacity" => &["opacity"],
        "-webkit-transform" => &["transform"],
        "-webkit-filter" => &["filter"],
        "-webkit-clip-path" => &["clip-path"],
        "mask-image" | "-webkit-mask" | "-webkit-mask-image" => &["mask"],
        "animation-name" | "-webkit-animation" | "-webkit-animation-name" => &["animation"],
        "flex-grow" | "flex-basis" | "-webkit-flex" | "-webkit-flex-grow" | "-webkit-flex-basis" => &["flex"],
        "mso-hide" => &["mso-hide"],
        "white-space" => &["white-space"],
        OTHER => &[OTHER],
        // (`all`'s list has every other under its own name.)
        name => EVERY.iter().position(|p| *p == name).and_then(|i| EVERY.get(i..=i)).unwrap_or(&[]),
    }
}

/// Whether a value is one every property has.
fn for_any(word: &str) -> bool {
    matches!(word, "initial" | "inherit" | "unset" | "revert" | "revert-layer")
}

/// Whether what `value` comes to can't be told by it: it's another's (`var(--x)`).
fn anothers(value: Part<'_>) -> bool {
    (value.from..value.to).any(|i| matches!(value.get(i), Some(Tok::Function(f)) if matches!(f.as_str(), "var" | "env" | "attr" | "if")))
}

/// `value` for `prop`, one of those told here, as short as it can be said; `None` when CSS knows
/// no such value.
fn valued(prop: &str, value: Part<'_>) -> Option<String> {
    let word = value.word();
    let is = |those: &[&str]| word.as_deref().filter(|w| those.contains(w)).map(str::to_string);
    let long = |bare: bool| length(value, By { em: 16.0, whole: 100.0 }, bare);
    let as_written = || Some(value.text().to_ascii_lowercase());
    // One whose length is `least` or more, as written.
    let from = |least: f32| match (long(true), value.only()) {
        // (Worked out, a length is brought to what it can be.)
        (Length::Px(px), Some(Tok::Num(..))) if px < least => None,
        (Length::Wrong, _) => None,
        _ => as_written(),
    };
    let set = |hides: bool| Some(if hides { "set" } else { "none" }.to_string());
    match prop {
        "display" => display(value),
        "visibility" => is(&["visible", "hidden", "collapse"]),
        "opacity" => (number(value) != Length::Wrong).then(as_written)?,
        "font-size" => is(&["xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large", "smaller", "larger", "math"])
            .or_else(|| from(0.0)),
        "text-indent" => from(f32::MIN),
        "top" | "right" | "bottom" | "left" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
            is(&["auto"]).or_else(|| from(f32::MIN))
        }
        "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => from(0.0),
        "overflow-x" | "overflow-y" => is(&["visible", "hidden", "clip", "scroll", "auto", "overlay"]),
        "height" | "width" | "min-height" | "min-width" | "max-height" | "max-width" => {
            let fits = [
                "min-content",
                "max-content",
                "fit-content",
                "stretch",
                "-webkit-fill-available",
                "-webkit-min-content",
                "-webkit-max-content",
                "-webkit-fit-content",
            ];
            let none = if prop.starts_with("max") { "none" } else { "auto" };
            let fitted = matches!(value.only(), Some(Tok::Function(f)) if f == "fit-content");
            // At least as large as what's in it, or as what it's in (which can be of any height).
            if prop.starts_with("min") && (fitted || is(&fits).is_some()) {
                let fills = is(&["stretch", "-webkit-fill-available"]).is_some();
                return Some(if fills && prop == "min-height" { "var()" } else { "max-content" }.into());
            }
            if fitted || is(&fits).or_else(|| is(&[none])).is_some() { Some("auto".into()) } else { from(0.0) }
        }
        "table-layout" => is(&["auto", "fixed"]),
        "position" => is(&["static", "relative", "absolute", "fixed", "sticky", "-webkit-sticky"]),
        "float" => is(&["none", "left", "right", "inline-start", "inline-end"]),
        "mso-hide" => word,
        "white-space" => Some(wrapped(value).into()),
        OTHER => Some("set".into()),
        "clip" | "clip-path" => set(is(&["auto", "none"]).is_none()),
        "transform" | "scale" | "translate" => set(moves(prop, value)),
        // (`set` is how those are written out again.)
        "filter" | "zoom" if word.as_deref() == Some("set") => word,
        "filter" => set(value.words().iter().any(|i| {
            matches!(value.get(*i), Some(Tok::Function(f)) if matches!(f.as_str(), "opacity" | "blur" | "contrast" | "brightness"))
                || matches!(value.get(*i), Some(Tok::Url))
        })),
        "mask" => set(is(&["none"]).is_none()),
        "content-visibility" => is(&["visible", "auto", "hidden"]),
        "line-height" => is(&["normal"]).or_else(|| from(0.0)),
        "zoom" => set(matches!(number(value), Length::Px(n) if n > 0.0 && n < 0.1)),
        "animation" => set(is(&["none"]).is_none()),
        "flex" => set(is(&["none", "initial"]).is_none()),
        "color" | "-webkit-text-fill-color" => ink(value),
        _ => None,
    }
}

/// How `white-space` breaks lines: `nowrap`, `pre`, `pre-wrap` (at those written, and where they
/// don't fit) or `normal`.
fn wrapped(value: Part<'_>) -> &'static str {
    let has = |those: &[&str]| {
        (value.from..value.to).any(|i| matches!(value.get(i), Some(Tok::Ident(w)) if those.iter().any(|t| w.eq_ignore_ascii_case(t))))
    };
    let kept = has(&["pre-wrap", "pre-line", "break-spaces", "preserve", "preserve-breaks"]);
    match has(&["nowrap"]) {
        _ if has(&["pre"]) => "pre",
        true if kept => "pre",
        true => "nowrap",
        false if kept => "pre-wrap",
        false => "normal",
    }
}

/// How an element is laid out, in the few ways told apart: `none`, `contents`, `inline`,
/// `inline-block`, `table` and `inline-table`, `table-cell`, `table-caption` and `table-row` (any other
/// part of one), `block`, and `flex` and `inline-flex` (each thing in it is a box, a grid's too).
fn display(value: Part<'_>) -> Option<String> {
    let words: Vec<String> = value.words().iter().map(|i| value.part(*i, i + 1).word()).collect::<Option<_>>()?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let said = match words.as_slice() {
        ["none"] => "none",
        ["contents"] => "contents",
        ["inline"] | ["ruby" | "ruby-text" | "math"] => "inline",
        ["inline-block"] => "inline-block",
        ["inline-flex" | "inline-grid" | "-webkit-inline-box" | "-webkit-inline-flex"] => "inline-flex",
        ["flex" | "grid" | "-webkit-box" | "-webkit-flex"] => "flex",
        ["inline-table"] => "inline-table",
        ["table"] => "table",
        ["table-cell"] => "table-cell",
        ["table-caption"] => "table-caption",
        ["table-row" | "table-row-group" | "table-header-group" | "table-footer-group" | "table-column" | "table-column-group"] => "table-row",
        ["block" | "flow-root" | "flow" | "list-item"] => "block",
        [_, _, ..] if words.len() <= 3 => {
            let known = ["block", "inline", "flow", "flow-root", "table", "flex", "grid", "ruby", "math", "list-item"];
            if !words.iter().all(|w| known.contains(w)) {
                return None;
            }
            let has = |w: &str| words.contains(&w);
            match has("table") {
                true if has("inline") => "inline-table",
                true => "table",
                false if has("flex") || has("grid") => {
                    if has("inline") {
                        "inline-flex"
                    } else {
                        "flex"
                    }
                }
                false if has("inline") && words.iter().all(|w| matches!(*w, "inline" | "flow" | "ruby" | "math")) => "inline",
                false if has("inline") => "inline-block",
                false => "block",
            }
        }
        _ => return None,
    };
    Some(said.to_string())
}

/// Whether a `transform`, or a property that is one of its kind, can take words from sight: not
/// one that moves them a little, or by nothing (`translateZ(0)`, which templates ask for).
fn moves(prop: &str, value: Part<'_>) -> bool {
    let small = |n: Length| !matches!(n, Length::Px(n) if n.abs() >= 0.1);
    let far = |v: Part<'_>| !matches!(length(v, By { em: 16.0, whole: 500.0 }, true), Length::Px(n) if n.abs() < 500.0);
    let turned = |v: Part<'_>| !matches!(v.only(), Some(Tok::Num(n, _)) if *n == 0.0);
    let alone = |i: &usize| value.part(*i, value.after(*i));
    if value.word().is_some_and(|w| w == "none") {
        return false;
    }
    match prop {
        "scale" => value.words().iter().any(|i| small(number(alone(i)))),
        "translate" => value.words().iter().any(|i| far(alone(i))),
        _ => value.words().iter().any(|i| {
            let args = value.inside(*i).listed();
            match value.get(*i) {
                Some(Tok::Function(f)) if f.starts_with("scale") => args.iter().any(|a| small(number(*a))),
                Some(Tok::Function(f)) if f.starts_with("translate") => args.iter().any(|a| far(*a)),
                Some(Tok::Function(f)) if matches!(f.as_str(), "rotatex" | "rotatey") => args.iter().any(|a| turned(*a)),
                Some(Tok::Function(f)) => !matches!(f.as_str(), "rotate" | "rotatez" | "skew" | "skewx" | "skewy"),
                _ => true,
            }
        }),
    }
}

/// Words less solid than this are hard to see at all.
pub(crate) const FAINT: f32 = 0.3;

/// Whether words of a colour are drawn at all: `transparent`, or `set`.
fn ink(value: Part<'_>) -> Option<String> {
    let clear = match value.only()? {
        Tok::Ident(c) if c.eq_ignore_ascii_case("currentcolor") => return Some("inherit".into()),
        Tok::Ident(c) => c.eq_ignore_ascii_case("transparent"),
        Tok::Hash(c, _) if matches!(c.len(), 3 | 4 | 6 | 8) && c.chars().all(|c| c.is_ascii_hexdigit()) => match c.len() {
            4 => c.ends_with('0'),
            8 => c.ends_with("00"),
            _ => false,
        },
        Tok::Function(_) => {
            // The last of four, or what follows a `/`.
            let inside = value.trimmed();
            let inside = inside.inside(inside.from);
            let share = match inside.find(inside.from, |t| *t == Tok::Delim('/')) {
                Some(at) => Some(inside.part(at + 1, inside.to)),
                None => inside.listed().get(3).copied(),
            };
            // (A mix of colours, or one made of another, can be of any.)
            let plain = ["rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch", "color"];
            let made = !matches!(value.only(), Some(Tok::Function(f)) if plain.contains(&f.as_str()));
            made || share.is_some_and(|s| !matches!(number(s), Length::Px(n) if n >= FAINT) && s.word().is_none_or(|w| w == "none"))
        }
        _ => return None,
    };
    Some(if clear { "transparent" } else { "set" }.to_string())
}

/// The size in `font: bold 14px/20px "Open Sans", Arial`, and its line's height; `None` when it's
/// not one CSS knows, which needs both a size and a typeface.
fn font(value: Part<'_>) -> Option<[String; 2]> {
    let plain = |size: &str| Some([size.to_string(), "normal".to_string()]);
    if value.word().is_some_and(|w| matches!(w.as_str(), "caption" | "icon" | "menu" | "message-box" | "small-caption" | "status-bar")) {
        return plain("medium");
    }
    let words = value.words();
    let sizes = ["xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large", "smaller", "larger"];
    // Its style, weight and the like come first, in any order: a weight can be a number.
    let before = |i: usize| match value.get(i) {
        Some(Tok::Ident(w)) => !sizes.contains(&w.to_ascii_lowercase().as_str()),
        Some(Tok::Num(n, u)) => u.is_empty() && *n >= 1.0,
        _ => false,
    };
    let at = words.iter().position(|i| !before(*i)).filter(|at| *at <= 5)?;
    let part = |at: usize| words.get(at).map(|i| value.part(*i, value.after(*i)));
    let size = part(at)?;
    // (Here a number alone is no size, on any page.)
    let long = length(size, By { em: 16.0, whole: 100.0 }, false);
    if size.word().is_none() && !(matches!(long, Length::Px(n) if n >= 0.0) || long == Length::Unknown) {
        return None;
    }
    let high = words.get(at + 1).filter(|i| value.get(**i) == Some(&Tok::Delim('/')));
    let (high, face) = match high {
        Some(_) => (valued("line-height", part(at + 2)?)?, at + 3),
        None => ("normal".to_string(), at + 1),
    };
    matches!(value.get(*words.get(face)?), Some(Tok::Ident(_) | Tok::Str(_))).then(|| [size.text().to_ascii_lowercase(), high])
}

/// One value for each side, as `padding: 1px 2px` gives them: from the top, clockwise.
fn sides(value: Part<'_>) -> Option<[Part<'_>; 4]> {
    let each: Vec<Part<'_>> = value.words().iter().map(|i| value.part(*i, value.after(*i))).collect();
    match each.as_slice() {
        [a] => Some([*a; 4]),
        [a, b] => Some([*a, *b, *a, *b]),
        [a, b, c] => Some([*a, *b, *c, *b]),
        [a, b, c, d] => Some([*a, *b, *c, *d]),
        _ => None,
    }
}

/// What `name: value` sets, each property with its value; `None` when CSS knows no such value, or
/// it's none of those told here.
fn told(name: &str, value: Part<'_>) -> Option<Vec<(&'static str, String)>> {
    let those = sets(name);
    let every = |v: &str| Some(those.iter().map(|p| (*p, v.to_string())).collect());
    if those.is_empty() {
        return None;
    }
    if anothers(value) {
        return every("var()");
    }
    if let Some(word) = value.word().filter(|w| for_any(w)) {
        return every(&word);
    }
    // What each of them is given.
    let each: Vec<Part<'_>> = match (name, those.len()) {
        ("all", _) => return None,
        ("font", _) => return font(value).map(|v| those.iter().copied().zip(v).collect()),
        ("flex", _) | (_, 1) => vec![value],
        ("padding" | "margin" | "inset", _) => sides(value)?.to_vec(),
        // One for both, or one each.
        _ => {
            let words = value.words();
            let part = |at: usize| words.get(at).map(|i| value.part(*i, value.after(*i)));
            let first = part(0).filter(|_| words.len() <= 2)?;
            vec![first, part(1).unwrap_or(first)]
        }
    };
    those.iter().zip(each).map(|(p, v)| valued(p, v).map(|v| (*p, v))).collect()
}

/// What's in a rule's `{…}`.
#[derive(Default)]
pub(super) struct Block<'t> {
    /// Its declarations told here: of each property the ones that count, one marked `!important`
    /// and one not.
    pub(super) decls: Vec<Decl>,
    /// The rules in it, their own blocks.
    pub(super) rules: Vec<Part<'t>>,
}

/// The declarations and the rules in `part`.
pub(super) fn block(part: Part<'_>) -> Block<'_> {
    let mut found = Block::default();
    let mut i = part.from;
    while let Some(tok) = part.get(i) {
        if matches!(tok, Tok::Space | Tok::Semi) {
            i += 1;
            continue;
        }
        let own = matches!(tok, Tok::Ident(n) if n.starts_with("--"));
        let end = part.find(i, |t| *t == Tok::Semi || (!own && *t == Tok::Open('{')));
        match end {
            Some(at) if part.get(at) == Some(&Tok::Open('{')) => {
                found.rules.push(part.inside(at));
                i = part.after(at);
            }
            end => {
                declaration(part.part(i, end.unwrap_or(part.to)), &mut found.decls);
                i = end.map_or(part.to, |e| e + 1);
            }
        }
    }
    found
}

fn declaration(part: Part<'_>, into: &mut Vec<Decl>) {
    let part = part.trimmed();
    let Some(Tok::Ident(name)) = part.get(part.from) else { return };
    let name = name.to_ascii_lowercase();
    let known = !sets(&name).is_empty();
    if !known && super::harmless::never_hides(&name) {
        return;
    }
    let colon = part.part(part.from + 1, part.to).trimmed();
    if colon.get(colon.from) != Some(&Tok::Colon) {
        return;
    }
    let mut value = part.part(colon.from + 1, part.to).trimmed();
    // `!important`, white space after its `!` or not.
    let bang = value.find(value.from, |t| *t == Tok::Delim('!'));
    let important = bang.is_some();
    if let Some(at) = bang {
        if value.part(at + 1, value.to).word().is_none_or(|w| w != "important") {
            return;
        }
        value = value.part(value.from, at).trimmed();
    }
    // What breaks a declaration: it counts for nothing.
    if value.is_empty() || (value.from..value.to).any(|i| value.get(i) == Some(&Tok::Bad) || value.stray(i)) {
        return;
    }
    let told = match known {
        true => told(&name, value).unwrap_or_default(),
        false if super::harmless::may_hide(&name, value) => vec![(OTHER, "set".to_string())],
        false => return,
    };
    for (prop, mut value) in told {
        // A number alone (`font-size: 14`) is so many pixels on a page that doesn't say it follows
        // the standard, and no value on one that does, where the one before it counts.
        let bare = |v: &str| v.parse::<f32>().is_ok_and(|n| n != 0.0);
        let counts_anywhere = matches!(prop, "opacity" | "line-height");
        if !counts_anywhere && bare(&value) && into.iter().any(|d| d.prop == prop && d.important == important && !bare(&d.value)) {
            value = "var()".to_string();
        }
        into.retain(|d| d.prop != prop || d.important != important);
        into.push(Decl { prop: prop.to_string(), value, important });
    }
}

/// The declarations of an element's `style` that can hide words or show them.
pub(crate) fn declarations(style: &str) -> Vec<Decl> {
    block(Tokens::read(style).whole()).decls
}

/// The length `value` gives (as [`declarations`] says it), by what's around it.
pub(crate) fn length_of(value: &str, by: By) -> Length {
    match value.strip_suffix("px").and_then(plain) {
        Some(px) => Length::Px(px),
        None => length(Tokens::read(value).whole(), by, true),
    }
}

/// `text`'s number when it's written in the plainest way, as nearly all are: a few digits, a point
/// among them or not, a `-` before them or not. (Read by its tokens each time, every element's
/// lengths took longer than all else about it.)
fn plain(text: &str) -> Option<f32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let few = digits.len() <= 6 && digits.starts_with(|c: char| c.is_ascii_digit()) && digits.ends_with(|c: char| c.is_ascii_digit());
    (few && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then(|| text.parse().ok()).flatten()
}

/// The number `value` gives.
pub(crate) fn number_of(value: &str) -> Length {
    plain(value).map_or_else(|| number(Tokens::read(value).whole()), Length::Px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(style: &str) -> String {
        let said = |d: Decl| format!("{}:{}{}", d.prop, d.value, if d.important { "!" } else { "" });
        declarations(style).into_iter().map(said).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_declaration_is_told_as_what_it_sets() {
        for (style, told) in [
            ("display:none", "display:none"),
            ("DISPLAY : None ! important", "display:none!"),
            ("display:none;display:bogus", "display:none"),
            ("display:none;display:block", "display:block"),
            ("display:none!important;display:block", "display:none! display:block"),
            ("display:inline flow-root", "display:inline-block"),
            ("display:none none", ""),
            ("display:var(--x)", "display:var()"),
            ("visibility:hiden;opacity:x;font-size:-1px;font-size:big", ""),
            ("font-size:clamp(1px, 2vw, 3px)", "font-size:clamp(1px, 2vw, 3px)"),
            ("font:700 14px/20px Arial", "font-size:14px line-height:20px"),
            ("font:normal 400 14px Arial", "font-size:14px line-height:normal"),
            ("font:bold 14px \"Open Sans\", x", "font-size:14px line-height:normal"),
            ("font:0/0 a", "font-size:0 line-height:0"),
            ("font:italic small serif", "font-size:small line-height:normal"),
            ("font:menu", "font-size:medium line-height:normal"),
            ("font:inherit", "font-size:inherit line-height:inherit"),
            ("font:14px", ""),
            ("font:14 Arial", ""),
            ("font:bold", ""),
            ("overflow:hidden", "overflow-x:hidden overflow-y:hidden"),
            ("overflow:hidden visible", "overflow-x:hidden overflow-y:visible"),
            ("overflow:hidden bogus", ""),
            ("max-height:none;height:auto;min-height:none", "max-height:auto height:auto"),
            ("inset:0 auto auto -9999px", "top:0 right:auto bottom:auto left:-9999px"),
            ("padding:0 4px", "padding-top:0 padding-right:4px padding-bottom:0 padding-left:4px"),
            ("transform:translateZ(0)", "transform:none"),
            ("transform:scale(0)", "transform:set"),
            ("transform:translateX(-9999px)", "transform:set"),
            ("color:rgba(0, 0, 0, 0);color:rgb(1, 2, 3)", "color:set"),
            // (Of any colour, or of none at all.)
            ("color:color-mix(in srgb, red, transparent)", "color:transparent"),
            ("color:#0000", "color:transparent"),
            ("color:rgb(1 2 3 / 0%)", "color:transparent"),
            ("background:url(https://x/it's.png);display:none", "display:none"),
            ("contain:strict;letter-spacing:-1em;color:red", "x-other:set color:set"),
            ("white-space:pre-line;white-space:collapse nowrap", "white-space:nowrap"),
            ("min-width:fit-content;min-height:stretch", "min-width:max-content min-height:var()"),
            ("display:none;color:red 'a\nb;opacity:0", "display:none opacity:0"),
            ("display:none);opacity:0", "opacity:0"),
            ("--x:{;};display:none", "display:none"),
            ("a{display:none}opacity:0", "opacity:0"),
            ("all:unset;display:none", ""),
        ] {
            if style.starts_with("all") {
                let all = of(style);
                assert!(all.contains("font-size:unset") && all.contains("display:none") && !all.contains("display:unset"), "{all}");
            } else {
                assert_eq!(of(style), told, "{style}");
            }
        }
    }
}
