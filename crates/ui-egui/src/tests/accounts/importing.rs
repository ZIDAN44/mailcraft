//! UI tests: a data file's import. Its bar and time left in the status bar from the first
//! progress, its details, its line in the folder pane, the file looked at before it's imported,
//! closing while it runs, and what it came to; every state and question drawn in light, dark and
//! right to left.

use mailcraft_engine::model::Job;
use mailcraft_engine::model::job::{
    Blocked, DataFileFacts, DataFileKind, ImportPhase, ImportProgress, ImportReport, PlannedFolder, SkipReason, StopHow, Work,
};

use super::*;
use crate::Action;

const PATH: &str = "C:/Mail/Archive.pst";

/// A data file imported into a new account (nothing reads it: the tests say how it goes).
fn import(a: &mut MailApp) -> String {
    let id = a.session.run("account.importPst", &json!({"path": PATH})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    id
}

fn progress(phase: ImportPhase, done: u64, total: u64, run_ms: u64) -> ImportProgress {
    ImportProgress {
        phase,
        work: Work { done, total, bytes_done: done * 1000, bytes_total: total * 1000 },
        folders_done: 1,
        folders_total: 4,
        folder: "INBOX".into(),
        imported: done,
        skipped: 2,
        run_ms,
        elapsed_ms: run_ms,
        ..Default::default()
    }
}

/// The folders a file's plan names: an Inbox (by the file's own name for it), a folder, and one
/// under it.
fn planned() -> Vec<PlannedFolder> {
    vec![
        PlannedFolder { path: "INBOX".into(), name: "Mail received".into(), items: 20 },
        PlannedFolder { path: "Projects".into(), name: "Projects".into(), items: 30 },
        PlannedFolder { path: "Projects/Festival 2024".into(), name: "Festival 2024".into(), items: 10 },
    ]
}

fn going(a: &mut MailApp, id: &str, p: ImportProgress) {
    a.session.apply(MailEvent::ImportProgress { account: id.to_string(), progress: p });
}

/// A report with a loss of every kind.
fn report(messages: u64) -> ImportReport {
    let mut r = ImportReport {
        file: PATH.into(),
        messages,
        folders: 4,
        contacts: 3,
        events: 2,
        notes: 1,
        elapsed_ms: 4_000_000,
        runs: 1,
        ..Default::default()
    };
    for (i, reason) in all_reasons().into_iter().enumerate() {
        r.skip(reason, u64::try_from(i).unwrap() + 1);
    }
    r
}

fn all_reasons() -> Vec<SkipReason> {
    use SkipReason::*;
    vec![
        MessageUnreadable,
        MessageNotRebuilt,
        NotWritten,
        ListsUnwritten,
        AttachmentUnreadable,
        AttachmentTooBig,
        AttachmentLink,
        AttachedMessageUnreadable,
        AttachedMessageFilesLeftOut,
        EmbeddedTooDeep,
        RecipientWithoutAddress,
        BodyNotConverted,
        CharsetUnsupported,
        FolderUnreadable,
        FolderTooDeep,
        FolderLeftOut,
        ItemInFolderLeftOut,
        ItemUnreadable,
        ItemNotUsable,
        StoppedEarly,
        Other,
    ]
}

fn ended(id: &str, r: ImportReport) -> MailEvent {
    let messages = usize::try_from(r.messages).unwrap();
    MailEvent::Imported { account: id.to_string(), messages, skipped: 0, done: true, error: None, report: Some(Box::new(r)) }
}

/// The text a frame draws (after one more: a dialog or a popup just opened is measured first).
fn drawn(ctx: &egui::Context, a: &mut MailApp) -> Vec<String> {
    frame(ctx, a, vec![]);
    drawn_strings(ctx, a, egui::vec2(1280.0, 800.0))
}

/// The frames of an import in each state and each of its questions, for the tour (light and
/// dark, every language) and the right-to-left test. Leaves no account behind.
pub(crate) fn tour(a: &mut MailApp, ctx: &egui::Context) {
    let id = import(a);
    frame(ctx, a, vec![]);
    a.session.apply(MailEvent::ImportPlanned { account: id.clone(), folders: planned() });
    for (p, details) in [
        (progress(ImportPhase::Planning, 0, 0, 500), false),
        (progress(ImportPhase::Importing, 10, 100, 25_000), false),
        (progress(ImportPhase::Importing, 30, 100, 50_000), true),
        (progress(ImportPhase::Importing, 40, 0, 60_000), true),
    ] {
        going(a, &id, p);
        a.ui.import_details = details.then(|| id.clone());
        frame(ctx, a, vec![]);
        frame(ctx, a, vec![]);
    }
    for d in [
        Dialog::StopImport { account: id.clone(), file: "Archive.pst".into() },
        Dialog::RemoveAccount { account: id.clone(), email: "Archive.pst".into() },
        Dialog::ImportOnClose { file: "Archive.pst".into(), permille: Some(425) },
        Dialog::ImportOnClose { file: "Archive.pst".into(), permille: None },
        Dialog::OpenDataFile { path: "D:/Old mail.pst".into() },
        Dialog::OpenDataFile { path: PATH.into() },
        Dialog::ImportDone { account: id.clone(), report: Box::new(report(1234)) },
    ] {
        a.ui.dialog = Some(d);
        frame(ctx, a, vec![]);
    }
    // Looked at: room for it, too little, and a file that couldn't be.
    for (path, facts) in [
        (
            "E:/Fits.pst",
            DataFileFacts {
                size: 41 << 30,
                messages: 34_000,
                folders: 120,
                estimate: 38 << 30,
                need: 40 << 30,
                free: Some(400 << 30),
                destination: "C:/Mail files".into(),
                ..Default::default()
            },
        ),
        (
            "E:/Big.pst",
            DataFileFacts {
                size: 41 << 30,
                messages: 34_000,
                folders: 120,
                estimate: 38 << 30,
                need: 40 << 30,
                free: Some(2 << 30),
                destination: "C:/Mail files".into(),
                ..Default::default()
            },
        ),
        ("E:/Broken.pst", DataFileFacts { error: Some("not an Outlook data file".into()), ..Default::default() }),
    ] {
        a.session.apply(MailEvent::DataFileInspected { path: path.into(), facts: Box::new(facts) });
        a.ui.dialog = Some(Dialog::OpenDataFile { path: path.into() });
        frame(ctx, a, vec![]);
    }
    a.ui.dialog = None;
    // Stopped by a full drive, its details open; then done, with what it came to.
    let mut blocked = progress(ImportPhase::Blocked, 40, 100, 61_000);
    blocked.blocked = Some(Blocked::DiskFull { free: 300 << 20 });
    going(a, &id, blocked);
    a.ui.import_details = Some(id.clone());
    frame(ctx, a, vec![]);
    frame(ctx, a, vec![]);
    a.session.run("account.resumeImport", &json!({"account": id})).unwrap();
    a.session.apply(ended(&id, report(100)));
    frame(ctx, a, vec![]);
    a.ui.dialog = None;
    a.ui.import_details = None;
    a.session.run("account.remove", &json!({"account": id})).unwrap();
    a.session.take_jobs();
    frame(ctx, a, vec![]);
}

/// The import from its first progress: a percentage at once (not "Opening…"), the time left once
/// there's a rate to go by, in the Activity panel and the account's status; its details on a click;
/// a line under the account in the folder pane instead of "Loading folders…".
#[test]
fn an_import_is_shown_from_its_first_second() {
    let (mut a, _) = app("import-shown");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let id = import(&mut a);
    a.ui.activity.open = true;
    for _ in 0..3 {
        drawn(&ctx, &mut a);
    }
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Importing Archive.pst…") && has(&texts, "Counting items…"), "{texts:?}");
    assert!(!has(&texts, "Loading folders") && !has(&texts, "Opening"), "{texts:?}");

    going(&mut a, &id, progress(ImportPhase::Importing, 1, 100, 1_000));
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Importing Archive.pst… 1%"), "a percentage from the first second: {texts:?}");
    assert!(has(&texts, "Importing INBOX… 1%"), "the folder pane's line: {texts:?}");
    assert!(!has(&texts, "left"), "too soon for the time left: {texts:?}");
    assert_eq!(crate::app::importing::account_status(&a.session, &a.ui.tokens, &id).map(|s| s.1).as_deref(), Some("Importing 1%"));

    going(&mut a, &id, progress(ImportPhase::Importing, 10, 100, 25_000));
    going(&mut a, &id, progress(ImportPhase::Importing, 30, 100, 50_000));
    let texts = drawn(&ctx, &mut a);
    assert!(texts.iter().any(|t| t.starts_with("Importing Archive.pst… 30% – About ") && t.ends_with(" min left")), "{texts:?}");

    // Read a few folders at a time (a .pst), no folder is named: no empty name in the line.
    let mut lanes = progress(ImportPhase::Importing, 30, 100, 50_000);
    lanes.folder.clear();
    going(&mut a, &id, lanes);
    let texts = drawn(&ctx, &mut a);
    assert!(!has(&texts, "Importing … 30%"), "{texts:?}");
    going(&mut a, &id, progress(ImportPhase::Importing, 30, 100, 50_000));

    // A click on the line under the account: its details, in the Activity panel (laid out as
    // they come, a frame or two).
    a.act(Action::ImportDetails(id.clone()));
    for _ in 0..2 {
        drawn(&ctx, &mut a);
    }
    let texts = drawn(&ctx, &mut a);
    for line in ["Messages: 30 of 100", "Data: 29 KB of 98 KB", "Folder: INBOX (2 of 4)", "Not brought in so far: 2", "Stop importing…"] {
        assert!(has(&texts, line), "{line}: {texts:?}");
    }

    // The folders the file holds, ahead of them: faint until each is in, then a folder as any.
    a.session.apply(MailEvent::ImportPlanned { account: id.clone(), folders: planned() });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Mail received") && has(&texts, "Festival 2024"), "{texts:?}");
    a.session.apply(MailEvent::Folders { account: id.clone(), folders: vec![inbox(&id)] });
    let texts = drawn(&ctx, &mut a);
    assert!(!has(&texts, "Mail received"), "once in, a folder as any: {texts:?}");
    assert!(has(&texts, "Festival 2024"), "{texts:?}");
}

/// Closing while a data file is imported says it goes on next time: closing then pauses it (its
/// place kept); with nothing imported, or the import already stopping, nothing is asked.
#[test]
fn closing_while_importing_says_it_goes_on() {
    let (mut a, _) = app("import-close");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let id = import(&mut a);
    going(&mut a, &id, progress(ImportPhase::Importing, 42, 100, 5_000));
    close(&ctx, &mut a);
    assert!(matches!(&a.ui.dialog, Some(Dialog::ImportOnClose { file, permille: Some(420) }) if file == "Archive.pst"), "{:?}", a.ui.dialog);
    assert!(!a.ui.close_now);
    // Keep importing: put away, nothing stops.
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.take_jobs().iter().all(|j| !matches!(j, Job::StopImport { .. })));
    // Close MailCraft: the import is paused, and the window closes.
    close(&ctx, &mut a);
    assert!(matches!(a.ui.dialog, Some(Dialog::ImportOnClose { .. })), "asked again");
    a.act(Action::Run("account.stopImport", json!({"all": true, "how": "pause"})));
    a.act(Action::CloseAnyway);
    assert!(a.ui.close_now);
    assert_eq!(a.session.take_jobs(), [Job::StopImport { account: id.clone(), how: StopHow::Pause }]);

    // Nothing being imported: nothing asked.
    let (mut a, _) = app("import-close-none");
    frame(&ctx, &mut a, vec![]);
    close(&ctx, &mut a);
    assert!(a.ui.dialog.is_none());
}

/// An import that finishes shows what it came to, every loss on a line of its own; one stopped
/// doesn't, and its report is there again from the account's menu once done.
#[test]
fn a_finished_import_shows_what_it_came_to() {
    let (mut a, _) = app("import-done");
    let ctx = egui::Context::default();
    let id = import(&mut a);
    a.session.run("account.stopImport", &json!({"account": id})).unwrap();
    a.session.apply(MailEvent::Folders { account: id.clone(), folders: vec![inbox(&id)] });
    a.session.apply(ended(&id, ImportReport { messages: 5, stopped: Some(StopHow::Cancel), ..Default::default() }));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "stopped: nothing to sum up yet");
    let texts = drawn(&ctx, &mut a);
    assert!(texts.iter().any(|t| t == "Import stopped: Archive.pst"), "the status bar says so: {texts:?}");

    a.session.run("account.resumeImport", &json!({"account": id})).unwrap();
    a.session.apply(ended(&id, report(1234)));
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::ImportDone { account, report }) if *account == id && report.messages == 1234));
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Imported Archive.pst") && has(&texts, "1234 messages in 4 folders (1 h 6 min)"), "{texts:?}");
    assert!(has(&texts, "Contacts: 3") && has(&texts, "Calendar items: 2") && has(&texts, "Notes: 1"), "{texts:?}");
    for (i, reason) in all_reasons().into_iter().enumerate() {
        let line = crate::dialogs::skip_line(reason, u64::try_from(i).unwrap() + 1);
        assert!(has(&texts, &line), "{reason:?}: {line}");
    }
    let lines: std::collections::BTreeSet<String> = all_reasons().into_iter().map(|r| crate::dialogs::skip_line(r, 7)).collect();
    assert_eq!(lines.len(), all_reasons().len(), "a sentence of its own for each reason");
    // Shown once.
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
}

/// A data file chosen is looked at first: counting, then what it holds and where its copy goes,
/// no Import when there's no room for it, and one already open as an account caught.
#[test]
fn a_data_file_is_looked_at_before_it_is_imported() {
    let (mut a, _) = app("import-look");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let path = "E:/Big.pst";
    a.ui.dialog = Some(Dialog::OpenDataFile { path: path.into() });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Counting items…"), "{texts:?}");
    assert!(a.session.inspecting(path), "asked");
    let facts = DataFileFacts {
        messages: 34_000,
        pim_items: 10,
        folders: 120,
        estimate: 38 << 30,
        need: 40 << 30,
        free: Some(2 << 30),
        destination: "C:/Files".into(),
        ..Default::default()
    };
    a.session.apply(MailEvent::DataFileInspected { path: path.into(), facts: Box::new(facts) });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "34010 items in 120 folders") && has(&texts, "about 38.0 GB, in C:/Files") && has(&texts, "Free there: 2.0 GB"), "{texts:?}");
    assert!(has(&texts, "There isn't room for the copy"), "{texts:?}");

    // Imported: the dialog goes, the account comes, and the status bar takes it from there.
    a.act(Action::ImportDataFile { path: PATH.into(), again: false, changes: None, take_over: false });
    assert!(a.session.imports().any(|(_, st)| st.path == PATH));
    a.session.take_jobs();
    // The same file again, as it may be written: caught, with another copy only when asked for.
    // Its other letter case is the same file only where file names ignore it (Windows, macOS):
    // on Linux `ARCHIVE.pst` is another file.
    let again = if cfg!(any(windows, target_os = "macos")) { r"c:\mail\ARCHIVE.pst" } else { r"C:\Mail\Archive.pst" };
    a.ui.dialog = Some(Dialog::OpenDataFile { path: again.into() });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "This data file is already open as Archive."), "{texts:?}");
    let before = a.session.accounts.len();
    a.act(Action::ImportDataFile { path: again.into(), again: false, changes: None, take_over: false });
    assert_eq!(a.session.accounts.len(), before, "refused");
    a.act(Action::ImportDataFile { path: again.into(), again: true, changes: None, take_over: false });
    assert_eq!(a.session.accounts.len(), before + 1);
}

/// Services whose file picker hands over one data file.
struct PicksDataFile(&'static str);

impl crate::Services for PicksDataFile {
    stub_services!();
    fn pick_data_file(&mut self) -> Option<std::path::PathBuf> {
        Some(self.0.into())
    }
}

/// The data files asked to be looked at since the last frame.
fn inspections(a: &mut MailApp) -> Vec<String> {
    a.session
        .take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::InspectDataFile { path } => Some(path),
            _ => None,
        })
        .collect()
}

fn facts(free: u64) -> DataFileFacts {
    DataFileFacts {
        messages: 34_000,
        folders: 120,
        estimate: 38 << 30,
        need: 40 << 30,
        free: Some(free),
        destination: "C:/Files".into(),
        ..Default::default()
    }
}

/// A file picked again is looked at afresh: room freed since a "no room" answer lets it be
/// imported without restarting MailCraft (the first answer was kept for the session).
#[test]
fn a_data_file_picked_again_is_looked_at_again() {
    let (mut a, _) = app("import-again");
    a.services = Box::new(PicksDataFile("E:/Big.pst"));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.act(Action::OpenDataFile);
    assert_eq!(inspections(&mut a), ["E:/Big.pst"]);
    a.session.apply(MailEvent::DataFileInspected { path: "E:/Big.pst".into(), facts: Box::new(facts(2 << 30)) });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "There isn't room for the copy"), "{texts:?}");

    // Room freed, the same file picked: asked again, and the new answer shown.
    a.ui.dialog = None;
    a.act(Action::OpenDataFile);
    assert_eq!(inspections(&mut a), ["E:/Big.pst"], "looked at again");
    assert!(has(&drawn(&ctx, &mut a), "Counting items…"), "the old answer isn't shown meanwhile");
    a.session.apply(MailEvent::DataFileInspected { path: "E:/Big.pst".into(), facts: Box::new(facts(400 << 30)) });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Free there: 400.0 GB") && !has(&texts, "There isn't room"), "{texts:?}");
}

/// A path with spaces at its ends is looked at by the path trimmed, and the dialog finds the
/// answer by it (it asked again on every frame, and stayed on "Counting items…").
#[test]
fn a_data_file_path_with_spaces_at_its_ends_is_answered() {
    let (mut a, _) = app("import-trim");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.ui.dialog = Some(Dialog::OpenDataFile { path: " E:/Big.pst ".into() });
    drawn(&ctx, &mut a);
    assert!(a.session.inspecting(" E:/Big.pst ") && a.session.inspecting("E:/Big.pst"), "asked");
    a.session.apply(MailEvent::DataFileInspected { path: "E:/Big.pst".into(), facts: Box::new(facts(400 << 30)) });
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "34000 items in 120 folders") && !has(&texts, "Counting items"), "{texts:?}");
    assert!(a.session.data_file_open_as(" E:/Big.pst ").is_none());
}

/// An import stopped by something (a full drive) is paused, one the user stopped is stopped:
/// said the same in the status bar, the folder pane and the account's status.
#[test]
fn a_paused_import_and_a_stopped_one_are_told_apart() {
    let (mut a, _) = app("import-paused");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let id = import(&mut a);
    let mut blocked = progress(ImportPhase::Blocked, 40, 100, 61_000);
    blocked.blocked = Some(Blocked::DiskFull { free: 300 << 20 });
    going(&mut a, &id, blocked);
    let status = |a: &MailApp| crate::app::importing::account_status(&a.session, &a.ui.tokens, &id).map(|s| s.1);
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Import paused: Archive.pst") && has(&texts, "Import paused: 40 of 100"), "{texts:?}");
    assert!(!has(&texts, "Import stopped"), "{texts:?}");
    assert_eq!(status(&a).as_deref(), Some("Import paused"));

    // Gone on with, then stopped by the user.
    a.session.run("account.resumeImport", &json!({"account": id})).unwrap();
    a.session.run("account.stopImport", &json!({"account": id})).unwrap();
    a.session.take_jobs();
    going(&mut a, &id, progress(ImportPhase::Importing, 50, 100, 70_000));
    a.session.apply(MailEvent::Imported {
        account: id.clone(),
        messages: 50,
        skipped: 0,
        done: true,
        error: None,
        report: Some(Box::new(ImportReport { messages: 50, stopped: Some(StopHow::Cancel), ..Default::default() })),
    });
    let st = a.session.import_state(&id).unwrap();
    assert!(!st.live && st.progress.blocked.is_none(), "{:?}", st.progress);
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Import stopped: Archive.pst") && has(&texts, "Import stopped: "), "{texts:?}");
    assert!(!has(&texts, "Import paused"), "{texts:?}");
    assert_eq!(status(&a).as_deref(), Some("Import stopped"));
}

/// Every state and question of an import drawn in Arabic and Hebrew, light and dark (mirrored
/// windows): nothing panics, and the import's words are in the language.
#[test]
fn an_import_is_drawn_right_to_left() {
    for lang in ["he", "ar"] {
        let (mut a, _) = app(&format!("import-rtl-{lang}"));
        a.ui.language = lang.to_string();
        crate::i18n::set_current(crate::i18n::Lang::from_code(lang).unwrap());
        let ctx = egui::Context::default();
        for dark in [Some(false), Some(true)] {
            a.ui.dark = dark;
            tour(&mut a, &ctx);
        }
        let id = import(&mut a);
        going(&mut a, &id, progress(ImportPhase::Importing, 30, 100, 5_000));
        let texts = drawn(&ctx, &mut a);
        let words = crate::i18n::t("Importing {file}… {percent}%");
        assert_ne!(words, "Importing {file}… {percent}%", "{lang}: translated");
        assert!(!has(&texts, "Importing Archive.pst"), "{lang}: {texts:?}");
        crate::i18n::set_current(crate::i18n::Lang::EN);
    }
}

fn inbox(account: &str) -> mailcraft_engine::model::Folder {
    mailcraft_engine::model::Folder {
        account: account.into(),
        path: "INBOX".into(),
        role: mailcraft_engine::model::FolderRole::Inbox,
        selectable: true,
        ..Default::default()
    }
}

/// An Outlook file's copy goes beside it, and the dialog says so; elsewhere when its folder can't
/// be written; the copy made there before is opened, and a file changed since asks whether to
/// read what's new into it or open it as it was.
#[test]
fn an_outlook_files_copy_is_beside_it_and_found_again() {
    let (mut a, _) = app("import-beside");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let path = "D:/Mail/Old.pst";
    let facts = |copy: &str, changed: bool, elsewhere: bool| DataFileFacts {
        kind: DataFileKind::Pst,
        messages: 40,
        folders: 3,
        estimate: 3 << 20,
        need: if copy.is_empty() { 4 << 20 } else { 0 },
        free: Some(8 << 30),
        destination: if elsewhere { "C:/Users/me/Documents/MailCraft Files".into() } else { "D:/Mail".into() },
        elsewhere,
        copy: copy.into(),
        copy_changed: changed,
        copy_rereadable: true,
        ..Default::default()
    };
    let show = |a: &mut MailApp, f: DataFileFacts| {
        a.session.apply(MailEvent::DataFileInspected { path: path.into(), facts: Box::new(f) });
        a.ui.dialog = Some(Dialog::OpenDataFile { path: path.into() });
        drawn(&ctx, a)
    };
    let texts = show(&mut a, facts("", false, false));
    assert!(has(&texts, "beside the file, about 3.0 MB, in D:/Mail. The file itself is never changed."), "{texts:?}");
    assert!(has(&texts, "Import"));
    let texts = show(&mut a, facts("", false, true));
    assert!(has(&texts, "This file's folder can't be written"), "{texts:?}");
    let texts = show(&mut a, facts("D:/Mail/Old.mailcraft", false, false));
    assert!(has(&texts, "with what was changed in MailCraft: D:/Mail/Old.mailcraft") && has(&texts, "Open"), "{texts:?}");
    assert!(!has(&texts, "The file has changed") && !has(&texts, "Free there"), "{texts:?}");
    let texts = show(&mut a, facts("D:/Mail/Old.mailcraft", true, false));
    assert!(has(&texts, "The file has changed since MailCraft read it."), "{texts:?}");
    assert!(has(&texts, "Read the changes in") && has(&texts, "Open as it was"), "{texts:?}");
    // A copy with no note of what came in from the file: opened as it was only.
    let texts = show(&mut a, DataFileFacts { copy_rereadable: false, ..facts("D:/Mail/Old.mailcraft", true, false) });
    assert!(has(&texts, "its changes can't be read in") && has(&texts, "Open as it was"), "{texts:?}");
    assert!(!has(&texts, "Read the changes in"), "{texts:?}");
    // A copy that's an account in another data folder: said which, and taken over only when asked.
    let held = |changed: bool| DataFileFacts { copy_held_by: "E:/Other MailCraft".into(), ..facts("D:/Mail/Old.mailcraft", changed, false) };
    let texts = show(&mut a, held(false));
    assert!(has(&texts, "It's an account in another MailCraft data folder: E:/Other MailCraft"), "{texts:?}");
    assert!(has(&texts, "Take it over") && has(&texts, "Import another copy") && !has(&texts, "Take it over and read"), "{texts:?}");
    let texts = show(&mut a, held(true));
    assert!(has(&texts, "Take it over and read the changes in") && !has(&texts, "Open as it was"), "{texts:?}");
}

/// What the folder pane's outline of the folders still to come costs a frame, for a plan of
/// 3,000 folders of which all but ten are in; and a fingerprint of what it draws (the same
/// before and after a change that only makes it faster). Run in release under the machine's lock:
/// `cargo test --release -p mailcraft-ui-egui --lib measure_import_outline -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_import_outline() {
    use std::hash::{Hash, Hasher};
    let (mut a, _) = app("measure-import-outline");
    let ctx = egui::Context::default();
    let id = import(&mut a);
    let plan: Vec<PlannedFolder> = (0..3000)
        .map(|n| PlannedFolder { path: format!("Projects/Folder {:04}/Part {}", n / 10, n % 10), name: format!("Part {n}"), items: 1 })
        .collect();
    a.session.apply(MailEvent::ImportPlanned { account: id.clone(), folders: plan.clone() });
    let base = a.session.accounts[0].folders.first().cloned().unwrap();
    let have: Vec<mailcraft_engine::model::Folder> =
        plan.iter().skip(10).map(|p| mailcraft_engine::model::Folder { path: p.path.clone(), ..base.clone() }).collect();
    let t = crate::theme::Tokens::light();
    let outline = |a: &MailApp| {
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(260.0, 900.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| crate::app::importing::outline(&a.session, &t, ui, &id, &have));
        out.textures_delta.clear();
        texts_in(&out.shapes)
    };
    let drawn = outline(&a);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for d in &drawn {
        (&d.text, d.rect.min.x.to_bits(), d.rect.min.y.to_bits()).hash(&mut h);
    }
    let started = std::time::Instant::now();
    for _ in 0..50 {
        let _ = outline(&a);
    }
    let each = started.elapsed().as_secs_f64() * 1000.0 / 50.0;
    println!("MEASURE import outline, 3000 planned, 2990 in: {each:.3} ms a frame; drawn {} texts, {:016x}", drawn.len(), h.finish());
}

/// Services whose Save as dialog hands over one path.
struct SavesAs(std::path::PathBuf);

impl crate::Services for SavesAs {
    stub_services!(clock, pick_files, open_path);
    fn save_path(&mut self, _: &str) -> Option<std::path::PathBuf> {
        Some(self.0.clone())
    }
}

/// Issue #360: File › Open & Export's New data file makes an empty data file where it's saved, a
/// name given without its ending taking `.mailcraft`: a mailbox of its own on this computer, in
/// the folder pane at once, the File page closed.
#[test]
fn a_new_data_file_is_made_where_its_saved() {
    let dir = scratch("new-data-file-window");
    let store = scratch_store(Store::open_packed(dir.join("app"), dir.join("MailCraft Files")).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let s = Session::open(Some(store), Clock::new(NOW, 0));
    let mut a = MailApp::new(s, Box::new(NullBackend), Box::new(SavesAs(dir.join("Kept mail"))));
    let ctx = egui::Context::default();
    a.act(Action::Backstage(crate::backstage::Page::Open));
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Make a data file") && has(&texts, "New data file…"), "{texts:?}");
    a.act(Action::NewDataFile);
    assert!(dir.join("Kept mail.mailcraft").is_file(), "made where it was saved, its ending added: {:?}", a.session.notices);
    assert!(a.ui.backstage.is_none(), "the File page closes");
    assert!(a.session.accounts.iter().any(|x| x.config.name == "Kept mail" && x.is_data_file()));
    assert!(has(&drawn(&ctx, &mut a), "Kept mail"), "in the folder pane");

    // Where mail isn't kept in data files (the sample mailbox's cache), it isn't offered.
    let (mut a, _) = app("new-data-file-no-files");
    a.act(Action::Backstage(crate::backstage::Page::Open));
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Open data file…") && !has(&texts, "New data file…"), "{texts:?}");
}
