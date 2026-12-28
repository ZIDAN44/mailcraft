//! UI tests: how much a list holds, said under its name, and a folder's, said on hover (issue
//! #441: the status bar said it before 0.43); and one of a thing, said as one.

use mailcraft_engine::model::FolderRole;

use super::*;

/// The window's texts, at its usual size.
fn texts(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) -> Vec<Drawn> {
    drawn_with(ctx, a, egui::vec2(1280.0, 800.0), events)
}

/// The app, its first frames drawn.
fn shown(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    a.session.prefs.animations = false;
    for _ in 0..3 {
        texts(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

#[test]
fn the_list_says_how_much_it_holds_and_how_many_are_selected() {
    let (mut a, ctx) = shown("list-counts");
    let Some(inbox) = a.session.accounts[0].folders.iter().find(|f| f.path == "INBOX").cloned() else { panic!("the sample's Inbox") };
    assert!(inbox.total > inbox.unread && inbox.unread > 0, "{} of {}", inbox.unread, inbox.total);
    let said = format!("{} items · {} unread", inbox.total, inbox.unread);
    let drawn = texts(&ctx, &mut a, vec![]);
    let Some(name) = drawn.iter().rfind(|d| d.text == "Inbox" && d.rect.min.x > 230.0) else { panic!("the list's name: {drawn:?}") };
    let Some(counts) = drawn.iter().find(|d| d.text == said) else { panic!("{said}: {drawn:?}") };
    assert!(counts.rect.min.y >= name.rect.max.y - 1.0 && (counts.rect.min.x - name.rect.min.x).abs() < 1.0, "under the name: {counts:?} {name:?}");

    // Mail on its server and not kept here counts too: the folder's, not the list's.
    if let Some(f) = a.session.accounts[0].folders.iter_mut().find(|f| f.path == "INBOX") {
        f.total = 1234;
    }
    assert!(texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == format!("1,234 items · {} unread", inbox.unread)));

    // Several selected: how many.
    let keys: Vec<String> = a.session.list.iter().take(2).map(|m| m.key.to_id()).collect();
    a.run("list.select", json!({"key": keys[0]}));
    a.run("list.select", json!({"key": keys[1], "add": true}));
    assert!(texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == "2 selected"));

    // The single-line list: after its name, on its one line.
    a.run("view.singleLine", json!({"on": true}));
    a.run("list.select", json!({"key": keys[0]}));
    let drawn = texts(&ctx, &mut a, vec![]);
    let line = format!("Inbox1,234 items · {} unread", inbox.unread);
    assert!(drawn.iter().any(|d| d.text == line), "{line}: {drawn:?}");
}

#[test]
fn a_folder_says_how_much_it_holds_on_hover() {
    let (mut a, ctx) = shown("folder-counts");
    let Some(sent) = a.session.accounts[0].folders.iter().find(|f| f.role == FolderRole::Sent).cloned() else { panic!("the sample's Sent Items") };
    assert!(sent.total > 0);
    let said = crate::list::items(sent.total, 0);
    let drawn = texts(&ctx, &mut a, vec![]);
    assert!(!drawn.iter().any(|d| d.text == said), "not until hovered");
    let Some(row) = drawn.iter().rfind(|d| d.text == "Sent Items" && d.rect.min.x < 230.0).map(|d| d.rect.center()) else { panic!("{drawn:?}") };
    texts(&ctx, &mut a, vec![Event::PointerMoved(row)]);
    let mut seen = false;
    for _ in 0..80 {
        seen |= texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == said);
    }
    assert!(seen, "{said} on hover");
}

/// Services whose folder picker hands over one folder.
struct PicksFolder(std::path::PathBuf);

impl crate::Services for PicksFolder {
    stub_services!();
    fn pick_folder(&mut self) -> Option<std::path::PathBuf> {
        Some(self.0.clone())
    }
}

/// One of a thing isn't said as several ("1 tasks"): the Tasks pane's count, the Notes pane's
/// (over the notes with the folder pane minimized), a note's files on hover, and the notice that
/// a message's attachments are saved.
#[test]
fn one_is_not_said_as_several() {
    for n in [1, 2] {
        let of = |what: &str| if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") };
        let (mut a, dir) = app(&format!("counts-of-{n}"));
        a.session.prefs.animations = false;
        for p in a.session.pim.values_mut() {
            p.tasks.truncate(n);
            p.notes.truncate(n);
            for (i, note) in p.notes.iter_mut().enumerate() {
                let files = if i == 0 { n } else { 0 };
                note.note.files = (0..files).map(|f| format!("ATTACH;ENCODING=BASE64;VALUE=BINARY;X-FILENAME=\"{f}.txt\":SGk=")).collect();
            }
        }
        let ctx = egui::Context::default();
        let said = |a: &mut MailApp, what: &str| {
            texts(&ctx, a, vec![]);
            let drawn = texts(&ctx, a, vec![]);
            assert!(drawn.iter().any(|d| d.text == of(what)), "{}: {drawn:?}", of(what));
            drawn
        };
        a.run("view.tasks", json!({}));
        said(&mut a, "task");
        a.run("view.notes", json!({}));
        said(&mut a, "note");
        a.run("view.folderPane", json!({"minimized": true}));
        let drawn = said(&mut a, "note");

        let Some(files) = drawn.iter().find(|d| d.text == n.to_string()).map(|d| d.rect.center()) else { panic!("the note's files: {drawn:?}") };
        texts(&ctx, &mut a, vec![Event::PointerMoved(files)]);
        assert!((0..80).any(|_| texts(&ctx, &mut a, vec![]).iter().any(|d| d.text == of("attachment"))), "on hover, {n}");

        let names = (0..n).map(|f| (format!("{f}.txt"), "text/plain", b"Hi".to_vec())).collect();
        let message = with_files(&mut a, 9950, names);
        a.run("list.open", json!({"key": message.to_id()}));
        let to = dir.join("saved");
        std::fs::create_dir_all(&to).unwrap();
        a.services = Box::new(PicksFolder(to.clone()));
        a.act(crate::Action::SaveAll);
        let notice = format!("Saved {} in {}", of("attachment"), to.display());
        assert!(a.session.notices.iter().any(|n| n.text == notice), "{notice}: {:?}", a.session.notices);
    }
}
