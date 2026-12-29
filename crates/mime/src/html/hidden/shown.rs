//! What's in a box with room for it or without, what's hidden in ways that can't be followed, and
//! words the text had no place for (issue #255): what's shown is never dropped, and what's hidden
//! is never given as if it were seen.

use super::browsers::*;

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
