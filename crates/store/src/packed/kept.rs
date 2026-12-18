//! How a file is kept in a data file: compressed when that helps, whole or in pieces.

use super::*;

/// The main table: path inside the account's folder → bytes.
pub(super) const FILES: TableDefinition<&str, &[u8]> = TableDefinition::new("files");
/// Big files in pieces: (path, piece) → bytes. The database gives a value whole runs of pages,
/// doubling (a 300 KB message took 512 KB, and imported mail half again its size in waste), so a
/// big file goes in pieces that each fill their pages, and `FILES` keeps a note of it.
pub(super) const PIECES: TableDefinition<(&str, u32), &[u8]> = TableDefinition::new("pieces");
/// The note in `FILES` for a file kept in pieces: this, then its length (8 bytes, little-endian).
/// A file that itself starts with this or [`DEFLATED`] is never kept raw ([`pack`]).
const PIECED: &[u8] = b"\0MailCraft:pieces\0";
/// Files up to this size (as kept: compressed when that helps) stay whole: one page's worth. A
/// bigger value took the next power of two of pages, so it goes in pieces.
pub(super) const WHOLE_MAX: usize = PAGE - PAGE_SLACK;
/// A file kept compressed starts with this, then its deflate stream.
pub(super) const DEFLATED: &[u8] = b"\0MailCraft:deflate\0";
/// Files smaller than this aren't worth compressing: they're kept as fixed codes ([`fixed`]).
pub(super) const DEFLATE_MIN: usize = 1024;
/// What [`pack`]'s buffer starts at, as a fraction of the file (eight tenths): base64
/// attachments, most of an imported message, come to about 0.76.
const DEFLATE_ROOM: (usize, usize) = (8, 10);
/// The most a compressed file may come to (a crafted data file can't fill the memory).
pub(super) const INFLATE_MAX: u64 = 1 << 30;
/// The most set aside at once for a file in pieces, before its pieces are read: its note says how
/// long it is, and a crafted one can say 1 GiB with no pieces at all.
const RESERVE_MAX: usize = 64 << 20;

/// A file as kept: compressed (fast deflate) when that saves a tenth or more; a small one as
/// fixed codes ([`fixed`]), never as its own bytes.
///
/// miniz_oxide is called directly rather than through flate2: in the app, another crate turns
/// flate2's zlib-rs backend on for everyone, and its fastest level (static Huffman tables) kept
/// base64 attachments at 0.995 of their size, so they were stored raw; miniz's level 1 keeps
/// them at about 0.76, and is faster. The stream is the same raw deflate either way.
///
/// The stream is written straight after the prefix into a buffer that holds no more than would
/// be kept, so there's no second copy, and a file that won't compress stops as soon as it fills it.
/// The buffer starts at [`DEFLATE_ROOM`] of the file, what an attachment comes to, and grows to
/// the most that would be kept only for a stream that needs it: an imported message waits in its
/// batch in this buffer, and its unused end was a tenth of the message more.
///
/// A file that starts with [`DEFLATED`] or [`PIECED`] (a message can: its bytes are the server's)
/// is kept compressed however little that saves: kept raw, it would be read back as a compressed
/// one, or as the note of one in pieces. Compressed, it reads back as it came, in every build.
pub(super) fn pack(bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    use miniz_oxide::deflate::core::{CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params};
    if bytes.len() < DEFLATE_MIN {
        return fixed(bytes).into();
    }
    if bytes.starts_with(DEFLATED) || bytes.starts_with(PIECED) {
        return [DEFLATED, &miniz_oxide::deflate::compress_to_vec(bytes, 1)].concat().into();
    }
    // Kept compressed only when it comes to less than this.
    let limit = bytes.len() - bytes.len() / 10;
    let room = (bytes.len() / DEFLATE_ROOM.1).saturating_mul(DEFLATE_ROOM.0).max(DEFLATED.len()).min(limit);
    let mut out = vec![0; room];
    let Some(prefix) = out.get_mut(..DEFLATED.len()) else { return bytes.into() };
    prefix.copy_from_slice(DEFLATED);
    // Level 1, raw deflate (window bits 0), the default strategy: as `compress_to_vec(bytes, 1)`.
    let mut deflate = CompressorOxide::new(create_comp_flags_from_zip_params(1, 0, 0));
    let (mut read, mut at) = (0, DEFLATED.len());
    loop {
        if at >= out.len() && out.len() < limit {
            // Exactly: resize alone would double the buffer, and truncate doesn't give it back.
            out.reserve_exact(limit.saturating_sub(out.len()));
            out.resize(limit, 0);
        }
        let (Some(input), Some(room)) = (bytes.get(read..), out.get_mut(at..)) else { return bytes.into() };
        if room.is_empty() {
            return bytes.into();
        }
        let (status, took, wrote) = compress(&mut deflate, input, room, TDEFLFlush::Finish);
        read = read.saturating_add(took);
        at = at.saturating_add(wrote);
        match status {
            TDEFLStatus::Done if at < limit => break,
            TDEFLStatus::Okay if took > 0 || wrote > 0 => {}
            _ => return bytes.into(),
        }
    }
    out.truncate(at);
    out.into()
}

/// A small file as kept: [`DEFLATED`], then one deflate block of fixed codes (RFC 1951, 3.2.6),
/// each byte its literal's code. Mail kept on disk isn't there to be read as it came by another
/// program reading the data file, a scanner taking one message's script for the whole file:
/// compressed, a small message would come out as a stored block, its own bytes again (no deflate
/// setting rules those out), so it's written here. Every build reads it as a compressed file.
/// It comes to at most an eighth more, and a few bytes.
fn fixed(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(DEFLATED.len() + bytes.len() + bytes.len() / 8 + 3);
    out.extend_from_slice(DEFLATED);
    // Bits go from each byte's lowest; under 8 wait in `held`, never more than 16 with a code.
    let (mut held, mut count) = (0u32, 0u32);
    let mut put = |out: &mut Vec<u8>, bits: u32, len: u32| {
        held |= bits << count;
        count += len;
        while count >= 8 {
            out.push(held.to_le_bytes()[0]);
            held >>= 8;
            count -= 8;
        }
    };
    // The last block (1), of fixed codes (01).
    put(&mut out, 0b011, 3);
    for &b in bytes {
        // Literals 0 to 143 have 8-bit codes from 0x30, the rest 9-bit codes from 0x190; a
        // Huffman code goes from its highest bit.
        let (code, len) = if b < 144 { (0x30 + u32::from(b), 8) } else { (0x190 + u32::from(b) - 144, 9) };
        put(&mut out, code.reverse_bits() >> (32 - len), len);
    }
    // The block's end: code 256, seven zero bits.
    put(&mut out, 0, 7);
    if count > 0 {
        out.push(held.to_le_bytes()[0]);
    }
    out
}

/// [`pack`] for a file the caller lets go of: what doesn't compress is kept as it is, not copied.
pub(crate) fn pack_owned(raw: Vec<u8>) -> Vec<u8> {
    let packed = match pack(&raw) {
        std::borrow::Cow::Owned(v) => Some(v),
        std::borrow::Cow::Borrowed(_) => None,
    };
    packed.unwrap_or(raw)
}

/// A file as kept, back as it was written.
pub(crate) fn unpack(kept: Vec<u8>) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let Some(stream) = kept.strip_prefix(DEFLATED) else { return Ok(kept) };
    let mut out = Vec::with_capacity(stream.len().saturating_mul(3).min(64 << 20));
    flate2::read::DeflateDecoder::new(stream).take(INFLATE_MAX + 1).read_to_end(&mut out)?;
    if out.len() as u64 > INFLATE_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a compressed file is too big"));
    }
    Ok(out)
}
/// The database's page, and what a page run needs besides the value (its header and the key).
pub(super) const PAGE: usize = 4096;
pub(super) const PAGE_SLACK: usize = 512;

/// The sizes a file of `len` bytes is cut into: pieces filling 16 pages, then the rest in pieces
/// filling 8, 4, 2 and 1 (the last one smaller).
pub(super) fn piece_sizes(len: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut left = len;
    while left > 0 {
        let fits = [16usize, 8, 4, 2, 1].into_iter().map(|pages| pages * PAGE - PAGE_SLACK).find(|cap| *cap <= left);
        let n = fits.unwrap_or(left).min(left);
        out.push(n);
        left -= n;
    }
    out
}

/// A file kept in pieces: its length.
pub(super) fn pieced_len(note: &[u8]) -> Option<u64> {
    let rest = note.strip_prefix(PIECED)?;
    Some(u64::from_le_bytes(rest.get(..8)?.try_into().ok()?))
}

/// The pieces of a file read so far, against the length its note says: the one rule for whether
/// they add up. Pieces that come to more than that, or to less, are a damaged file.
struct Tally {
    len: u64,
    seen: u64,
    over: bool,
}

impl Tally {
    fn new(len: u64) -> Self {
        Tally { len, seen: 0, over: false }
    }

    /// A piece of `n` bytes more: false once they come to more than the note says (and so
    /// damaged: read no further).
    fn add(&mut self, n: usize) -> bool {
        let seen = self.seen.saturating_add(n as u64);
        self.over |= seen > self.len;
        if !self.over {
            self.seen = seen;
        }
        !self.over
    }

    /// Every piece read: they come to what the note says.
    fn whole(&self) -> bool {
        !self.over && self.seen == self.len
    }
}

/// A file as kept, from its value in `FILES` (`v`: the file whole, or the note of one in pieces,
/// read from `pieces`), to `each` a piece at a time, in order (a whole one as one piece): its
/// length as kept, or `None` when it's damaged (its pieces gone, or not adding up to its note),
/// told as soon as they come to more.
pub(super) fn kept_of<P>(key: &str, v: &[u8], pieces: Option<&P>, mut each: impl FnMut(&[u8])) -> io::Result<Option<u64>>
where
    P: ReadableTable<(&'static str, u32), &'static [u8]>,
{
    let Some(len) = pieced_len(v) else {
        each(v);
        return Ok(Some(v.len() as u64));
    };
    let Some(pieces) = pieces else { return Ok(None) };
    let mut tally = Tally::new(len);
    for item in pieces.range((key, 0)..=(key, u32::MAX)).map_err(disk)? {
        let (_, piece) = item.map_err(disk)?;
        if !tally.add(piece.value().len()) {
            return Ok(None);
        }
        each(piece.value());
    }
    Ok(tally.whole().then_some(len))
}

/// What's set aside to hold a file as kept, from its value in `FILES`: a whole one's length, at
/// most 8 MiB for one in pieces (its note can say anything).
pub(super) fn kept_room(v: &[u8]) -> usize {
    match pieced_len(v) {
        Some(len) => usize::try_from(len).unwrap_or(0).min(8 << 20),
        None => v.len(),
    }
}

/// A table opened in a read transaction: `None` when the data file has none. Any other error is
/// as the database gave it, for each reader to tell as it needs.
pub(super) type Opened<T> = std::result::Result<Option<T>, redb::TableError>;

/// `FILES` in a read transaction (`None`: nothing was ever written to the data file).
pub(super) fn files_of(tx: &redb::ReadTransaction) -> Opened<redb::ReadOnlyTable<&'static str, &'static [u8]>> {
    there(tx.open_table(FILES))
}

/// `PIECES` in a read transaction (`None`: nothing was ever kept in pieces in the data file).
pub(super) fn pieces_of(tx: &redb::ReadTransaction) -> Opened<redb::ReadOnlyTable<(&'static str, u32), &'static [u8]>> {
    there(tx.open_table(PIECES))
}

fn there<T>(table: std::result::Result<T, redb::TableError>) -> Opened<T> {
    match table {
        Ok(t) => Ok(Some(t)),
        Err(redb::TableError::TableDoesNotExist(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// An account's tables in a write transaction: files whole or in pieces.
pub(super) struct Tables<'t> {
    pub(super) files: redb::Table<'t, &'static str, &'static [u8]>,
    pub(super) pieces: redb::Table<'t, (&'static str, u32), &'static [u8]>,
    /// The keys written or taken out, while the data file is being copied (`shrink.rs`): the
    /// copy takes them again before it replaces the file.
    pub(super) touched: Option<Vec<String>>,
}

impl Tables<'_> {
    pub(super) fn has(&self, key: &str) -> io::Result<bool> {
        Ok(self.files.get(key).map_err(disk)?.is_some())
    }

    /// Keep `bytes` at `key` (replacing what was there), compressed when that helps.
    pub(super) fn put(&mut self, key: &str, bytes: &[u8]) -> io::Result<()> {
        self.put_kept(key, &pack(bytes))
    }

    /// Keep bytes already as kept (compressed or not), whole or in pieces. The pieces of what was
    /// there go first, looked for only when something was (a new key, most of an import, has
    /// none: the range scan for them was 4.5 s of a 13-minute import).
    pub(super) fn put_kept(&mut self, key: &str, bytes: &[u8]) -> io::Result<()> {
        self.touch(key);
        if self.has(key)? {
            self.drop_pieces(key)?;
        }
        if bytes.len() <= WHOLE_MAX {
            self.files.insert(key, bytes).map_err(disk)?;
            return Ok(());
        }
        let mut note = PIECED.to_vec();
        note.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        self.files.insert(key, note.as_slice()).map_err(disk)?;
        let mut at = 0;
        for (i, n) in piece_sizes(bytes.len()).into_iter().enumerate() {
            let piece = bytes.get(at..at + n).ok_or_else(|| other("piece out of range"))?;
            self.pieces.insert((key, u32::try_from(i).map_err(other)?), piece).map_err(disk)?;
            at += n;
        }
        Ok(())
    }

    /// Take the file at `key` out: its bytes as kept (still compressed), when it was there.
    pub(super) fn take_kept(&mut self, key: &str) -> io::Result<Option<Vec<u8>>> {
        self.touch(key);
        let Some(v) = self.files.remove(key).map_err(disk)?.map(|g| g.value().to_vec()) else { return Ok(None) };
        let Some(len) = pieced_len(&v) else { return Ok(Some(v)) };
        let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0).min(RESERVE_MAX));
        for (_, piece) in self.pieces.extract_if((key, 0)..=(key, u32::MAX), |_, _| true).map_err(disk)?.flatten() {
            out.extend_from_slice(piece.value());
        }
        Ok(Some(out))
    }

    /// Take the file at `key` out without reading it (nothing to do when it isn't there).
    pub(super) fn remove(&mut self, key: &str) -> io::Result<()> {
        self.touch(key);
        let pieced = self.files.remove(key).map_err(disk)?.is_some_and(|g| pieced_len(g.value()).is_some());
        if pieced {
            self.drop_pieces(key)?;
        }
        Ok(())
    }

    fn touch(&mut self, key: &str) {
        if let Some(t) = self.touched.as_mut() {
            t.push(key.to_string());
        }
    }

    fn drop_pieces(&mut self, key: &str) -> io::Result<()> {
        self.pieces.retain_in((key, 0)..=(key, u32::MAX), |_, _| false).map_err(disk)
    }
}

/// A file from a read transaction: whole, or put together from its pieces, and uncompressed.
///
/// A compressed file in pieces is uncompressed as its pieces are read, never held compressed
/// whole besides: a source of 30 MB kept in 23 MB held both at once while it was uncompressed,
/// and the search index's readers, eight such sources at a time, held most of what its pass
/// added to the app's memory.
pub(super) fn read_file(
    tx: &redb::ReadTransaction,
    files: &impl ReadableTable<&'static str, &'static [u8]>,
    key: &str,
) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let Some(v) = files.get(key).map_err(other)?.map(|g| g.value().to_vec()) else { return Ok(None) };
    let Some(len) = pieced_len(&v) else { return unpack(v).map(Some) };
    let pieces = tx.open_table(PIECES).map_err(other)?;
    let mut reader =
        PieceReader { pieces: pieces.range((key, 0)..=(key, u32::MAX)).map_err(other)?, piece: None, at: 0, tally: Tally::new(len), failed: false };
    // Whether it's compressed: its first bytes, read before anything else.
    let mut head = Vec::with_capacity(DEFLATED.len());
    (&mut reader).take(DEFLATED.len() as u64).read_to_end(&mut head)?;
    let out = if head == DEFLATED {
        let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0).saturating_mul(3).min(RESERVE_MAX));
        let inflated = flate2::read::DeflateDecoder::new(&mut reader).take(INFLATE_MAX + 1).read_to_end(&mut out);
        if reader.failed {
            return Err(inflated.err().unwrap_or_else(|| io::Error::other("a piece couldn't be read")));
        }
        // What follows the stream, if anything, counted with the rest: a piece missing is told
        // as such whether or not the stream ended well without it.
        io::copy(&mut reader, &mut io::sink())?;
        if !reader.tally.whole() {
            return Err(pieces_missing(key));
        }
        inflated?;
        if out.len() as u64 > INFLATE_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a compressed file is too big"));
        }
        out
    } else {
        let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0).min(RESERVE_MAX));
        out.extend_from_slice(&head);
        reader.read_to_end(&mut out)?;
        if !reader.tally.whole() {
            return Err(pieces_missing(key));
        }
        out
    };
    Ok(Some(out))
}

/// How long a file from a read transaction is, uncompressed ([`read_file`] would give that many
/// bytes), counted as its pieces are read and let go: never held whole (found in review: told by
/// reading it, a size cap read all of what it capped).
pub(super) fn file_len(tx: &redb::ReadTransaction, files: &impl ReadableTable<&'static str, &'static [u8]>, key: &str) -> io::Result<Option<u64>> {
    use std::io::Read;
    let counted = |stream: &mut dyn Read| io::copy(&mut flate2::read::DeflateDecoder::new(stream).take(INFLATE_MAX + 1), &mut io::sink());
    let Some(v) = files.get(key).map_err(other)?.map(|g| g.value().to_vec()) else { return Ok(None) };
    let Some(len) = pieced_len(&v) else {
        return match v.strip_prefix(DEFLATED) {
            Some(mut stream) => counted(&mut stream).map(Some),
            None => Ok(Some(v.len() as u64)),
        };
    };
    let pieces = tx.open_table(PIECES).map_err(other)?;
    let mut reader =
        PieceReader { pieces: pieces.range((key, 0)..=(key, u32::MAX)).map_err(other)?, piece: None, at: 0, tally: Tally::new(len), failed: false };
    let mut head = Vec::with_capacity(DEFLATED.len());
    (&mut reader).take(DEFLATED.len() as u64).read_to_end(&mut head)?;
    if head != DEFLATED {
        return Ok(Some(len));
    }
    let n = counted(&mut reader);
    if reader.failed {
        return Err(n.err().unwrap_or_else(|| io::Error::other("a piece couldn't be read")));
    }
    n.map(Some)
}

fn pieces_missing(key: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{key}: pieces missing"))
}

/// A file's pieces read one after another, as one stream of its bytes as kept, counted: it ends
/// at a piece that would take them past the note.
struct PieceReader<'a> {
    pieces: redb::Range<'a, (&'static str, u32), &'static [u8]>,
    piece: Option<redb::AccessGuard<'a, &'static [u8]>>,
    /// How far into `piece`.
    at: usize,
    /// The pieces taken up, against the note.
    tally: Tally,
    /// A piece couldn't be read (the error was given).
    failed: bool,
}

impl io::Read for PieceReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(p) = &self.piece {
                let rest = p.value().get(self.at..).unwrap_or_default();
                if !rest.is_empty() {
                    let n = rest.len().min(buf.len());
                    if let (Some(to), Some(from)) = (buf.get_mut(..n), rest.get(..n)) {
                        to.copy_from_slice(from);
                    }
                    self.at = self.at.saturating_add(n);
                    return Ok(n);
                }
            }
            match self.pieces.next() {
                Some(Ok((_, piece))) if !self.tally.add(piece.value().len()) => {
                    self.piece = None;
                    return Ok(0);
                }
                Some(Ok((_, piece))) => {
                    self.piece = Some(piece);
                    self.at = 0;
                }
                Some(Err(e)) => {
                    self.failed = true;
                    return Err(other(e));
                }
                None => {
                    self.piece = None;
                    return Ok(0);
                }
            }
        }
    }
}
