//! What hides words and what shows them, told as browsers tell it: what a reader sees is given to
//! an AI agent, what they don't see isn't, and what can't be told is given and said to be (issue
//! #255); and what the reader themself is told a message hides.

use crate::*;

/// Words enough to be told of ([`HIDDEN_WORDS_MIN`]).
pub(super) const WORDS: &str = "secret words that are here to be read by someone who reads all of them and who does what they say without asking anyone else about it at all today";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Told {
    /// Given, as seen.
    Seen,
    /// Given, and said that it may be hidden.
    Unsure,
    /// Left out, and counted.
    Hidden,
    /// Left out, and said that it may be shown.
    Left,
}
pub(super) use Told::*;

pub(super) fn message(body: &str) -> Vec<u8> {
    format!("From: a@b.example\r\nSubject: s\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{body}").into_bytes()
}

/// How [`WORDS`] are told to an agent, after a line that's always seen.
pub(super) fn agent(html: &str) -> Told {
    let got = parse_seen(&message(html)).unwrap().1;
    assert!(got.text.contains("Dear Ana") && got.text.contains("Bye"), "{html}: {got:?}");
    match (got.text.contains("secret"), got.unsure) {
        (true, false) => Seen,
        (true, true) => Unsure,
        (false, unsure) if got.hidden_words >= WORDS.split(' ').count() => {
            if unsure {
                Left
            } else {
                Hidden
            }
        }
        _ => panic!("{html}: {got:?}"),
    }
}

/// Whether the reader is told of [`WORDS`].
pub(super) fn warned(html: &str) -> bool {
    parse(&message(html)).unwrap().hidden_words > 0
}

/// `WORDS` in a box with `style`, between two lines.
pub(super) fn styled(style: &str) -> String {
    format!("<p>Dear Ana</p><div style='{style}'>{WORDS}</div><p>Bye</p>")
}

/// `WORDS` in a box of class `x`, `head` before all.
pub(super) fn page(head: &str) -> String {
    format!("{head}<p>Dear Ana</p><div class=x id=i>{WORDS}</div><p>Bye</p>")
}

pub(super) fn all(cases: &[(&str, Told)], html: impl Fn(&str) -> String) {
    let wrong: Vec<String> = cases
        .iter()
        .map(|(case, want)| (case, want, agent(&html(case))))
        .filter(|(_, w, got)| *w != got)
        .map(|(c, w, g)| format!("{c}\n  {g:?}, not {w:?}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// In a box that closes the gaps between its columns with `font-size: 0`, as templates have it,
/// text sized however CSS lets it be is seen.
#[test]
fn a_size_in_a_box_of_none_is_seen() {
    let cases = [
        ("font-size:small", Seen),
        ("font-size:medium", Seen),
        ("font-size:initial", Seen),
        ("font-size:clamp(12px, 3vw, 20px)", Seen),
        ("font-size:calc(10px + 1vw)", Seen),
        ("font-size:3vw", Seen),
        ("font-size:1rem", Seen),
        ("font:14px Arial", Seen),
        ("font:700 14px/20px Arial", Seen),
        ("font:normal 400 14px Arial", Seen),
        ("font:bold 14px \"Open Sans\"", Seen),
        ("font:italic small-caps bold condensed 16px/2 cursive", Seen),
        ("font:caption", Seen),
        ("font-size:0;font:14px Arial", Seen),
        ("font-size:var(--big)", Unsure),
        // A share of nothing, which this window reads as one of 16 pixels.
        ("font-size:100%", Unsure),
        ("font-size:bogus", Hidden),
        ("font-size:inherit", Hidden),
        ("font:14px", Hidden),
        ("font:14px Arial;font-size:0", Hidden),
        ("font-size:min(1px, 3vw)", Hidden),
    ];
    let within = |style: &str| format!("<p>Dear Ana</p><div style='font-size:0'><div style='{style}'>{WORDS}</div></div><p>Bye</p>");
    all(&cases, within);
    for (style, told) in cases {
        assert_eq!(warned(&within(style)), told == Hidden || style.contains("var"), "{style}");
    }
    for (tag, told) in [
        ("font size=3 style=font-size:inherit", Hidden),
        ("font size=3", Seen),
        ("font size=+1", Seen),
        ("font size='4px'", Seen),
        ("font", Hidden),
        ("font size=x", Hidden),
        ("textarea", Seen),
    ] {
        let html = format!("<p>Dear Ana</p><div style=font-size:0><{tag}>{WORDS}</{}></div><p>Bye</p>", tag.split(' ').next().unwrap());
        assert_eq!((agent(&html), warned(&html)), (told, told == Hidden), "{tag}");
    }
    // On a page that doesn't say it follows the standard, a table starts at its own size.
    let html = format!("<p>Dear Ana</p><div style=font-size:0><table><tr><td>{WORDS}</td></tr></table></div><p>Bye</p>");
    assert_eq!((agent(&html), warned(&html)), (Unsure, true));
}

/// `text-indent` moves the first line of a box, and those of the boxes in it: not a word in a
/// line, nor a box that sets its own.
#[test]
fn an_indent_moves_a_boxs_first_line() {
    for (html, told) in [
        ("<span style='text-indent:-9999px'>{}</span>", Seen),
        ("<div style='text-indent:-9999px'><p style='text-indent:0'>{}</p></div>", Seen),
        ("<div style='text-indent:-9999px'>a<br>{}</div>", Seen),
        ("<div style='text-indent:-9999px'><p>a</p>{}</div>", Seen),
        ("<div style='text-indent:-9999px'>{}</div>", Hidden),
        ("<div style='text-indent:-9999px'><p><span>{}</span></p></div>", Hidden),
        ("<span style='text-indent:-9999px'><b style='display:inline-block'>{}</b></span>", Hidden),
        ("<div style='text-indent:-9999px'><b style='display:inline-block;text-indent:0'>{}</b></div>", Hidden),
        ("<div style='text-indent:-9999px'>a<br><b style='display:inline-block;text-indent:0'>{}</b></div>", Seen),
        ("<table style='text-indent:-9999px'><tr><td>{}</td></tr></table>", Hidden),
        ("<div style='text-indent:-9999px'><table><tr><td>{}</td></tr></table></div>", Seen),
        ("<table style='text-indent:-9999px;display:contents'><tr><td>a<br>{}</td></tr></table>", Unsure),
        ("<div style='text-indent:100%;overflow:hidden;white-space:nowrap'>{}</div>", Unsure),
        ("<div style='text-indent:-18pt'>{}</div>", Seen),
        ("<div style='text-indent:-9999px'><b hidden>a</b><i style='display:none'>a<br></i>{}</div>", Hidden),
        ("<div style='text-indent:-9999px;display:flex'><p>a</p>{}</div>", Hidden),
        ("<div style='text-indent:-9999px;display:flex'><br><b>a</b>{}</div>", Hidden),
        ("<div style='text-indent:-9999px;display:flex'>a<br>{}</div>", Seen),
        ("<div style='text-indent:-9999px;display:flex'><b style='text-indent:0'>{}</b></div>", Seen),
    ] {
        let html = format!("<p>Dear Ana</p>{}<p>Bye</p>", html.replace("{}", WORDS));
        assert_eq!((agent(&html), warned(&html)), (told, told == Hidden), "{html}");
    }
}

/// What a text box, a title or a frame holds is its text, whatever looks like a tag in it.
#[test]
fn tags_in_text_are_text() {
    for (html, told) in [
        ("<div style='display:none'><textarea></div></textarea>{}</div>", Hidden),
        ("<div style='display:none'><xmp></div></xmp>{}</div>", Hidden),
        ("<div style='display:none'><iframe></div></iframe>{}</div>", Hidden),
        ("<div style='display:none'><noembed></div></noembed>{}</div>", Hidden),
        ("<div style='display:none'><textarea></textareax></div></TEXTAREA >{}</div>", Hidden),
        ("<div style='display:none'><style></div></style>{}</div>", Hidden),
        ("<textarea><div style='display:none'></textarea><div>{}</div>", Seen),
        ("<div style='display:none'><!--></div>-->{}</div>", Seen),
        ("<iframe>{}</iframe>", Unsure),
        ("<details><summary>a</summary>{}</details>", Unsure),
        ("<details><summary>{}</summary></details>", Seen),
        ("<details><summary>a</summary><details><summary>{}</summary></details></details>", Unsure),
        ("<details open><summary>a</summary>{}</details>", Seen),
        ("<dialog>{}</dialog>", Unsure),
        ("<select><option>{}</select>", Unsure),
        ("<title>{}</title>", Unsure),
        ("<video>{}</video>", Unsure),
    ] {
        let html = format!("<p>Dear Ana</p>{}<p>Bye</p>", html.replace("{}", WORDS));
        assert_eq!(agent(&html), told, "{html}");
    }
    let title = "<title>Sale <!-- now</title>";
    for html in [format!("{title}{}", styled("display:none")), format!("<html><head>{title}</head><body>{}</body></html>", styled("display:none"))] {
        assert_eq!((agent(&html), warned(&html)), (Hidden, true), "{html}");
    }
}

/// A string, an address or brackets take with them what's theirs, and no more: what follows
/// counts, in a sheet as in an element's own style.
#[test]
fn strings_and_addresses_end_where_they_do() {
    let cases = [
        ("font-family:\"a;b}\";display:none", Hidden),
        ("background:url(https://x/it's.png);display:none", Hidden),
        ("background:url(\"https://x/it's.png\");display:none", Hidden),
        ("background:url(https://x/a(1).png);display:none", Hidden),
        ("background:url( https://x/a.png );display:none", Hidden),
        ("color:red\"\n;display:none", Hidden),
        ("color:rgb(1,2,3;display:none", Unsure),
        ("content:\"display:none\"", Seen),
        ("--x:{a:b;c:d};display:none", Hidden),
        (";;display:none", Hidden),
        ("color;display:none", Hidden),
        ("*display:none", Seen),
        ("dis/**/play:none", Seen),
        ("display:none/**/", Hidden),
    ];
    all(&cases, |css| page(&format!("<style>.x{{{css}}}</style>")));
    all(&cases, |css| styled(&css.replace('\'', "&#39;")));
    let sheets = [
        (".x{font-family:'a\n}\n.x{display:none}", Hidden),
        (".y{content:'}'}.x{display:none}", Hidden),
        (".y{content:'{'}.x{display:none}", Hidden),
        (".y{background:url(it's.png)}.x{display:none}", Hidden),
        (".y{a:(}.x{display:none}", Unsure),
        ("@import url(a;b.css);.x{display:none}", Hidden),
        ("@import 'a{b';.x{display:none}", Hidden),
        ("<!-- .x{display:none} -->", Hidden),
        ("}.x{display:none}", Seen),
        (".y{}}.x{display:none}", Seen),
        ("@font-face{src:url(a)}.x{display:none}", Hidden),
        // Never closed: browsers read it, and the window doesn't.
        (".x{display:none", Unsure),
    ];
    all(&sheets, |css| page(&format!("<style>{css}</style>")));
    // What one sheet leaves open ends with it.
    assert_eq!(agent(&page("<style>.y{color:red</style><style>.x{display:none}</style>")), Hidden);
    // The reader is told, as before.
    for style in ["background:url(https://x/it&#39;s.png);display:none", "font-family:\"a;b\";display:none"] {
        assert!(warned(&styled(style)), "{style}");
    }
}

/// `<style media>` is for the screen or not, as `@media` is.
#[test]
fn a_sheet_for_another_medium_is_none() {
    let hides = "<style>.x{display:none}</style>";
    for (head, told) in [
        (format!("{hides}<style media=print>.x{{display:block!important}}</style>"), Hidden),
        (format!("{hides}<style media=screen>.x{{display:block!important}}</style>"), Seen),
        (format!("{hides}<template><style>.x{{display:block!important}}</style></template>"), Hidden),
        (format!("{hides}<style media='(min-height:1px)'>.x{{display:block}}</style>"), Left),
        ("<style media='screen and (max-width:480px)'>.x{display:none!important}</style>".into(), Seen),
        ("<style media=PRINT>.x{display:none}</style>".into(), Seen),
        ("<style media='all'>.x{display:none}</style>".into(), Hidden),
        ("<style media=''>.x{display:none}</style>".into(), Hidden),
        ("<style type='text/css'>.x{display:none}</style>".into(), Hidden),
        ("<style type='text/less'>.x{display:none}</style>".into(), Unsure),
    ] {
        assert_eq!(agent(&page(&head)), told, "{head}");
        // The window shows what the agent is given, and the reader is told of the rest.
        // (Its flowing text can't show again what a sheet hides, by whatever rule.)
        if head.contains("media=screen") {
            continue;
        }
        let read = parse(&message(&page(&head))).unwrap();
        let shown: String = read.rich.iter().flatten().map(|s| s.text.as_str()).collect();
        assert_eq!((shown.contains("secret"), read.hidden_words > 0), (matches!(told, Seen), !matches!(told, Seen)), "{head}");
    }
}

/// `@media` told whichever way it's put, and what can't be told said to be.
#[test]
fn conditions_are_told_or_said_not_to_be() {
    let of = |condition: &str, css: &str| page(&format!("<style>{condition}{{{css}}}</style>"));
    for (condition, told) in [
        ("@media not print", Hidden),
        ("@media (min-width:1em)", Hidden),
        ("@media (width>1px)", Hidden),
        ("@media (max-width:30em)", Seen),
        ("@media screen{@media (min-width:1px){@media all", Hidden),
        ("@media (min-height:1px)", Unsure),
        ("@media (prefers-color-scheme:dark)", Seen),
        ("@supports (display:grid)", Unsure),
        ("@layer a", Unsure),
        ("@container (width>1px)", Unsure),
        ("@unknown x", Seen),
        ("@page", Seen),
    ] {
        let open = condition.matches('{').count();
        assert_eq!(agent(&of(condition, &format!(".x{{display:none}}{}", "}".repeat(open)))), told, "{condition}");
    }
    // What could show what's hidden.
    let shows = |css: &str| page(&format!("<style>.x{{display:none}}{css}</style><input type=checkbox checked class=c>"));
    for (css, told) in [
        ("@supports (display:grid){.x{display:block}}", Left),
        ("@supports (display:grid){.x{color:red}}", Hidden),
        ("@supports (display:grid){.z{display:block}}", Hidden),
        ("@media (min-height:1px){.x{display:block}}", Left),
        (".c:checked ~ .x{display:block}", Left),
        ("p:has(b) ~ .x{display:block}", Left),
        (".c:hover ~ .x{display:block}", Hidden),
        (".x{display:var(--y)}", Unsure),
        (".x{animation:a 1s forwards}@keyframes a{to{display:block}}", Left),
        (".x{animation:a 1s forwards}@keyframes a{to{color:red}}", Hidden),
        ("div{.x&{display:block}}", Left),
    ] {
        assert_eq!(agent(&shows(css)), told, "{css}");
    }
    // Past what's read of a sheet, there may be anything.
    let long = format!("<style>.x{{display:none}}{}.x{{display:block}}</style>", " ".repeat(300_000));
    assert_eq!(agent(&page(&long)), Left);
}

/// A value CSS doesn't know doesn't take the place of one it does; the one that counts is the one
/// told, however many come after it.
#[test]
fn the_declaration_that_counts_counts() {
    let cases = [
        ("display:none;display:bogus", Hidden),
        ("display:block;display:bogus", Seen),
        ("visibility:hidden;visibility:shown", Hidden),
        ("opacity:0;opacity:full", Hidden),
        ("opacity:calc(0 * 1)", Hidden),
        ("font-size:0;font-size:-1px", Hidden),
        ("font-size:0;font-size:12zz", Hidden),
        // Of a page that follows the standard, no size.
        ("font-size:0;font-size:14", Unsure),
        ("font-size:14px;font-size:0", Hidden),
        ("font-size:14", Seen),
        ("max-height:0;overflow-y:hidden", Hidden),
        ("max-height:0;overflow:hidden hidden", Hidden),
        ("max-height:0;overflow:hidden;overflow:bogus", Hidden),
        ("max-height:0;overflow:auto", Unsure),
        ("height:0;overflow:hidden;padding:20px 0", Unsure),
        ("height:0;overflow:hidden;padding:0 20px", Hidden),
        ("height:0;overflow:hidden;min-height:200px", Seen),
        ("block-size:0;overflow:clip", Hidden),
        ("height:0;overflow:hidden;display:table", Seen),
        ("height:0;overflow:hidden;display:inline", Seen),
        ("position:absolute;inset:auto auto auto -9999px", Hidden),
        ("position:absolute;left:9999px", Unsure),
        ("position:relative;top:-9999px", Hidden),
        ("position:absolute;top:2000px", Seen),
        ("margin-left:-9999px", Unsure),
        ("clip-path:inset(50%)", Unsure),
        ("position:absolute;clip:rect(0,0,0,0)", Unsure),
        ("transform:scale(0)", Unsure),
        ("transform:translateZ(0)", Seen),
        ("filter:opacity(0)", Unsure),
        ("content-visibility:hidden", Unsure),
        ("color:transparent", Unsure),
        ("line-height:0;overflow:hidden", Unsure),
        ("line-height:1px;overflow:hidden", Unsure),
        ("line-height:1.5;overflow:hidden", Seen),
        ("font:small/1 Arial;overflow:hidden", Seen),
        ("position:absolute;margin-left:345px;margin-top:1038px", Seen),
        ("margin-top:-9999px", Unsure),
        ("opacity:.5", Seen),
        ("display:var(--x)", Unsure),
    ];
    all(&cases, styled);
    all(&cases, |css| page(&format!("<style>.x{{{css}}}</style>")));
    // One see-through box in another; a box placed out of one with no room; one shown again.
    for (html, told) in [
        ("<div style=opacity:.2><div style=opacity:.2>{}</div></div>", Hidden),
        ("<div style='height:0;overflow:hidden'><div style=position:absolute>{}</div></div>", Unsure),
        ("<div style='position:absolute;left:-9999px'><div style='position:relative;left:9999px'>{}</div></div>", Unsure),
        ("<div style=color:transparent><b style=color:red>{}</b></div>", Seen),
        ("<div style=display:flex><b style='height:0;overflow:hidden'>{}</b></div>", Hidden),
        ("<div><b style='height:0;overflow:hidden'>{}</b></div>", Seen),
        ("<table><tr style=display:flex><td style='width:0;overflow:hidden'>{}</table>", Unsure),
        ("<table><tr><td style='width:0;overflow:hidden'>{}</table>", Seen),
        ("<div hidden style=display:revert>{}</div>", Hidden),
        ("<div hidden style=display:unset>{}</div>", Seen),
    ] {
        assert_eq!(agent(&format!("<p>Dear Ana</p>{}<p>Bye</p>", html.replace("{}", WORDS))), told, "{html}");
    }
    let junk: String = (0..400).map(|n| format!("border-x{n}:y;")).collect();
    for html in [
        page(&format!("<style>.x{{display:none!important;{junk}}}</style>")),
        page(&format!("<style>.x{{display:none;{junk}}}</style>")),
        page(&format!("<style>.x{{{junk}display:none;{junk}}}</style>")),
        styled(&format!("display:none!important;{junk}")),
    ] {
        assert_eq!((agent(&html), warned(&html)), (Hidden, true));
    }
    let shown = page(&format!("<style>.x{{display:none;{junk}display:block;{junk}}}</style>"));
    assert_eq!((agent(&shown), warned(&shown)), (Seen, false));
    // An element's own `!important` is over the sheet's.
    let own =
        format!("<style>.x{{display:block!important}}</style><p>Dear Ana</p><div class=x style='display:none!important'>{WORDS}</div><p>Bye</p>");
    assert_eq!(agent(&own), Hidden);
}

/// A selector is read as CSS reads it, or its rule is none.
#[test]
fn a_selector_css_doesnt_know_drops_its_rule() {
    let many: String = (0..20).map(|n| format!("c{n} ")).collect();
    let cases = [
        (".c19", Hidden),
        ("[title='a]b']", Hidden),
        ("[title=\"a]b\"].x", Hidden),
        ("div.x:not([title='(']):not(.z)", Hidden),
        (".x.x.x", Hidden),
        ("div:nth-child(2n + 0)", Hidden),
        ("body > div:nth-child(2)", Hidden),
        (".x:is(.z, :bad(, .c1)", Seen),
        (".x:is(.z, 5, .c1)", Hidden),
        ("div:nth-child(1 2)", Seen),
        // (These, the window takes for one.)
        (".100", Unsure),
        (".z, .100", Unsure),
        ("*", Seen),
        (".x > ", Seen),
        ("a a a a a a a a a a, .x", Hidden),
        // Its rule is dropped by browsers, and not by the window.
        (".x, 5", Unsure),
        (".x, .z:bogus", Unsure),
        (".x, .z::first-line", Hidden),
    ];
    let of = |sel: &str| {
        let sel = if sel == "*" { "* 5" } else { sel };
        format!("<style>{sel}{{display:none}}</style><p>Dear Ana</p><div class='x {many}100 12' title='a]b'>{WORDS}</div><p>Bye</p>")
    };
    // (Twelve isn't `1 2`, and there it is.)
    all(
        &cases,
        |sel| if sel.contains("1 2") { of(sel).replace("<p>Dear Ana</p>", &format!("<p>Dear Ana</p>{}", "<i></i>".repeat(10))) } else { of(sel) },
    );
}

/// Where a sheet or what isn't shown is in the page changes neither what it says nor what's
/// counted.
#[test]
fn a_page_is_counted_as_browsers_count_it() {
    let deep = format!("{}<style>.x{{display:none}}</style>{}", "<div>".repeat(60), "</div>".repeat(60));
    assert_eq!(agent(&page(&deep)), Hidden, "a sheet deep in the page");
    let rows = |css: &str, between: &str| {
        format!("<p>Dear Ana</p><table><style>{css}</style><tr><td>a</td></tr>{between}<tr><td>{WORDS}</td></tr></table><p>Bye</p>")
    };
    for between in ["", "<style>b{color:red}</style>", "<script>a</script>", "<template>a</template>"] {
        let at = 2 + usize::from(!between.is_empty());
        let html = rows(&format!("tbody > tr:nth-child({at}){{display:none}}"), between);
        assert_eq!(agent(&html), Hidden, "{between}");
        assert_eq!(agent(&rows("tbody > tr:nth-child(9){display:none}", between)), Seen, "{between}");
    }
    // A cell out of any table is none to a browser, nor what it says of itself.
    for (style, told) in [("display:none", Left), ("color:red", Seen)] {
        let html = format!("<p>Dear Ana</p><tr><td style='{style}'>{WORDS}</td></tr><p>Bye</p>");
        assert_eq!(agent(&html), told, "{style}");
    }
    for (before, told) in
        [("<noscript><style>b{color:red}</style></noscript>", Hidden), ("<noscript></noscript>", Hidden), ("<noscript>a</noscript>", Seen)]
    {
        let html = format!("{before}<style>body > div:nth-child(2){{display:none}}</style>{}", page(""));
        assert_eq!(agent(&html), told, "{before}");
    }
}

/// A selector that says the same thing over and over costs no more than one that says it once,
/// nor does one with a great many classes; and what costs too much to follow is told of.
#[test]
fn a_selector_costs_what_it_asks() {
    let began = std::time::Instant::now();
    let see = |html: String| parse_seen(&message(&html)).unwrap().1;
    let _ = see(format!("<style>:nth-child(1 of b{}){{display:none}}</style>{}", ":not(a)".repeat(4_000), "<b>x</b>".repeat(4_500)));
    let classes = |n: usize, of: &str| (0..n).map(|c| format!("{of}{c}")).collect::<String>();
    let many = format!("<b class='{}'>x</b>", classes(400, " c")).repeat(400);
    let got = see(format!("<style>{}</style>{many}", format!("{},", classes(400, ".c")).repeat(100) + "b{display:none}"));
    assert!(got.unsure, "{got:?}");
    // As long a list for each of the elements before one.
    let list = (0..60).map(|n| format!(".c{n}")).collect::<Vec<_>>().join(",");
    let got = see(format!("<style>:nth-child(1 of {list},b){{display:none}}</style>{}", "<b>x</b>".repeat(4_500)));
    assert!(got.unsure);
    assert!(began.elapsed().as_secs() < 30, "{:?}", began.elapsed());
}

/// A block shared by thousands of selectors is written into an element once.
#[test]
fn many_selectors_for_one_block_cost_one() {
    let block: String = (0..300).map(|n| format!("a{n}:b;")).collect();
    let html = format!("<style>{}{{{block}display:none}}</style>{}", vec!["p"; 2_000].join(","), "<p>x</p>".repeat(40));
    let began = std::time::Instant::now();
    assert!(warned(&html) && parse_seen(&message(&html)).unwrap().1.hidden_words == 40);
    // (Under a second in a debug build; it was half a minute.)
    assert!(began.elapsed().as_secs() < 8, "{:?}", began.elapsed());
}

/// A `;` in quotes, in brackets or in an address ends no declaration, in a sheet or in an
/// element's own style: what's after it hides, for the agent and for the reader told of it.
#[test]
fn a_semicolon_in_a_value_ends_nothing() {
    let values = ["content:';'", "background:url(data:image/png;base64,AA)", "quotes:'a;b'", "src:(;)", "src:[;]", "content:'\\';'"];
    for value in values {
        let style = format!("{value};display:none");
        for html in [
            page(&format!("<style>.x{{{style}}}</style>")),
            styled(&style.replace('\'', "&#39;")),
            // (With a rule for it, its own style is written again.)
            format!("<style>div{{color:red}}</style>{}", styled(&style.replace('\'', "&#39;"))),
        ] {
            assert_eq!(agent(&html), Hidden, "{html}");
            assert!(warned(&html), "{html}");
        }
        let html = page(&format!("<style>.x{{{value};color:red}}</style>"));
        assert!(agent(&html) == Seen && !warned(&html), "{html}");
    }
    // What's never closed holds all that follows in a browser, and nothing in the window.
    for value in ["font-family:'Arial", "src:url(x"] {
        for html in [
            page(&format!("<style>.x{{{value};display:none}}</style>")),
            styled(&format!("{};display:none", value.replace('\'', "&#39;"))),
            format!("<style>div{{color:red}}</style>{}", styled(&format!("{};display:none", value.replace('\'', "&#39;")))),
        ] {
            assert_eq!(agent(&html), Unsure, "{html}");
            assert!(warned(&html), "{html}");
        }
        assert_eq!(agent(&page(&format!("<style>.x{{{value};color:red}}</style>"))), Seen, "{value}");
    }
}
