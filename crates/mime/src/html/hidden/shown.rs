//! What's in a box with room for it or without, what's hidden in ways that can't be followed, and
//! words the text had no place for (issue #255): what's shown is never dropped, and what's hidden
//! is never given as if it were seen.

use super::browsers::*;
use crate::*;

/// `width: 1px; min-width: 100%`, as newsletters fit a column to the page: shown, and the reader
/// isn't told of anything hidden.
#[test]
fn a_box_kept_from_getting_small_is_seen() {
    let cases = [
        ("width:0;min-width:100%;overflow:hidden", Seen),
        ("width:1px;min-width:100%;overflow:hidden", Seen),
        ("max-width:0;min-width:100%;overflow:hidden", Seen),
        ("width:0;min-width:fit-content;overflow:hidden", Seen),
        ("width:0;min-width:max-content;overflow:hidden", Seen),
        ("width:0;min-width:-webkit-fill-available;overflow:hidden", Seen),
        ("height:0;min-height:fit-content;overflow:hidden", Seen),
        // A share of a height that isn't known.
        ("height:0;min-height:100%;overflow:hidden", Unsure),
        ("height:0;min-height:0%;overflow:hidden", Hidden),
        ("width:0;min-width:0%;overflow:hidden", Hidden),
        ("width:0;min-width:fit;overflow:hidden", Hidden),
    ];
    for (style, told) in cases {
        for html in [styled(style), page(&format!("<style>.x{{{style}}}</style>"))] {
            assert_eq!((agent(&html), warned(&html)), (told, told == Hidden), "{html}");
        }
    }
}

/// Style sheets that aren't read where they are.
#[test]
fn a_sheet_in_an_address_or_a_drawing_is_told_of() {
    for head in [
        "<style>@import 'data:text/css,.x{display:none}';</style>",
        "<style>@import url(data:text/css,.x{display:none});</style>",
        "<style>@import url('data:text/css,.x{display:none}')</style>",
        "<link rel=stylesheet href='data:text/css,.x{display:none}'>",
        "<svg><style><![CDATA[.x{display:none}]]></style></svg>",
        "<div><template shadowrootmode=open><p>a</p></template></div>",
    ] {
        assert_eq!(agent(&page(head)), Unsure, "{head}");
    }
    for head in [
        // Not asked for, by the window either.
        "<style>@import url(https://fonts.example/css);</style>",
        "<link rel=stylesheet href='https://fonts.example/css'>",
        "<link rel=icon href='data:image/png;base64,AA'>",
        "<svg><style>.y{fill:red}</style></svg>",
        "<template><p>a</p></template>",
    ] {
        assert_eq!(agent(&page(head)), Seen, "{head}");
    }
}

/// `@media` by a width that isn't the same on every desktop; and places however they're written.
#[test]
fn rules_for_some_windows_and_places_are_told() {
    let of = |css: &str| page(&format!("<style>{css}</style>"));
    let cases = [
        ("@media (min-width:1025px){.x{display:none}}", Unsure),
        ("@media (min-width:600px){.x{display:none}}", Hidden),
        ("@media (max-width:600px){.x{display:none}}", Seen),
        ("div:nth-of-type(n/**/+/**/1){display:none}", Hidden),
        ("div:nth-of-type(\\6e){display:none}", Hidden),
        ("div:nth-of-type(-n+99999999999){display:none}", Hidden),
        ("div:nth-of-type(e\\76 en){display:none}", Seen),
    ];
    all(&cases, of);
    // The window's own reading is by its own width.
    assert!(!warned(&page("<style media='(min-width:1025px)'>.x{display:none}</style>")));
    assert!(warned(&page("<style media='(max-width:1200px)'>.x{display:none}</style>")));
}

/// Words the text converter has no place for: in the window, its text and an agent's.
#[test]
fn captions_and_drawings_words_are_read() {
    let read = |html: &str| {
        let raw = message(html);
        let (p, s) = (parse(&raw).unwrap(), parse_seen(&raw).unwrap().1);
        let rich: String = p.rich.iter().flatten().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" ");
        (p.text, rich, s)
    };
    for (html, words, unsure) in [
        ("<table><caption>Sales <b>by month</b></caption><tr><td>a</td><td>b</td></tr></table>", "Sales by month", false),
        ("<table><tr><td>a<table><caption>Sales by month</caption><tr><td>x</td></tr></table></td></tr></table>", "Sales by month", false),
        ("<style>td{color:red}</style><table><caption>Sales by month</caption><tr><td>a</td></tr></table>", "Sales by month", false),
        ("<p>a <svg width=90><g><text x=1>Sales</text><text>by <tspan>month</tspan></text></g></svg> b</p>", "Sales by month", true),
    ] {
        let (text, rich, seen) = read(html);
        for (what, got) in [("text", &text), ("rich", &rich), ("agent", &seen.text)] {
            let got = got.replace('*', "");
            let got = got.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(got.contains(words), "{html}: {what} {got}");
        }
        assert_eq!(seen.unsure, unsure, "{html}");
    }
    // At the table's end when it's to be there, and hidden with it.
    let (text, _, _) = read("<table><caption style=caption-side:bottom>Below</caption><tr><td>a</td><td>b</td></tr></table>");
    assert!(text.find("Below") > text.find("a b"), "{text}");
    let html = format!("<p>Dear Ana</p><table style=display:none><caption>{WORDS}</caption><tr><td>a</td></tr></table><p>Bye</p>");
    assert_eq!((agent(&html), warned(&html)), (Hidden, true));
    let html = format!("<style>caption{{display:none}}</style><p>Dear Ana</p><table><caption>{WORDS}</caption><tr><td>a</td></tr></table><p>Bye</p>");
    assert_eq!((agent(&html), warned(&html)), (Hidden, true));
}

/// Rows and cells out of any table are nothing to a browser, nor is what a rule says of them:
/// those in a box, and those after a table right in another's row, which ends that one.
#[test]
fn a_rule_for_a_cell_says_nothing_of_one_out_of_a_table() {
    for (rule, held, told) in [
        ("td", format!("<div><tbody><tr><td>{WORDS}</td></tr></tbody></div>"), Left),
        ("tbody", format!("<table><thead><tr><table><tr><td>a</table></thead><tr><td>{WORDS}</td></tr></table>"), Left),
        ("td", format!("<table><tbody><tr><td>{WORDS}</td></tr></table>"), Hidden),
        ("tbody", format!("<table><thead><tr><td><table><tr><td>a</table></thead><tr><td>{WORDS}</td></tr></table>"), Hidden),
    ] {
        let html = format!("<style>{rule}{{display:none}}</style><p>Dear Ana</p>{held}<p>Bye</p>");
        assert_eq!(agent(&html), told, "{html}");
    }
}
