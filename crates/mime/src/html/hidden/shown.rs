//! What's in a box with room for it or without, what's hidden in ways that can't be followed, and
//! words the text had no place for (issue #255): what's shown is never dropped, and what's hidden
//! is never given as if it were seen.

use super::browsers::*;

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
