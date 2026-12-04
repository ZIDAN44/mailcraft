//! Files of 4 KiB pages (`wVer` 36), as Outlook 2013 and later keep their offline copies: made
//! here byte by byte, laid out as Outlook's own are.

use std::io::Cursor;

use super::file::*;
use super::header::HEADER_READ;
use super::*;
use crate::crc::crc;
use crate::crypt::Crypt;

const BBT_AT: usize = 0x1000;
const NBT_AT: usize = 0x2000;
const BLOCKS_AT: usize = 0x3000;
const BBT_BID: u64 = 0x100;
const NBT_BID: u64 = 0x104;

/// A block to put in the file: its ID, its data as kept, and its size inflated.
struct Block {
    bid: u64,
    stored: Vec<u8>,
    inflated: usize,
}

fn plain(bid: u64, data: &[u8]) -> Block {
    Block { bid, stored: data.to_vec(), inflated: data.len() }
}

fn compressed(bid: u64, data: &[u8]) -> Block {
    Block { bid, stored: miniz_oxide::deflate::compress_to_vec_zlib(data, 6), inflated: data.len() }
}

fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes);
}

mod relay;

/// A B-tree leaf page of `entries`, each `size` bytes, with its trailer.
fn leaf_page(ptype: u8, bid: u64, entries: &[Vec<u8>], size: u8) -> Vec<u8> {
    bt_page(ptype, bid, entries, size, 0)
}

/// A B-tree page of `level` (0: leaves) of `entries`, each `size` bytes, with its trailer.
fn bt_page(ptype: u8, bid: u64, entries: &[Vec<u8>], size: u8, level: u8) -> Vec<u8> {
    let mut p = vec![0u8; 4096];
    for (i, e) in entries.iter().enumerate() {
        put(&mut p, i * usize::from(size), e);
    }
    put(&mut p, 4056, &u16::try_from(entries.len()).unwrap().to_le_bytes());
    put(&mut p, 4058, &(4056 / u16::from(size)).to_le_bytes());
    p[4060] = size;
    p[4061] = level;
    p[4072] = ptype;
    p[4073] = ptype;
    let sum = crc(&p[..4072]);
    put(&mut p, 4076, &sum.to_le_bytes());
    put(&mut p, 4080, &bid.to_le_bytes());
    p
}

/// A file of 4 KiB pages, Outlook's offline copy, holding `blocks` (in order of their IDs) and
/// one node naming the first of them.
fn file(blocks: &[Block], crypt: u8) -> Vec<u8> {
    let mut out = vec![0u8; BLOCKS_AT];
    let mut entries = Vec::new();
    for b in blocks {
        let ib = out.len();
        let total = (b.stored.len() + 24).div_ceil(512) * 512;
        out.resize(ib + total, 0);
        put(&mut out, ib, &b.stored);
        let t = ib + total - 24;
        let cb = u16::try_from(b.stored.len()).unwrap();
        let inflated = u16::try_from(b.inflated).unwrap();
        put(&mut out, t, &cb.to_le_bytes());
        put(&mut out, t + 4, &crc(&b.stored).to_le_bytes());
        put(&mut out, t + 8, &b.bid.to_le_bytes());
        put(&mut out, t + 16, &2u16.to_le_bytes());
        put(&mut out, t + 18, &inflated.to_le_bytes());
        let mut e = Vec::new();
        e.extend(b.bid.to_le_bytes());
        e.extend((ib as u64).to_le_bytes());
        e.extend(cb.to_le_bytes());
        e.extend(inflated.to_le_bytes());
        e.extend(2u16.to_le_bytes());
        e.extend([0, 0]);
        entries.push(e);
    }
    put(&mut out, BBT_AT, &leaf_page(PT_BBT, BBT_BID, &entries, 24));
    let mut node = Vec::new();
    node.extend(0x61u64.to_le_bytes());
    node.extend(blocks[0].bid.to_le_bytes());
    node.extend([0u8; 16]);
    put(&mut out, NBT_AT, &leaf_page(PT_NBT, NBT_BID, &[node], 32));
    let mut raw = vec![0u8; HEADER_READ];
    put(&mut raw, 0, MAGIC);
    put(&mut raw, 8, CLIENT_OFFLINE);
    put(&mut raw, 10, &36u16.to_le_bytes());
    raw[512] = 0x80;
    let root = Root {
        eof: out.len() as u64,
        nbt: Bref { bid: NBT_BID, ib: NBT_AT as u64 },
        bbt: Bref { bid: BBT_BID, ib: BBT_AT as u64 },
        ..Root::default()
    };
    let header = Header { format: Format::Unicode4k, crypt: Crypt::None, root, next_page: 0x200, next_block: 0x200, unique: 1, nids: [0; 32], raw };
    let mut head = header.to_bytes().unwrap();
    if crypt != 0 {
        head[513] = crypt;
        let partial = crc(&head[8..8 + 471]);
        put(&mut head, 4, &partial.to_le_bytes());
        let full = crc(&head[8..8 + 516]);
        put(&mut head, 524, &full.to_le_bytes());
    }
    put(&mut out, 0, &head);
    out
}

fn open(bytes: Vec<u8>) -> std::io::Result<PstFile> {
    PstFile::read_from(Box::new(Cursor::new(bytes)))
}

/// Text longer than a 512-byte-page file's block holds, which compresses well.
fn long_text() -> Vec<u8> {
    (0..30_000u32).map(|i| b"alpha bravo charlie "[(i % 20) as usize]).collect()
}

#[test]
fn an_offline_copy_of_4_kib_pages_is_read() {
    let text = long_text();
    let pst = open(file(&[compressed(0x10, &text), plain(0x14, b"kept as it is")], 0)).unwrap();
    assert_eq!((pst.format(), pst.is_offline()), (Format::Unicode4k, true));
    assert_eq!(pst.node(0x61).unwrap().data, 0x10);
    assert_eq!(pst.read_block(0x10).unwrap(), text);
    assert_eq!(pst.read_block(0x14).unwrap(), b"kept as it is");
}

/// A data tree's list may itself be compressed (one of Outlook's is): it's inflated as any.
#[test]
fn a_data_tree_reads_its_compressed_blocks_in_order() {
    let text = long_text();
    let mut list = vec![BT_DATA, 1];
    list.extend(2u16.to_le_bytes());
    list.extend(u32::try_from(text.len() + 4).unwrap().to_le_bytes());
    list.extend(0x10u64.to_le_bytes());
    list.extend(0x14u64.to_le_bytes());
    let pst = open(file(&[compressed(0x10, &text), plain(0x14, b"tail"), compressed(0x1A, &list)], 0)).unwrap();
    let mut want = text.clone();
    want.extend(b"tail");
    assert_eq!(pst.read_value(0x1A).unwrap(), want);
}

#[test]
fn a_damaged_compressed_block_is_an_error() {
    let text = long_text();
    // The stream cut short, its CRC made for what's left: it no longer inflates.
    let mut cut = compressed(0x10, &text);
    cut.stored.truncate(cut.stored.len() - 6);
    assert!(open(file(&[cut], 0)).unwrap().read_block(0x10).is_err());
    // A stream that inflates to less than its block says.
    let mut short = compressed(0x10, &text);
    short.inflated += 1;
    assert!(open(file(&[short], 0)).unwrap().read_block(0x10).is_err());
    // An inflated size past what any block holds.
    let mut huge = compressed(0x10, &text);
    huge.inflated = 65_530;
    assert!(open(file(&[huge], 0)).unwrap().read_block(0x10).is_err());
}

#[test]
fn a_block_whose_entry_and_trailer_disagree_is_an_error() {
    let mut bytes = file(&[compressed(0x10, &long_text())], 0);
    // The BBT entry's size inflated, made another, its page's CRC made right again.
    let at = BBT_AT + 18;
    bytes[at] ^= 1;
    let sum = crc(&bytes[BBT_AT..BBT_AT + 4072]);
    put(&mut bytes, BBT_AT + 4076, &sum.to_le_bytes());
    assert!(open(bytes).unwrap().read_block(0x10).unwrap_err().to_string().contains("isn't the one named"));
}

#[test]
fn a_file_windows_information_protection_encrypted_is_refused() {
    let e = open(file(&[plain(0x10, b"x")], 0x10)).err().unwrap();
    assert!(e.to_string().contains("Windows Information Protection"), "{e}");
}

#[test]
fn an_offline_copy_is_never_written() {
    let path = crate::scratch::scratch("pst-ost-written").join("mail.ost");
    let bytes = file(&[plain(0x10, b"x")], 0);
    std::fs::write(&path, &bytes).unwrap();
    assert!(crate::write::create_folder(&path, &["Inbox"], "IPF.Note").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let made = path.with_file_name("new.pst");
    assert!(crate::write::create_empty(&made, Format::Unicode4k).is_err());
    assert!(!made.exists());
    // Outlook 2003–2010's offline copies are laid out as a Unicode data file: read, not written.
    let older = path.with_file_name("older.ost");
    crate::write::create_empty(&older, Format::Unicode).unwrap();
    let mut bytes = std::fs::read(&older).unwrap();
    put(&mut bytes, 8, CLIENT_OFFLINE);
    let partial = crc(&bytes[8..8 + 471]);
    put(&mut bytes, 4, &partial.to_le_bytes());
    let full = crc(&bytes[8..8 + 516]);
    put(&mut bytes, 524, &full.to_le_bytes());
    std::fs::write(&older, &bytes).unwrap();
    assert!(open(bytes.clone()).unwrap().is_offline());
    let e = crate::write::create_folder(&older, &["Inbox", "More"], "IPF.Note").unwrap_err();
    assert!(e.to_string().contains("offline copy"), "{e}");
    assert_eq!(std::fs::read(&older).unwrap(), bytes);
}

/// A list of blocks naming `children` (`level` 1: blocks, 2: lists), `total` bytes in all.
fn list(level: u8, children: &[u64], total: u32) -> Vec<u8> {
    let mut b = vec![BT_DATA, level];
    b.extend(u16::try_from(children.len()).unwrap().to_le_bytes());
    b.extend(total.to_le_bytes());
    for c in children {
        b.extend(c.to_le_bytes());
    }
    b
}

/// A 64 KiB list compresses to a few bytes: one named over and over would be read as often, a
/// small file making a great deal of work. A tree names each of its lists once, and has no more
/// leaves than its size could need.
#[test]
fn a_data_tree_naming_blocks_over_and_over_ends_early() {
    let leaf = || plain(0x10, b"x");
    let full = list(1, &[0x10; 8188], 8188);
    // The same list twice.
    let twice = list(2, &[0x22, 0x22], 2 * 8188);
    let pst = open(file(&[leaf(), compressed(0x22, &full), compressed(0x26, &twice)], 0)).unwrap();
    assert!(pst.read_value(0x26).unwrap_err().to_string().contains("twice"));
    // Nine lists, each its own, naming one small block 8188 times: more leaves than a tree's size
    // can need.
    let lists: Vec<u64> = (0..9).map(|i| 0x22 + 4 * i).collect();
    let mut blocks = vec![leaf()];
    blocks.extend(lists.iter().map(|&bid| compressed(bid, &full)));
    blocks.push(compressed(0x22 + 4 * 9, &list(2, &lists, 9 * 8188)));
    let pst = open(file(&blocks, 0)).unwrap();
    assert!(pst.read_value(0x22 + 4 * 9).unwrap_err().to_string().contains("more blocks"));
}

/// A subnode tree names each of its lists once.
#[test]
fn a_subnode_tree_naming_a_list_twice_is_an_error() {
    let mut leaf = vec![BT_SUBNODE, 0];
    leaf.extend(1u16.to_le_bytes());
    leaf.extend([0u8; 4]);
    leaf.extend(0x21u64.to_le_bytes());
    leaf.extend(0x10u64.to_le_bytes());
    leaf.extend(0u64.to_le_bytes());
    let mut top = vec![BT_SUBNODE, 1];
    top.extend(2u16.to_le_bytes());
    top.extend([0u8; 4]);
    for _ in 0..2 {
        top.extend(0x21u64.to_le_bytes());
        top.extend(0x22u64.to_le_bytes());
    }
    let pst = open(file(&[plain(0x10, b"x"), compressed(0x22, &leaf), plain(0x26, &top)], 0)).unwrap();
    assert!(pst.subnodes(0x26).unwrap_err().to_string().contains("twice"));
}
