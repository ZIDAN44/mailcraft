//! The little of BER that LDAP uses (RFC 4511 §5.1): one-byte tags and definite lengths. The
//! reader only walks along what it's given, one element at a time, and never into one by itself:
//! nothing a server nests can make it recurse.

pub const BOOLEAN: u8 = 0x01;
pub const INTEGER: u8 = 0x02;
pub const OCTETS: u8 = 0x04;
pub const ENUMERATED: u8 = 0x0a;
pub const SEQUENCE: u8 = 0x30;

/// The low five bits of a tag that say it goes on in further bytes: LDAP has none.
const LONG_TAG: u8 = 0x1f;

/// How many bytes an element's length takes after its first length byte, and that byte's own
/// value; `None` for a length without an end, or of more than four bytes.
pub fn length_bytes(first: u8) -> Option<(usize, usize)> {
    match first {
        0..=0x7f => Some((0, usize::from(first))),
        0x81..=0x84 => Some((usize::from(first & 0x7f), 0)),
        _ => None,
    }
}

/// A length written in `bytes`, most significant first.
pub fn length(bytes: &[u8]) -> Option<usize> {
    bytes.iter().try_fold(0usize, |n, b| n.checked_mul(256)?.checked_add(usize::from(*b)))
}

/// Elements one after another.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { rest: bytes }
    }

    /// The next element's tag and contents; `None` at the end, and for anything malformed.
    pub fn next(&mut self) -> Option<(u8, &'a [u8])> {
        let (&tag, rest) = self.rest.split_first()?;
        let (&first, rest) = rest.split_first()?;
        if tag & LONG_TAG == LONG_TAG {
            return None;
        }
        let (more, short) = length_bytes(first)?;
        let (long, rest) = rest.split_at_checked(more)?;
        let n = if more == 0 { short } else { length(long)? };
        let (contents, rest) = rest.split_at_checked(n)?;
        self.rest = rest;
        Some((tag, contents))
    }

    /// The next element's contents, when it's a `tag`.
    pub fn take(&mut self, tag: u8) -> Option<&'a [u8]> {
        self.next().filter(|(t, _)| *t == tag).map(|(_, contents)| contents)
    }

    /// The next element, a whole number (`tag`: an `INTEGER` or an `ENUMERATED`) of up to 32 bits.
    pub fn number(&mut self, tag: u8) -> Option<i32> {
        let bytes = self.take(tag)?;
        let first = *bytes.first()?;
        if bytes.len() > 4 {
            return None;
        }
        let start = if first & 0x80 == 0 { 0 } else { -1i32 };
        Some(bytes.iter().fold(start, |n, b| (n << 8) | i32::from(*b)))
    }
}

/// An element: its tag, its length, its contents.
pub fn element(tag: u8, contents: &[u8]) -> Vec<u8> {
    let n = contents.len();
    let mut out = Vec::with_capacity(n.saturating_add(10));
    out.push(tag);
    match u8::try_from(n) {
        Ok(short) if short < 0x80 => out.push(short),
        _ => {
            let bytes: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|b| *b == 0).collect();
            out.push(0x80 | u8::try_from(bytes.len()).unwrap_or(0x7f));
            out.extend(bytes);
        }
    }
    out.extend_from_slice(contents);
    out
}

/// An element holding others.
pub fn group(tag: u8, parts: &[Vec<u8>]) -> Vec<u8> {
    element(tag, &parts.concat())
}

/// A whole number (`tag`: an `INTEGER` or an `ENUMERATED`), in as few bytes as it takes.
pub fn number(tag: u8, n: i32) -> Vec<u8> {
    let bytes = n.to_be_bytes();
    // A leading byte that only repeats the next one's sign says nothing.
    let spare = bytes.windows(2).take_while(|w| matches!(w, [0, b] if b & 0x80 == 0) || matches!(w, [0xff, b] if b & 0x80 != 0)).count();
    element(tag, bytes.get(spare..).unwrap_or(&bytes))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// What's written reads back, whatever its length and number.
        #[test]
        fn elements_read_back(n: i32, contents in proptest::collection::vec(any::<u8>(), 0..70_000)) {
            let both = [number(INTEGER, n), element(OCTETS, &contents)].concat();
            let mut r = Reader::new(&both);
            prop_assert_eq!(r.number(INTEGER), Some(n));
            prop_assert_eq!(r.take(OCTETS), Some(contents.as_slice()));
            prop_assert!(r.next().is_none());
        }

        /// Any bytes are walked along to an end, each step taking some.
        #[test]
        fn any_bytes_end(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut r = Reader::new(&bytes);
            let mut steps = 0;
            while r.next().is_some() {
                steps += 1;
                prop_assert!(steps <= bytes.len());
            }
        }
    }

    #[test]
    fn what_ldap_does_not_use_is_refused() {
        for (why, bytes) in [
            ("a length without an end", &[0x30, 0x80, 0x00, 0x00][..]),
            ("a length of five bytes", &[0x04, 0x85, 0, 0, 0, 0, 1, 7]),
            ("a tag of several bytes", &[0x1f, 0x81, 0x01, 0x00]),
            ("more than there is", &[0x04, 0x05, 1, 2]),
            ("a length past what a computer holds", &[0x04, 0x84, 0xff, 0xff, 0xff, 0xff]),
        ] {
            assert!(Reader::new(bytes).next().is_none(), "{why}");
        }
        assert_eq!(number(INTEGER, 128), [2, 2, 0, 128]);
        assert_eq!(number(INTEGER, -1), [2, 1, 255]);
        assert_eq!(Reader::new(&[2, 0]).number(INTEGER), None);
        assert_eq!(Reader::new(&[2, 5, 1, 1, 1, 1, 1]).number(INTEGER), None);
    }
}
