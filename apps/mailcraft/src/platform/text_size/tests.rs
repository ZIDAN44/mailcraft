use super::*;

/// Windows' Text size, as the registry keeps it: missing is 100 %, and only its own range counts.
#[test]
fn windows_text_size_is_its_percent() {
    assert_eq!(from_windows(None), None);
    assert_eq!(from_windows(Some(150)), Some(1.5));
    assert_eq!(from_windows(Some(225)), Some(2.25));
    assert_eq!(from_windows(Some(99)), None);
    assert_eq!(from_windows(Some(4000)), None);
}

/// The scale kept: 1 when none was said or it's out of range; a change is said once.
#[test]
fn the_scale_is_kept_within_reason() {
    let text = SystemText::default();
    assert_eq!(text.scale(), 1.0);
    assert!(text.set_scale(Some(1.25)));
    assert!(!text.set_scale(Some(1.25)), "the same again isn't a change");
    assert_eq!(text.scale(), 1.25);
    for odd in [Some(f32::NAN), Some(9.0), Some(0.1), None] {
        text.set_scale(odd);
        assert_eq!(text.scale(), 1.0, "{odd:?}");
    }
}

/// GNOME's font descriptions: the family without its style words, and the size.
#[test]
fn gnome_fonts_are_read_from_their_description() {
    assert_eq!(pango_font("Cantarell 11"), Some(("Cantarell".into(), 11.0)));
    assert_eq!(pango_font("Adwaita Sans 11"), Some(("Adwaita Sans".into(), 11.0)));
    assert_eq!(pango_font("Noto Sans Bold Italic 10.5"), Some(("Noto Sans".into(), 10.5)));
    assert_eq!(pango_font("Inter, 12"), Some(("Inter".into(), 12.0)));
    assert_eq!(pango_font("Cantarell"), None, "no size");
    assert_eq!(pango_font("Cantarell -3"), None);
    assert_eq!(pango_font(""), None);
}

/// KDE's font, from its value and from `kdeglobals`' `[General]` section alone.
#[test]
fn kde_fonts_are_read_from_kdeglobals() {
    assert_eq!(kde_font("Noto Sans,10,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"), Some(("Noto Sans".into(), 10.0)));
    assert_eq!(kde_font("Inter,12.5,-1,5,50,0,0,0,0,0"), Some(("Inter".into(), 12.5)));
    assert_eq!(kde_font("Noto Sans"), None);
    let file = "[WM]\nfont=Wrong,30\n\n[General]\nfixed=Hack,10,-1,5,400\nfont=Noto Sans,11,-1,5,400,0,0,0,0,0\n";
    assert_eq!(kdeglobals_font(file), Some(("Noto Sans".into(), 11.0)));
    assert_eq!(kdeglobals_font("[General]\nfixed=Hack,10\n"), None);
}

/// A family is looked for once: the same again isn't, and one that can't be drawn in leaves the
/// window's font as it is.
#[test]
fn a_family_is_looked_for_once() {
    let text = SystemText::default();
    let found = UiFont { opsz: Some(11.0), ..UiFont::default() };
    assert!(text.set_family("Inter", |_| Some(found.clone())));
    assert!(!text.set_family("Inter", |_| panic!("looked for again")));
    assert_eq!(text.take_font(), Some(found));
    assert_eq!(text.take_font(), None, "taken once");
    assert!(!text.set_family("Not There", |_| None));
    assert_eq!(text.take_font(), None);
}

/// What a desktop said, as the window takes it: GNOME's font against 11 points times its text
/// scaling factor, KDE's against 10, nothing said as it comes.
#[test]
fn the_desktops_font_and_size_are_chosen() {
    assert_eq!(chosen(Some("Cantarell 11"), Some(1.0), None, false), (Some("Cantarell".into()), Some(1.0)));
    assert_eq!(chosen(Some("Inter 13.75"), Some(1.2), None, false), (Some("Inter".into()), Some(1.5)));
    assert_eq!(chosen(None, Some(1.25), None, false), (None, Some(1.25)), "the factor alone");
    assert_eq!(chosen(Some("Cantarell 11"), None, Some("Noto Sans,12,-1,5,400"), false), (Some("Noto Sans".into()), Some(1.2)), "KDE's first");
    assert_eq!(chosen(Some("Cantarell 11"), Some(f64::NAN), None, false), (Some("Cantarell".into()), Some(1.0)));
    assert_eq!(chosen(None, None, None, false), (None, Some(1.0)));
}

/// Issue #287: on Linux Mint's Cinnamon (X11) text was made larger twice, magnified until set to
/// 80 or 90 %: GNOME's and Cinnamon's text scaling factor is in `Xft.dpi`, so in the window's
/// scale already. An X11 window takes the font's size alone; a Wayland one the factor too.
#[test]
fn an_x11_windows_scale_has_the_factor_already() {
    assert_eq!(chosen(None, Some(1.25), None, true), (None, Some(1.0)), "the factor alone: in the window's scale");
    assert_eq!(chosen(Some("Inter 13.75"), Some(1.2), None, true), (Some("Inter".into()), Some(1.25)), "the font's size alone");
    assert_eq!(chosen(Some("Inter 13.75"), Some(1.2), None, false), (Some("Inter".into()), Some(1.5)), "on Wayland both");
    let text = SystemText::default();
    assert!(!text.x11());
    text.drawn_through_x11(true);
    assert!(text.x11());
}
