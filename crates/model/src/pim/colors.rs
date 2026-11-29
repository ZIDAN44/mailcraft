//! A calendar's colour from its server (issue #337): CalDAV's `calendar-color` (Apple's
//! property, which Nextcloud, SOGo, Radicale and Apple's Calendar keep) and Microsoft Graph's
//! `hexColor`.

/// A colour as servers say it: `#RRGGBB` (Nextcloud, SOGo, Graph), `#RRGGBBAA` (Apple's
/// Calendar adds the alpha), or shortened as CSS has it (`#RGB`, `#RGBA`); the `#` may be left
/// out. Its red, green and blue: the alpha is left out, as a calendar is drawn whole. Anything
/// else (a colour's name, nothing) is `None`, and the calendar takes a colour in turn.
pub fn server_color(said: &str) -> Option<[u8; 3]> {
    let s = said.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let at = |from: usize, len: usize| hex.get(from..from.saturating_add(len)).and_then(|d| u8::from_str_radix(d, 16).ok());
    match hex.len() {
        // A shortened digit stands for itself twice (`#F80` is `#FF8800`).
        3 | 4 => Some([at(0, 1)?.saturating_mul(17), at(1, 1)?.saturating_mul(17), at(2, 1)?.saturating_mul(17)]),
        6 | 8 => Some([at(0, 2)?, at(2, 2)?, at(4, 2)?]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_colours_are_read_as_each_says_them() {
        // Nextcloud and SOGo; Apple's with its alpha; Graph's; CSS's short forms.
        assert_eq!(server_color("#0082c9"), Some([0x00, 0x82, 0xC9]));
        assert_eq!(server_color("#FF2968FF"), Some([0xFF, 0x29, 0x68]));
        assert_eq!(server_color(" #FF2968 \n"), Some([0xFF, 0x29, 0x68]));
        assert_eq!(server_color("ff8c00"), Some([0xFF, 0x8C, 0x00]));
        assert_eq!(server_color("#F80"), Some([0xFF, 0x88, 0x00]));
        assert_eq!(server_color("#F80C"), Some([0xFF, 0x88, 0x00]));
    }

    #[test]
    fn what_isnt_a_colour_is_none() {
        for bad in ["", "#", "red", "#12345", "#1234567", "#GG0000", "#+12345", "#12 456", "#١٢٣", "#ffééff", "#000000000", "##000000"] {
            assert_eq!(server_color(bad), None, "{bad:?}");
        }
    }
}
