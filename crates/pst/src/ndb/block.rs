//! Reading blocks (MS-PST 2.2.2.8): one by itself, a data tree of them, and a subnode tree.

use std::collections::{BTreeMap, HashSet};
use std::io;

use super::btree::id_at;
use super::*;
use crate::crc::matches;
use crate::util::{align_to, invalid, size, u8_at, u16_at, u32_at, u64_at};

/// A subnode tree's entries read at most: what a tree of the two levels MS-PST allows holds.
const MAX_SUBNODES: usize = 1 << 20;

/// What a walk over a data tree hands over.
enum Piece {
    /// About how many bytes are to come, before the first block; never more than the tree can
    /// hold, whatever its top block claims.
    Expect(usize),
    /// A block's data, in order.
    Block(Vec<u8>),
}

/// A node's subnodes (`SLENTRY`s): for each, its data block and its own subnode tree.
pub(crate) type SubNodes = BTreeMap<u32, (u64, u64)>;

impl PstFile {
    /// The block `bid`'s data as it is in the file, its trailer checked, and whether it's
    /// compressed (to the size it gives).
    fn stored_block(&self, bid: u64) -> io::Result<(Vec<u8>, Option<usize>)> {
        let format = self.header.format;
        let entry = self.block_entry(bid)?;
        let len = usize::from(entry.size);
        let trailer = format.block_trailer();
        let total = align_to(len + trailer, format.block_align());
        if len > format.block_data() || total > format.max_block() {
            return Err(invalid("a block of a size no block can have"));
        }
        let mut b = vec![0u8; total];
        self.read_at(entry.ib, &mut b)?;
        let at = total - trailer;
        let (cb, stored, id) = if format.wide() {
            (u16_at(&b, at)?, u32_at(&b, at + 4)?, u64_at(&b, at + 8)?)
        } else {
            (u16_at(&b, at)?, u32_at(&b, at + 8)?, u64::from(u32_at(&b, at + 4)?))
        };
        if usize::from(cb) != len || id & !1 != bid & !1 {
            return Err(invalid("a block isn't the one named"));
        }
        // A 4 KiB-page file's block is compressed when its size inflated, which both its entry
        // and its trailer give, is another.
        let inflated = if format.big() {
            let again = usize::from(u16_at(&b, at + 18)?);
            if again != usize::from(entry.inflated) {
                return Err(invalid("a block isn't the one named"));
            }
            if again > format.block_data() {
                return Err(invalid("a block of a size no block can have"));
            }
            (again != len).then_some(again)
        } else {
            None
        };
        b.truncate(len);
        if !matches(&b, stored) {
            return Err(invalid("a block is damaged"));
        }
        Ok((b, inflated))
    }

    /// The block `bid`'s data as it is in the file, inflated: what lists other blocks (they're
    /// never encoded).
    pub(crate) fn raw_block(&self, bid: u64) -> io::Result<Vec<u8>> {
        let (b, inflated) = self.stored_block(bid)?;
        match inflated {
            Some(n) => inflate(&b, n),
            None => Ok(b),
        }
    }

    /// The data block `bid`'s data, readable.
    fn data_block(&self, bid: u64) -> io::Result<Vec<u8>> {
        let (mut b, inflated) = self.stored_block(bid)?;
        let Some(n) = inflated else {
            self.crypt().decode(&mut b, bid);
            return Ok(b);
        };
        // Which comes first, encoding or compressing, nothing written says (the offline copies
        // Outlook was seen to make weren't encoded): a stream that inflates whole, its checksum
        // right, was compressed last; else it's decoded first.
        if let Ok(mut out) = inflate(&b, n) {
            self.crypt().decode(&mut out, bid);
            return Ok(out);
        }
        if self.crypt() == crate::crypt::Crypt::None {
            return Err(invalid("a compressed block is damaged"));
        }
        self.crypt().decode(&mut b, bid);
        inflate(&b, n)
    }

    /// The leaf blocks of the data tree at `bid`, up to `limit` bytes in all (past it: an error,
    /// before any of it is read), handed to `each` in order. A tree is read only as far as the
    /// size its top block declares, so blocks named over and over can't make it bigger than
    /// that; it names each of its lists once, and has no more leaves than full ones would take
    /// for the most a tree's size can say, so small blocks named over and over (a 64 KiB list,
    /// compressed to a few bytes, names 8188) can't make it a great deal of work either.
    fn walk_tree(&self, bid: u64, limit: u64, each: &mut dyn FnMut(Piece) -> io::Result<()>) -> io::Result<()> {
        if bid & BID_INTERNAL == 0 {
            let b = self.data_block(bid)?;
            if b.len() as u64 > limit {
                return Err(too_big(b.len() as u64, limit));
            }
            return each(Piece::Block(b));
        }
        let top = self.raw_block(bid)?;
        let list = Internal::parse(&top, self.header.format)?;
        if u64::from(list.total) > limit {
            return Err(too_big(u64::from(list.total), limit));
        }
        if !matches!(list.level, 1 | 2) {
            return Err(invalid("a data tree of a depth none has"));
        }
        let data = self.header.format.block_data();
        let per_list = if list.level == 2 { data / self.header.format.id_size() } else { 1 };
        let most = list.count.saturating_mul(per_list).saturating_mul(data);
        each(Piece::Expect(size(u64::from(list.total))?.min(most)))?;
        let mut left = u64::from(list.total);
        let (mut lists, mut leaves) = (HashSet::new(), 0usize);
        let most_leaves = u32::MAX as usize / data + 1;
        let mut leaf_more = || {
            leaves += 1;
            if leaves > most_leaves { Err(invalid("a data tree of more blocks than any has")) } else { Ok(()) }
        };
        for i in 0..list.count {
            if left == 0 {
                break;
            }
            let child = list.id(&top, i)?;
            if list.level == 1 {
                if child & BID_INTERNAL != 0 {
                    return Err(invalid("a data tree names a list where a block should be"));
                }
                leaf_more()?;
                left = self.take_leaf(child, left, each)?;
            } else {
                if child & BID_INTERNAL == 0 {
                    return Err(invalid("a data tree names a block where a list should be"));
                }
                if !lists.insert(child) {
                    return Err(invalid("a data tree names one of its lists twice"));
                }
                let middle = self.raw_block(child)?;
                let inner = Internal::parse(&middle, self.header.format)?;
                if inner.level != 1 {
                    return Err(invalid("a data tree doesn't go down level by level"));
                }
                for j in 0..inner.count {
                    if left == 0 {
                        break;
                    }
                    let leaf = inner.id(&middle, j)?;
                    if leaf & BID_INTERNAL != 0 {
                        return Err(invalid("a data tree names a list where a block should be"));
                    }
                    leaf_more()?;
                    left = self.take_leaf(leaf, left, each)?;
                }
            }
        }
        Ok(())
    }

    fn take_leaf(&self, bid: u64, left: u64, each: &mut dyn FnMut(Piece) -> io::Result<()>) -> io::Result<u64> {
        let mut b = self.data_block(bid)?;
        let n = (b.len() as u64).min(left);
        b.truncate(size(n)?);
        each(Piece::Block(b))?;
        Ok(left - n)
    }

    /// The data tree at `bid` whole, up to the file's limit.
    pub(crate) fn read_value(&self, bid: u64) -> io::Result<Vec<u8>> {
        self.read_value_within(bid, self.max_value())
    }

    /// The data tree at `bid` whole, up to `limit` bytes (and the file's limit).
    pub(crate) fn read_value_within(&self, bid: u64, limit: u64) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        self.walk_tree(bid, limit.min(self.max_value()), &mut |piece| {
            match piece {
                Piece::Expect(n) => out.try_reserve_exact(n).map_err(|_| too_big(n as u64, limit))?,
                Piece::Block(b) if out.capacity() == 0 => out = b,
                Piece::Block(b) => {
                    out.try_reserve(b.len()).map_err(|_| too_big(b.len() as u64, limit))?;
                    out.extend_from_slice(&b);
                }
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// The data tree at `bid`, block by block, up to the file's limit.
    pub(crate) fn read_blocks(&self, bid: u64) -> io::Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        self.walk_tree(bid, self.max_value(), &mut |piece| {
            if let Piece::Block(b) = piece {
                out.push(b);
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// The data tree at `bid` whole, up to the file's limit.
    pub fn read_block(&self, bid: u64) -> io::Result<Vec<u8>> {
        self.read_value(bid)
    }

    /// The subnodes in the tree at `bid` (0: none).
    pub(crate) fn subnodes(&self, bid: u64) -> io::Result<SubNodes> {
        let mut out = SubNodes::new();
        if bid == 0 {
            return Ok(out);
        }
        let format = self.header.format;
        let top = self.raw_block(bid)?;
        let list = SubnodeBlock::parse(&top, format)?;
        match list.level {
            0 => list.leaves(&top, format, &mut out)?,
            1 => {
                // Each list once: one named over and over, compressed to a few bytes, was read as
                // often as it was named.
                let mut seen = HashSet::new();
                for i in 0..list.count {
                    let child = id_at(&top, list.first + i * list.entry + format.id_size(), format)?;
                    if !seen.insert(child) {
                        return Err(invalid("a subnode tree names one of its lists twice"));
                    }
                    let inner = self.raw_block(child)?;
                    let leaf = SubnodeBlock::parse(&inner, format)?;
                    if leaf.level != 0 {
                        return Err(invalid("a subnode tree doesn't go down level by level"));
                    }
                    leaf.leaves(&inner, format, &mut out)?;
                }
            }
            _ => return Err(invalid("a subnode tree of a depth none has")),
        }
        Ok(out)
    }
}

/// A zlib stream (RFC 1950) inflated to exactly `n` bytes, or an error.
fn inflate(b: &[u8], n: usize) -> io::Result<Vec<u8>> {
    let out = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(b, n).map_err(|_| invalid("a compressed block is damaged"))?;
    if out.len() != n {
        return Err(invalid("a compressed block is damaged"));
    }
    Ok(out)
}

fn too_big(n: u64, limit: u64) -> io::Error {
    io::Error::new(io::ErrorKind::FileTooLarge, format!("a value of {n} bytes, over the limit of {limit}"))
}

/// A block listing data blocks (`XBLOCK` or `XXBLOCK`).
struct Internal {
    level: u8,
    count: usize,
    total: u32,
    format: Format,
}

impl Internal {
    fn parse(b: &[u8], format: Format) -> io::Result<Internal> {
        if u8_at(b, 0)? != BT_DATA {
            return Err(invalid("a data tree's list is damaged"));
        }
        let level = u8_at(b, 1)?;
        let count = usize::from(u16_at(b, 2)?);
        let total = u32_at(b, 4)?;
        if count.saturating_mul(format.id_size()).saturating_add(8) > b.len() {
            return Err(invalid("a data tree's list ends past its block"));
        }
        Ok(Internal { level, count, total, format })
    }

    fn id(&self, b: &[u8], i: usize) -> io::Result<u64> {
        id_at(b, 8 + i * self.format.id_size(), self.format)
    }
}

/// A block of a subnode tree (`SLBLOCK` or `SIBLOCK`).
struct SubnodeBlock {
    level: u8,
    count: usize,
    first: usize,
    entry: usize,
}

impl SubnodeBlock {
    fn parse(b: &[u8], format: Format) -> io::Result<SubnodeBlock> {
        if u8_at(b, 0)? != BT_SUBNODE {
            return Err(invalid("a subnode tree is damaged"));
        }
        let level = u8_at(b, 1)?;
        let count = usize::from(u16_at(b, 2)?);
        let id = format.id_size();
        let (first, entry) = (format.sub_header(), if level == 0 { 3 * id } else { 2 * id });
        if count.saturating_mul(entry).saturating_add(first) > b.len() {
            return Err(invalid("a subnode tree's block ends past its data"));
        }
        Ok(SubnodeBlock { level, count, first, entry })
    }

    fn leaves(&self, b: &[u8], format: Format, out: &mut SubNodes) -> io::Result<()> {
        let w = format.id_size();
        for i in 0..self.count {
            if out.len() >= MAX_SUBNODES {
                return Err(invalid("a subnode tree of more entries than any has"));
            }
            let at = self.first + i * self.entry;
            #[allow(clippy::cast_possible_truncation)] // a node's ID is its key's low 32 bits
            let nid = id_at(b, at, format)? as u32;
            out.insert(nid, (id_at(b, at + w, format)?, id_at(b, at + 2 * w, format)?));
        }
        Ok(())
    }
}
