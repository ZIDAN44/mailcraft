//! A node's bytes as a heap of small allocations (MS-PST 2.3.1).

use std::io;

use super::HN_SIG;
use crate::ndb::PstFile;
use crate::util::{invalid, short, u8_at, u16_at, u32_at};

/// Blocks a heap can have: a heap ID's block index is 16 bits.
const MAX_BLOCKS: usize = 1 << 16;

/// An allocation in a heap (`HID`): five type bits (zero), its index from 1, then its block.
pub(crate) type HeapId = u32;

/// Bits of a heap ID that give an allocation's index: 11, but 14 in a file of 4 KiB pages, whose
/// blocks of up to 64 KiB hold more allocations (Outlook's own: a block's 2048th is there), and
/// whose heaps then have up to 2^13 blocks.
const INDEX_BITS: u32 = 11;
const INDEX_BITS_BIG: u32 = 14;

/// A node's data, read as a heap.
pub(crate) struct Heap {
    blocks: Vec<Vec<u8>>,
    /// What the heap is for (`bClientSig`).
    pub(crate) client: u8,
    /// The heap's root allocation.
    pub(crate) root: HeapId,
    /// How many of a heap ID's bits are an allocation's index.
    index_bits: u32,
}

/// Where a block's map of allocations is (`ibHnpm`): always a block's first two bytes.
fn page_map_at(block: &[u8]) -> io::Result<usize> {
    u16_at(block, 0).map(usize::from)
}

impl Heap {
    /// The heap in the data tree at `bid`.
    pub(crate) fn read(pst: &PstFile, bid: u64) -> io::Result<Heap> {
        let blocks = pst.read_blocks(bid)?;
        Heap::with_index_bits(blocks, if pst.format().big() { INDEX_BITS_BIG } else { INDEX_BITS })
    }

    /// The heap held in these blocks.
    #[cfg(test)]
    pub(crate) fn of(blocks: Vec<Vec<u8>>) -> io::Result<Heap> {
        Heap::with_index_bits(blocks, INDEX_BITS)
    }

    fn with_index_bits(blocks: Vec<Vec<u8>>, index_bits: u32) -> io::Result<Heap> {
        if blocks.len() > MAX_BLOCKS >> (index_bits - INDEX_BITS) {
            return Err(invalid("a heap of more blocks than one can have"));
        }
        let first = blocks.first().ok_or_else(|| invalid("a heap with no block"))?;
        if u8_at(first, 2)? != HN_SIG {
            return Err(invalid("a heap's header is damaged"));
        }
        let (client, root) = (u8_at(first, 3)?, u32_at(first, 4)?);
        Ok(Heap { blocks, client, root, index_bits })
    }

    /// The allocation `hid`.
    pub(crate) fn alloc(&self, hid: HeapId) -> io::Result<&[u8]> {
        if hid & 0x1F != 0 {
            return Err(invalid("not a heap ID"));
        }
        let block_index = usize::try_from(hid >> (5 + self.index_bits)).map_err(|_| short())?;
        let index = usize::try_from((hid >> 5) & ((1 << self.index_bits) - 1)).map_err(|_| short())?;
        let block = self.blocks.get(block_index).ok_or_else(|| invalid("a heap ID past its heap's blocks"))?;
        let map = page_map_at(block)?;
        let count = usize::from(u16_at(block, map)?);
        if index == 0 || index > count {
            return Err(invalid("a heap ID past its block's allocations"));
        }
        let offset = |i: usize| -> io::Result<usize> { u16_at(block, map + 4 + i * 2).map(usize::from) };
        let (start, end) = (offset(index - 1)?, offset(index)?);
        block.get(start..end).ok_or_else(|| invalid("a heap allocation past its block"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A heap's one block, of these allocations.
    pub(crate) fn heap_block(client: u8, root: HeapId, allocations: &[&[u8]]) -> Vec<u8> {
        let mut b = vec![0u8; 12];
        let mut offsets = vec![12u16];
        for a in allocations {
            b.extend_from_slice(a);
            offsets.push(u16::try_from(b.len()).unwrap());
        }
        if !b.len().is_multiple_of(2) {
            b.push(0);
        }
        let map = u16::try_from(b.len()).unwrap();
        b.extend(u16::try_from(allocations.len()).unwrap().to_le_bytes());
        b.extend(0u16.to_le_bytes());
        for o in offsets {
            b.extend(o.to_le_bytes());
        }
        b[0..2].copy_from_slice(&map.to_le_bytes());
        b[2] = HN_SIG;
        b[3] = client;
        b[4..8].copy_from_slice(&root.to_le_bytes());
        b
    }

    pub(crate) fn hid(block: u32, index: u32) -> HeapId {
        (block << 16) | (index << 5)
    }

    #[test]
    fn allocations_read_by_their_ids() {
        let h = Heap::of(vec![heap_block(0xBC, hid(0, 1), &[b"one", b"", b"three"])]).unwrap();
        assert_eq!((h.client, h.root), (0xBC, hid(0, 1)));
        assert_eq!(h.alloc(hid(0, 1)).unwrap(), b"one");
        assert_eq!(h.alloc(hid(0, 2)).unwrap(), b"");
        assert_eq!(h.alloc(hid(0, 3)).unwrap(), b"three");
    }

    /// A file of 4 KiB pages gives an allocation's index 14 bits: Outlook's own offline copies
    /// have blocks of more than 2047 allocations (a message to 1500 people's recipients).
    #[test]
    fn a_big_pages_heap_ids_have_wider_indexes() {
        let allocations: Vec<Vec<u8>> = (0..2100u32).map(|i| i.to_le_bytes().to_vec()).collect();
        let refs: Vec<&[u8]> = allocations.iter().map(Vec::as_slice).collect();
        let two = || vec![heap_block(0xBC, 0, &refs), heap_block(0xBC, 0, &[b"second"])];
        let big = Heap::with_index_bits(two(), INDEX_BITS_BIG).unwrap();
        assert_eq!(big.alloc(2049 << 5).unwrap(), 2048u32.to_le_bytes());
        assert_eq!(big.alloc((1 << 19) | (1 << 5)).unwrap(), b"second");
        // Read as a file of 512-byte pages reads them, the 2049th is the second block's first.
        let small = Heap::of(two()).unwrap();
        assert_eq!(small.alloc(2049 << 5).unwrap(), b"second");
    }

    #[test]
    fn ids_past_the_heap_and_damaged_headers_are_errors() {
        let h = Heap::of(vec![heap_block(0xBC, hid(0, 1), &[b"one"])]).unwrap();
        for bad in [hid(0, 0), hid(0, 2), hid(1, 1), hid(0, 1) | 1, u32::MAX] {
            assert!(h.alloc(bad).is_err(), "{bad:#x}");
        }
        let mut block = heap_block(0xBC, hid(0, 1), &[b"one"]);
        block[2] = 0;
        assert!(Heap::of(vec![block]).is_err());
        assert!(Heap::of(vec![]).is_err());
        assert!(Heap::of(vec![vec![]]).is_err());
    }

    #[test]
    fn a_map_with_offsets_past_its_block_is_an_error() {
        let mut block = heap_block(0xBC, hid(0, 1), &[b"one"]);
        let map = usize::from(u16::from_le_bytes([block[0], block[1]]));
        block[map + 6] = 0xFF;
        block[map + 7] = 0xFF;
        let h = Heap::of(vec![block]).unwrap();
        assert!(h.alloc(hid(0, 1)).is_err());
    }
}
