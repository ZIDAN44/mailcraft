use mailcraft_model::{AccountConfig, Flags, MessageKey, Summary};
use redb::ReadableTable;

use crate::Store;
use crate::tests::process::{child, command, retry_while_held};
use crate::tests::random::noise;
use crate::tests::scratch;

mod beside;
mod bulk;
mod commits;
mod compact;
mod compaction;
mod folders;
mod full;
mod health;
mod in_place;
mod kept;
mod long;
mod measure;
mod online;
mod opening;
mod shrink;

fn temp(name: &str) -> std::path::PathBuf {
    scratch(&format!("packed-{name}"))
}

/// Only Windows' sharing and lock violations say something else has a data file open: elsewhere
/// the same numbers are other errors (a broken pipe, a number out of range). On Windows, a data
/// file held open to no one else is said to be in use as it's read.
#[test]
fn only_windows_sharing_violations_say_a_data_file_is_in_use() {
    for code in [32, 33] {
        assert_eq!(super::held_elsewhere(&std::io::Error::from_raw_os_error(code)), cfg!(windows), "{code}");
    }
    assert!(!super::held_elsewhere(&std::io::Error::from_raw_os_error(5)), "access denied");
    assert!(!super::held_elsewhere(&std::io::Error::other("no number")));
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let t = temp("held");
        std::fs::create_dir_all(&t).unwrap();
        let file = t.join("held.mailcraft");
        std::fs::write(&file, b"anything").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let e = super::read_data_file(&file, &t.join("read.tmp"), &|| false, &mut |_| Ok(())).unwrap_err();
        drop(held);
        assert!(e.to_string().contains("in use"), "{e}");
    }
}

fn account(id: &str, email: &str) -> AccountConfig {
    AccountConfig { id: id.into(), email: email.into(), ..Default::default() }
}

/// A data store with account `a1`, at `t`.
fn packed_store(t: &std::path::Path) -> Store {
    let s = Store::open_packed(t.join("app"), t.join("Files")).unwrap();
    s.save_accounts(&[account("a1", "zoe@studio.example")]).unwrap();
    s
}

/// The data files of a data store.
fn packs(s: &Store) -> &crate::packed::Packs {
    let crate::Files::Packed(packs) = &s.files.main else { panic!("packed") };
    packs
}

/// Message `uid` in `a1`'s Inbox.
fn inbox(uid: u32) -> MessageKey {
    MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid }
}

/// Mail text of about `n` bytes (compresses well).
fn text(n: usize, seed: u64) -> Vec<u8> {
    format!("Subject: note {seed}\r\n\r\n").bytes().chain(b"the figures for the quarter are in ".iter().copied().cycle().take(n)).collect()
}

/// A new account starts from an existing data file: its folders, mail and documents come in,
/// the messages as this account's; junk is refused and paths that climb out are dropped.
#[test]
fn an_account_starts_from_an_existing_data_file() {
    use mailcraft_model::{Folder, FolderRole};
    let t = temp("from-file");
    let old = Store::open_packed(t.join("old"), t.join("Old Files")).unwrap();
    old.save_accounts(&[account("a1", "zoe@studio.example")]).unwrap();
    old.save_folders("a1", &[Folder { path: "INBOX".into(), role: FolderRole::Inbox, ..Default::default() }]).unwrap();
    let k = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 7 };
    old.write_body(&k, b"Subject: hi\r\n\r\nhello").unwrap();
    let mut st = old.load_folder("a1", "INBOX").unwrap();
    st.validity = 1;
    st.messages.push(Summary { key: k.clone(), subject: "hi".into(), ..Default::default() }.into());
    old.save_folder("a1", "INBOX", &st).unwrap();
    old.save_account_doc("a1", "pim.json", &serde_json::json!({"notes": []})).unwrap();
    // An import into it noted how far it got: this account's isn't that import.
    old.save_account_doc("a1", "import.json", &serde_json::json!({"version": 1, "state": "running"})).unwrap();
    // Changes still to make on its server, and mail still to send: they stay behind.
    old.save_ops("a1", &[mailcraft_model::Op::Expunge { keys: vec![k.clone()] }]).unwrap();
    old.outbox_add("a1", &crate::OutboxItem { id: 4, ..Default::default() }, b"Subject: later\r\n\r\nx").unwrap();
    let file = old.data_file("a1").unwrap();
    // Open, it's refused, here or from another copy, before any of it is copied: commits going
    // on would tear the copy.
    let other = Store::open_packed(t.join("other"), t.join("Other Files")).unwrap();
    other.save_accounts(&[account("o1", "ana@example.org")]).unwrap();
    for (s, a) in [(&old, "a2"), (&other, "o1")] {
        let refused = s.import_data_file_until(a, &file, &|| panic!("nothing is copied")).unwrap_err();
        assert!(refused.to_string().contains("in use"), "{refused}");
        assert!(s.load_folders(a).unwrap().is_empty());
    }
    drop((old, other));

    let s = Store::open_packed(t.join("app"), t.join("MailCraft Files")).unwrap();
    s.save_accounts(&[account("p7", "ana@example.org")]).unwrap();
    assert_eq!(s.import_data_file("p7", &file).unwrap(), 1);
    let folders = s.load_folders("p7").unwrap();
    assert_eq!(folders.len(), 1);
    assert_eq!(folders[0].account, "p7", "its folders are this account's (opening one named the old account)");
    assert!(s.load_ops("p7").unwrap().is_empty() && s.outbox("p7").is_empty(), "the old account's pending work stays behind");
    let st = s.load_folder("p7", "INBOX").unwrap();
    let mine = MessageKey { account: "p7".into(), ..k.clone() };
    assert_eq!(st.messages[0].key, mine, "renumbered as this account's");
    assert_eq!(s.read_body(&mine).unwrap(), b"Subject: hi\r\n\r\nhello");
    assert_eq!(s.load_account_doc::<serde_json::Value>("p7", "pim.json").unwrap(), serde_json::json!({"notes": []}));
    assert_eq!(s.load_account_doc::<Option<serde_json::Value>>("p7", "import.json").unwrap(), None, "an import's note stays behind");
    assert!(file.exists(), "the file it came from stays");
    assert!(!t.join("MailCraft Files").join(".import-p7.tmp").exists(), "the copy read from is gone");

    // Asked to stop: nothing more is read, and the copy read from goes all the same. That copy
    // is made in the data files' folder, on the drive whose room was asked for.
    let beside = std::cell::Cell::new(false);
    let stop = || {
        beside.set(t.join("MailCraft Files").join(".import-p6.tmp").exists());
        true
    };
    let stopped = s.import_data_file_until("p6", &file, &stop).unwrap_err();
    assert!(beside.get(), "copied beside the data files");
    assert!(matches!(&stopped, crate::StoreError::Io { source, .. } if source.kind() == std::io::ErrorKind::Interrupted), "{stopped}");
    assert!(s.load_folders("p6").unwrap().is_empty());
    assert!(!t.join("MailCraft Files").join(".import-p6.tmp").exists(), "the copy read from is gone");
    // …and while the file is still being copied to be read (a big one takes minutes): it stops
    // part-way through the copy, which goes too.
    let big = t.join("big.mailcraft");
    std::fs::write(&big, vec![7u8; 3 * super::COPY_CHUNK]).unwrap();
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    let tmp = t.join("app").join(".import-p5.tmp");
    let stopped = super::read_data_file(&big, &tmp, &stop, &mut |_| panic!("nothing is read")).unwrap_err();
    assert!(matches!(&stopped, crate::StoreError::Io { source, .. } if source.kind() == std::io::ErrorKind::Interrupted), "{stopped}");
    assert_eq!(asked.get(), 2, "stopped after the first chunk, not at the end of the copy");
    assert!(!tmp.exists(), "the copy part-way is gone");

    // Junk: refused, and nothing written.
    let junk = t.join("junk.mailcraft");
    std::fs::write(&junk, b"not a database at all").unwrap();
    assert!(s.import_data_file("p8", &junk).is_err());
    assert!(s.load_folders("p8").unwrap().is_empty());

    // A crafted file: paths that climb out of the account are left out.
    let crafted = t.join("crafted.mailcraft");
    {
        let db = redb::Database::create(&crafted).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut table = tx.open_table(super::FILES).unwrap();
            for key in ["../escape.json", "a/../../b", "C:/x", "/root", "ok/fine.json", "sent-copies/1.eml", "outbox/1.eml"] {
                table.insert(key, b"x".as_slice()).unwrap();
            }
        }
        tx.commit().unwrap();
    }
    s.import_data_file("p9", &crafted).unwrap();
    assert!(s.files.exists(&t.join("app").join("p9").join("ok").join("fine.json")));
    assert!(
        s.sent_copies("p9").is_empty() && !s.files.exists(&t.join("app").join("p9").join("outbox").join("1.eml")),
        "sent from the account it was"
    );
    assert!(!t.join("app").join("escape.json").exists() && !t.join("escape.json").exists() && !t.join("b").exists());
}
#[test]
fn each_account_is_one_data_file_named_after_it() {
    let t = temp("one-file");
    let s = Store::open_packed(t.join("app"), t.join("MailCraft Files")).unwrap();
    s.save_accounts(&[account("a1", "zoe@studio.example"), account("a2", "old.pst")]).unwrap();
    let k = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 7 };
    s.write_body(&k, b"Subject: hi\r\n\r\nhello").unwrap();
    let mut st = s.load_folder("a1", "INBOX").unwrap();
    st.validity = 1;
    st.messages.push(Summary { key: k.clone(), subject: "hi".into(), flags: Flags::default(), ..Default::default() }.into());
    s.save_folder("a1", "INBOX", &st).unwrap();
    s.save_account_doc("a2", "pim.json", &serde_json::json!({"x": 1})).unwrap();
    // One file per account, named as Outlook names a .pst; nothing loose in the app folder.
    let mut files: Vec<String> =
        std::fs::read_dir(t.join("MailCraft Files")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    assert_eq!(files, ["old.mailcraft", "zoe@studio.example.mailcraft"]);
    assert!(!t.join("app").join("a1").exists());
    assert_eq!(s.data_file("a1"), Some(t.join("MailCraft Files").join("zoe@studio.example.mailcraft")));
    // Read back, also after opening again.
    drop(s);
    let s = Store::open_packed(t.join("app"), t.join("MailCraft Files")).unwrap();
    assert_eq!(s.read_body(&k).unwrap(), b"Subject: hi\r\n\r\nhello");
    assert_eq!(s.load_folder("a1", "INBOX").unwrap().messages.len(), 1);
    assert!(s.account_size("a1") > 0);
    // Folder renames move inside the file; the account going takes its file.
    s.save_folders("a1", &[mailcraft_model::Folder { account: "a1".into(), path: "INBOX".into(), selectable: true, ..Default::default() }]).unwrap();
    s.apply_op("a1", &mailcraft_model::Op::RenameFolder { from: "INBOX".into(), to: "Kept".into() }).unwrap();
    assert_eq!(s.load_folder("a1", "Kept").unwrap().messages.len(), 1);
    assert!(s.read_body(&MessageKey { folder: "Kept".into(), ..k.clone() }).is_some(), "its messages moved too");
    // Removing the account keeps its file, as Outlook keeps a .pst: closed, and no one's.
    let kept = t.join("MailCraft Files").join("zoe@studio.example.mailcraft");
    assert_eq!(s.remove_account("a1").unwrap(), Some(kept.clone()));
    assert!(kept.exists() && s.data_file("a1").is_none());
    // It still reads (as a file opened from Open & Export).
    let mut keys = Vec::new();
    super::read_data_file(&kept, &t.join("read.tmp"), &|| false, &mut |batch| {
        keys.extend(batch.into_iter().map(|(k, _)| k));
        Ok(())
    })
    .unwrap();
    assert!(keys.iter().any(|k| k.ends_with(".eml")) && keys.iter().any(|k| k == "folders.json"), "{keys:?}");
    // The same address added again: a file of its own beside the kept one, which stays as it was.
    let before = std::fs::read(&kept).unwrap();
    s.save_accounts(&[account("a1", "zoe@studio.example")]).unwrap();
    s.save_folder("a1", "INBOX", &st).unwrap();
    assert_eq!(s.data_file("a1"), Some(t.join("MailCraft Files").join("zoe@studio.example (2).mailcraft")));
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    // Deleting (what never held anyone's mail) takes the file.
    s.delete_account("a1").unwrap();
    assert!(!t.join("MailCraft Files").join("zoe@studio.example (2).mailcraft").exists() && kept.exists());
}

/// Big files go in pieces that fill their pages (a whole value took the next power of two
/// of pages: imported mail came to more than twice its size), and come back whole, through
/// renames, removals, overwrites and copies into another data file.
#[test]
fn big_files_are_kept_in_pieces_and_come_back_whole() {
    let t = temp("pieces");
    let s = packed_store(&t);
    // Bytes that don't compress, so they're kept in pieces as they are.
    let big = noise(1_234_567, 1);
    let edge = noise(super::WHOLE_MAX + 1, 2);
    let small = b"Subject: small

x"
    .to_vec();
    let key = |uid: u32| MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid };
    s.write_bodies(vec![(key(1), big.clone()), (key(2), edge.clone()), (key(3), small.clone())]).unwrap();
    assert_eq!(s.read_body(&key(1)).unwrap(), big);
    assert_eq!(s.read_body(&key(2)).unwrap(), edge);
    assert_eq!(s.read_body(&key(3)).unwrap(), small);
    assert!(s.has_body(&key(1)));
    let dir = s.body_path(&key(1)).parent().unwrap().to_path_buf();
    // Sizes are what the files take (compressed: this test's bytes repeat), not the notes'.
    let kept = s.files.size(&dir);
    assert!(kept > 1_000 && kept <= (big.len() + edge.len() + super::pack(&small).len()) as u64, "{kept}");
    // Overwritten smaller: no pieces left behind; and bigger again.
    s.write_body(&key(1), &small).unwrap();
    assert_eq!(s.read_body(&key(1)).unwrap(), small);
    s.write_body(&key(1), &big).unwrap();
    assert_eq!(s.read_body(&key(1)).unwrap(), big);
    // A folder renamed takes its pieces.
    s.save_folders("a1", &[mailcraft_model::Folder { account: "a1".into(), path: "INBOX".into(), selectable: true, ..Default::default() }]).unwrap();
    s.apply_op("a1", &mailcraft_model::Op::RenameFolder { from: "INBOX".into(), to: "Kept".into() }).unwrap();
    let kept = |uid: u32| MessageKey { folder: "Kept".into(), ..key(uid) };
    assert_eq!(s.read_body(&kept(1)).unwrap(), big);
    assert!(s.read_body(&key(1)).is_none());
    // Removed: gone, pieces and all.
    s.remove_body(&kept(2));
    assert!(s.read_body(&kept(2)).is_none() && !s.has_body(&kept(2)));
    // Copied into another account's data file: whole.
    let file = s.data_file("a1").unwrap();
    drop(s);
    let other = Store::open_packed(t.join("app2"), t.join("Files2")).unwrap();
    other.save_accounts(&[account("b1", "ana@example.org")]).unwrap();
    other.import_data_file("b1", &file).unwrap();
    assert_eq!(other.read_body(&MessageKey { account: "b1".into(), ..kept(1) }).unwrap(), big);
    // The pieces fill their pages: many messages of awkward sizes leave little unused (a whole
    // value each left 40% of the file unused).
    let t2 = temp("pieces-waste");
    let s = Store::open_packed(t2.join("app"), t2.join("Files")).unwrap();
    s.save_accounts(&[account("a1", "zoe@studio.example")]).unwrap();
    let bodies: Vec<(MessageKey, Vec<u8>)> =
        (0..120u32).map(|i| (key(i), noise(70_000 + (i as usize * 2_731) % 200_000, u64::from(i) + 9))).collect();
    let stored: usize = bodies.iter().map(|(_, b)| b.len()).sum();
    s.write_bodies(bodies.clone()).unwrap();
    let file2 = s.data_file("a1").unwrap();
    drop(s);
    let pages = |path: &std::path::Path| {
        let db = redb::Database::open(path).unwrap();
        let st = db.begin_write().unwrap().stats().unwrap();
        st.allocated_pages() * st.page_size() as u64
    };
    let pieced = pages(&file2);
    // The same bodies as whole values, for comparison.
    let whole_file = t2.join("whole.redb");
    {
        let db = redb::Database::create(&whole_file).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut table = tx.open_table(super::FILES).unwrap();
            for (k, b) in &bodies {
                table.insert(format!("m{}", k.uid).as_str(), b.as_slice()).unwrap();
            }
        }
        tx.commit().unwrap();
    }
    let whole = pages(&whole_file);
    assert!(pieced < stored as u64 * 112 / 100, "pieces took {pieced} for {stored}");
    assert!(pieced * 100 < whole * 85, "pieces {pieced}, whole values {whole}");
    let sizes = super::piece_sizes(big.len());
    assert_eq!(sizes.iter().sum::<usize>(), big.len());
    assert!(sizes.iter().all(|n| *n <= 16 * super::PAGE - super::PAGE_SLACK));
    assert!(super::piece_sizes(0).is_empty() && super::piece_sizes(1) == [1]);
}

/// A file in pieces is read back as written whether it's kept compressed (uncompressed as its
/// pieces are read) or not, and every byte of a compressed one comes from its pieces in order;
/// one with a piece gone, at its start, in its middle or at its end, is told as damaged (taken
/// as missing), never handed back short.
#[test]
fn a_file_in_pieces_reads_back_compressed_or_not() {
    let t = temp("pieces-read");
    let s = packed_store(&t);
    let key = |uid: u32| MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid };
    // An attachment's base64 (kept compressed, in about 40 pieces) and noise (kept as it is).
    let attached: Vec<u8> = b"Subject: sheet\r\n\r\n".iter().copied().chain(base64(&noise(2_000_000, 5))).collect();
    let raw = noise(1_500_000, 6);
    assert!(super::pack(&attached).starts_with(super::DEFLATED) && super::pack(&attached).len() > 16 * super::PAGE * 4);
    let packs = packs(&s);
    let pieces_of = |uid: u32| -> (String, usize) {
        let inside = s.body_path(&key(uid)).strip_prefix(t.join("app").join("a1")).unwrap().to_str().unwrap().replace('\\', "/");
        let db = packs.db("a1", false).unwrap().unwrap();
        let tx = redb::ReadableDatabase::begin_read(&*db).unwrap();
        let n = tx.open_table(super::PIECES).unwrap().range((inside.as_str(), 0)..=(inside.as_str(), u32::MAX)).unwrap().count();
        (inside, n)
    };
    for (uid, bytes) in [(1, &attached), (2, &raw)] {
        s.write_body(&key(uid), bytes).unwrap();
        assert_eq!(s.read_body(&key(uid)).as_ref(), Some(bytes));
        let (_, n) = pieces_of(uid);
        assert!(n > 3, "{n} pieces");
        // A piece gone: the first, one in the middle, the last.
        for (i, gone) in [0, n / 2, n - 1].into_iter().enumerate() {
            let uid2 = uid * 10 + i as u32;
            s.write_body(&key(uid2), bytes).unwrap();
            let (inside, _) = pieces_of(uid2);
            let db = packs.db("a1", false).unwrap().unwrap();
            let tx = db.begin_write().unwrap();
            tx.open_table(super::PIECES).unwrap().remove((inside.as_str(), gone as u32)).unwrap();
            tx.commit().unwrap();
            assert_eq!(s.load_body(&key(uid2)).unwrap(), None, "uid {uid}: piece {gone} of {n} gone");
            let e = packs.read(&s.body_path(&key(uid2))).unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::InvalidData, "uid {uid}: piece {gone} of {n} gone: {e}");
        }
    }
    drop(s);
}

/// Text (mail, folder lists) is kept compressed and reads back as written; what doesn't
/// compress is kept as it is; files from before compression still read; and a crafted
/// compressed value that would come to more than the cap is refused, not inflated.
#[test]
fn text_is_kept_compressed() {
    let t = temp("deflate");
    let s = packed_store(&t);
    let key = |uid: u32| MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid };
    let text: Vec<u8> = "Subject: report

"
    .bytes()
    .chain("The figures for October are in the attached sheet. ".repeat(4000).bytes())
    .collect();
    s.write_body(&key(1), &text).unwrap();
    assert_eq!(s.read_body(&key(1)).unwrap(), text);
    let dir = s.body_path(&key(1)).parent().unwrap().to_path_buf();
    assert!(s.files.size(&dir) * 20 < text.len() as u64, "kept in {} bytes", s.files.size(&dir));
    let random = noise(5000, 3);
    assert_eq!(super::pack(&random).as_ref(), random.as_slice(), "not compressed when it doesn't help");
    assert!(super::pack(b"short").starts_with(super::DEFLATED), "a small file isn't kept as it came");
    assert_eq!(super::unpack(super::pack(b"short").into_owned()).unwrap(), b"short");
    assert_eq!(super::unpack(b"plain old bytes".to_vec()).unwrap(), b"plain old bytes", "from before compression");
    // A crafted value: a deflate stream of more than the cap.
    let bomb = {
        use std::io::Write;
        let mut z = flate2::write::DeflateEncoder::new(super::DEFLATED.to_vec(), flate2::Compression::best());
        let zeros = vec![0u8; 1 << 20];
        for _ in 0..(super::INFLATE_MAX >> 20) + 2 {
            z.write_all(&zeros).unwrap();
        }
        z.finish().unwrap()
    };
    assert!(super::unpack(bomb).is_err());
}

/// Base64 (as attachments travel in mail) in lines of 76.
fn base64(bytes: &[u8]) -> Vec<u8> {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    for (i, c) in bytes.chunks(3).enumerate() {
        let n = c.iter().enumerate().fold(0u32, |n, (j, b)| n | (u32::from(*b) << (16 - 8 * j)));
        for j in 0..4 {
            out.push(if j <= c.len() { ABC[((n >> (18 - 6 * j)) & 63) as usize] } else { b'=' });
        }
        if i % 19 == 18 {
            out.extend_from_slice(b"\r\n");
        }
    }
    out
}

/// An attachment's base64 is kept compressed, at most 0.80 of its size: base64 carries six bits
/// in eight, so even random bytes shrink by about a quarter. (The fast level of flate2's zlib-rs
/// backend, which the app's build turned on, kept it at 0.995, so it was stored raw.)
#[test]
fn base64_attachments_are_kept_compressed() {
    let text = base64(&noise(1 << 20, 7));
    let kept = super::pack(&text);
    assert!(kept.starts_with(super::DEFLATED), "stored raw");
    assert!(kept.len() * 100 <= text.len() * 80, "kept {} of {} bytes", kept.len(), text.len());
    assert_eq!(super::unpack(kept.into_owned()).unwrap(), text);
}

/// `pack` writes the stream straight into its own buffer and gives up once that's full: it keeps
/// exactly what compressing the whole file and then applying the tenth rule would have kept,
/// right up to the line, from text that compresses well to noise that doesn't.
#[test]
fn packing_in_place_keeps_what_the_tenth_rule_would() {
    let (mut raw, mut deflated) = (0, 0);
    for noisy in (0..=100).step_by(2) {
        let len = 40_000;
        let noisy_len = len * noisy / 100;
        let mut bytes = noise(noisy_len, noisy as u64 + 1);
        bytes.extend("The figures for October are in the attached sheet. ".bytes().cycle().take(len - noisy_len));
        let stream = miniz_oxide::deflate::compress_to_vec(&bytes, 1);
        let expected = if super::DEFLATED.len() + stream.len() >= len - len / 10 {
            raw += 1;
            bytes.clone()
        } else {
            deflated += 1;
            [super::DEFLATED, &stream].concat()
        };
        assert_eq!(super::pack(&bytes).as_ref(), expected.as_slice(), "{noisy}% noise");
    }
    assert!(raw > 0 && deflated > 0, "both sides of the line: {raw} raw, {deflated} compressed");
}

/// A packed attachment holds no more memory than eight tenths of its source while it waits in an
/// import's batch (the buffer used to start at nine tenths and keep its unused end), and a file
/// that comes to between eight and nine tenths is still kept compressed.
#[test]
fn packing_reserves_what_an_attachment_comes_to() {
    let text = base64(&noise(1 << 20, 11));
    let kept = super::pack_owned(text.clone());
    assert!(kept.starts_with(super::DEFLATED), "stored raw");
    assert!(kept.capacity() * 10 <= text.len() * 8, "{} held for {} bytes", kept.capacity(), text.len());
    let mut grown = 0;
    for noisy in (0..=100).step_by(2) {
        let len = 40_000;
        let mut bytes = noise(len * noisy / 100, noisy as u64 + 1);
        bytes.extend("The figures for October are in the attached sheet. ".bytes().cycle().take(len - bytes.len()));
        let kept = super::pack_owned(bytes.clone());
        if kept.starts_with(super::DEFLATED) && kept.len() * 10 > len * 8 {
            grown += 1;
            assert!(kept.capacity() * 10 <= len * 9, "{} held for {len} bytes", kept.capacity());
            assert_eq!(super::unpack(kept).unwrap(), bytes, "{noisy}% noise");
        }
    }
    assert!(grown > 0, "no file came to between eight and nine tenths");
}

#[test]
fn folders_from_before_come_into_the_data_file() {
    let t = temp("bring-in");
    let app = t.join("app");
    let old = Store::open(&app).unwrap();
    old.save_accounts(&[account("a1", "zoe@studio.example")]).unwrap();
    let k = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 3, uid: 1 };
    old.write_body(&k, b"Subject: kept\r\n\r\nbody").unwrap();
    old.save_account_doc("a1", "pop-seen.json", &vec!["u1".to_string()]).unwrap();
    assert!(app.join("a1").is_dir());
    // Open on the folder layout here (another copy of MailCraft writing it): nothing comes in,
    // and nothing is removed.
    let before = folders::tree(&app.join("a1"));
    let held = old.clone();
    drop(old);
    let refused = Store::open_packed(&app, t.join("Files")).unwrap_err();
    assert!(refused.to_string().contains("open in another copy of MailCraft"), "{refused}");
    assert_eq!(folders::tree(&app.join("a1")), before, "the folder and its files untouched");
    assert!(!t.join("Files").join("zoe@studio.example.mailcraft").exists(), "no data file made");
    assert_eq!(held.read_body(&k).unwrap(), b"Subject: kept\r\n\r\nbody");
    // Its last clone let go of, the lease goes with it.
    drop(held);
    let s = Store::open_packed(&app, t.join("Files")).unwrap();
    assert!(!app.join("a1").exists(), "the folder went once it was in");
    assert_eq!(s.read_body(&k).unwrap(), b"Subject: kept\r\n\r\nbody");
    assert_eq!(s.load_account_doc::<Vec<String>>("a1", "pop-seen.json").unwrap(), vec!["u1".to_string()]);
    assert!(t.join("Files").join("zoe@studio.example.mailcraft").is_file());
}

#[test]
fn a_damaged_data_file_is_set_aside() {
    let t = temp("damaged");
    let files = t.join("Files");
    std::fs::create_dir_all(&files).unwrap();
    std::fs::write(files.join("zoe@studio.example.mailcraft"), b"not a database at all, just junk bytes").unwrap();
    std::fs::create_dir_all(t.join("app")).unwrap();
    std::fs::write(t.join("app").join("datafiles.json"), br#"{"a1": "zoe@studio.example.mailcraft"}"#).unwrap();
    let s = Store::open_packed(t.join("app"), &files).unwrap();
    let k = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 1 };
    assert!(s.read_body(&k).is_none());
    s.write_body(&k, b"x").unwrap();
    assert!(files.join("zoe@studio.example.mailcraft.damaged").exists());
    // Started again, it's a file this build made: everything in it is kept as this build keeps it.
    assert!(s.data_file_health("a1").unwrap().unwrap().recompressed);
    drop(s);
}

/// Whether any file under `dir` holds `needle`: as it is, or as a small file keeps it (fixed
/// codes, at any bit).
fn on_disk(dir: &std::path::Path, needle: &[u8]) -> bool {
    let bits = |bytes: &[u8]| bytes.iter().flat_map(|b| (0..8).map(move |i| b >> i & 1 == 1)).collect::<Vec<_>>();
    let coded: Vec<bool> = needle
        .iter()
        .flat_map(|&b| {
            let (code, len) = if b < 144 { (0x30 + u32::from(b), 8) } else { (0x190 + u32::from(b) - 144, 9) };
            (0..len).rev().map(move |i| code >> i & 1 == 1)
        })
        .collect();
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| {
        let p = e.path();
        if p.is_dir() {
            return on_disk(&p, needle);
        }
        std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle) || bits(&b).windows(coded.len()).any(|w| w == coded))
    })
}

/// Issue #4: an account kept online only writes none of its mail anywhere. What it had on disk
/// comes into memory and its data file goes; it works as before while MailCraft runs (lists,
/// sources, changes waiting, the Outbox), and the next start finds nothing of it. Other
/// accounts keep theirs; turned off again, what's held is written out.
#[test]
fn an_online_only_account_leaves_nothing_on_disk() {
    use mailcraft_model::{Folder, FolderRole};
    let t = temp("online-only");
    let (app, files) = (t.join("app"), t.join("MailCraft Files"));
    let s = Store::open_packed(&app, &files).unwrap();
    s.save_accounts(&[account("a1", "zoe@studio.example"), account("a2", "ana@studio.example")]).unwrap();
    let k = |a: &str, uid| MessageKey { account: a.into(), folder: "INBOX".into(), validity: 1, uid };
    let fill = |s: &Store, a: &str, uid, text: &str| {
        s.save_folders(a, &[Folder { path: "INBOX".into(), role: FolderRole::Inbox, ..Default::default() }]).unwrap();
        let mut st = s.load_folder(a, "INBOX").unwrap();
        st.validity = 1;
        st.messages.push(Summary { key: k(a, uid), subject: format!("{text} subject"), ..Default::default() }.into());
        s.save_folder(a, "INBOX", &st).unwrap();
        s.write_body(&k(a, uid), format!("Subject: {text}\r\n\r\n{text} body").as_bytes()).unwrap();
    };
    fill(&s, "a1", 1, "EARLIER-ZOE");
    fill(&s, "a2", 1, "ANA-KEPT");
    let zoe_file = s.data_file("a1").unwrap();
    // (A data file can be read only once it's closed.)
    drop(s);
    assert!(zoe_file.exists() && on_disk(&t, b"EARLIER-ZOE"), "the search finds what's kept");
    let s = Store::open_packed(&app, &files).unwrap();

    s.set_online_only("a1", true).unwrap();
    assert!(s.is_online_only("a1") && !s.is_online_only("a2"));
    assert!(!zoe_file.exists(), "its data file goes");
    assert_eq!(s.data_file("a1"), None);
    // What it had is still there while MailCraft runs.
    assert_eq!(s.load_folder("a1", "INBOX").unwrap().messages.len(), 1);
    assert_eq!(s.read_body(&k("a1", 1)).unwrap(), b"Subject: EARLIER-ZOE\r\n\r\nEARLIER-ZOE body");
    // New mail, changes, the Outbox and documents: in memory only.
    fill(&s, "a1", 2, "SECRET-ZOE");
    s.write_bodies(vec![(k("a1", 3), b"Subject: x\r\n\r\nSECRET-BATCH".to_vec()), (k("a2", 3), b"Subject: x\r\n\r\nANA-BATCH".to_vec())]).unwrap();
    s.save_ops("a1", &[mailcraft_model::Op::Expunge { keys: vec![k("a1", 1)] }]).unwrap();
    s.outbox_add("a1", &crate::OutboxItem { id: 4, ..Default::default() }, b"Subject: later\r\n\r\nSECRET-OUTBOX").unwrap();
    s.save_account_doc("a1", "pim.json", &serde_json::json!({"notes": ["SECRET-NOTE"]})).unwrap();
    assert_eq!(s.load_folder("a1", "INBOX").unwrap().messages.len(), 2);
    assert!(s.has_body(&k("a1", 2)) && s.read_body(&k("a1", 3)).is_some());
    assert_eq!(s.load_ops("a1").unwrap().len(), 1);
    assert_eq!(s.outbox("a1").len(), 1);
    assert!(s.account_size("a1") > 0);

    // MailCraft closes: nothing of it on disk, and the next start finds nothing of it.
    drop(s);
    for secret in [&b"EARLIER-ZOE"[..], b"SECRET-ZOE", b"SECRET-BATCH", b"SECRET-OUTBOX", b"SECRET-NOTE"] {
        assert!(!on_disk(&t, secret), "{}", String::from_utf8_lossy(secret));
    }
    assert!(on_disk(&t, b"ANA-BATCH") && on_disk(&t, b"ANA-KEPT"), "the other account keeps its mail on disk");
    assert!(!std::fs::read_to_string(app.join(super::NAMES)).unwrap().contains("a1"), "no data file is named for it");
    let s = Store::open_packed(&app, &files).unwrap();
    s.set_online_only("a1", true).unwrap();
    assert!(s.load_folder("a1", "INBOX").unwrap().messages.is_empty() && s.load_ops("a1").unwrap().is_empty());
    assert_eq!(s.read_body(&k("a2", 1)).unwrap(), b"Subject: ANA-KEPT\r\n\r\nANA-KEPT body");

    // Turned off: what's held is written out to a data file again.
    fill(&s, "a1", 5, "BACK-ON-DISK");
    s.set_online_only("a1", false).unwrap();
    assert!(!s.is_online_only("a1"));
    assert!(s.data_file("a1").is_some_and(|f| f.exists()));
    assert_eq!(s.read_body(&k("a1", 5)).unwrap(), b"Subject: BACK-ON-DISK\r\n\r\nBACK-ON-DISK body");
    drop(s);
    let s = Store::open_packed(&app, &files).unwrap();
    assert_eq!(s.load_folder("a1", "INBOX").unwrap().messages.len(), 1, "kept across a start");

    // Removing an online-only account: nothing to keep, nothing left.
    s.set_online_only("a1", true).unwrap();
    assert_eq!(s.remove_account("a1").unwrap(), None);
    assert!(!s.is_online_only("a1") && s.load_folder("a1", "INBOX").unwrap().messages.is_empty());
    drop(s);
    assert!(!on_disk(&t, b"BACK-ON-DISK"));
}

/// An account's data file reached from several threads at once, before anything has opened
/// it (its connections starting together): each of them gets it, none is told it's open in
/// another copy of MailCraft.
#[test]
fn threads_opening_a_data_file_together_all_get_it() {
    for round in 0..20 {
        let t = temp(&format!("together-{round}"));
        let s = Store::open_packed(t.join("app"), t.join("MailCraft Files")).unwrap();
        s.save_accounts(&[account("a2", "a2@studio.example")]).unwrap();
        let start = std::sync::Arc::new(std::sync::Barrier::new(8));
        let threads: Vec<_> = (0..8)
            .map(|i| {
                let (s, start) = (s.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    let folder = format!("F{i}");
                    let mut st = s.load_folder("a2", &folder).unwrap_or_default();
                    st.validity = 1;
                    s.save_folder("a2", &folder, &st).map_err(|e| e.to_string())
                })
            })
            .collect();
        for h in threads {
            assert_eq!(h.join().unwrap(), Ok(()), "round {round}");
        }
        drop(s);
    }
}

/// Listing a real data file's mail, timed (counts and timings told, not held to a mark):
/// `MC_DATA` names a copy of a data folder (opening a data file may write to it, so never the
/// original), its data files in "MailCraft Files". Each folder's cached mail is listed once
/// each, and its own files without the mail inside its folders.
#[test]
#[ignore = "needs a copy of a real data folder in MC_DATA"]
fn a_real_data_files_mail_listing_is_timed() {
    let Some(root) = std::env::var_os("MC_DATA").map(std::path::PathBuf::from) else { return };
    let s = Store::open_packed(&root, root.join("MailCraft Files")).unwrap();
    for a in s.load_accounts().unwrap() {
        let (mut folders, mut bodies, mut names) = (0usize, 0usize, 0usize);
        let (mut listing, mut listing_folders) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for f in s.load_folders(&a.id).unwrap() {
            let validity = s.load_folder(&a.id, &f.path).unwrap().validity;
            let t = std::time::Instant::now();
            let mut uids = s.cached_bodies(&a.id, &f.path, validity);
            listing += t.elapsed();
            let dir = s.folder_dir(&a.id, &f.path);
            let t = std::time::Instant::now();
            let listed = s.files.list(&dir);
            listing_folders += t.elapsed();
            let n = uids.len();
            uids.sort_unstable();
            uids.dedup();
            assert_eq!(uids.len(), n, "{}: each cached message once", f.path);
            assert!(listed.iter().all(|(_, p)| p.parent() == Some(dir.as_path())), "{}: only the folder's own files", f.path);
            (bodies, names, folders) = (bodies + n, names + listed.len(), folders + 1);
        }
        eprintln!("{folders} folders: cached_bodies {bodies} in {listing:?}; folder files {names} in {listing_folders:?}");
    }
}

/// A folder's files are listed by key alone: the folders inside it are passed over in one step
/// each, not walked message by message (a mail folder's list beside thousands of messages read
/// them all), and the names come out as they did, cached mail included.
#[test]
fn a_folder_is_listed_without_walking_what_is_inside_it() {
    let t = temp("children");
    let s = packed_store(&t);
    let key = |validity: u32, uid: u32| MessageKey { account: "a1".into(), folder: "INBOX".into(), validity, uid };
    let mut bodies: Vec<(MessageKey, Vec<u8>)> = (1..=2000).map(|uid| (key(7, uid), b"Subject: x\r\n\r\nx".to_vec())).collect();
    bodies.push((key(70, 1), b"Subject: y\r\n\r\ny".to_vec()));
    s.write_bodies(bodies).unwrap();
    let st = crate::FolderState { validity: 7, ..Default::default() };
    s.save_folder("a1", "INBOX", &st).unwrap();
    let dir = s.folder_dir("a1", "INBOX");
    // Names beside the folders that sort before, between and after them.
    for name in ["7.json", "6-x.json", "70.json", "8.json"] {
        s.files.write(&dir.join(name), b"{}").unwrap();
    }
    s.files.write(&dir.join("7").join("deeper").join("1.eml"), b"z").unwrap();

    let mut names: Vec<String> = s
        .files
        .list(&dir)
        .into_iter()
        .map(|(n, p)| {
            assert_eq!(p, dir.join(&n));
            n
        })
        .collect();
    names.sort();
    assert_eq!(names, ["6-x.json", "7.json", "70.json", "8.json", "state.json"]);
    let packs = packs(&s);
    let inside = dir.strip_prefix(t.join("app").join("a1")).unwrap().to_str().unwrap().to_string();
    let (_, looked) = packs.children("a1", &inside).unwrap();
    // The five files, the two folders and the key after the last one: not the 2,002 inside.
    assert!(looked <= 8, "looked at {looked} keys");
    let mut cached = s.cached_bodies("a1", "INBOX", 7);
    cached.sort_unstable();
    assert_eq!(cached, (1..=2000).collect::<Vec<u32>>(), "only the messages, not the folder inside");
    assert_eq!(s.cached_bodies("a1", "INBOX", 70), [1]);
    assert!(s.cached_bodies("a1", "INBOX", 9).is_empty() && s.cached_bodies("a1", "Other", 7).is_empty());
    // The account's own files: its folders aren't walked either.
    let (top, looked) = packs.children("a1", "").unwrap();
    assert!(top.is_empty() && looked <= 3, "{top:?} {looked}");
    // A folder exists when anything is under it, found from the first key.
    assert!(s.files.exists(&dir.join("70")) && s.files.exists(&dir.join("7").join("deeper")));
    assert!(!s.files.exists(&dir.join("9")) && !s.files.exists(&dir.join("7").join("de")));
    drop(s);
}
