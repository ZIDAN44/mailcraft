//! The paper a document is laid out on: A4, or Letter (or Legal) where that's what's in the
//! printer, as the system or the region says.

/// A page's size, in points (72 to an inch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
}

impl Default for Paper {
    fn default() -> Self {
        Paper::A4
    }
}

/// Where Letter is the paper (CLDR's `paperSize`: US-Letter); A4 everywhere else.
const LETTER_REGIONS: [&str; 14] = ["BZ", "CA", "CL", "CO", "CR", "GT", "MX", "NI", "PA", "PH", "PR", "SV", "US", "VE"];

impl Paper {
    /// ISO A4, 210 × 297 mm.
    pub const A4: Paper = Paper { width: 595.28, height: 841.89 };
    /// US Letter, 8.5 × 11 in.
    pub const LETTER: Paper = Paper { width: 612.0, height: 792.0 };
    /// US Legal, 8.5 × 14 in.
    pub const LEGAL: Paper = Paper { width: 612.0, height: 1008.0 };

    /// The paper a name says, as systems write it: `a4`, `letter`, `legal` (`/etc/papersize`,
    /// `PAPERSIZE`), a PWG name (`iso_a4_210x297mm`, `na_letter_8.5x11in`: CUPS' `media`), or
    /// macOS' (`iso-a4`, `na-letter`). `None` for any other.
    pub fn named(name: &str) -> Option<Paper> {
        let n = name.trim().to_ascii_lowercase();
        let n = n.split(['_', '-']).collect::<Vec<_>>();
        // A PWG or macOS name: its size's name is the second part (`na`/`iso` first).
        let key = match n.as_slice() {
            ["iso" | "na", size, ..] => *size,
            [size] => *size,
            _ => return None,
        };
        match key {
            "a4" => Some(Paper::A4),
            "letter" => Some(Paper::LETTER),
            "legal" => Some(Paper::LEGAL),
            _ => None,
        }
    }

    /// The paper of a region (an ISO 3166 country code, `US`): Letter where it's used, A4
    /// elsewhere.
    pub fn of_region(region: &str) -> Paper {
        let r = region.trim().to_ascii_uppercase();
        if LETTER_REGIONS.contains(&r.as_str()) { Paper::LETTER } else { Paper::A4 }
    }

    /// The region of a locale (`en_US.UTF-8`, `en-US`, `fr_CA`, `es-419`), when it names one.
    pub fn region_of_locale(locale: &str) -> Option<String> {
        let base = locale.split(['.', '@']).next().unwrap_or_default();
        base.split(['_', '-']).skip(1).find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic())).map(|p| p.to_ascii_uppercase())
    }

    /// Its size, kept to what a page can be (a hostile or broken one is A4).
    pub(super) fn checked(self) -> Paper {
        let ok = |v: f32| v.is_finite() && (144.0..=5000.0).contains(&v);
        if ok(self.width) && ok(self.height) { self } else { Paper::A4 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn papers_by_name_and_by_region() {
        for (name, paper) in [
            ("a4", Paper::A4),
            ("A4\n", Paper::A4),
            ("letter", Paper::LETTER),
            ("iso_a4_210x297mm", Paper::A4),
            ("na_letter_8.5x11in", Paper::LETTER),
            ("na-letter", Paper::LETTER),
            ("iso-a4", Paper::A4),
            ("na_legal_8.5x14in", Paper::LEGAL),
        ] {
            assert_eq!(Paper::named(name), Some(paper), "{name}");
        }
        assert_eq!(Paper::named("a3"), None);
        assert_eq!(Paper::named(""), None);
        for (region, paper) in
            [("US", Paper::LETTER), ("ca", Paper::LETTER), ("MX", Paper::LETTER), ("DE", Paper::A4), ("GB", Paper::A4), ("", Paper::A4)]
        {
            assert_eq!(Paper::of_region(region), paper, "{region}");
        }
        assert_eq!(Paper::region_of_locale("en_US.UTF-8").as_deref(), Some("US"));
        assert_eq!(Paper::region_of_locale("fr-CA").as_deref(), Some("CA"));
        assert_eq!(Paper::region_of_locale("es-419"), None);
        assert_eq!(Paper::region_of_locale("C.UTF-8"), None);
        assert_eq!(Paper { width: f32::NAN, height: 10.0 }.checked(), Paper::A4);
    }
}
