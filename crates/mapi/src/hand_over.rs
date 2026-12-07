//! A message handed over to MailCraft: its files copied to a folder MailCraft clears, and MailCraft
//! started with them (`mailcraft.exe --attach mailto:… FILE…`, `apps/mailcraft/src/startup/args.rs`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::Answer;
use crate::message::{File, Message};

/// MailCraft's key among the computer's mail apps. The user's own is looked at before the
/// computer's, as Windows does to find this DLL.
const CLIENT: &str = r"Software\Clients\Mail\MailCraft";
/// Its value with MailCraft's program file.
const PROGRAM: &str = "Program";
/// The folder the files go in, in the user's temporary folder: one of those MailCraft clears as it
/// closes and starts (`scratch_dir("send")`, `SCRATCH` in the store).
const FOLDER: &str = "mailcraft-send";
/// Longest command line: Windows takes 32,767 letters, some kept for the quotes.
const MAX_LINE: usize = 31_000;
/// Longest name a copy is given.
const MAX_NAME: usize = 120;

/// Start MailCraft on a new message like `m`.
pub(crate) fn send(m: &Message) -> Result<(), Answer> {
    let program = program().ok_or(Answer::Failure)?;
    let link = link(m);
    if link.len() > MAX_LINE {
        return Err(Answer::TextTooLarge);
    }
    let folder = std::env::temp_dir().join(FOLDER);
    let files = copy(&m.files, &folder)?;
    let length = files.iter().fold(link.len(), |n, f| n.saturating_add(f.as_os_str().len()).saturating_add(3));
    let started = if length > MAX_LINE {
        Err(Answer::TextTooLarge)
    } else {
        let mut c = Command::new(&program);
        c.arg("--attach").arg(&link).args(&files).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // Not the program's folder, which MailCraft would hold for as long as it runs.
        if let Some(own) = program.parent() {
            c.current_dir(own);
        }
        c.spawn().map(drop).map_err(|_| Answer::Failure)
    };
    if started.is_err() {
        remove(&files);
    }
    started
}

/// MailCraft's program file, as the installer registered it.
fn program() -> Option<PathBuf> {
    [windows_registry::CURRENT_USER, windows_registry::LOCAL_MACHINE]
        .into_iter()
        .filter_map(|root| root.open(CLIENT).and_then(|k| k.get_string(PROGRAM)).ok())
        .map(PathBuf::from)
        .find(|p| p.is_absolute() && p.is_file())
}

/// Who the message is to, its subject and its text, as a `mailto:` link (RFC 6068).
fn link(m: &Message) -> String {
    let [to, cc, bcc] = m.people.each_ref().map(|p| p.iter().map(|who| encode(who)).collect::<Vec<_>>().join(","));
    let mut link = format!("mailto:{to}");
    let mut mark = '?';
    for (field, value) in [("cc", cc), ("bcc", bcc), ("subject", encode(&m.subject)), ("body", encode(&m.text))] {
        if !value.is_empty() {
            let _ = write!(link, "{mark}{field}={value}");
            mark = '&';
        }
    }
    link
}

/// Percent-encoded, all but letters, digits and what an address is mostly made of.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// The files copied into `folder`, each in a folder of its own under the name the program calls
/// it: the program deletes its own once this is done. None is left when one can't be copied.
fn copy(files: &[File], folder: &Path) -> Result<Vec<PathBuf>, Answer> {
    let mut copies = Vec::new();
    for f in files {
        match copy_one(f, folder) {
            Ok(to) => copies.push(to),
            Err(e) => {
                remove(&copies);
                return Err(e);
            }
        }
    }
    Ok(copies)
}

fn copy_one(f: &File, folder: &Path) -> Result<PathBuf, Answer> {
    if !f.path.is_file() {
        return Err(Answer::FileNotFound);
    }
    let mut from = std::fs::File::open(&f.path).map_err(|_| Answer::FileOpenFailure)?;
    let own = own_folder(folder).ok_or(Answer::Failure)?;
    let to = own.join(name(f));
    // Written afresh, not copied with its date: MailCraft clears the folder by how old a file is,
    // and a document last saved yesterday would go before it was attached.
    let copied = std::fs::File::create_new(&to).and_then(|mut t| std::io::copy(&mut from, &mut t));
    if copied.is_err() {
        remove(&[to]);
        return Err(Answer::Failure);
    }
    Ok(to)
}

/// A new folder in `folder`, no other copy's.
fn own_folder(folder: &Path) -> Option<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    std::fs::create_dir_all(folder).ok()?;
    (0..1000).find_map(|_| {
        let own = folder.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&own).is_ok().then_some(own)
    })
}

/// These copies taken away, with their folders.
fn remove(copies: &[PathBuf]) {
    for c in copies {
        let _ = std::fs::remove_file(c);
        if let Some(own) = c.parent() {
            let _ = std::fs::remove_dir(own);
        }
    }
}

/// What a copy is called: as the program calls the file, else as it's called where it is, made a
/// name Windows takes (never a path, or a device such as `CON`).
fn name(f: &File) -> String {
    let given = f.name.rsplit(['\\', '/']).next().unwrap_or_default();
    let own = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    [given, &own].into_iter().map(clean).find(|n| !n.is_empty()).unwrap_or_else(|| "file".into())
}

fn clean(name: &str) -> String {
    let letters: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let whole = letters.trim().trim_end_matches(['.', ' ']);
    let (stem, ending) = match whole.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.chars().count() <= 16 => (s, format!(".{e}")),
        _ => (whole, String::new()),
    };
    let stem: String = stem.chars().take(MAX_NAME.saturating_sub(ending.chars().count())).collect();
    let device = stem.split('.').next().unwrap_or_default().trim().to_ascii_uppercase();
    let numbered = |d: &str| d.len() == 4 && (d.starts_with("COM") || d.starts_with("LPT")) && d.ends_with(|c: char| c.is_ascii_digit());
    let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&device.as_str()) || numbered(&device);
    format!("{}{stem}{ending}", if reserved { "_" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &Path, name: &str) -> File {
        File { path: path.to_path_buf(), name: name.into() }
    }

    #[test]
    fn the_link_says_who_what_and_why() {
        let m = Message {
            people: [vec!["zoe@studio.example".into(), "Sam O".into()], vec!["a+b@x.example".into()], Vec::new()],
            subject: "50% & more?".into(),
            text: "Hi\r\n中".into(),
            files: Vec::new(),
        };
        assert_eq!(link(&m), "mailto:zoe@studio.example,Sam%20O?cc=a%2Bb@x.example&subject=50%25%20%26%20more%3F&body=Hi%0D%0A%E4%B8%AD");
        assert_eq!(link(&Message::default()), "mailto:");
    }

    #[test]
    fn a_copy_has_the_name_the_program_gives_it() {
        let temp = Path::new(r"C:\Temp\~WRD0001.docx.docx");
        for (given, named) in [
            ("Letter.docx", "Letter.docx"),
            ("", "~WRD0001.docx.docx"),
            (r"C:\Users\me\Letter.docx", "Letter.docx"),
            (r"..\..\evil.exe", "evil.exe"),
            ("..", "~WRD0001.docx.docx"),
            ("a:b*c?.txt", "a_b_c_.txt"),
            ("CON.txt", "_CON.txt"),
            ("com1", "_com1"),
            ("报告.xlsx. ", "报告.xlsx"),
        ] {
            assert_eq!(name(&file(temp, given)), named, "{given:?}");
        }
        let long = name(&file(temp, &format!("{}.xlsx", "é".repeat(500))));
        assert!(long.ends_with(".xlsx") && long.chars().count() == MAX_NAME, "{long}");
    }

    /// The copies have the files' bytes and a date of now, files of one name don't meet, and none
    /// is left when one of them can't be copied.
    #[test]
    fn files_are_copied_before_the_program_deletes_them() {
        let dir = std::env::temp_dir().join(format!("mailcraft-mapi-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (doc, folder) = (dir.join("doc.tmp"), dir.join("send"));
        std::fs::write(&doc, "budget").unwrap();
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(90 * 24 * 60 * 60);
        std::fs::File::options().write(true).open(&doc).unwrap().set_modified(long_ago).unwrap();
        let copies = copy(&[file(&doc, "Budget.xlsx"), file(&doc, "Budget.xlsx")], &folder).unwrap();
        std::fs::remove_file(&doc).unwrap();
        for c in &copies {
            assert!(c.ends_with("Budget.xlsx") && std::fs::read(c).unwrap() == b"budget");
            assert!(std::fs::metadata(c).unwrap().modified().unwrap().elapsed().unwrap_or_default().as_secs() < 60);
        }
        assert_ne!(copies[0], copies[1]);
        remove(&copies);
        std::fs::write(&doc, "budget").unwrap();
        assert_eq!(copy(&[file(&doc, ""), file(&dir.join("gone.txt"), "")], &folder), Err(Answer::FileNotFound));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "nothing left");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
