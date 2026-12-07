//! What MailCraft is started with besides its options: `mailto:` links and mail files.
//!
//! Chosen as the system's mail app, MailCraft is started with the link clicked
//! (`mailcraft.exe "mailto:…"` on Windows, `mailcraft mailto:…` from the desktop entry's `%U` on
//! Linux and the BSDs); opened with it, with the file's path, or on Linux a `file://` link to it.
//! The first MailCraft opens them once its window is up; a later launch hands them to the one
//! running (`single_instance.rs`), with each path made absolute, since that one doesn't share
//! this launch's working folder. On macOS, files come as Apple events instead (`apple_events.rs`).
//!
//! Files to send come after `--attach` (issue #96): Windows' Send to › MailCraft, the file
//! managers' Send with MailCraft (`packaging/linux/`), and on macOS any other file dropped on the
//! Dock icon. They make a new message with them attached, as files dropped on the window do.
//! Nothing else attaches a file: never a `mailto:` link, which a web page can start MailCraft
//! with, and never what follows `--open`, which comes from a link or a file the system opened.

use std::path::Path;

/// What a launch gives the window: links and files to open, and files to attach, each group to a
/// new message of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handed {
    /// `mailto:` links and mail files ([`handed`]).
    pub open: Vec<String>,
    /// Files to send ([`attaching`]), a group from each launch.
    pub attach: Vec<Vec<String>>,
}

impl Handed {
    /// Links and files to open, and one launch's files to send (a new message, when there are
    /// any).
    pub fn new(open: Vec<String>, attach: Vec<String>) -> Handed {
        Handed { open, attach: if attach.is_empty() { Vec::new() } else { vec![attach] } }
    }

    /// Links and files to open, nothing to attach.
    #[cfg(test)]
    pub fn opening(open: Vec<String>) -> Handed {
        Handed::new(open, Vec::new())
    }

    /// Nothing to open or attach.
    pub fn is_empty(&self) -> bool {
        self.open.is_empty() && self.attach.is_empty()
    }

    /// Files the Finder sent (opened with MailCraft, or dropped on its Dock icon): message,
    /// calendar and contact files are opened as ever, any others attached to one new message.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn from_finder(files: Vec<String>) -> Handed {
        let (open, attach): (Vec<String>, Vec<String>) = files.into_iter().partition(|f| mailcraft_engine::cmd::is_mail_file(f));
        Handed::new(open, attach.into_iter().take(MAX_ATTACHED).collect())
    }

    /// Give the window what was handed over: links and files opened, files attached.
    pub fn give(self, app: &mut mailcraft_ui_egui::MailApp) {
        for what in &self.open {
            app.open_handed(what);
        }
        for files in &self.attach {
            app.attach_handed(files);
        }
    }
}

/// What `--help` prints.
pub const USAGE: &str = "MailCraft: mail, calendar, contacts and notes.

Usage: mailcraft [options] [mailto:LINK | FILE]…
       mailcraft [options] --attach [mailto:LINK] FILE…

  --sample          open the sample mailbox (its own data, nothing of yours)
  --data DIR        keep everything in DIR instead of the usual folders
  --light, --dark   start in the light or dark theme
  --cmd ID[=JSON]   run a command once the window opens (repeatable), e.g.
                    --cmd 'list.open={\"key\":\"sample:1:1:INBOX\"}' --cmd mail.reply
  --open LINK|FILE  open that and take nothing after it for an option (how the
                    system starts MailCraft for a link or a file)
  --attach FILE…    a new message (the mailto: link's, if one comes first) with
                    these files attached; everything after it is a file (how
                    Send to › MailCraft starts it)
  --log             also write the log to the terminal
  --version, -V     print the version
  --help, -h        print this

A mailto: link starts a new message; a .eml or .msg file is shown, and a .ics or .vcf
file's events or people are added. If MailCraft is running, they open there.

A portable copy keeps its data beside the app when portable.txt is there.
The command-line client is mailcraft-cli (mailcraft-cli --help).";

/// `--version`: the version, plus the commit and date of release builds (packaging/common.sh).
pub fn version_line() -> String {
    mailcraft_engine::version_line("mailcraft")
}

/// Started by the system for a link or a file: `--open` first, as the Windows installer
/// registers MailCraft (`mailcraft.exe --open "%1"`). What follows is what to open and nothing
/// else: the options, emptied, and those links and files. Windows puts the link into that line
/// as it is, so one with a `"` in it (from a program that doesn't escape what it hands over)
/// ends the argument, and the rest of the link read as MailCraft's own options: `--cmd` ran
/// commands as its window opened, `--data` pointed it at another folder.
pub fn opened(args: Vec<String>) -> (Vec<String>, Option<Vec<String>>) {
    if args.first().is_none_or(|a| a != "--open") {
        return (args, None);
    }
    // One thing: the link, or the file (its path whole again, when it came apart at spaces).
    // Nothing more is opened for what came after a link: a path there was looked for (on
    // another computer, when it named one) and opened (a calendar file's events taken in).
    let given: Vec<String> = args.into_iter().skip(1).take(MAX_HANDED * 8).collect();
    let what = match given.first() {
        Some(link) if scheme(link).is_some() => link.clone(),
        _ => given.join(" "),
    };
    (Vec::new(), Some(one(&what).into_iter().collect()))
}

/// Files to send: the options before `--attach`, and the files after it, each a path made absolute
/// (or a `file:` link's), in order. Nothing after it is an option: a file there named like one
/// (`--data`) is a file. Links of any other kind (`mailto:`, `https:`) and empty ones are left
/// out, but for a `mailto:` link right after `--attach`: the message the files go with (issue #409:
/// Word and Excel send so, `crates/mapi`), kept first. Whether each is a file is for the window
/// to find ([`MailApp::attach_handed`]).
///
/// [`MailApp::attach_handed`]: mailcraft_ui_egui::MailApp::attach_handed
pub fn attaching(mut args: Vec<String>) -> (Vec<String>, Vec<String>) {
    let Some(at) = args.iter().position(|a| a == "--attach") else {
        return (args, Vec::new());
    };
    let mut files: Vec<String> = args.split_off(at).into_iter().skip(1).take(MAX_ATTACHED * 8).collect();
    let message = files.first().filter(|f| mailcraft_engine::model::mailto::is_mailto(f)).and_then(|f| one(f));
    if message.is_some() {
        files.remove(0);
    }
    let files = rejoin_split_paths(files, |p| Path::new(p).is_file());
    (args, message.into_iter().chain(files.iter().filter_map(|f| local_path(f)).take(MAX_ATTACHED)).collect())
}

/// Options followed by a value of their own.
const WITH_VALUE: [&str; 2] = ["--data", "--cmd"];
/// Most links and files taken from one launch.
const MAX_HANDED: usize = 64;
/// Most files attached from one launch (as many as one drop on the window attaches).
pub const MAX_ATTACHED: usize = 100;

/// The links and files among `args` (everything that isn't an option or an option's value), in
/// order: links as they are, paths absolute. Junk is kept for the window to say it can't open.
pub fn handed(args: &[String]) -> Vec<String> {
    handed_with(args, |p| Path::new(p).is_file())
}

/// [`handed`], with `exists` telling whether a path names a file.
fn handed_with(args: &[String], exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut given = Vec::new();
    let mut skip = false;
    for a in args {
        if std::mem::take(&mut skip) {
            continue;
        }
        if a.starts_with('-') {
            // `--data DIR`, `--cmd ID`; also `-psn_…` (old macOS) and any other option.
            skip = WITH_VALUE.contains(&a.as_str());
            continue;
        }
        // Enough for the most taken split at many spaces; each is looked for on disk.
        if given.len() >= MAX_HANDED * 8 {
            break;
        }
        given.push(a.clone());
    }
    rejoin_split_paths(given, exists).iter().filter_map(|a| one(a)).take(MAX_HANDED).collect()
}

/// Some programs start the mail app with a file's path unquoted (`mailcraft.exe D:\Mail\Order
/// 42.eml`), so a path with spaces arrives as several arguments. When one names no file but it and
/// the ones after it, joined with a space, do, they're joined again (the longest such run, at
/// most 32 arguments); anything else is kept as given (as PdfCraft's launch). Runs of several
/// spaces can't be told apart: the split lost them.
fn rejoin_split_paths(args: Vec<String>, exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut i = 0;
    while let Some(first) = args.get(i) {
        if exists(first) {
            out.push(first.clone());
            i += 1;
            continue;
        }
        let end = (i + 2..=args.len().min(i + 32)).rev().find(|&j| args.get(i..j).is_some_and(|run| exists(&run.join(" "))));
        match end.and_then(|j| Some((j, args.get(i..j)?.join(" ")))) {
            Some((j, joined)) => {
                out.push(joined);
                i = j;
            }
            None => {
                out.push(first.clone());
                i += 1;
            }
        }
    }
    out
}

/// One argument as handed on: a `mailto:` or `mailcraft:` link as it is; a `file:` link or a path
/// as an absolute path; nothing for an empty one or a link MailCraft doesn't open (another
/// scheme, a `file:` link to another computer).
fn one(arg: &str) -> Option<String> {
    let arg = arg.trim();
    if arg.is_empty() || arg == "/?" {
        return None;
    }
    // A notification's link (issue #273): as it is, for the window to read.
    if mailcraft_engine::model::app_link::is_app_link(arg) {
        return (arg.len() <= mailcraft_engine::model::app_link::MAX_LINK).then(|| arg.to_string());
    }
    if mailcraft_engine::model::mailto::is_mailto(arg) {
        let mut end = arg.len().min(mailcraft_engine::model::mailto::MAX_LINK);
        while !arg.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        return arg.get(..end).map(str::to_string);
    }
    local_path(arg)
}

/// A path or a `file:` link to one on this computer, as an absolute path; nothing for an empty
/// one or a link of another kind.
fn local_path(arg: &str) -> Option<String> {
    let arg = arg.trim();
    if arg.is_empty() {
        return None;
    }
    let path = match scheme(arg) {
        Some(s) if s.eq_ignore_ascii_case("file") => from_file_link(arg)?,
        Some(_) => return None,
        None => arg.to_string(),
    };
    Some(std::path::absolute(Path::new(&path)).map_or(path, |p| p.to_string_lossy().into_owned()))
}

/// A link's scheme (`https` in `https://…`): letters, then digits, `+`, `-` or `.`, before a `:`.
/// A Windows drive (`C:\…`) has a one-letter one and is a path.
fn scheme(arg: &str) -> Option<&str> {
    let name = arg.get(..arg.find(':')?)?;
    let starts_with_letter = name.bytes().next().is_some_and(|b| b.is_ascii_alphabetic());
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"+-.".contains(&b);
    let is_drive_letter = name.len() == 1;
    (starts_with_letter && !is_drive_letter && name.bytes().all(allowed)).then_some(name)
}

/// The path of a `file:` link on this computer (`file:///home/zoe/a%20b.eml`,
/// `file://localhost/…`, `file:///C:/…`), or `None` for one to another computer. Pictures in
/// copied HTML are found with it too (`desktop::office_file`).
pub(crate) fn from_file_link(link: &str) -> Option<String> {
    let rest = link.get(5..)?;
    let path = match rest.strip_prefix("//") {
        Some(r) => {
            let (host, path) = r.find('/').map_or((r, ""), |i| (r.get(..i).unwrap_or(""), r.get(i..).unwrap_or("")));
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return None;
            }
            path
        }
        None => rest,
    };
    let path = mailcraft_engine::model::mailto::percent_decode(path.split(['?', '#']).next().unwrap_or(""));
    // `/C:/Users/…` is `C:/Users/…` on Windows.
    let windows_drive = path.get(1..3).is_some_and(|d| d.ends_with(':') && d.starts_with(|c: char| c.is_ascii_alphabetic()));
    let path = if cfg!(windows) && windows_drive { path.get(1..).unwrap_or_default().to_string() } else { path };
    (!path.is_empty()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(args: &[&str]) -> Vec<String> {
        handed(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    /// Options and their values aren't handed over; links and files are, in order.
    #[test]
    fn options_are_left_and_links_and_files_taken() {
        assert!(h(&["--sample", "--light", "--log"]).is_empty());
        assert!(h(&["--data", "D:/Mail", "--cmd", "mail.new", "-psn_0_12345"]).is_empty(), "values of options aren't files");
        let got = h(&["--sample", "mailto:ana@x.example?subject=Hi", "--cmd", "ui.about", "MAILTO:bo@x.example"]);
        assert_eq!(got, ["mailto:ana@x.example?subject=Hi", "MAILTO:bo@x.example"]);
        assert!(h(&["", "  ", "/?", "https://x.example/a.eml", "javascript:alert(1)", "ms-outlook:x"]).is_empty(), "nothing to open");
        assert_eq!(h(&["--data"]), Vec::<String>::new(), "a missing value is fine");
        let many: Vec<String> = (0..200).map(|i| format!("mailto:{i}@x.example")).collect();
        assert_eq!(handed(&many).len(), MAX_HANDED);
    }

    /// Found in review: started by the system for a link (`--open`), nothing after it is an
    /// option. A link with a `"` in it, put into the command line as it is, ended its argument
    /// there, and what followed ran as `--cmd` or moved the data with `--data`.
    #[test]
    fn what_follows_open_is_never_an_option() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // As Windows splits `mailcraft.exe --open "mailto:a@x.example" --cmd "mail.new" --data "\\\\host\\share"`.
        let (options, handed) = opened(args(&["--open", "mailto:a@x.example", "--cmd", "mail.new", "--data", r"\\host\share", "--sample"]));
        assert!(options.is_empty(), "no option is left to act on");
        assert_eq!(handed.unwrap(), ["mailto:a@x.example"], "the link and nothing after it");
        // A file's path that came apart at its spaces is one path; one after a link isn't opened.
        // (A path the system takes as whole: one that isn't is read from the folder MailCraft
        // started in.)
        let whole = if cfg!(windows) { r"D:\Mail\Order" } else { "/home/zoe/Order" };
        let (_, handed) = opened(args(&["--open", whole, "42.eml"]));
        assert_eq!(handed.unwrap(), [format!("{whole} 42.eml")]);
        let (_, handed) = opened(args(&["--open", "mailto:a@x.example", r"\\host\share\x.ics"]));
        assert_eq!(handed.unwrap(), ["mailto:a@x.example"]);
        // Just the link, or the file.
        assert_eq!(opened(args(&["--open", "mailto:a@x.example?subject=Hi"])).1.unwrap(), ["mailto:a@x.example?subject=Hi"]);
        assert_eq!(opened(args(&["--open"])), (Vec::new(), Some(Vec::new())));
        // A notification's link, clicked in the notification centre (issue #273); one too long
        // to be a notification's, nothing.
        let link = "mailcraft:show?key=sample%3A1%3A1%3AINBOX";
        assert_eq!(opened(args(&["--open", link])).1.unwrap(), [link]);
        let long = format!("mailcraft:show?key={}", "a".repeat(mailcraft_engine::model::app_link::MAX_LINK));
        assert!(opened(args(&["--open", &long])).1.unwrap().is_empty());
        // Not first: an option like any other, and the rest are read as ever.
        let given = args(&["--sample", "--open", "mailto:a@x.example", "--cmd", "ui.about"]);
        assert_eq!(opened(given.clone()), (given.clone(), None));
        assert_eq!(handed_with(&given, |_| false), ["mailto:a@x.example"]);
    }

    /// Issue #96: what follows `--attach` is files to send, never options; links of any kind but
    /// `file:` aren't taken. The options before it are read as ever, and nothing after it is
    /// opened.
    #[test]
    fn files_after_attach_are_sent() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let here = std::env::current_dir().unwrap();
        let abs = |p: &str| here.join(p).to_string_lossy().to_string();
        let (options, files) =
            attaching(args(&["--sample", "--attach", "report.pdf", "--data", "mailto:a@x.example", "https://x.example/a", " ", "photo.jpg"]));
        assert_eq!(options, args(&["--sample"]), "the options before it");
        assert_eq!(files, [abs("report.pdf"), abs("--data"), abs("photo.jpg")], "a file named like an option is a file; links aren't files");
        assert!(handed(&options).is_empty(), "nothing to open");
        if cfg!(windows) {
            assert_eq!(attaching(args(&["--attach", "file:///C:/Users/Zoe/My%20Files/a.pdf"])).1, [r"C:\Users\Zoe\My Files\a.pdf"]);
        } else {
            assert_eq!(attaching(args(&["--attach", "file:///home/zoe/My%20Files/a.pdf"])).1, ["/home/zoe/My Files/a.pdf"]);
        }
        assert_eq!(attaching(args(&["--light", "invite.ics"])), (args(&["--light", "invite.ics"]), Vec::new()), "no --attach, nothing sent");
        assert_eq!(attaching(args(&["--attach"])), (Vec::new(), Vec::new()));
        let many: Vec<String> = std::iter::once("--attach".to_string()).chain((0..500).map(|i| format!("{i}.txt"))).collect();
        assert_eq!(attaching(many).1.len(), MAX_ATTACHED);
        // The message they go with, first or not at all (issue #409).
        let (_, sent) = attaching(args(&["--attach", "mailto:a@x.example?subject=Hi", "b.txt", "mailto:c@x.example"]));
        assert_eq!((sent.len(), sent[0].as_str()), (2, "mailto:a@x.example?subject=Hi"), "{sent:?}");
        assert_eq!(attaching(args(&["--attach", "mailto:"])).1, ["mailto:"], "a message with no files");
        // Started by the system for a link or a file: `--attach` after it is part of what's opened.
        let (options, opened) = opened(args(&["--open", "mailto:a@x.example", "--attach", "C:/secret.txt"]));
        assert_eq!(attaching(options), (Vec::new(), Vec::new()), "a link never attaches a file");
        assert_eq!(opened.unwrap(), ["mailto:a@x.example"]);
    }

    /// Issue #96 on macOS: of the files the Finder sends, message, calendar and contact files are
    /// opened as ever; any others are attached to one new message.
    #[test]
    fn finder_files_are_opened_or_sent() {
        let files = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let h = Handed::from_finder(files(&["/u/a.eml", "/u/report.pdf", "/u/Invite.ICS", "/u/b.vcf", "/u/photo.jpg", "/u/c.msg", "/u/d.emlx"]));
        assert_eq!(h.open, files(&["/u/a.eml", "/u/Invite.ICS", "/u/b.vcf", "/u/c.msg", "/u/d.emlx"]));
        assert_eq!(h.attach, [files(&["/u/report.pdf", "/u/photo.jpg"])], "one message");
        assert_eq!(Handed::from_finder(files(&["/u/a.eml"])), Handed::opening(files(&["/u/a.eml"])), "nothing to attach, no message");
        assert!(Handed::from_finder(Vec::new()).is_empty());
        let many: Vec<String> = (0..500).map(|i| format!("/u/{i}.pdf")).collect();
        assert_eq!(Handed::from_finder(many).attach[0].len(), MAX_ATTACHED);
    }

    /// Paths are made absolute against this launch's folder; `file:` links are read.
    /// A path a launcher passed unquoted, split at its spaces, is one path again; files that are
    /// there on their own, links and anything that names nothing stay as given.
    #[test]
    fn unquoted_paths_with_spaces_are_joined_again() {
        let have = [r"D:\Mail\Order 42.eml", r"C:\a b c.eml", r"C:\a.eml", r"C:\x y.ics"];
        let exists = |p: &str| have.contains(&p);
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(rejoin_split_paths(args(&[r"D:\Mail\Order", "42.eml"]), exists), args(&[r"D:\Mail\Order 42.eml"]));
        assert_eq!(rejoin_split_paths(args(&[r"C:\a", "b", "c.eml", r"C:\a.eml"]), exists), args(&[r"C:\a b c.eml", r"C:\a.eml"]));
        assert_eq!(rejoin_split_paths(args(&[r"C:\a.eml", r"C:\x", "y.ics"]), exists), args(&[r"C:\a.eml", r"C:\x y.ics"]));
        assert_eq!(rejoin_split_paths(args(&["mailto:zoe@example.com", "missing.eml"]), exists), args(&["mailto:zoe@example.com", "missing.eml"]));
        assert!(rejoin_split_paths(Vec::new(), exists).is_empty());
        // Options before it aren't part of a path.
        let handed = handed_with(&args(&["--sample", r"D:\Mail\Order", "42.eml"]), exists);
        assert_eq!(handed.len(), 1);
        assert!(handed[0].ends_with("Order 42.eml"), "{handed:?}");
    }

    #[test]
    fn paths_are_absolute() {
        let here = std::env::current_dir().unwrap();
        let got = h(&["invite.ics"]);
        assert_eq!(got, [here.join("invite.ics").to_string_lossy().to_string()]);
        if cfg!(windows) {
            assert_eq!(h(&[r"C:\Users\Zoe\Mail\a.eml"]), [r"C:\Users\Zoe\Mail\a.eml"]);
            assert_eq!(h(&["file:///C:/Users/Zoe/My%20Mail/a.eml"]), [r"C:\Users\Zoe\My Mail\a.eml"]);
        } else {
            assert_eq!(h(&["/home/zoe/a.eml"]), ["/home/zoe/a.eml"]);
            assert_eq!(h(&["file:///home/zoe/My%20Mail/caf%C3%A9.eml"]), ["/home/zoe/My Mail/café.eml"]);
            assert_eq!(h(&["file://localhost/home/zoe/b.vcf"]), ["/home/zoe/b.vcf"]);
            assert_eq!(h(&["file:/home/zoe/c.ics"]), ["/home/zoe/c.ics"]);
        }
        assert!(h(&["file://server.example/share/a.eml", "file://", "file:///"]).iter().all(|p| !p.contains("server")), "not another computer");
    }

    #[test]
    fn schemes_and_drives() {
        assert_eq!(scheme("mailto:x"), Some("mailto"));
        assert_eq!(scheme("svn+ssh://x"), Some("svn+ssh"));
        assert_eq!(scheme(r"C:\x"), None);
        assert_eq!(scheme("a b:c"), None);
        assert_eq!(scheme("1x:y"), None);
        assert_eq!(scheme("plain.eml"), None);
    }

    /// Whatever the system hands over is read without trouble.
    #[test]
    fn junk_is_handled() {
        let huge = format!("mailto:a@b?body={}", "é".repeat(mailcraft_engine::model::mailto::MAX_LINK));
        assert!(h(&[&huge]).first().is_some_and(|l| l.len() <= mailcraft_engine::model::mailto::MAX_LINK));
        for odd in ["file:", "file:%", "file:///%ZZ", "\u{0}", "::::", "mailto:", "é:é", "C:"] {
            let _ = h(&[odd]);
        }
    }
}
