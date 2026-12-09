//! The message a program asks to have sent (`MapiMessage`, `MAPI.h`): who it's to, its subject,
//! its text and its files.
//!
//! Its fields are addresses and 32-bit numbers, each at an address's width from the last, so one
//! count of fields does for 32- and 64-bit programs. Files and recipients are lists of such
//! records, whose numbers come first, packed together.

use std::path::PathBuf;

use crate::Answer;
use crate::memory::{self, Text};

/// As wide as an address in this program.
const WIDE: usize = size_of::<usize>();
/// Most files taken, as many as MailCraft attaches from one start (`MAX_ATTACHED`, `args.rs`).
const MAX_FILES: usize = 100;
/// Most recipients taken.
const MAX_PEOPLE: usize = 1000;
/// Longest text read, in bytes; a longer one wouldn't fit MailCraft's command line either.
const MAX_TEXT: usize = 1 << 17;

/// A message to write in MailCraft.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Message {
    /// The addresses (or the names, where a program gives no address) by `to`, `cc` and `bcc`.
    pub(crate) people: [Vec<String>; 3],
    pub(crate) subject: String,
    pub(crate) text: String,
    pub(crate) files: Vec<File>,
}

/// A file to attach.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct File {
    /// Where it is: often a temporary file of the program's, gone once the call returns.
    pub(crate) path: PathBuf,
    /// What the program calls it (Word's `Letter.docx` is at `~WRD0001.docx.docx`); may be empty.
    pub(crate) name: String,
}

/// The message at `at`.
pub(crate) fn read(at: usize, kind: Text) -> Result<Message, Answer> {
    // Field by field: reserved, subject, text, type, date, conversation, flags, originator,
    // how many recipients, where they are, how many files, where they are.
    let field = |i: usize| at.checked_add(i.saturating_mul(WIDE)).ok_or(Answer::Failure);
    let count = |i: usize| memory::number(field(i)?).map(|n| usize::try_from(n).unwrap_or(usize::MAX)).ok_or(Answer::Failure);
    let address = |i: usize| memory::address(field(i)?).ok_or(Answer::Failure);

    let mut m = Message { subject: words(address(1)?, kind)?, text: words(address(2)?, kind)?, ..Message::default() };
    let (people, files) = (count(8)?, count(10)?);
    if people > MAX_PEOPLE {
        return Err(Answer::TooManyRecipients);
    }
    if files > MAX_FILES {
        return Err(Answer::TooManyFiles);
    }
    // A recipient: reserved, its kind, its name, its address, an id's length and the id.
    let list = if people > 0 { address(9)? } else { 0 };
    for i in 0..people {
        let record = Record::nth(list, i, 2, 4)?;
        // To, Cc or Bcc, the top bit left out (a message sent again has it); 0 is the sender.
        let class = memory::number(record.at.saturating_add(4)).ok_or(Answer::Failure)? & 0xF;
        let who = person(&words(record.address(1)?, kind)?, &words(record.address(0)?, kind)?);
        let place = usize::try_from(class).ok().and_then(|c| c.checked_sub(1)).and_then(|c| m.people.get_mut(c));
        if let (Some(list), false) = (place, who.is_empty()) {
            list.push(who);
        }
    }
    // A file: reserved, flags, its place in the text, its path, its name and its type.
    let list = if files > 0 { address(11)? } else { 0 };
    for i in 0..files {
        let record = Record::nth(list, i, 3, 3)?;
        let path = PathBuf::from(words(record.address(0)?, kind)?);
        // A path that isn't whole would be looked for in whatever folder the program is in.
        if !path.is_absolute() {
            return Err(Answer::FileNotFound);
        }
        m.files.push(File { path, name: words(record.address(1)?, kind)? });
    }
    Ok(m)
}

/// The text at `at`, empty where the program gives none.
fn words(at: usize, kind: Text) -> Result<String, Answer> {
    if at == 0 { Ok(String::new()) } else { memory::text(at, kind, MAX_TEXT).ok_or(Answer::Failure) }
}

/// One of a list's records: some 32-bit numbers, then (from the next address's width) the
/// addresses.
struct Record {
    at: usize,
    addresses: usize,
}

impl Record {
    /// The `i`th of the list at `list`, each with `numbers` numbers and `wide` fields after them.
    fn nth(list: usize, i: usize, numbers: usize, wide: usize) -> Result<Record, Answer> {
        let addresses = numbers.saturating_mul(4).next_multiple_of(WIDE);
        let size = addresses.saturating_add(wide.saturating_mul(WIDE));
        let at = list.checked_add(i.saturating_mul(size)).filter(|_| list != 0).ok_or(Answer::Failure)?;
        Ok(Record { at, addresses: at.saturating_add(addresses) })
    }

    /// Its `i`th address.
    fn address(&self, i: usize) -> Result<usize, Answer> {
        memory::address(self.addresses.saturating_add(i.saturating_mul(WIDE))).ok_or(Answer::Failure)
    }
}

/// Who a recipient is, as MailCraft's To takes one: the address without its kind (`SMTP:`), or the
/// name where there's no address. A comma would make two of one.
fn person(address: &str, name: &str) -> String {
    let who = if address.trim().is_empty() { name } else { address }.trim();
    let kind = ["smtp:", "mailto:"].into_iter().find(|k| who.get(..k.len()).is_some_and(|s| s.eq_ignore_ascii_case(k)));
    let who = kind.and_then(|k| who.get(k.len()..)).unwrap_or(who);
    who.replace([',', ';'], " ").trim().to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A program's message in its memory, kept for as long as this is.
    #[derive(Default)]
    pub(crate) struct Program {
        texts: Vec<Vec<u16>>,
        lists: Vec<Vec<usize>>,
    }

    impl Program {
        fn text(&mut self, s: &str) -> usize {
            self.texts.push(s.encode_utf16().chain([0]).collect());
            self.texts.last().map_or(0, |t| t.as_ptr().expose_provenance())
        }

        fn list(&mut self, fields: Vec<usize>) -> usize {
            self.lists.push(fields);
            self.lists.last().map_or(0, |l| l.as_ptr().expose_provenance())
        }

        /// Numbers packed as a record's first fields are, in address-wide pieces.
        fn packed(numbers: &[u32]) -> Vec<usize> {
            let mut bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_ne_bytes()).collect();
            bytes.resize(bytes.len().next_multiple_of(WIDE), 0);
            bytes.as_chunks::<WIDE>().0.iter().map(|c| usize::from_ne_bytes(*c)).collect()
        }

        /// A message with `people` (kind, name, address) and `files` (path, name): where it is.
        pub(crate) fn message(&mut self, subject: &str, text: &str, people: &[(u32, &str, &str)], files: &[(&str, &str)]) -> usize {
            let mut who = Vec::new();
            for (class, name, address) in people {
                who.extend(Self::packed(&[0, *class]));
                who.extend([self.text(name), if address.is_empty() { 0 } else { self.text(address) }, 0, 0]);
            }
            let mut what = Vec::new();
            for (path, name) in files {
                what.extend(Self::packed(&[0, 0, u32::MAX]));
                what.extend([self.text(path), if name.is_empty() { 0 } else { self.text(name) }, 0]);
            }
            let (who, what) = (self.list(who), self.list(what));
            let (subject, text) = (self.text(subject), self.text(text));
            self.list(vec![0, subject, text, 0, 0, 0, 0, 0, people.len(), who, files.len(), what])
        }

        /// A message of these fields, as they are.
        pub(crate) fn raw(&mut self, fields: [usize; 12]) -> usize {
            self.list(fields.to_vec())
        }
    }

    #[test]
    fn a_programs_message_is_read_whole() {
        let mut p = Program::default();
        let people =
            [(0, "Me", "SMTP:me@studio.example"), (1, "Park, Zoe", "SMTP:zoe@studio.example"), (2, "sam@studio.example", ""), (3, "Riley, Chen", "")];
        let at = p.message("Budget 中文", "Here it is.\r\nZoe", &people, &[(r"C:\Temp\~WRD0001.docx.docx", "Letter.docx"), (r"C:\b.pdf", "")]);
        let m = read(at, Text::Utf16).unwrap();
        assert_eq!((m.subject.as_str(), m.text.as_str()), ("Budget 中文", "Here it is.\r\nZoe"));
        assert_eq!(m.people, [vec!["zoe@studio.example".to_string()], vec!["sam@studio.example".into()], vec!["Riley  Chen".into()]]);
        let files: Vec<(String, &str)> = m.files.iter().map(|f| (f.path.display().to_string(), f.name.as_str())).collect();
        assert_eq!(files, [(r"C:\Temp\~WRD0001.docx.docx".to_string(), "Letter.docx"), (r"C:\b.pdf".into(), "")]);
        assert_eq!(read(p.raw([0; 12]), Text::CodePage), Ok(Message::default()), "an empty one: a new message");
    }

    #[test]
    fn a_message_that_isnt_one_is_refused() {
        let mut p = Program::default();
        let relative = p.message("", "", &[], &[("budget.xlsx", "")]);
        assert_eq!(read(relative, Text::Utf16), Err(Answer::FileNotFound));
        for (fields, says) in [
            ([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 101, 8], Answer::TooManyFiles),
            ([0, 0, 0, 0, 0, 0, 0, 0, 1001, 8, 0, 0], Answer::TooManyRecipients),
            ([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0], Answer::Failure),
            ([0, 0, 0, 0, 0, 0, 0, 0, 2, usize::MAX - 8, 0, 0], Answer::Failure),
            ([0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], Answer::Failure),
        ] {
            assert_eq!(read(p.raw(fields), Text::Utf16), Err(says), "{fields:?}");
        }
        for at in [0, 8, usize::MAX, usize::MAX - 64] {
            assert_eq!(read(at, Text::CodePage), Err(Answer::Failure), "{at:#x}");
        }
    }
}
