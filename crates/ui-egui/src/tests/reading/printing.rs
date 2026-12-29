//! UI tests: a message printed (issue #291), again while the PDF viewer still has the first, and
//! with what the PDF's font doesn't have drawn by the window's own fallback fonts; handed to the
//! system's printing, and printed from Calendar, People and Tasks (issue #329).

use std::path::PathBuf;

use super::*;
use crate::{PrintWhat, Printed};

/// What was handed to the printer: the PDF, its name, at once or not.
type Handed = crate::tests::Shared<Vec<(PathBuf, String, bool)>>;

/// Services that print as `answer` says, remembering what they were handed and what they opened.
struct Prints {
    handed: Handed,
    opened: crate::tests::Shared<Vec<PathBuf>>,
    answer: Result<Printed, String>,
}

impl crate::Services for Prints {
    stub_services!(clock, pick_files, save_path);
    fn open_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        self.opened.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
    fn print_pdf(&mut self, path: &std::path::Path, title: &str, quick: bool) -> Result<Printed, String> {
        assert!(std::fs::read(path).unwrap().starts_with(b"%PDF-"), "a PDF is handed over");
        self.handed.borrow_mut().push((path.to_path_buf(), title.to_string(), quick));
        self.answer.clone()
    }
    // A computer in the US.
    fn paper(&mut self) -> Option<mailcraft_engine::Paper> {
        Some(mailcraft_engine::Paper::LETTER)
    }
}

/// An app whose printing answers `answer`: what it hands over, and what it opens.
fn printing(name: &str, answer: Result<Printed, String>) -> (MailApp, Handed, crate::tests::Shared<Vec<PathBuf>>) {
    let (mut a, _) = app(name);
    let handed = Handed::default();
    let opened = crate::tests::Shared::new(Vec::new());
    a.services = Box::new(Prints { handed: handed.clone(), opened: opened.clone(), answer });
    (a, handed, opened)
}

fn last_notice(a: &MailApp) -> (String, bool) {
    a.session.notices.last().map(|n| (n.text.clone(), n.error)).unwrap_or_default()
}

/// Issue #329: Print opened the PDF in the viewer, a step more, and where no viewer prints
/// (a managed computer) no way to paper; Quick print did the same. Now the PDF goes to the
/// system's printing: Quick print at once to the default printer, Print through its dialog.
/// Where the system has no way from here, the viewer, as before; a printer's refusal is said.
#[test]
fn print_and_quick_print_go_to_the_systems_printing() {
    let (mut a, handed, opened) = printing("print-system", Ok(Printed::Sent));
    open_saying(&mut a, 9986, "<p>Hello</p>");
    a.act(crate::Action::QuickPrint);
    let (path, title, quick) = handed.borrow().last().cloned().expect("handed to the printer");
    assert!(quick && title == "Summit" && path.extension().is_some_and(|e| e == "pdf"), "{path:?} {title}");
    // On the system's paper (they were A4 on Letter too).
    assert!(String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("/MediaBox [0 0 612.00 792.00]"), "Letter");
    assert_eq!(last_notice(&a), ("Sent to the printer".to_string(), false));
    assert!(opened.borrow().is_empty(), "nothing opened in the viewer");
    // The dialog has it: nothing more to say.
    let (mut a, handed, opened) = printing("print-dialog", Ok(Printed::Asked));
    open_saying(&mut a, 9987, "<p>Hello</p>");
    let before = a.session.notices.len();
    a.act(crate::Action::Print);
    assert!(handed.borrow().last().is_some_and(|h| !h.2), "through the dialog");
    assert!(opened.borrow().is_empty() && a.session.notices.len() == before);
    // No way here: the viewer, as before.
    let (mut a, handed, opened) = printing("print-viewer", Ok(Printed::NotHere));
    open_saying(&mut a, 9988, "<p>Hello</p>");
    a.act(crate::Action::Print);
    assert_eq!(opened.borrow().as_slice(), [handed.borrow()[0].0.clone()]);
    assert_eq!(last_notice(&a).0, "Opened as a PDF: print it from the viewer");
    // Refused: said.
    let (mut a, _, opened) = printing("print-refused", Err("lp: Error - No default destination.".into()));
    open_saying(&mut a, 9989, "<p>Hello</p>");
    a.act(crate::Action::QuickPrint);
    assert_eq!(last_notice(&a), ("It couldn't be printed: lp: Error - No default destination.".to_string(), true));
    assert!(opened.borrow().is_empty());
}

/// Issue #329: Print's hover text said it opens the PDF in the viewer, which Print no longer does
/// where the system has a print dialog. It says what it does everywhere: print, or (with no way
/// from here) the viewer. Every Print button with a hover text has this one.
#[test]
fn prints_hover_text_says_what_it_does() {
    let hint = "Print, or open as a PDF to print from the viewer";
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["reading/header.rs", "app/windows.rs"] {
        let code = std::fs::read_to_string(src.join(file)).unwrap();
        assert!(!code.contains("Open as a PDF to print"), "{file}: the old text");
        assert!(code.contains(&format!("on_hover_text(tl!(\"{hint}\"))")), "{file}");
    }
    // In every language (`every_interface_string_is_translated` counts it): not English there.
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    assert_ne!(crate::i18n::t(hint), hint);
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #323 (and #97): with Print going to the system's print dialog, which shows no pages,
/// there was no way left to look a message over as it prints before printing. Print preview
/// opens it as it prints in the PDF viewer (as Print did before), whatever the system's
/// printing can do; it's beside Print in the message's ⋯ menu, and its window's.
#[test]
fn print_preview_shows_it_as_it_prints() {
    let (mut a, handed, opened) = printing("print-preview-viewer", Ok(Printed::Asked));
    open_saying(&mut a, 9991, "<p>Hello</p>");
    a.act(crate::Action::PrintPreview);
    assert!(handed.borrow().is_empty(), "not handed to the printer");
    let shown = opened.borrow().last().cloned().expect("opened in the viewer");
    assert!(std::fs::read(&shown).unwrap().starts_with(b"%PDF-") && shown.file_name().is_some_and(|n| n == "Summit.pdf"), "{shown:?}");
    // Offered beside Print, in every language.
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["reading/header.rs", "app/windows.rs"] {
        let code = std::fs::read_to_string(src.join(file)).unwrap();
        assert!(code.contains("Action::PrintPreview") && code.contains("\"Print preview\""), "{file}");
    }
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    assert_ne!(crate::i18n::t("Print preview"), "Print preview");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Hand-run: what Calendar, People and Tasks print, and a message in Hebrew and Arabic, in
/// English, German, Hebrew and Arabic, with a system font, into the folder `MAILCRAFT_KEEP_PDF`
/// names, to look at (`cargo test -p mailcraft-ui-egui --lib pdfs_to_look_at -- --ignored`).
#[test]
#[ignore = "writes PDFs to look at, where MAILCRAFT_KEEP_PDF says"]
fn pdfs_to_look_at() {
    let keep = PathBuf::from(std::env::var_os("MAILCRAFT_KEEP_PDF").expect("MAILCRAFT_KEEP_PDF: a folder for the PDFs"));
    let windows = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from).join("Fonts");
    let font = |name: &str| std::fs::read(windows.join(name)).ok();
    let (mut a, _) = app("print-look");
    a.session.print_fonts = Some((font("segoeui.ttf").expect("Segoe UI"), font("segoeuib.ttf")));
    let html = "<p>שלום לכולם, הפגישה ביום חמישי (בחדר 12) עם Ann.</p><p>مرحبا بالجميع، الاجتماع يوم الخميس في الغرفة 12.</p><p>Hello, the meeting is on Thursday.</p>";
    open_saying(&mut a, 9990, html);
    a.run("calendar.view", json!({"mode": "week"}));
    let (from, to) = a.session.cal_days();
    for code in ["en", "de", "he", "ar"] {
        crate::i18n::set_current(crate::i18n::Lang::from_code(code).unwrap());
        a.session.mail_words = crate::i18n::mail_words();
        let s = &a.session;
        let month = {
            let (y, m, _) = mailcraft_engine::model::dates::civil_from_days(from);
            let first = mailcraft_engine::model::dates::days_from_civil(y, m, 1);
            let monday = first - i64::from(mailcraft_engine::model::dates::weekday_index(first));
            s.calendar_doc(monday, monday + 42, true)
        };
        let docs = [
            ("event", s.event_doc(&json!({"uid": "review@sample.mailcraft"})).unwrap()),
            ("contact", s.contact_doc(&json!({"uid": "zoe@sample.mailcraft"})).unwrap()),
            ("people", s.people_doc(&[])),
            ("task", s.task_doc(&json!({"uid": "task-grade@sample.mailcraft"})).unwrap()),
            ("tasks", s.tasks_doc("")),
            ("calendar-list", s.calendar_doc(from, to, false)),
            ("calendar-week", s.calendar_doc(from, to, true)),
            ("calendar-month", month),
        ];
        for (name, doc) in docs {
            std::fs::write(keep.join(format!("{code}-{name}.pdf")), s.pdf_of(&doc)).unwrap();
        }
        std::fs::write(keep.join(format!("{code}-message.pdf")), s.message_pdf().unwrap()).unwrap();
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    // On Letter, as in the US.
    a.session.mail_words = crate::i18n::mail_words();
    a.session.print_paper = mailcraft_engine::Paper::LETTER;
    std::fs::write(keep.join("letter-message.pdf"), a.session.message_pdf().unwrap()).unwrap();
    let doc = a.session.calendar_doc(from, to, false);
    std::fs::write(keep.join("letter-calendar-list.pdf"), a.session.pdf_of(&doc)).unwrap();
}

/// Issue #329: nothing printed from Calendar, People or Tasks. Their ribbons print what they
/// list (the calendar's days as shown or as a list, everyone listed, the tasks), a contact's
/// details print theirs, and an event's and a task's forms print it.
#[test]
fn calendar_people_and_tasks_print() {
    let (mut a, handed, _) = printing("print-modules", Ok(Printed::Asked));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let printed = |a: &mut MailApp, ctx: &egui::Context, clicks: &[&str]| {
        for _ in 0..2 {
            frame(ctx, a, vec![]);
        }
        // With a form open there are two Prints: the form's is below the ribbon's. Taken by
        // place, as the nodes' order follows their ids' hashes, which a new ahash changes.
        for c in clicks {
            let size = crate::tests::windows::layout::SIZE.with(std::cell::Cell::get);
            let at = named(ctx, a, size)
                .iter()
                .filter(|n| n.label.as_deref() == Some(*c) && !n.disabled)
                .filter_map(Named::centre)
                .max_by(|p, q| p.y.total_cmp(&q.y));
            click(ctx, a, at.unwrap_or_else(|| panic!("no {c} to click")));
        }
        frame(ctx, a, vec![]);
        handed.borrow().last().map(|h| h.1.clone())
    };
    a.run("view.module", json!({"name": "calendar"}));
    assert_eq!(printed(&mut a, &ctx, &["Print", "As a list"]).as_deref(), Some("Calendar"));
    assert_eq!(printed(&mut a, &ctx, &["Print", "As shown"]).as_deref(), Some("Calendar"));
    a.run("view.module", json!({"name": "people"}));
    assert_eq!(printed(&mut a, &ctx, &["Print"]).as_deref(), Some("Contacts"));
    a.run("view.module", json!({"name": "tasks"}));
    assert_eq!(printed(&mut a, &ctx, &["Print"]).as_deref(), Some("Tasks"));
    // A form prints what it holds, saved or not, as Outlook prints an open form.
    a.ui.dialog = crate::Dialog::open_task(&a.session, "task-grade@sample.mailcraft");
    if let Some(crate::Dialog::Task(f)) = a.ui.dialog.as_mut() {
        f.title = "Send the notes, edited".into();
    }
    assert_eq!(printed(&mut a, &ctx, &["Print"]).as_deref(), Some("Send the notes, edited"));
    let pdf = handed.borrow().last().map(|h| std::fs::read(&h.0).unwrap()).unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("(Send the notes, edited)"), "the PDF's title is the form's");
    a.ui.dialog = Some(crate::Dialog::new_task(&a.session, None));
    if let Some(crate::Dialog::Task(f)) = a.ui.dialog.as_mut() {
        f.title = "Not saved yet".into();
    }
    assert_eq!(printed(&mut a, &ctx, &["Print"]).as_deref(), Some("Not saved yet"));
    // A contact's form too, as Outlook's contact window prints.
    let zoe = a.session.find_person("zoe@sample.mailcraft").map(|p| p.card.clone()).unwrap();
    a.ui.dialog = Some(crate::Dialog::edit_contact(&zoe));
    if let Some(crate::Dialog::Contact(f)) = a.ui.dialog.as_mut() {
        f.name = "Zoe Park-Lee".into();
    }
    assert_eq!(printed(&mut a, &ctx, &["Print"]).as_deref(), Some("Zoe Park-Lee"));
    let pdf = handed.borrow().last().map(|h| std::fs::read(&h.0).unwrap()).unwrap();
    assert!(String::from_utf8_lossy(&pdf).contains("(Zoe Park-Lee)"), "the PDF's title is the form's");
    assert_eq!(a.session.find_person("zoe@sample.mailcraft").map(|p| p.card.display()).as_deref(), Some("Zoe Park"), "nothing saved");
    a.ui.dialog = None;
    a.run("view.module", json!({"name": "calendar"}));
    let review = "review@sample.mailcraft";
    let at = a.session.find_event(review).map(|(_, e)| e.event.start).unwrap();
    a.ui.dialog = crate::pim_dialogs::EventForm::open(&a.session, None, review, at).map(|f| crate::Dialog::Event(Box::new(f)));
    if let Some(crate::Dialog::Event(f)) = a.ui.dialog.as_mut() {
        // Its form, past the view it opens to (issue #429).
        f.reading = false;
        f.summary = "Storyboard review, moved".into();
    }
    assert_eq!(printed(&mut a, &ctx, &["Print"]).as_deref(), Some("Storyboard review, moved"));
    assert_eq!(a.session.find_event(review).map(|(_, e)| e.event.summary.clone()).as_deref(), Some("Storyboard review"), "nothing saved");
    a.ui.dialog = None;
    a.act(crate::Action::PrintItem(PrintWhat::Contact(json!({"uid": "zoe@sample.mailcraft"}))));
    assert_eq!(handed.borrow().last().map(|h| h.1.as_str()), Some("Zoe Park"));
    assert!(a.session.notices.iter().all(|n| !n.error), "{:?}", a.session.notices);
}

/// Issue #468: a subject with a slash was printed, saved as a PDF and saved as .eml under what
/// followed its last slash ("(docx/xlsx/pptx)" as `pptx).pdf`), and a form's title too: a title
/// isn't a path. Its slashes are kept, as the other characters a file name can't have, as `_`.
#[test]
fn a_subjects_slashes_stay_in_its_file_name() {
    let (mut a, handed, _) = printing("print-slash", Ok(Printed::Sent));
    open_with(&mut a, 9981, "TEST MC4 – Office-Dateien (docx/xlsx/pptx)", "<p>Hello</p>");
    let name = "TEST MC4 – Office-Dateien (docx_xlsx_pptx)";
    assert_eq!(a.message_file_name(), name, "Save as PDF and Save as .eml offer it");
    a.act(crate::Action::QuickPrint);
    let path = handed.borrow().last().map(|h| h.0.clone()).expect("handed to the printer");
    assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(format!("{name}.pdf").as_str()));
    a.ui.dialog = Some(crate::Dialog::new_task(&a.session, None));
    let form = match a.ui.dialog.as_mut() {
        Some(crate::Dialog::Task(f)) => {
            f.title = "Budget 2026/27".into();
            f.params()
        }
        _ => panic!("a task's form"),
    };
    a.act(crate::Action::PrintItem(PrintWhat::Task(form)));
    let path = handed.borrow().last().map(|h| h.0.clone()).expect("handed to the printer");
    assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("Budget 2026_27.pdf"));
}

/// A message with these words in it, opened.
fn open_saying(a: &mut MailApp, uid: u32, html: &str) -> MessageKey {
    open_with(a, uid, "Summit", html)
}

/// A message with this subject and these words in it, opened.
fn open_with(a: &mut MailApp, uid: u32, subject: &str, html: &str) -> MessageKey {
    let store = a.session.store.clone().unwrap();
    let mut inbox = store.load_folder("sample", "INBOX").unwrap();
    let key = MessageKey { account: "sample".into(), folder: "INBOX".into(), validity: inbox.validity, uid };
    let raw = format!("From: Ann <ann@news.example>\r\nSubject: {subject}\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n").into_bytes();
    inbox.messages.insert(0, mailcraft_engine::mime::summary_from_full(&raw, key.clone(), Default::default(), 0, NOW).into());
    store.save_folder("sample", "INBOX", &inbox).unwrap();
    store.write_body(&key, &raw).unwrap();
    a.session.apply(MailEvent::FolderChanged { account: "sample".into(), folder: "INBOX".into() });
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.run("list.open", json!({"key": key.to_id()}));
    key
}

/// Issue #291: printing again while the PDF viewer still had the first failed with "The process
/// cannot access the file because it is being used by another process" (Print writes the same
/// name each time). The new one goes in a numbered folder beside it, under the same name, and is
/// opened; the one held is left alone. Windows alone: elsewhere a file a viewer has open can be
/// written.
#[cfg(windows)]
#[test]
fn printing_again_while_the_viewer_has_the_first_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let (mut a, _) = app("print-held");
    let opened = crate::tests::Shared::new(Vec::new());
    a.services = Box::new(attachments::Opens(opened.clone()));
    open_saying(&mut a, 9982, "<p>Hello</p>");
    a.act(crate::Action::Print);
    let first = opened.borrow().last().cloned().expect("opened");
    let before = std::fs::read(&first).unwrap();
    // Held as a PDF viewer holds the file it shows.
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&first).unwrap();
    a.act(crate::Action::Print);
    assert!(a.session.notices.iter().all(|n| !n.error), "{:?}", a.session.notices);
    let second = opened.borrow().last().cloned().unwrap();
    assert!(second != first && second.file_name() == first.file_name(), "{second:?}");
    assert!(std::fs::read(&second).unwrap().starts_with(b"%PDF"));
    drop(held);
    assert_eq!(std::fs::read(&first).unwrap(), before, "the one held is left alone");
}

/// Issue #291: icons in a message (a calendar, a clock, an arrow) printed as empty boxes: the
/// PDF's font hasn't them, and it had no other. The window's fallback fonts draw them, as on
/// screen: one is embedded only when the message has something for it.
#[test]
fn what_the_pdfs_font_lacks_is_drawn_with_the_windows_fallbacks() {
    let (mut a, _) = app("print-fallbacks");
    // egui's own text font, which has letters and not emoji: the same on every system.
    let defaults = egui::FontDefinitions::default();
    let text_font = defaults.font_data.get("Ubuntu-Light").map(|d| (*d.font).as_ref().to_vec()).expect("egui's text font");
    a.session.print_fonts = Some((text_font, None));
    assert!(!a.session.print_fallbacks.is_empty(), "the window gives its fallbacks");
    // A font past the regular and bold ones (`/F1`, `/F2`) named on the pages: a fallback.
    let fallback_in_pdf = |a: &MailApp| {
        let pdf = String::from_utf8_lossy(&a.session.message_pdf().unwrap()).into_owned();
        (3..40).any(|n| pdf.contains(&format!("/F{n} ")))
    };
    open_saying(&mut a, 9983, "<p>\u{1F4C5} Thursday \u{1F552} 10:00</p>");
    assert!(fallback_in_pdf(&a), "a fallback is embedded and named");
    open_saying(&mut a, 9984, "<p>Thursday 10:00</p>");
    assert!(!fallback_in_pdf(&a), "none is, with nothing for it");
    // Without fallbacks, as before: none.
    a.session.print_fallbacks.clear();
    open_saying(&mut a, 9985, "<p>\u{1F4C5} Thursday</p>");
    assert!(!fallback_in_pdf(&a));
}

/// Issue #323: a message being written is looked over as it prints from its own ⋯ menu, and stays
/// open as it was.
#[test]
fn a_message_being_written_has_a_print_preview() {
    let (mut a, handed, opened) = printing("print-written", Ok(Printed::Asked));
    a.session.run("mail.new", &json!({})).unwrap();
    a.session.run("compose.update", &json!({"to": "ana@soundlab.example", "subject": "Mix: notes?", "body": "Second verse"})).unwrap();
    a.act(crate::Action::PrintWritten { preview: true });
    assert!(handed.borrow().is_empty(), "not handed to the printer");
    let shown = opened.borrow().last().cloned().expect("opened in the viewer");
    assert!(std::fs::read(&shown).unwrap().starts_with(b"%PDF-"), "{shown:?}");
    a.act(crate::Action::PrintWritten { preview: false });
    assert_eq!(handed.borrow().len(), 1, "Print goes to the printer's dialog");
    assert_eq!(a.session.compose.as_ref().map(|c| c.subject.as_str()), Some("Mix: notes?"));
}
