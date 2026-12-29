//! The properties that can't keep words from their reader, whatever they say or as long as they
//! say it in bounds. A message's style with any other says that it can't be told whether its words
//! are seen (issue #255): CSS gets new ways to hide things, and a list of those is never whole.

use super::lengths::{By, Length, length, number};
use super::tokens::{Part, Tok};

/// Letters or words set closer than this, in pixels, run into one another.
const CLOSER: f32 = -2.0;
/// Raised or lowered further than this, a word is out of its line.
const RAISED: f32 = 100.0;
/// So many times as wide as high, a box has no room for a line.
const FLAT: f32 = 20.0;
/// Nor has a row, or a column, of so few pixels.
const NARROW: f32 = 5.0;

/// `name` as it is without a browser's own prefix.
fn unprefixed(name: &str) -> &str {
    name.strip_prefix("-webkit-").or_else(|| name.strip_prefix("-moz-")).unwrap_or(name)
}

/// Whether whatever `name` says hides no words.
pub(super) fn never_hides(name: &str) -> bool {
    harmless(unprefixed(name)) || no_browsers(name)
}

/// Whether `name: value`, none of those told by themselves ([`super::hiding`]), could keep words
/// from their reader.
pub(super) fn may_hide(name: &str, value: Part<'_>) -> bool {
    let long = || length(value, By { em: 16.0, whole: 16.0 }, true);
    let is = |those: &[&str]| value.word().is_some_and(|w| those.contains(&w.as_str()));
    // Every property has these: as if it weren't set, or as it is around it.
    if never_hides(name) || is(&["initial", "inherit", "unset", "revert", "revert-layer"]) {
        return false;
    }
    match unprefixed(name) {
        "letter-spacing" | "word-spacing" => match long() {
            Length::Px(px) => px < CLOSER,
            Length::Unknown => true,
            Length::Wrong => false,
        },
        "vertical-align" | "baseline-shift" => match long() {
            Length::Px(px) => px.abs() > RAISED,
            Length::Unknown => true,
            Length::Wrong => false,
        },
        // Behind what it's in.
        "z-index" => !matches!(number(value), Length::Px(n) if n >= 0.0) && !is(&["auto"]),
        // A picture in place of what it's for.
        "content" => (value.from..value.to).any(|i| matches!(value.get(i), Some(Tok::Url | Tok::Function(_)))),
        "line-clamp" | "max-lines" | "font-size-adjust" | "text-security" | "offset-path" | "shape-outside" => !is(&["none"]),
        // (A box grows to what's in it, but for one as good as flat.)
        "aspect-ratio" => match numbers(value).as_slice() {
            [] => !is(&["auto"]),
            [wide] => *wide > FLAT,
            [wide, high, ..] => *wide > FLAT * high,
        },
        // As high as if it were empty.
        "container" | "container-type" => {
            (value.from..value.to).any(|i| matches!(value.get(i), Some(Tok::Ident(w)) if w.eq_ignore_ascii_case("size")))
        }
        "grid" | "grid-template" | "grid-template-rows" | "grid-template-columns" | "grid-auto-rows" | "grid-auto-columns" => no_track(value),
        "mix-blend-mode" => !is(&["normal"]),
        "contain" => (value.from..value.to).any(|i| matches!(value.get(i), Some(Tok::Ident(w)) if !harmless_contained(w))),
        "text-wrap" | "text-wrap-mode" => {
            (value.from..value.to).any(|i| matches!(value.get(i), Some(Tok::Ident(w)) if w.eq_ignore_ascii_case("nowrap")))
        }
        // In the plane of the page.
        "rotate" => value.words().len() != 1,
        _ => true,
    }
}

/// The numbers in `value`.
fn numbers(value: Part<'_>) -> Vec<f32> {
    (value.from..value.to).filter_map(|i| if let Some(Tok::Num(n, _)) = value.get(i) { Some(*n) } else { None }).collect()
}

/// Whether a grid has a row or a column with no room for what's in it (`0`, `0fr`): not one that
/// is at least that (`minmax(0, 1fr)`).
fn no_track(value: Part<'_>) -> bool {
    // In `minmax(` and `repeat(`, before their comma: the least it is, and how many there are.
    let mut before = false;
    (value.from..value.to).any(|i| {
        match value.get(i) {
            Some(Tok::Function(f)) if matches!(f.as_str(), "minmax" | "repeat") => before = true,
            Some(Tok::Function(f)) if f != "fit-content" => return true,
            Some(Tok::Num(n, unit)) if !before => return *n < if unit.eq_ignore_ascii_case("px") { NARROW } else { 0.1 },
            Some(Tok::Comma) => before = false,
            _ => {}
        }
        false
    })
}

/// What browsers don't know, and read past: custom properties, the names of a program's own
/// (`mso-`, `-ms-`, `-qt-`), those Word writes as if they were CSS's, and attributes written as if
/// they were properties.
fn no_browsers(name: &str) -> bool {
    let own = (name.starts_with('-') && !name.starts_with("-webkit-") && !name.starts_with("-moz-")) || name.starts_with('_');
    own || ["mso-", "tab-", "layout-grid", "text-kashida", "text-line-through", "text-effect", "vnd."].iter().any(|p| name.starts_with(p))
        || matches!(
            name,
            "behavior"
                | "panose-1"
                | "punctuation-wrap"
                | "supported-color-schemes"
                | "text-fit"
                | "align"
                | "valign"
                | "bgcolor"
                | "cellpadding"
                | "cellspacing"
                | "colspan"
                | "rowspan"
                | "nowrap"
                | "alt"
                | "href"
                | "link"
                | "target"
                | "title"
                | "class"
                | "id"
                | "face"
                | "bold"
        )
}

fn harmless_contained(word: &str) -> bool {
    ["none", "layout", "style", "paint", "content"].iter().any(|w| word.eq_ignore_ascii_case(w))
}

fn harmless(name: &str) -> bool {
    // (Those with a value to look at, among what's harmless by how they start.)
    if matches!(name, "font-size-adjust" | "text-wrap" | "text-wrap-mode") {
        return false;
    }
    const STARTS: &[&str] = &[
        "background",
        "border",
        "outline",
        "font-",
        "text-decoration",
        "text-emphasis",
        "text-underline",
        "text-align",
        "text-size-adjust",
        "text-stroke",
        "text-wrap",
        "text-box",
        "list-style",
        "column",
        "grid-area",
        "grid-auto-flow",
        "grid-column",
        "grid-gap",
        "grid-row",
        "grid-template-areas",
        "justify-",
        "align-",
        "place-",
        "flex-",
        "box-",
        "page",
        "break-",
        "transition",
        "transform-",
        "perspective",
        "scroll",
        "overscroll",
        "margin",
        "counter-",
        "ruby-",
        "hyphen",
        "caret",
        "image-",
        "object-",
        "print-",
        "touch-",
        "user-",
        "animation-",
        "speak",
        "pause",
        "voice-",
        "math-",
    ];
    STARTS.iter().any(|p| name.starts_with(p))
        || matches!(
            name,
            "accent-color"
                | "appearance"
                | "azimuth"
                | "backface-visibility"
                | "caption-side"
                | "clear"
                | "color-adjust"
                | "color-scheme"
                | "container-name"
                | "cue"
                | "cursor"
                | "direction"
                | "elevation"
                | "empty-cells"
                | "fill"
                | "font-smoothing"
                | "forced-color-adjust"
                | "gap"
                | "row-gap"
                | "hanging-punctuation"
                | "initial-letter"
                | "isolation"
                | "line-break"
                | "locale"
                | "nbsp-mode"
                | "order"
                | "orphans"
                | "osx-font-smoothing"
                | "overflow-scrolling"
                | "overflow-anchor"
                | "overflow-wrap"
                | "pitch"
                | "pointer-events"
                | "quotes"
                | "resize"
                | "richness"
                | "size"
                | "src"
                | "stress"
                | "stroke"
                | "stroke-width"
                | "tab-size"
                | "table-layout"
                | "tap-highlight-color"
                | "text-autospace"
                | "text-combine-upright"
                | "text-justify"
                | "text-orientation"
                | "text-overflow"
                | "text-rendering"
                | "text-shadow"
                | "text-spacing-trim"
                | "text-transform"
                | "unicode-bidi"
                | "unicode-range"
                | "volume"
                | "white-space"
                | "white-space-collapse"
                | "widows"
                | "will-change"
                | "word-break"
                | "word-wrap"
                | "writing-mode"
        )
}

#[cfg(test)]
mod tests {
    use super::super::tokens::Tokens;
    use super::*;

    #[test]
    fn what_isnt_known_to_hide_nothing_may_hide() {
        for style in [
            "contain:strict",
            "contain:size",
            "rotate:x 90deg",
            "letter-spacing:-1em",
            "word-spacing:calc(1px * var(--x))",
            "font-size-adjust:0",
            "vertical-align:-9999px",
            "z-index:-1",
            "content:url(x)",
            "-webkit-line-clamp:1",
            "aspect-ratio:1000/1",
            "mix-blend-mode:screen",
            "-webkit-text-security:disc",
            "something-new:1",
        ] {
            let (name, value) = style.split_once(':').unwrap();
            assert!(may_hide(name, Tokens::read(value).whole()), "{style}");
        }
        for style in [
            "contain:none",
            "rotate:3deg",
            "letter-spacing:-.02em",
            "letter-spacing:normal",
            "vertical-align:middle",
            "vertical-align:-3px",
            "z-index:2",
            "content:''",
            "background-color:red",
            "-webkit-text-size-adjust:100%",
            "-moz-border-radius:3px",
            "mso-line-height-rule:exactly",
            "--x:none",
            "-qt-block-indent:0",
            "text-autospace:ideograph-numeric",
            "tab-interval:.5in",
            "supported-color-schemes:light dark",
            "something-new:inherit",
        ] {
            let (name, value) = style.split_once(':').unwrap();
            assert!(!may_hide(name, Tokens::read(value).whole()), "{style}");
        }
    }
}
