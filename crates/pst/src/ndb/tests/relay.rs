//! A Unicode data file the writer made, laid out again as Outlook lays out its offline copies:
//! 4 KiB pages, blocks on 512 bytes with 24-byte trailers, those that shrink compressed (lists of
//! blocks among them), B-trees of more than one level. Then read through, value by value, against
//! the file it was made from. With `MC_PST_4K_SEED` set to a folder, the file is also written
//! there, a seed for the `pst` fuzz target.

use std::io;
use std::rc::Rc;

use super::super::btree::{BtPage, block_entry, block_entry_size, node_entry, node_entry_size};
use super::*;
use crate::messaging::{AttachmentData, Message, PstStore};
use crate::write::{self, NewAttachment, NewRecipient, RecipientType};

/// Entries a page gets: few, so a small file's trees have levels above their leaves.
const PER_PAGE: usize = 12;

/// Whether a data block's encoding is undone before or after it's inflated.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    EncodedThenCompressed,
    CompressedThenEncoded,
}

/// Every leaf entry of the tree at `root`, in order.
fn leaves<T>(pst: &PstFile, root: Bref, ptype: u8, leaf: usize, read: fn(&BtPage, usize, Format) -> io::Result<T>, out: &mut Vec<T>) {
    let p = BtPage::parse(pst.page(root.ib, ptype, root.bid).unwrap(), Format::Unicode, leaf).unwrap();
    for i in 0..p.count {
        if p.level == 0 {
            out.push(read(&p, i, Format::Unicode).unwrap());
        } else {
            leaves(pst, p.child(i, Format::Unicode).unwrap(), ptype, leaf, read, out);
        }
    }
}

/// `n` rounded up to a multiple of `to`.
fn up(n: usize, to: usize) -> usize {
    n.div_ceil(to) * to
}

/// Where something with a CRC is: its start, its length, and where its CRC is.
type Region = (usize, usize, usize);

/// The tree of `entries` (each its key and its bytes), its pages put at the end of `out` (and
/// noted in `regions`): its root.
fn tree(out: &mut Vec<u8>, regions: &mut Vec<Region>, ptype: u8, mut entries: Vec<(u64, Vec<u8>)>, size: u8, next_bid: &mut u64) -> Bref {
    let mut level = 0;
    loop {
        let mut above = Vec::new();
        for chunk in entries.chunks(PER_PAGE) {
            let bid = *next_bid;
            *next_bid += 4;
            let at = up(out.len(), 4096);
            let bytes: Vec<Vec<u8>> = chunk.iter().map(|(_, e)| e.clone()).collect();
            out.resize(at, 0);
            out.extend(bt_page(ptype, bid, &bytes, size, level));
            regions.push((at, 4072, at + 4076));
            let mut e = chunk[0].0.to_le_bytes().to_vec();
            e.extend(bid.to_le_bytes());
            e.extend((at as u64).to_le_bytes());
            above.push((chunk[0].0, e));
        }
        if above.len() == 1 {
            let (_, e) = &above[0];
            return Bref { bid: u64::from_le_bytes(e[8..16].try_into().unwrap()), ib: u64::from_le_bytes(e[16..24].try_into().unwrap()) };
        }
        (entries, level) = (above, level + 1);
    }
}

/// The file `pst` (a Unicode one, not encoded) laid out again in 4 KiB pages, its data blocks
/// encoded with `crypt` in `order` with their compression; and where its blocks and pages are.
fn relay(pst: &PstFile, crypt: Crypt, order: Order) -> (Vec<u8>, Vec<Region>) {
    let (mut blocks, mut nodes) = (Vec::new(), Vec::new());
    leaves(pst, pst.header.root.bbt, PT_BBT, block_entry_size(Format::Unicode), block_entry, &mut blocks);
    leaves(pst, pst.header.root.nbt, PT_NBT, node_entry_size(Format::Unicode), node_entry, &mut nodes);
    let mut out = vec![0u8; 4096];
    let mut regions = Vec::new();
    let mut bbt = Vec::new();
    let (mut lists, mut data_blocks) = (0, 0);
    for (k, e) in blocks.iter().enumerate() {
        let mut data = pst.raw_block(e.bid).unwrap();
        let list = e.bid & BID_INTERNAL != 0;
        if !list && order == Order::EncodedThenCompressed {
            crypt.encode(&mut data, e.bid);
        }
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&data, 6);
        // What shrinks is compressed, as Outlook does; every other list of blocks, as one of its was.
        let compress = packed.len() < data.len() && (!list || k % 2 == 0);
        let inflated = data.len();
        if compress {
            *(if list { &mut lists } else { &mut data_blocks }) += 1;
        }
        let mut stored = if compress { packed } else { data };
        if !list && order == Order::CompressedThenEncoded {
            crypt.encode(&mut stored, e.bid);
        }
        let ib = up(out.len(), 512);
        let total = up(stored.len() + 24, 512);
        out.resize(ib + total, 0);
        put(&mut out, ib, &stored);
        let t = ib + total - 24;
        let (cb, inflated) = (u16::try_from(stored.len()).unwrap(), u16::try_from(inflated).unwrap());
        put(&mut out, t, &cb.to_le_bytes());
        put(&mut out, t + 4, &crc(&stored).to_le_bytes());
        regions.push((ib, stored.len(), t + 4));
        put(&mut out, t + 8, &e.bid.to_le_bytes());
        put(&mut out, t + 16, &2u16.to_le_bytes());
        put(&mut out, t + 18, &inflated.to_le_bytes());
        let mut entry = e.bid.to_le_bytes().to_vec();
        entry.extend((ib as u64).to_le_bytes());
        entry.extend(cb.to_le_bytes());
        entry.extend(inflated.to_le_bytes());
        entry.extend(e.refs.to_le_bytes());
        entry.extend([0, 0]);
        bbt.push((e.bid, entry));
    }
    let nbt = nodes
        .iter()
        .map(|n| {
            let mut e = u64::from(n.nid).to_le_bytes().to_vec();
            e.extend(n.data.to_le_bytes());
            e.extend(n.sub.to_le_bytes());
            e.extend(n.parent.to_le_bytes());
            e.extend([0u8; 4]);
            (u64::from(n.nid), e)
        })
        .collect();
    assert!(lists > 0 && data_blocks > 0, "{lists} lists and {data_blocks} data blocks compressed");
    assert!(bbt.len() > PER_PAGE && nodes.len() > PER_PAGE, "trees of more than one level");
    let mut next_bid = pst.header.next_page + 0x1000;
    let bbt = tree(&mut out, &mut regions, PT_BBT, bbt, 24, &mut next_bid);
    let nbt = tree(&mut out, &mut regions, PT_NBT, nbt, 32, &mut next_bid);
    let mut header = pst.header.clone();
    header.format = Format::Unicode4k;
    header.crypt = crypt;
    header.raw[8..10].copy_from_slice(CLIENT_OFFLINE);
    header.raw[10..12].copy_from_slice(&36u16.to_le_bytes());
    header.root = Root { eof: out.len() as u64, nbt, bbt, ..header.root };
    let head = header.to_bytes().unwrap();
    put(&mut out, 0, &head);
    (out, regions)
}

/// Every folder's messages, from the top: each one's properties, its recipients' and its
/// attachments' properties and bytes.
fn everything(store: &Rc<PstStore>) -> Vec<String> {
    let mut seen = Vec::new();
    let mut folders = vec![store.open_folder(store.ipm_subtree().unwrap()).unwrap()];
    while let Some(f) = folders.pop() {
        seen.push(format!("{:?}", f.properties()));
        if let Some(t) = f.read_hierarchy_table().unwrap() {
            folders.extend(t.rows_matrix().map(|r| store.open_folder(r.id()).unwrap()));
        }
        let Some(t) = f.read_contents_table().unwrap() else { continue };
        for row in t.rows_matrix() {
            let m = Message::read(store.clone(), row.id()).unwrap();
            seen.push(format!("{:?}", m.properties()));
            if let Some(r) = m.recipient_table() {
                for row in r.rows_matrix() {
                    seen.push(format!("{:?}", (0..r.columns().len()).map(|i| r.value(row, i)).collect::<Vec<_>>()));
                }
            }
            if let Some(a) = m.attachment_table() {
                for row in a.rows_matrix() {
                    let att = crate::messaging::Attachment::read(m.clone(), row.id()).unwrap();
                    let bytes = match att.data() {
                        Some(AttachmentData::Binary(b)) => b.buffer().len(),
                        _ => 0,
                    };
                    seen.push(format!("{:?} {bytes}", att.properties()));
                }
            }
        }
    }
    seen
}

/// A data file with mail of several kinds: long bodies (data trees), an attachment bigger than a
/// block, recipients, nested folders.
fn sample(path: &std::path::Path) {
    let body: String = (0..4000).map(|i| ["alpha ", "bravo ", "charlie\r\n"][i % 3]).collect();
    let big: Vec<u8> = (0..40_000u32).map(|i| (i % 251) as u8).collect();
    let recipients: Vec<NewRecipient<'_>> = ["Ana", "Ben", "Cleo"]
        .iter()
        .map(|n| NewRecipient { name: n, email: "people@example.org", recipient_type: RecipientType::To, ..Default::default() })
        .collect();
    let first = write::NewMessage { body: &body, recipients: &recipients, ..crate::sample::message("Long one") };
    let file = NewAttachment { filename: "data.bin", mime_type: "application/octet-stream", data: &big, ..Default::default() };
    write::create_with(path, &["Inbox"], &first, &[file]).unwrap();
    for (i, folder) in [&["Inbox"][..], &["Projects"], &["Projects", "Old"]].iter().enumerate() {
        for j in 0..5 {
            let subject = format!("Message {i}.{j}");
            write::append_message(path, folder, &crate::sample::message(&subject), &[]).unwrap();
        }
    }
}

#[test]
fn a_file_laid_out_as_outlooks_offline_copies_reads_as_it_was() {
    let path = crate::scratch::scratch("pst-relay").join("source.pst");
    sample(&path);
    let source = Rc::new(PstFile::open(&path).unwrap());
    let want = everything(&PstStore::read(source.clone()).unwrap());
    assert!(want.len() > 20, "{}", want.len());
    for (crypt, order) in [
        (Crypt::None, Order::EncodedThenCompressed),
        (Crypt::Permute, Order::EncodedThenCompressed),
        (Crypt::Permute, Order::CompressedThenEncoded),
        (Crypt::Cyclic, Order::CompressedThenEncoded),
    ] {
        let (bytes, _) = relay(&source, crypt, order);
        let pst = Rc::new(open(bytes.clone()).unwrap());
        assert_eq!((pst.format(), pst.is_offline()), (Format::Unicode4k, true));
        let got = everything(&PstStore::read(pst).unwrap());
        assert!(got == want, "{crypt:?}: the file read otherwise");
        if crypt == Crypt::None
            && let Some(dir) = std::env::var_os("MC_PST_4K_SEED")
        {
            std::fs::write(std::path::Path::new(&dir).join("offline-4k"), &bytes).unwrap();
        }
    }
}

/// Reads all it can of `bytes`, giving up on nothing but what can't be read: what a damaged file
/// does must end in data or errors.
fn read_all(bytes: Vec<u8>) -> usize {
    let Ok(pst) = open(bytes) else { return 0 };
    pst.set_max_value_size(1 << 20);
    let Ok(store) = PstStore::read(Rc::new(pst)) else { return 0 };
    let _ = store.named_property_map();
    let Ok(top) = store.ipm_subtree() else { return 0 };
    let (mut stack, mut seen, mut read) = (vec![(top, 0usize)], Vec::new(), 0);
    while let Some((node, depth)) = stack.pop() {
        if depth > 16 || seen.contains(&node) {
            continue;
        }
        seen.push(node);
        let Ok(folder) = store.open_folder(node) else { continue };
        for row in folder.contents_table().iter().flat_map(|t| t.rows_matrix()) {
            let Ok(m) = Message::read(store.clone(), row.id()) else { continue };
            read += 1;
            for t in m.recipient_table().into_iter().chain(m.attachment_table()) {
                for r in t.rows_matrix() {
                    for i in 0..t.columns().len() {
                        let _ = t.value(r, i);
                    }
                }
            }
            for r in m.attachment_table().iter().flat_map(|t| t.rows_matrix()) {
                let _ = crate::messaging::Attachment::read(m.clone(), r.id());
            }
        }
        for row in folder.hierarchy_table().iter().flat_map(|t| t.rows_matrix()) {
            stack.push((row.id(), depth + 1));
        }
    }
    read
}

/// Damage inside a block or a page, its CRC made right again so it gets past the check (as the
/// fuzz target takes every CRC for right): reading gives data or errors, and ends.
#[test]
fn damage_behind_the_checks_reads_as_far_as_it_goes() {
    let path = crate::scratch::scratch("pst-relay-damage").join("source.pst");
    sample(&path);
    let source = PstFile::open(&path).unwrap();
    let (file, regions) = relay(&source, Crypt::Permute, Order::EncodedThenCompressed);
    let mut random: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random
    };
    for _ in 0..600 {
        let mut damaged = file.clone();
        let (start, len, crc_at) = regions[(next() % regions.len() as u64) as usize];
        for _ in 0..=next() % 6 {
            let at = start + (next() % len.max(1) as u64) as usize;
            damaged[at] = next() as u8;
        }
        let sum = crc(&damaged[start..start + len]);
        put(&mut damaged, crc_at, &sum.to_le_bytes());
        assert!(read_all(damaged) <= 16);
    }
}
