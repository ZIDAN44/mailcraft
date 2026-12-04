//! An offline copy Outlook made (`.ost`, 4 KiB pages), or any data file, read through: every
//! folder, message, recipient and attachment. Outlook makes one for an IMAP account (the
//! mailcraft-issues skill's local Dovecot, with mail of every kind in it); run by hand:
//! `MAILCRAFT_REAL_OST=<file.ost> cargo test -p mailcraft-pst --test real_ost -- --ignored --nocapture`.

use std::rc::Rc;

use mailcraft_pst::{AttachmentData, Format, Message, PropertyValue, PstFile, PstFolder, PstStore};

#[derive(Default, Debug)]
struct Seen {
    folders: usize,
    messages: usize,
    subjects: usize,
    bodies: usize,
    recipients: usize,
    recipient_names: usize,
    attachments: usize,
    attachment_bytes: usize,
    errors: Vec<String>,
}

const PR_SUBJECT: u16 = 0x0037;
const PR_BODY: u16 = 0x1000;
const PR_DISPLAY_NAME: u16 = 0x3001;

fn message(store: &Rc<PstStore>, nid: u32, seen: &mut Seen) {
    let m = match Message::read(store.clone(), nid) {
        Ok(m) => m,
        Err(e) => return seen.errors.push(format!("message {nid:#x}: {e}")),
    };
    seen.messages += 1;
    seen.subjects += usize::from(m.properties().get(PR_SUBJECT).is_some());
    seen.bodies += usize::from(m.properties().get(PR_BODY).is_some());
    if let Some(table) = m.recipient_table() {
        let name = table.columns().iter().position(|c| c.prop_id() == PR_DISPLAY_NAME);
        for row in table.rows_matrix() {
            seen.recipients += 1;
            if let Some(i) = name {
                seen.recipient_names += usize::from(matches!(table.value(row, i), Some(PropertyValue::String8(_) | PropertyValue::Unicode(_))));
            }
        }
    }
    if let Some(table) = m.attachment_table() {
        for row in table.rows_matrix() {
            match mailcraft_pst::Attachment::read(m.clone(), row.id()) {
                Ok(a) => {
                    seen.attachments += 1;
                    if let Some(AttachmentData::Binary(b)) = a.data() {
                        seen.attachment_bytes += b.buffer().len();
                    }
                }
                Err(e) => seen.errors.push(format!("attachment {:#x} of {nid:#x}: {e}", row.id())),
            }
        }
    }
}

fn folder(store: &Rc<PstStore>, f: &Rc<PstFolder>, depth: usize, seen: &mut Seen) {
    seen.folders += 1;
    let name = f.properties().display_name().unwrap_or_default();
    let mut here = 0;
    match f.read_contents_table() {
        Ok(Some(t)) => {
            for row in t.rows_matrix() {
                here += 1;
                message(store, row.id(), seen);
            }
        }
        Ok(None) => {}
        Err(e) => seen.errors.push(format!("contents of {name}: {e}")),
    }
    println!("{}{name}: {here}", "  ".repeat(depth));
    match f.read_hierarchy_table() {
        Ok(Some(t)) => {
            for row in t.rows_matrix() {
                match store.open_folder(row.id()) {
                    Ok(sub) => folder(store, &sub, depth + 1, seen),
                    Err(e) => seen.errors.push(format!("folder {:#x}: {e}", row.id())),
                }
            }
        }
        Ok(None) => {}
        Err(e) => seen.errors.push(format!("hierarchy of {name}: {e}")),
    }
}

#[test]
#[ignore = "needs an offline copy Outlook made: MAILCRAFT_REAL_OST"]
fn real_ost_reads_through() {
    let Some(path) = std::env::var_os("MAILCRAFT_REAL_OST") else { return };
    let pst = Rc::new(PstFile::open(&path).unwrap());
    println!("format {:?}", pst.format());
    let store = PstStore::read(pst.clone()).unwrap();
    store.named_property_map().unwrap();
    let root = store.open_folder(store.ipm_subtree().unwrap()).unwrap();
    let mut seen = Seen::default();
    folder(&store, &root, 0, &mut seen);
    println!("{seen:#?}");
    assert!(matches!(pst.format(), Format::Unicode4k | Format::Unicode));
    assert!(seen.errors.is_empty(), "{:#?}", seen.errors);
    assert_eq!((seen.subjects, seen.recipient_names), (seen.messages, seen.recipients));
}
