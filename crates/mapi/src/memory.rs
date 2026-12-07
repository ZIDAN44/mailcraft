//! The calling program's memory, copied by Windows (`ReadProcessMemory`, on this very process)
//! rather than read through a pointer: an address with nothing behind it is an error here, where
//! a pointer would end the program.

/// A page, the least Windows gives a program: text is copied up to the end of each, as the one
/// after it may not be there.
const PAGE: usize = 4096;

/// How a message's text is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Text {
    /// The system's code page (`MAPISendMail`).
    CodePage,
    /// UTF-16 (`MAPISendMailW`).
    Utf16,
}

/// The `n` bytes at `at`: none when any of them can't be read.
fn bytes(at: usize, n: usize) -> Option<Vec<u8>> {
    if at == 0 {
        return None;
    }
    let mut out = vec![0; n];
    let from = std::ptr::with_exposed_provenance_mut(at);
    let copied = winsafe::HPROCESS::GetCurrentProcess().ReadProcessMemory(from, &mut out).ok()?;
    (copied == n).then_some(out)
}

/// The address at `at`, as wide as the program's.
pub(crate) fn address(at: usize) -> Option<usize> {
    Some(usize::from_ne_bytes(bytes(at, size_of::<usize>())?.try_into().ok()?))
}

/// The 32-bit number at `at`.
pub(crate) fn number(at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes(at, size_of::<u32>())?.try_into().ok()?))
}

/// The text at `at`, up to its ending zero: none when it can't be read, or has none within `most`
/// bytes.
pub(crate) fn text(at: usize, kind: Text, most: usize) -> Option<String> {
    let unit = if kind == Text::Utf16 { 2 } else { 1 };
    let mut out: Vec<u8> = Vec::new();
    let mut from = at;
    while out.len() < most {
        // At an odd address, a letter can lie across two pages: it's copied by itself.
        let room = PAGE.saturating_sub(from % PAGE) / unit * unit;
        let part = bytes(from, room.max(unit))?;
        if let Some(end) = part.chunks_exact(unit).position(|c| c.iter().all(|b| *b == 0)) {
            out.extend(part.iter().take(end.saturating_mul(unit)));
            return decode(&out, kind);
        }
        out.extend_from_slice(&part);
        from = from.checked_add(part.len())?;
    }
    None
}

fn decode(bytes: &[u8], kind: Text) -> Option<String> {
    let units: Vec<u16> = match kind {
        _ if bytes.is_empty() => Vec::new(),
        Text::Utf16 => bytes.as_chunks::<2>().0.iter().map(|c| u16::from_ne_bytes(*c)).collect(),
        Text::CodePage => winsafe::MultiByteToWideChar(winsafe::co::CP::ACP, winsafe::co::MBC::default(), bytes).ok()?,
    };
    Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at<T>(of: &[T]) -> usize {
        of.as_ptr().expose_provenance()
    }

    /// Text in either form, at an odd address and longer than a page too.
    #[test]
    fn text_is_copied_to_its_end() {
        assert_eq!(text(at(b"Budget\0more"), Text::CodePage, 100).as_deref(), Some("Budget"));
        assert_eq!(text(at(b"\0"), Text::CodePage, 100).as_deref(), Some(""));
        let long: String = "中文 é ".repeat(3000);
        let units: Vec<u16> = long.encode_utf16().chain([0]).collect();
        assert_eq!(text(at(&units), Text::Utf16, 1 << 20).as_deref(), Some(long.as_str()));
        let odd: Vec<u8> = std::iter::once(b'x').chain(units.iter().flat_map(|u| u.to_ne_bytes())).collect();
        assert_eq!(text(at(&odd) + 1, Text::Utf16, 1 << 20).as_deref(), Some(long.as_str()));
        assert_eq!(text(at(&units), Text::Utf16, 4096), None, "no end within the most taken");
    }

    /// Where there's nothing to read, there's an answer, not a crash.
    #[test]
    fn an_address_with_nothing_behind_it_is_an_error() {
        for a in [0, 1, 8, 0xFFFF, usize::MAX, usize::MAX - 1, usize::MAX - 7] {
            assert_eq!(address(a), None, "{a:#x}");
            assert_eq!(number(a), None, "{a:#x}");
            assert_eq!(text(a, Text::CodePage, 100), None, "{a:#x}");
            assert_eq!(text(a, Text::Utf16, 100), None, "{a:#x}");
        }
    }
}
