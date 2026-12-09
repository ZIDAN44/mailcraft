//! What every screen says and where, and how typical messages are drawn, against what was saved
//! from the last change (#419). The other tests check what each was written for; these catch what
//! a change wasn't meant to touch: the work days back to front (#339), a guest no longer a chip
//! (#378), a form's answers drawn in lines, white words on a pale box.
//!
//! A change meant to show differently saves them again, and the commit shows what changed:
//! `MAILCRAFT_SNAPSHOTS=save cargo test -p mailcraft-ui-egui snapshots`. Read that diff: a screen
//! in it the change wasn't about is a bug it brought. Drawn with egui's own fonts, so the same on
//! every computer; compared on Windows, as the buttons' order and the keys' names are the system's.

use super::*;
use crate::backstage::{Backstage, Page, Section};

const SIZE: egui::Vec2 = egui::vec2(1400.0, 900.0);

/// A text drawn: its words, where, its colour, and the colour of the box it's on.
struct Words {
    text: String,
    rect: egui::Rect,
    ink: egui::Color32,
    on: egui::Color32,
}

/// The texts a frame draws, each with what's behind it: the last box drawn before it that holds
/// its start.
fn words(ctx: &egui::Context, a: &mut MailApp) -> Vec<Words> {
    fn walk(shape: &egui::Shape, clip: egui::Rect, boxes: &mut Vec<(egui::Rect, egui::Color32)>, out: &mut Vec<Words>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, boxes, out)),
            egui::Shape::Rect(r) if r.fill.a() == 255 => boxes.push((r.rect.intersect(clip), r.fill)),
            egui::Shape::Text(t) if !t.galley.job.text.trim().is_empty() => {
                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                let at = rect.left_center() + egui::vec2(1.0, 0.0);
                if !clip.intersects(rect) {
                    return;
                }
                let look = t.galley.job.sections.iter().find(|s| !s.byte_range.is_empty()).map(|s| &s.format);
                let own = look.map(|f| f.color);
                let highlight = look.map(|f| f.background).filter(|c| c.a() == 255);
                let ink = t.override_text_color.or(own.filter(|c| *c != egui::Color32::PLACEHOLDER)).unwrap_or(t.fallback_color);
                let on = highlight.or_else(|| boxes.iter().rfind(|(r, _)| r.contains(at)).map(|(_, c)| *c)).unwrap_or_default();
                out.push(Words { text: t.galley.job.text.clone(), rect, ink, on });
            }
            _ => {}
        }
    }
    let out = sized_frame(ctx, a, SIZE, vec![]);
    let (mut boxes, mut texts) = (Vec::new(), Vec::new());
    for s in &out.shapes {
        walk(&s.shape, s.clip_rect, &mut boxes, &mut texts);
    }
    texts
}

/// The words a line at a time, as they're read: those on one line side by side, from the left.
fn lines(mut words: Vec<Words>) -> Vec<Vec<Words>> {
    words.sort_by(|a, b| a.rect.center().y.total_cmp(&b.rect.center().y));
    let mut rows: Vec<Vec<Words>> = Vec::new();
    for w in words {
        match rows.last_mut().filter(|r| r.first().is_some_and(|f| (f.rect.center().y - w.rect.center().y).abs() < 5.0)) {
            Some(row) => row.push(w),
            None => rows.push(vec![w]),
        }
    }
    for r in &mut rows {
        r.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
    }
    rows
}

/// What's the computer's or the version's, not the screen's.
fn steady(text: &str, dir: &std::path::Path) -> String {
    let text = text.replace(&*dir.to_string_lossy(), "<data>").replace(env!("CARGO_PKG_VERSION"), "<version>");
    text.replace('\n', " / ").trim().to_string()
}

/// `now` against the snapshot `name`, or saved as it.
fn compare(name: &str, now: &str) {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/snapshots").join(format!("{name}.txt"));
    if std::env::var("MAILCRAFT_SNAPSHOTS").is_ok_and(|v| v == "save") {
        std::fs::write(&file, now).unwrap();
        return;
    }
    let saved = std::fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    if saved == now {
        return;
    }
    let (was, is): (Vec<&str>, Vec<&str>) = (saved.lines().collect(), now.lines().collect());
    let at = was.iter().zip(&is).position(|(a, b)| a != b).unwrap_or(was.len().min(is.len()));
    let screen = is.iter().take(at + 1).rfind(|l| l.starts_with("## ")).copied().unwrap_or_default();
    panic!(
        "{name}: {screen} isn't as it was, line {}:\n  was {:?}\n  now {:?}\nMeant? Save it again (see the top of tests/snapshots.rs) and read the diff.",
        at + 1,
        was.get(at),
        is.get(at)
    );
}

/// A window drawn until it has settled, nothing moving.
fn settled(a: &mut MailApp) -> egui::Context {
    let ctx = egui::Context::default();
    a.session.prefs.animations = false;
    for _ in 0..4 {
        words(&ctx, a);
    }
    ctx
}

/// Everything `a` says now, under `name`, but what was `behind` it.
fn screen(out: &mut String, name: &str, a: &mut MailApp, dir: &std::path::Path, behind: &[Words]) {
    let ctx = settled(a);
    let mut now = words(&ctx, a);
    now.retain(|w| !behind.iter().any(|b| b.text == w.text && b.rect == w.rect));
    out.push_str(&format!("## {name}\n"));
    for row in lines(now) {
        out.push_str(&row.iter().map(|w| steady(&w.text, dir)).collect::<Vec<_>>().join(" | "));
        out.push('\n');
    }
    out.push('\n');
}

#[test]
#[cfg_attr(not(windows), ignore = "the buttons' order and the keys' names are Windows'")]
fn every_view_says_what_it_did() {
    let mut out = String::new();
    let open = json!({"key": "sample:1:1:INBOX"});
    let views: [(&str, &[(&str, serde_json::Value)]); 17] = [
        ("mail", &[("list.open", open.clone())]),
        ("mail, reading pane below", &[("view.readingPane", json!({"value": "bottom"})), ("list.open", open.clone())]),
        ("mail, single line", &[("view.readingPane", json!({"value": "off"})), ("view.singleLine", json!({}))]),
        ("mail, conversations", &[("view.conversations", json!({})), ("list.open", open.clone())]),
        ("mail, To-Do Bar", &[("view.todoBar", json!({})), ("list.open", open.clone())]),
        ("mail, two accounts", &[("account.add", json!({"email": "zoe@studio.example", "local": true})), ("folder.unified", json!({}))]),
        ("a reply", &[("list.open", open.clone()), ("mail.reply", json!({}))]),
        ("a search", &[("search.run", json!({"query": "storyboard"}))]),
        ("calendar, day", &[("view.calendar", json!({})), ("calendar.view", json!({"mode": "day"}))]),
        ("calendar, work week", &[("view.calendar", json!({})), ("calendar.view", json!({"mode": "workWeek"}))]),
        ("calendar, week", &[("view.calendar", json!({})), ("calendar.view", json!({"mode": "week"}))]),
        ("calendar, month", &[("view.calendar", json!({})), ("calendar.view", json!({"mode": "month"}))]),
        ("calendar, schedule", &[("view.calendar", json!({})), ("calendar.view", json!({"mode": "schedule"}))]),
        ("people", &[("view.people", json!({}))]),
        ("tasks", &[("view.tasks", json!({}))]),
        ("notes", &[("view.notes", json!({}))]),
        ("no accounts", &[("account.remove", json!({"account": "sample"}))]),
    ];
    for (name, commands) in views {
        let (mut a, dir) = app("snapshot-view");
        for (id, params) in commands {
            a.session.run(id, params).unwrap_or_else(|e| panic!("{name}: {id}: {e}"));
        }
        screen(&mut out, name, &mut a, &dir, &[]);
    }
    for tab in [crate::RibbonTab::SendReceive, crate::RibbonTab::View] {
        let (mut a, dir) = app("snapshot-tab");
        a.ui.tab = tab;
        screen(&mut out, &format!("ribbon, {tab:?}"), &mut a, &dir, &[]);
    }
    for page in [Page::Info, Page::Open, Page::About] {
        let (mut a, dir) = app("snapshot-file");
        a.ui.backstage = Some(Backstage::new(page));
        let mut said = String::new();
        screen(&mut said, &format!("File, {page:?}"), &mut a, &dir, &[]);
        // About ends with the credits of the fonts and dictionaries built in, which are the
        // build's: GitHub's has them, one without CRAFT_FONTS_DIR and CRAFT_I18N_DIR doesn't.
        let credits = ["\nFonts\n", "\nSpelling dictionaries\n"].iter().filter_map(|c| said.find(c)).min();
        if let Some(at) = credits.filter(|_| page == Page::About) {
            said.truncate(at);
            said.push_str("\n\n");
        }
        out.push_str(&said);
    }
    for section in Section::ALL {
        let (mut a, dir) = app("snapshot-options");
        let mut b = Backstage::new(Page::Options);
        b.section = section;
        a.ui.backstage = Some(b);
        screen(&mut out, &format!("File, Options, {}", section.label()), &mut a, &dir, &[]);
    }
    compare("views", &out);
}

#[test]
#[cfg_attr(not(windows), ignore = "the buttons' order and the keys' names are Windows'")]
fn every_dialog_says_what_it_did() {
    let mut out = String::new();
    let (mut a, _) = app("snapshot-count");
    for i in 0..crate::screens::count(&mut a) {
        let (mut a, dir) = app("snapshot-dialog");
        // What's behind it is the views' snapshot's.
        let ctx = settled(&mut a);
        let behind: Vec<Words> = words(&ctx, &mut a);
        let d = crate::screens::dialog(&mut a, i).unwrap_or_else(|| panic!("dialog {i}"));
        let kind: String = format!("{d:?}").chars().take_while(char::is_ascii_alphanumeric).collect();
        a.act(crate::Action::Dialog(d));
        screen(&mut out, &format!("{i} {kind}"), &mut a, &dir, &behind);
    }
    compare("dialogs", &out);
}

/// The messages in `snapshots/mail`, each as mail of a kind people get, in the reading pane, light
/// and dark: their words a line at a time, where each starts, and their colour on what's behind.
#[test]
#[cfg_attr(not(windows), ignore = "drawn the same everywhere; compared with the others")]
fn typical_messages_are_drawn_as_they_were() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/snapshots/mail");
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).collect();
    files.sort();
    let mut out = String::new();
    for file in files {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        let html = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n").replace('\n', "\r\n");
        for dark in [false, true] {
            let (mut a, _) = app("snapshot-mail");
            // In the place of one of the sample's.
            let (key, subject) = a.session.list.first().map(|m| (m.key.clone(), m.subject.clone())).unwrap();
            let head = "From: Ana Lima <ana@soundlab.example>\r\nTo: riley@studio.example\r\nDate: Mon, 12 Oct 2026 10:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: 8bit";
            let raw = format!("{head}\r\nSubject: {subject}\r\n\r\n{html}");
            a.session.store.clone().unwrap().write_body(&key, raw.as_bytes()).unwrap();
            a.run("list.open", json!({"key": key.to_id()}));
            a.ui.dark = Some(dark);
            let ctx = settled(&mut a);
            let drawn = words(&ctx, &mut a);
            let subject = drawn.iter().filter(|w| w.text == subject).map(|w| w.rect).max_by(|a, b| a.height().total_cmp(&b.height())).unwrap();
            let body = drawn.into_iter().filter(|w| w.rect.left() > subject.left() - 4.0 && w.rect.top() > subject.bottom() + 60.0).collect();
            out.push_str(&format!("## {name}, {}\n", if dark { "dark" } else { "light" }));
            for row in lines(body) {
                for w in row {
                    let (ink, on) = ([w.ink.r(), w.ink.g(), w.ink.b()], [w.on.r(), w.on.g(), w.on.b()]);
                    // Whatever was saved: never words that can't be read, nor a table drawn in lines.
                    assert!(crate::theme::contrast(ink, on) >= 2.5, "{name}, dark {dark}: {:?} is {ink:x?} on {on:x?}", w.text);
                    assert!(!w.text.contains(['─', '│', '┬', '┴']), "{name}: {:?}", w.text);
                    let x = (w.rect.left() - subject.left()).round();
                    let hex = |c: [u8; 3]| c.map(|v| format!("{v:02x}")).concat();
                    out.push_str(&format!("{x:>4} {} on {}  {}\n", hex(ink), hex(on), w.text.trim()));
                }
            }
            out.push('\n');
        }
    }
    compare("messages", &out);
}
