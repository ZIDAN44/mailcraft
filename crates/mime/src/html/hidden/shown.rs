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

/// A box too low for its lines cuts them off.
#[test]
fn lines_past_a_boxs_height_may_be_cut_off() {
    let cut = |style: &str, before: &str| format!("<p>Dear Ana</p><div style='{style}'>{before}{WORDS}</div><p>Bye</p>");
    for (style, before, told) in [
        ("height:2.5px;overflow:hidden", "", Unsure),
        ("max-height:3px;overflow:hidden", "", Unsure),
        ("height:18px;overflow:hidden", "Hello<br>", Unsure),
        ("height:18px;overflow:clip", "<p>Hello</p>", Unsure),
        ("height:90px;overflow:hidden", "<img height=100 src=x>", Unsure),
        ("height:90px;overflow:hidden", "<div style=height:90px></div>", Unsure),
        ("height:90px;overflow:hidden", "<div style=padding-top:90px></div>", Unsure),
        ("height:90px;overflow:hidden", "<br><br><br><br><br>", Unsure),
        ("height:90px;overflow:hidden;line-height:300px", "", Unsure),
        ("height:90px;overflow:hidden;padding-top:90px;box-sizing:border-box", "<p style=margin-top:99px>", Unsure),
        ("height:90px;overflow:hidden;white-space:pre", "\n\n\n\n\n\n\n", Unsure),
        ("width:300px;overflow:hidden;white-space:nowrap", "", Unsure),
        ("width:5px;overflow:hidden", "", Unsure),
        // Room for all of it.
        ("height:90px;overflow:hidden", "Hello<br>", Seen),
        ("height:300px;overflow:hidden", "<p>Hello</p><div style=height:90px></div>", Seen),
        ("height:18px", "Hello<br>", Seen),
        ("height:18px;overflow:auto", "Hello<br>", Seen),
        ("max-height:900px;overflow:hidden;white-space:pre-line", "\n\n\n", Seen),
        ("overflow:hidden;width:600px", "Hello<br>", Seen),
    ] {
        let html = cut(style, before);
        assert_eq!((agent(&html), warned(&html)), (told, false), "{html}");
    }
    // Of what's in one another, the lowest; and what's after one is past its height alone.
    let html = "<p>Dear Ana</p><div style='height:60px;overflow:hidden'><div style='height:50px;overflow:hidden'>x</div><br>".to_string();
    assert_eq!(agent(&format!("{html}{WORDS}</div><p>Bye</p>")), Unsure);
    let html = format!("<p>Dear Ana</p><div style='height:20px;overflow:hidden'>x</div>{WORDS}<p>Bye</p>");
    assert_eq!(agent(&html), Seen);
}

/// Placed past what's shown.
#[test]
fn what_is_placed_out_of_sight_isnt_given_as_seen() {
    let cases = [
        ("position:fixed;top:100%", Unsure),
        ("position:fixed;top:5000px", Unsure),
        ("position:fixed;top:10px", Seen),
        ("padding-left:9999px", Unsure),
        // A page goes down as far as what's on it.
        ("position:absolute;top:5000px", Seen),
    ];
    all(&cases, styled);
    let within = |style: &str| {
        format!("<p>Dear Ana</p><div style='position:relative;height:90px;overflow:hidden'><div style='{style}'>{WORDS}</div></div><p>Bye</p>")
    };
    all(&[("position:absolute;top:95px", Unsure), ("position:absolute;left:700px", Unsure), ("position:absolute;top:5px", Seen)], within);
}

/// Words too faint or too small to be seen by most.
#[test]
fn faint_and_tiny_words_are_told_of() {
    let cases = [
        ("color:color-mix(in srgb, red, transparent 100%)", Unsure),
        ("color:rgba(0,0,0,.1)", Unsure),
        ("font-size:2px", Unsure),
        ("opacity:.05", Unsure),
        ("font-size:9px;opacity:.7;color:rgba(0,0,0,.6)", Seen),
    ];
    all(&cases, styled);
}

/// What isn't known to hide nothing.
#[test]
fn what_could_hide_in_a_way_not_told_is_said_to() {
    let cases = [
        ("contain:strict", Unsure),
        ("rotate:x 90deg", Unsure),
        ("letter-spacing:-1em", Unsure),
        ("font-size-adjust:0", Unsure),
        ("something-new:1", Unsure),
        ("letter-spacing:-.5px;-webkit-font-smoothing:antialiased;mso-line-height-rule:exactly;border-radius:3px", Seen),
    ];
    for (style, told) in cases {
        for html in [styled(style), page(&format!("<style>.x{{{style}}}</style>")), page(&format!("<style>@supports (a:b){{.x{{{style}}}}}</style>"))]
        {
            assert_eq!((agent(&html), warned(&html)), (told, false), "{html}");
        }
    }
}

/// Elements whose words are shown when something opens them, or not at all.
#[test]
fn elements_that_show_nothing_are_told_of() {
    for tag in ["div popover", "div popover=manual", "rp", "meter", "progress", "math><annotation"] {
        let name = tag.split([' ', '>']).next().unwrap();
        let html = format!("<p>Dear Ana</p><{tag}>{WORDS}</{name}><p>Bye</p>");
        assert_eq!((agent(&html), warned(&html)), (Unsure, false), "{html}");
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

/// A box off to the left with no width of its own is as wide as there's room for, past the page's
/// edge and onto it, when a column of `100%` is in it: what's in the other columns is on the page.
#[test]
fn a_wide_table_reaches_out_of_a_box_off_the_page() {
    let off = |style: &str, held: &str| format!("<p>Dear Ana</p><div style='position:absolute;left:-9999px;{style}'>{held}</div><p>Bye</p>");
    let wide = format!("<table width=100%><tr><td style=width:100%><br></td><td>{WORDS}</td></tr></table>");
    for (html, told) in [(off("", &wide), Unsure), (off("width:300px", &wide), Hidden), (off("", &format!("<p>{WORDS}</p>")), Hidden)] {
        assert_eq!((agent(&html), warned(&html)), (told, true), "{html}");
    }
}

/// What's off the page is on it again where it's long enough, or high enough: a browser shows 622
/// of 800 words moved off by `text-indent: -9999px`, and all of them were left out.
#[test]
fn what_reaches_back_onto_the_page_isnt_left_out() {
    let long = format!("{WORDS} ").repeat(12);
    let off = |style: &str, held: &str| format!("<p>Dear Ana</p><div style='{style}'>{held}</div><p>Bye</p>");
    let high = |n: usize| format!("<div style=height:{n}px></div>{WORDS}");
    for (html, told) in [
        (off("text-indent:-9999px", &long), Unsure),
        (off("position:absolute;left:-9999px", &long), Unsure),
        (off("position:relative;left:-9999px;white-space:nowrap", &long), Unsure),
        (off("position:absolute;top:-9999px;width:50px", &long.repeat(4)), Unsure),
        (off("position:absolute;top:-9999px", &high(11_000)), Unsure),
        (off("position:absolute;top:-9999px", &high(500)), Hidden),
        (off("position:absolute;top:-9999px;left:-9999px", &high(11_000)), Hidden),
        // From where it would be, or where what it's in is.
        (off("height:11000px", "") + &off("position:relative;top:-9999px", WORDS), Unsure),
        (off("height:11000px", "") + &format!("<div style=position:relative>{}</div>", off("position:absolute;top:-9999px", WORDS)), Unsure),
        (off("height:11000px", "") + &off("position:absolute;top:-9999px", WORDS), Hidden),
        (off("position:relative;top:-9999px", WORDS), Hidden),
        // Lines no longer than its width.
        (off("position:absolute;left:-9999px;width:300px", &long), Hidden),
        (off("position:relative;left:-9999px", &long), Hidden),
        (off("position:absolute;left:-9999px", &format!("<p>{WORDS}</p>").repeat(12)), Hidden),
        (off("text-indent:-9999px", &format!("<p>{WORDS}</p>").repeat(12)), Hidden),
        // Hidden some other way as well.
        (off("text-indent:-9999px;display:none", &long), Hidden),
        (off("position:absolute;top:-9999px;height:0;overflow:hidden", &high(11_000)), Hidden),
    ] {
        assert_eq!((agent(&html), warned(&html)), (told, true), "{}", html.get(..120).unwrap_or(&html));
    }
}

/// Found in review: moved out of sight by less than what's surely off the page, words were given
/// as seen. What mail moves a little for its looks is seen all the same.
#[test]
fn what_is_moved_a_little_out_of_sight_is_told_of() {
    let after = |before: &str, css: &str| format!("<p>Dear Ana</p>{before}<div style='{css}'>{WORDS}</div><p>Bye</p>");
    let picture = "<img height=300 src=x>";
    for (html, told) in [
        (after("", "position:absolute;top:-450px"), Unsure),
        (after(picture, "position:absolute;top:-60px"), Unsure),
        (after("", "position:relative;top:-60px"), Unsure),
        (after("", "position:absolute;left:-450px;width:400px"), Unsure),
        (after("", "position:relative;right:450px"), Unsure),
        (after("", "position:relative;bottom:60px"), Unsure),
        (after("", "margin-top:-400px"), Unsure),
        (after("", "margin:-60px 0 0"), Unsure),
        (after("", "margin-left:-450px"), Unsure),
        (after("", "text-indent:-450px"), Unsure),
        (after("", "height:2px;overflow:auto"), Unsure),
        (after("", "max-height:6px;overflow:scroll"), Unsure),
        (after("", "height:2px;min-height:0;overflow:auto"), Unsure),
        (after("", "display:grid;grid-template-rows:0;overflow:hidden"), Unsure),
        (after("", "display:grid;grid-template-rows:0fr"), Unsure),
        (after("", "display:grid;grid:minmax(0, 0) / 1fr"), Unsure),
        (after("", "float:right;margin-right:-9999px"), Unsure),
        (after("", "float:right;margin:0 -450px 0 0"), Unsure),
        // With what's before it, in the line or under it.
        (after("<div style=margin-top:-400px></div>", ""), Unsure),
        (after("<div style=margin-bottom:-400px></div>", ""), Unsure),
        (after("<hr style='margin:0 0 -400px'>", ""), Unsure),
        (after("<b style=margin-left:-450px></b>", "display:inline"), Unsure),
        (format!("<p>Dear Ana</p><div style=height:600px><p style=margin-top:-400px>{WORDS}</p></div><p>Bye</p>"), Unsure),
        (
            format!("{}{}", "<table><tr><td>".repeat(12), after("", "margin-top:-60px"))
                .replace("<p>Dear Ana</p>", "")
                .replace("<p>Bye</p>", "Dear Ana. Bye"),
            Unsure,
        ),
        // As mail has them.
        (after("", "margin:0 inherit;margin-right:inherit"), Seen),
        (after("<div style='margin-bottom:-9999px;padding-bottom:9999px'>a</div>", ""), Seen),
        (after(&"<p style=margin-top:-12px>a</p>".repeat(40), ""), Seen),
        (after("<b style=margin-left:-450px></b>", ""), Seen),
        (after(picture, "margin-top:-60px"), Seen),
        (after(picture, "position:relative;top:-60px"), Seen),
        (after("", "margin:-8px -8px 0 -20px"), Seen),
        (after("", "margin-left:-5.4pt"), Seen),
        (after("", "margin-left:144pt;text-indent:-144pt"), Seen),
        (after("", "margin-right:-15px"), Seen),
        (after("", "position:absolute;top:10px;right:-10px"), Seen),
        (after("", "position:absolute;bottom:200px"), Seen),
        (after("", "height:20px;overflow:auto"), Seen),
        (after("", "height:2px;min-height:40px;overflow:auto"), Seen),
        (after("", "display:grid;grid-template-columns:repeat(2, minmax(0, 1fr));grid-auto-rows:20px"), Seen),
    ] {
        assert_eq!(agent(&html), told, "{html}");
    }
}

/// Found in review: ordinary properties, each of which said that some words may be hidden.
#[test]
fn what_mail_is_laid_out_with_hides_nothing() {
    for (css, told) in [
        ("-webkit-overflow-scrolling:touch;-moz-tab-size:4;-webkit-padding-start:40px", Seen),
        ("aspect-ratio:16/9", Seen),
        ("aspect-ratio:600/400", Seen),
        ("aspect-ratio:auto 2", Seen),
        ("aspect-ratio:1000/1", Unsure),
        ("container-type:inline-size;container-name:a", Seen),
        ("container:a / size", Unsure),
        ("container-type:size;overflow:hidden", Unsure),
    ] {
        let html = format!("<p>Dear Ana</p><div style='{css}'>{WORDS}</div><p>Bye</p>");
        assert_eq!(agent(&html), told, "{html}");
    }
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
