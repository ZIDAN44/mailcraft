//! What's drawn, looked at as a reader would: text cut by its room's edge, and two texts drawn
//! over one another. In a small window and in languages with long words, where both happened.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use serde_json::json;

use super::*;

thread_local! {
    /// The window's size for the frames drawn on this thread.
    pub(crate) static SIZE: Cell<egui::Vec2> = const { Cell::new(egui::vec2(1280.0, 800.0)) };
    /// The language they're drawn in ("": as the app has it).
    static LANG: Cell<&'static str> = const { Cell::new("") };
    /// What a tour found, while one is looking: the finding, and the frame it was first in.
    static FOUND: RefCell<Option<BTreeMap<String, String>>> = const { RefCell::new(None) };
    static FRAME: Cell<usize> = const { Cell::new(0) };
}

/// The smallest window MailCraft goes to.
const SMALL: egui::Vec2 = crate::MIN_WINDOW_SIZE;

/// Frames in a window of `size`, in `lang` ("": as the app has it), until the test ends.
pub(crate) struct Dressed;

impl Dressed {
    pub(crate) fn new(size: egui::Vec2, lang: &'static str) -> Self {
        SIZE.with(|s| s.set(size));
        LANG.with(|l| l.set(lang));
        Self
    }
}

impl Drop for Dressed {
    fn drop(&mut self) {
        SIZE.with(|s| s.set(egui::vec2(1280.0, 800.0)));
        LANG.with(|l| l.set(""));
        crate::i18n::set_current(crate::i18n::Lang::EN);
    }
}

pub(crate) fn dress(app: &mut MailApp) {
    let lang = LANG.with(Cell::get);
    if !lang.is_empty() {
        app.ui.language = lang.into();
    }
}

/// A line of text as drawn: its letters' reach, and the room it's cut to.
struct Piece {
    text: String,
    ink: egui::Rect,
    clip: egui::Rect,
}

fn pieces(shapes: &[egui::epaint::ClippedShape]) -> Vec<Piece> {
    fn walk(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<Piece>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            egui::Shape::Text(t) if t.opacity_factor > 0.0 => {
                for r in &t.galley.rows {
                    let ink = r.row.glyphs.iter().filter(|g| !g.chr.is_whitespace()).map(|g| (g.pos.x, g.max_x()));
                    let (l, rt) = ink.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), (a, b)| (l.min(a), r.max(b)));
                    if l >= rt {
                        continue;
                    }
                    let top = t.pos.y + r.pos.y;
                    let ink = egui::Rect::from_x_y_ranges(t.pos.x + r.pos.x + l..=t.pos.x + r.pos.x + rt, top..=top + r.row.size.y);
                    out.push(Piece { text: r.row.glyphs.iter().map(|g| g.chr).collect(), ink, clip });
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in shapes {
        walk(&s.shape, s.clip_rect, &mut out);
    }
    out
}

/// What reads badly in a frame: `cut` text (its letters run past the edge of its room, so it
/// stops mid-letter with no "…"), and text drawn `over` other text in the same room.
fn findings(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let all = pieces(shapes);
    let mut out = Vec::new();
    for p in &all {
        let seen = p.ink.intersect(p.clip);
        if seen.width() > 0.0 && seen.height() > 2.0 && (p.ink.min.x < p.clip.min.x - 1.5 || p.ink.max.x > p.clip.max.x + 1.5) {
            out.push(format!("cut {:?}: {:?} in {:?}", p.text.chars().take(50).collect::<String>(), p.ink.x_range(), p.clip.x_range()));
        }
    }
    for (i, a) in all.iter().enumerate() {
        for b in all.iter().skip(i + 1).filter(|b| a.clip == b.clip && a.text != b.text) {
            let both = a.ink.intersect(b.ink).intersect(a.clip);
            if both.width() > 3.0 && both.height() > 4.0 {
                let short = |p: &Piece| p.text.chars().take(30).collect::<String>();
                out.push(format!("over {:?} / {:?}: {:?} and {:?}", short(a), short(b), a.ink, b.ink));
            }
        }
    }
    out
}

/// Every frame the tests draw comes by here; a tour that's looking keeps what it finds.
pub(crate) fn look(app: &MailApp, shapes: &[egui::epaint::ClippedShape]) {
    let n = FRAME.with(|f| {
        f.set(f.get() + 1);
        f.get()
    });
    FOUND.with(|found| {
        if let Some(found) = found.borrow_mut().as_mut() {
            let dialog = app.ui.dialog.as_ref().map(|d| format!("{d:?}").chars().take(28).collect::<String>()).unwrap_or_default();
            for f in findings(shapes) {
                found.entry(f).or_insert_with(|| format!("frame {n} {dialog}"));
            }
        }
    });
}

/// The frame as it is once it has settled (the ribbon fits itself over a frame or two), and
/// what reads badly in it.
fn settled(ctx: &egui::Context, a: &mut MailApp) -> (Vec<Piece>, Vec<String>) {
    for _ in 0..4 {
        frame(ctx, a, vec![]);
    }
    dress(a);
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE.with(Cell::get))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| a.ui(ui));
    out.textures_delta.clear();
    (pieces(&out.shapes), findings(&out.shapes))
}

fn first_message(a: &MailApp) -> String {
    a.session.list.first().map(|m| m.key.to_id()).unwrap_or_default()
}

/// A frame in a window `w` wide and 800 tall (not dressed or looked at, as [`frame`]'s are).
fn sized(ctx: &egui::Context, a: &mut MailApp, w: f32) {
    sized_frame(ctx, a, egui::vec2(w, 800.0), vec![]);
}

/// In the smallest window the message read keeps a width it can be read in: the folders and the
/// list give way. It was a strip a word wide ("Storyboa / rd"), and a reply written there had a
/// ribbon of one button a row.
#[test]
fn a_small_window_keeps_room_to_read_and_write() {
    let _dressed = Dressed::new(SMALL, "de");
    let (mut a, _) = app("layout-small");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let k = first_message(&a);
    a.run("list.open", json!({"key": k}));
    let (drawn, found) = settled(&ctx, &mut a);
    let subject = a.session.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.subject.clone()).unwrap_or_default();
    let first_words: String = subject.split(' ').take(2).collect::<Vec<_>>().join(" ");
    assert!(first_words.contains(' '), "{subject:?}");
    // Right of the list (which shows the subject too), in a pane wide enough for words.
    let pane = drawn.iter().filter(|p| p.ink.min.x > 440.0 && p.text.starts_with(&first_words)).count();
    assert_eq!(pane, 1, "the subject's words whole in the pane: {found:?}");
    assert!(found.is_empty(), "{found:?}");
    // A reply there: the ribbon's rows one under the other, no room between them.
    // As on the desktop, where a message can go to a window of its own: Pop out is drawn.
    ctx.set_embed_viewports(false);
    a.run("mail.reply", json!({}));
    let (drawn, found) = settled(&ctx, &mut a);
    // Save draft and its row aren't under Discard and Pop out (a text box may be cut: it scrolls).
    let over: Vec<_> = found.iter().filter(|f| f.starts_with("over")).collect();
    assert!(over.is_empty(), "{over:?}");
    let top = |name: &str| drawn.iter().find(|p| p.text == crate::i18n::t(name)).map(|p| p.ink.min.y);
    // The ribbon's buttons on one row (their words given up as it needs), or the next at the
    // start of the next row: the font size's box and the words still drawn no further apart
    // than that.
    let bold = top("11").expect("the ribbon is drawn");
    for name in ["Attach file", "Link"] {
        let apart = top(name).map_or(0.0, |y| y - bold);
        assert!((0.0..=40.0).contains(&apart), "{name}: rows {apart} apart");
    }
}

/// The calendar, tasks, people and the File page in the smallest window, in languages with long
/// words: nothing cut mid-letter, nothing over anything else.
#[test]
fn the_other_pages_fit_a_small_window() {
    for lang in ["fr", "de", "ru"] {
        let _dressed = Dressed::new(SMALL, lang);
        let (mut a, _) = app(&format!("layout-pages-{lang}"));
        let ctx = egui::Context::default();
        // Mail first: the folder pane is at its narrowest from there on.
        frame(&ctx, &mut a, vec![]);
        for (page, cmd) in [("calendar", "view.calendar"), ("tasks", "view.tasks"), ("people", "view.people")] {
            a.run(cmd, json!({}));
            let (drawn, found) = settled(&ctx, &mut a);
            assert!(found.is_empty(), "{lang} {page}: {found:?}");
            // The A–Z index beside the people: all of it above the status bar, within reach.
            if page == "people" {
                let index: Vec<_> = drawn.iter().filter(|p| p.text.chars().count() == 1 && p.text.chars().all(|c| c.is_ascii_lowercase())).collect();
                assert!(!index.is_empty(), "{lang}: the index is drawn");
                assert!(index.iter().all(|p| p.ink.max.y <= p.clip.max.y && p.ink.max.y < SMALL.y - 26.0), "{lang}: the index fits its height");
            }
        }
        a.run("view.calendar", json!({}));
        let (drawn, _) = settled(&ctx, &mut a);
        let all_day = crate::i18n::t("All day");
        assert!(drawn.iter().any(|p| p.text == all_day && p.ink.min.x >= p.clip.min.x), "{lang}: {all_day:?} whole");
        a.run("view.mail", json!({}));
        a.act(crate::Action::Backstage(crate::backstage::Page::Info));
        let (_, found) = settled(&ctx, &mut a);
        assert!(found.is_empty(), "{lang} File: {found:?}");
    }
}

/// A message opened by a command is brought into view in the list (it stayed out of sight,
/// below the rows shown); and a notice is in the corner where lines end, the left one in Arabic.
#[test]
fn an_opened_message_and_a_notice_are_where_they_are_looked_for() {
    let _dressed = Dressed::new(SMALL, "ar");
    let (mut a, _) = app("layout-opened");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let last = a.session.list.last().cloned().unwrap();
    let start: String = last.subject.chars().take(8).collect();
    let in_list = |drawn: &[Piece]| drawn.iter().any(|p| p.clip.width() < 295.0 && p.text.contains(&start) && p.ink.max.y <= p.clip.max.y);
    let (drawn, _) = settled(&ctx, &mut a);
    assert!(!in_list(&drawn), "the last message starts out of sight: {start:?}");
    a.run("list.open", json!({"key": last.key.to_id()}));
    // The list glides there over some frames.
    for _ in 0..12 {
        settled(&ctx, &mut a);
    }
    let (drawn, _) = settled(&ctx, &mut a);
    let seen: Vec<_> = drawn.iter().filter(|p| p.text.contains(&start)).map(|p| (p.ink, p.clip)).collect();
    assert!(in_list(&drawn), "opened, it's in view in the list: {seen:?}");
    a.session.notice("Archive.pst: 100 messages imported", false);
    let (drawn, _) = settled(&ctx, &mut a);
    let notice = drawn.iter().find(|p| p.text.starts_with("Archive.pst")).map(|p| p.ink);
    assert!(notice.is_some_and(|r| r.max.x < SMALL.x / 2.0), "{notice:?}");
}

/// A message in a window of its own: its toolbar fits the window, its last buttons without
/// their labels when it must (in French "Imprimer" ran under "Fermer", and what came after was
/// cut by the window's edge).
#[test]
fn a_message_windows_toolbar_fits() {
    let _dressed = Dressed::new(egui::vec2(900.0, 600.0), "fr");
    let (mut a, _) = app("layout-window");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let k = first_message(&a);
    a.run("message.popOut", json!({"key": k}));
    let (drawn, found) = settled(&ctx, &mut a);
    assert!(drawn.iter().any(|p| p.text == crate::i18n::t("Reply all")), "the window's toolbar is drawn");
    assert!(found.is_empty(), "{found:?}");
}

/// A subject of two thousand characters is a few lines over its message, not the whole pane;
/// and a conversation's messages in the pane keep clear of their times.
#[test]
fn a_long_subject_and_a_conversation_keep_their_room() {
    let _dressed = Dressed::new(SMALL, "en");
    let (mut a, _) = app("layout-subject");
    let store = a.session.store.clone().unwrap();
    let long = "long subject words ".repeat(120);
    let key = MessageKey { account: "sample".into(), folder: "Archive".into(), validity: 1, uid: 1 };
    store.write_body(&key, format!("Subject: {long}\r\n\r\nbody\r\n").as_bytes()).unwrap();
    archive_of(&mut a, vec![Summary { key: key.clone(), subject: long.clone(), date: NOW - 3600, ..Default::default() }]);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("list.open", json!({"key": key.to_id()}));
    let (drawn, _) = settled(&ctx, &mut a);
    let lines = drawn.iter().filter(|p| p.clip.min.x > 400.0 && p.text.contains("long subject")).count();
    assert!((1..=4).contains(&lines), "{lines} lines of subject");
    assert!(drawn.iter().any(|p| p.text == "body"), "the message is in view under it");
    // The conversation in the sample Inbox, read in the pane.
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.run("view.conversations", json!({"on": true}));
    frame(&ctx, &mut a, vec![]);
    a.run("list.open", json!({"key": first_message(&a)}));
    let (drawn, found) = settled(&ctx, &mut a);
    assert!(drawn.iter().any(|p| p.text.contains("messages in this conversation")), "the conversation is listed");
    assert!(found.is_empty(), "{found:?}");
}

/// A tour of every pane and dialog at three window sizes in five languages, printing what
/// reads badly: `cargo test -p mailcraft-ui-egui layout::tour_findings -- --ignored --nocapture`.
/// Not everything it prints is wrong (a text box scrolls, a frame before the ribbon has fitted).
#[test]
#[ignore = "a probe: prints what it finds"]
fn tour_findings() {
    for (w, h) in [(1320.0, 820.0), (1000.0, 700.0), (760.0, 480.0)] {
        for lang in ["en", "de", "ru", "fr", "ar"] {
            let _dressed = Dressed::new(egui::vec2(w, h), lang);
            FRAME.with(|f| f.set(0));
            FOUND.with(|f| *f.borrow_mut() = Some(BTreeMap::new()));
            tour();
            let found = FOUND.with(|f| f.borrow_mut().take()).unwrap_or_default();
            println!("==== {w}x{h} {lang}: {}", found.len());
            for (k, v) in found {
                println!("{k}   <- {v}");
            }
        }
    }
}

/// Issue #8: the classic ribbon on every tab and module, light and dark, in a wide window and
/// a narrow one (it scrolls rather than dropping labels): drawn without trouble and taller than
/// the simplified one; switched off, the simplified ribbon comes back.
#[test]
fn the_classic_ribbon_draws_every_tab() {
    let (mut a, _) = app("classic-ribbon");
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let simplified = a.ui.ribbon_rect.expect("the ribbon is drawn").height();
    a.run("view.classicRibbon", json!({"on": true}));
    assert!(a.session.prefs.classic_ribbon);
    for dark in [Some(false), Some(true)] {
        a.ui.dark = dark;
        for w in [1280.0, 520.0] {
            for module in ["mail", "calendar", "people", "tasks", "notes"] {
                a.run("view.module", json!({"name": module}));
                for tab in [crate::RibbonTab::Home, crate::RibbonTab::SendReceive, crate::RibbonTab::View] {
                    a.ui.tab = tab;
                    for _ in 0..3 {
                        sized(&ctx, &mut a, w);
                    }
                }
            }
            a.run("view.module", json!({"name": "mail"}));
            a.ui.tab = crate::RibbonTab::Home;
            sized(&ctx, &mut a, w);
            assert!(a.ui.ribbon_rect.unwrap().height() > simplified + 30.0, "{} vs {simplified}", a.ui.ribbon_rect.unwrap().height());
        }
    }
    a.run("view.classicRibbon", json!({}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert!((a.ui.ribbon_rect.unwrap().height() - simplified).abs() < 1.0);
}

/// Not shown in groups, the list has no headings (Today, Yesterday…) between its messages;
/// shown in groups again, the headings are back.
#[test]
fn the_list_without_groups_has_no_headings() {
    let (mut a, _) = app("list-no-groups");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let headings: Vec<&'static str> =
        a.session.rows().iter().filter_map(|r| if let mailcraft_engine::Row::Header(h) = r { Some(*h) } else { None }).collect();
    assert!(headings.len() > 1, "the sample's list has headings: {headings:?}");
    let drawn_headings = |ctx: &egui::Context, a: &mut MailApp| {
        let mut drawn = Vec::new();
        for _ in 0..2 {
            drawn = drawn_text(ctx, a, size);
        }
        drawn.iter().filter(|d| d.seen() && headings.contains(&d.text.as_str())).count()
    };
    assert!(drawn_headings(&ctx, &mut a) > 0, "headings are drawn");
    a.run("view.groups", json!({}));
    assert!(!a.session.prefs.groups);
    assert_eq!(drawn_headings(&ctx, &mut a), 0, "no heading is drawn");
    a.run("view.groups", json!({}));
    assert!(drawn_headings(&ctx, &mut a) > 0, "headings again");
}

/// The ribbon hidden: its buttons go and the list has their room, the tabs stay on the top bar;
/// a click on a tab shows its buttons until a click elsewhere, and Ctrl+F1 brings it back.
#[test]
fn the_ribbon_hides_and_a_tab_shows_it_for_now() {
    let (mut a, _) = app("ribbon-hidden");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let ribbon = a.ui.ribbon_rect.expect("the ribbon is drawn");
    // Where the list's first row is: higher once the ribbon's room is the list's.
    let first_row = |ctx: &egui::Context, a: &mut MailApp| {
        named(ctx, a, SIZE.with(Cell::get))
            .iter()
            .filter(|n| n.role == egui::accesskit::Role::ListItem)
            .filter_map(|n| n.rect)
            .map(|r| r.top())
            .fold(f32::INFINITY, f32::min)
    };
    let row_before = first_row(&ctx, &mut a);
    a.run("view.hideRibbon", json!({}));
    assert!(a.session.prefs.ribbon_hidden);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.ui.ribbon_rect.is_none(), "the ribbon's buttons are gone");
    assert!(a.ui.top_bar_rect.is_some(), "the top bar, with the tabs, stays");
    let row_after = first_row(&ctx, &mut a);
    assert!(row_after < row_before - 20.0, "the list's first row at {row_after}, {row_before} before");
    // A tab shows its buttons, over where they were.
    click_named(&ctx, &mut a, "View");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.tab, crate::RibbonTab::View);
    let shown = a.ui.ribbon_rect.expect("a tab clicked shows the ribbon");
    assert!((shown.height() - ribbon.height()).abs() < 1.0);
    // A click on the ribbon keeps it, one in the window below puts it away.
    click(&ctx, &mut a, egui::pos2(shown.right() - 4.0, shown.center().y));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.ribbon_rect.is_some(), "a click on the ribbon keeps it");
    let size = SIZE.with(std::cell::Cell::get);
    click(&ctx, &mut a, egui::pos2(size.x - 30.0, size.y - 60.0));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.ribbon_rect.is_none(), "a click elsewhere puts it away");
    assert!(a.session.prefs.ribbon_hidden);
    // The same tab clicked twice: shown, then put away.
    click_named(&ctx, &mut a, "Home");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.ribbon_rect.is_some());
    click_named(&ctx, &mut a, "Home");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.ribbon_rect.is_none(), "its tab clicked again puts it away");
    // Ctrl+F1 brings it back for good.
    frame(&ctx, &mut a, vec![key(egui::Key::F1, egui::Modifiers::COMMAND)]);
    for _ in 0..6 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(!a.session.prefs.ribbon_hidden);
    assert!(a.ui.ribbon_rect.is_some());
    // The list under it again (the View tab, picked above, is the one shown: its own height).
    let back = a.ui.ribbon_rect.map_or(0.0, |r| r.bottom());
    assert!(first_row(&ctx, &mut a) > back, "the list under the ribbon");
}

/// The single-line list's head is one line: the folder's name, and on the same line the filter,
/// in a menu named by the one chosen; choosing another there filters the list.
#[test]
fn the_single_line_list_has_its_head_on_one_line() {
    let (mut a, _) = app("single-line-head");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    let title = crate::view_title(&a.session);
    // The filter's menu, and the folder's name where it's drawn on that line (the folder pane has it too).
    let places = |ctx: &egui::Context, a: &mut MailApp, filter: &str| {
        let mut drawn = Vec::new();
        for _ in 0..2 {
            drawn = drawn_text(ctx, a, size);
        }
        let menu = drawn.iter().find(|d| d.text == filter && d.seen()).map(|d| d.rect).unwrap_or_else(|| panic!("{filter} isn't drawn"));
        // (How much the list holds follows the name in the same line, issue #441.)
        let name = drawn
            .iter()
            .filter(|d| d.text.starts_with(&title) && d.seen())
            .map(|d| d.rect)
            .find(|r| r.top() < menu.bottom() && r.bottom() > menu.top());
        (name, menu)
    };
    a.run("view.singleLine", json!({}));
    let (name, filter) = places(&ctx, &mut a, "All");
    let name = name.expect("the folder's name is on the filter's line");
    assert!(filter.left() > name.right(), "the filter after the name: {name:?} {filter:?}");
    // Its menu has the filters.
    click(&ctx, &mut a, filter.center());
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Unread");
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.filter, mailcraft_engine::ListFilter::Unread);
    places(&ctx, &mut a, "Unread");
}

/// The single-line list's head keeps the Inbox's Focused and Other: one of them clicked shows
/// that part of the Inbox, as in the list's usual head.
#[test]
fn the_single_line_list_keeps_focused_and_other() {
    let (mut a, _) = app("single-line-focused");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.focused_inbox = true;
    a.run("view.singleLine", json!({}));
    assert!(a.session.focus_split(), "the sample opens on its Inbox");
    let size = egui::vec2(1280.0, 800.0);
    let seen = |ctx: &egui::Context, a: &mut MailApp, text: &str| {
        let mut drawn = Vec::new();
        for _ in 0..2 {
            drawn = drawn_text(ctx, a, size);
        }
        drawn.iter().any(|d| d.text == text && d.seen())
    };
    assert!(seen(&ctx, &mut a, "Focused") && seen(&ctx, &mut a, "Other"), "Focused and Other on the head's line");
    assert!(!a.session.focus_other);
    click_named(&ctx, &mut a, "Other");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.focus_other, "Other clicked shows the Inbox's other mail");
}

/// Shown for now by a tab while hidden, then kept (Ctrl+F1) and hidden again (Ctrl+F1): it hides,
/// as it would had no tab been clicked.
#[test]
fn the_ribbon_hidden_again_hides_after_a_tab_showed_it() {
    let (mut a, _) = app("ribbon-hidden-again");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("view.hideRibbon", json!({}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "View");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.ribbon_rect.is_some(), "a tab clicked shows it");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![key(egui::Key::F1, egui::Modifiers::COMMAND)]);
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.session.prefs.ribbon_hidden);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.ribbon_rect.is_none(), "hidden again, it's hidden");
}

/// Issue #22: the ribbon's tabs and the search box share the top bar, one row where there were
/// two, with the ribbon's buttons right under it, as tall on every tab and in every module, in a
/// wide window, the narrowest and a narrow one; the File page has the window to itself.
#[test]
fn the_tabs_and_search_share_one_bar() {
    let (mut a, _) = app("one-bar");
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let bar = a.ui.top_bar_rect.expect("the top bar is drawn");
    let ribbon = a.ui.ribbon_rect.expect("the ribbon is drawn");
    assert_eq!(bar.top(), 0.0);
    assert!((bar.height() - crate::app::frame::TOP_BAR_H).abs() < 0.5, "{bar:?}");
    assert!(ribbon.top() >= bar.bottom() && ribbon.top() - bar.bottom() < 8.0, "{bar:?} {ribbon:?}");
    // The bar and the ribbon together: 40 points less than the bar, the tabs and the buttons were.
    assert!(ribbon.bottom() < 82.0, "{ribbon:?}");
    let height = ribbon.height();
    for dark in [Some(false), Some(true)] {
        a.ui.dark = dark;
        for plain in [false, true] {
            a.session.prefs.plain_top_bar = plain;
            for w in [2560.0, 1280.0, 760.0, 520.0] {
                for module in ["mail", "calendar", "people", "tasks", "notes"] {
                    a.run("view.module", json!({"name": module}));
                    for tab in [crate::RibbonTab::Home, crate::RibbonTab::SendReceive, crate::RibbonTab::View] {
                        a.ui.tab = tab;
                        for _ in 0..2 {
                            sized(&ctx, &mut a, w);
                        }
                        let r = a.ui.ribbon_rect.unwrap();
                        assert!((r.height() - height).abs() < 1.0, "{module} {tab:?} at {w}: {} vs {height}", r.height());
                        // Nothing pushed past the window's edge: the narrow one has the box on a
                        // row of its own.
                        assert!((a.ui.top_bar_rect.unwrap().width() - w).abs() < 1.0, "{module} {tab:?} at {w}: {:?}", a.ui.top_bar_rect);
                        assert_eq!(a.ui.bar_two_rows, w < 700.0, "{module} {tab:?} at {w}");
                    }
                }
            }
        }
    }
    a.session.prefs.plain_top_bar = false;
    a.run("view.module", json!({"name": "mail"}));
    // Searching: the Search tab joins the others on the bar (and stays while the search does),
    // the ribbon as tall.
    a.run("search.run", json!({"query": "storyboard"}));
    a.ui.tab = crate::RibbonTab::Search;
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(a.ui.tab, crate::RibbonTab::Search);
    assert!((a.ui.ribbon_rect.unwrap().height() - height).abs() < 1.0);
    a.run("search.clear", json!({}));
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.top_bar_rect.is_none() && a.ui.ribbon_rect.is_none(), "the File page has no bar");
}

/// The single-line list: a message's sender, subject and time on one line, the subject after
/// the sender's column, and more messages in the same height; switched off, the subject is
/// back under the sender.
#[test]
fn the_single_line_list_has_a_message_on_one_line() {
    let (mut a, _) = app("single-line-list");
    let ctx = egui::Context::default();
    let (name, subject) = ("Alexandra Whitfield", "Quarterly figures for the board");
    let d = mailcraft_engine::mime::Draft { subject: subject.into(), body: "Attached.".into(), ..Default::default() };
    let from = mailcraft_engine::model::EmailAddress::new(name, "alexandra@example.com");
    let raw = mailcraft_engine::mime::build(&d, &from, NOW, "<single@x>").unwrap();
    with_raw(&mut a, 9902, &raw);
    a.session.prefs.reading_pane = ReadingPane::Bottom;
    let size = egui::vec2(1280.0, 800.0);
    let places = |ctx: &egui::Context, a: &mut MailApp| {
        let mut drawn = Vec::new();
        for _ in 0..2 {
            drawn = drawn_text(ctx, a, size);
        }
        let of = |text: &str| drawn.iter().find(|d| d.text == text && d.seen()).map(|d| d.rect).unwrap_or_else(|| panic!("{text} isn't drawn"));
        (of(name), of(subject))
    };
    let (who, what) = places(&ctx, &mut a);
    assert!(what.top() > who.bottom() - 4.0, "the subject under the sender: {who:?} {what:?}");
    let page = a.ui.list_page;
    a.run("view.singleLine", json!({}));
    assert!(a.session.prefs.single_line);
    let (who, what) = places(&ctx, &mut a);
    assert!((what.center().y - who.center().y).abs() < 3.0, "on one line: {who:?} {what:?}");
    assert!(what.left() > who.right(), "the subject after the sender: {who:?} {what:?}");
    assert!(a.ui.list_page > page, "more rows a page: {} then {page}", a.ui.list_page);
    // Every other setting of the list with it, light and dark, wide and narrow, right to left.
    for (compact, preview) in [(true, false), (false, true)] {
        a.session.prefs.compact = compact;
        a.session.prefs.show_preview = preview;
        for pane in [ReadingPane::Right, ReadingPane::Off, ReadingPane::Bottom] {
            a.session.prefs.reading_pane = pane;
            for w in [1280.0, 520.0] {
                sized(&ctx, &mut a, w);
            }
        }
    }
    let (who, what) = places(&ctx, &mut a);
    assert!((what.center().y - who.center().y).abs() < 3.0, "still on one line: {who:?} {what:?}");
    a.run("view.singleLine", json!({"on": false}));
    let (who, what) = places(&ctx, &mut a);
    assert!(what.top() > who.bottom() - 4.0, "the subject under the sender again: {who:?} {what:?}");
}

/// Issue #488: a window small for a moment (opened before it's maximized, or restored and then
/// maximized again) left the panes at the sizes they were squeezed to, for good: the message
/// list's height over the reading pane went back at the next start. As the user had them again
/// once there's room, and never saved as squeezed.
#[test]
fn the_panes_take_their_sizes_back_when_the_window_grows() {
    let (big, small) = (egui::vec2(1920.0, 1040.0), egui::vec2(900.0, 520.0));
    for pane in [ReadingPane::Bottom, ReadingPane::Right] {
        let (mut a, _) = app("panes-squeezed");
        a.session.prefs.reading_pane = pane;
        a.restore_state(&json!({"prefs": a.session.prefs, "panes": {"folders": 350.0, "list": 640.0, "listAbove": 700.0}}));
        let chosen = a.ui.pane_sizes;
        let ctx = egui::Context::default();
        let drawn = |a: &MailApp| {
            let list = a.ui.panes.iter().find(|(p, _)| *p == crate::Pane::List).unwrap().1;
            if pane == ReadingPane::Bottom { list.height() } else { list.width() }
        };
        for size in [small, big, small, big] {
            for _ in 0..4 {
                a.ui.panes.clear();
                sized_frame(&ctx, &mut a, size, vec![]);
            }
            assert_eq!(a.ui.pane_sizes, chosen, "{pane:?} at {size:?}");
        }
        let wanted = if pane == ReadingPane::Bottom { 700.0 } else { 640.0 };
        assert!((drawn(&a) - wanted).abs() <= 1.0, "{pane:?}: drawn {} once there's room", drawn(&a));
        // Dragged smaller: that's the size now.
        let edge = {
            let list = a.ui.panes.iter().find(|(p, _)| *p == crate::Pane::List).unwrap().1;
            if pane == ReadingPane::Bottom { egui::pos2(list.center().x, list.bottom()) } else { egui::pos2(list.right(), list.center().y) }
        };
        let by = if pane == ReadingPane::Bottom { egui::vec2(0.0, -100.0) } else { egui::vec2(-100.0, 0.0) };
        let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for events in [
            vec![Event::PointerMoved(edge)],
            vec![press(edge, true)],
            vec![Event::PointerMoved(edge + by * 0.5)],
            vec![Event::PointerMoved(edge + by)],
            vec![press(edge + by, false)],
            vec![],
            vec![],
        ] {
            a.ui.panes.clear();
            sized_frame(&ctx, &mut a, big, events);
        }
        let kept = if pane == ReadingPane::Bottom { a.ui.pane_sizes.list_above } else { a.ui.pane_sizes.list };
        assert!((kept.unwrap() - (wanted - 100.0)).abs() <= 2.0, "{pane:?}: dragged to {kept:?}");
        assert!((drawn(&a) - (wanted - 100.0)).abs() <= 2.0, "{pane:?}: drawn {}", drawn(&a));
    }
}

/// Issue #171: the message list's width, as dragged, is there at the next start (it went back to
/// its first width every time), as is the folder pane's; a damaged size isn't taken.
#[test]
fn the_panes_keep_their_sizes_between_starts() {
    let (mut a, _) = app("pane-sizes");
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let first = a.ui.pane_sizes;
    let (folders, list) = (first.folders.expect("the folder pane's width"), first.list.expect("the list's width"));
    // The edge between the list and the reading pane, dragged 100 points to the right.
    let edge = egui::pos2(folders + list + 1.0, 400.0);
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut a, vec![Event::PointerMoved(edge)]);
    frame(&ctx, &mut a, vec![press(edge, true)]);
    for dx in [25.0, 50.0, 75.0, 100.0] {
        frame(&ctx, &mut a, vec![Event::PointerMoved(edge + egui::vec2(dx, 0.0))]);
    }
    frame(&ctx, &mut a, vec![press(edge + egui::vec2(100.0, 0.0), false)]);
    frame(&ctx, &mut a, vec![]);
    let wider = a.ui.pane_sizes.list.unwrap();
    assert!((wider - list - 100.0).abs() <= 2.0, "dragged from {list} to {wider}");

    // Started again with the settings kept: as dragged.
    let saved = a.saved_state();
    let (mut b, _) = app("pane-sizes-again");
    b.restore_state(&saved);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut b, vec![]);
    }
    assert_eq!(b.ui.pane_sizes.list, Some(wider));
    assert_eq!(b.ui.pane_sizes.folders, Some(folders));

    // A size no pane has (a damaged settings file): not taken.
    let (mut c, _) = app("pane-sizes-damaged");
    c.restore_state(&json!({"panes": {"list": -5.0, "folders": 1e30}}));
    assert_eq!((c.ui.pane_sizes.list, c.ui.pane_sizes.folders), (None, None));
}

/// Issue #172: MailCraft starts in what File › Options › Start in says: All Inboxes, or the
/// folder open when it last closed; the first Inbox when nothing is said, as before.
#[test]
fn it_starts_in_the_folder_chosen() {
    use mailcraft_engine::View;
    let (mut a, _) = app("start-in");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.act(crate::Action::Backstage(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Mail);
    let tall = egui::vec2(1280.0, 2400.0);
    drawn_text(&ctx, &mut a, tall);
    let shown = drawn_strings(&ctx, &mut a, tall);
    assert!(shown.iter().any(|s| s == "Start in") && shown.iter().any(|s| s == "The first account's Inbox"), "{shown:?}");
    a.ui.backstage = None;
    a.run("options.startIn", json!({"open": "allInboxes"}));
    let (mut b, _) = app("start-in-again");
    b.restore_state(&a.saved_state());
    assert_eq!(b.session.view, View::Unified { role: mailcraft_engine::model::FolderRole::Inbox });
    // The folder open last.
    a.run("options.startIn", json!({"open": "last"}));
    a.run("folder.open", json!({"account": "sample", "folder": "Projects"}));
    let (mut b, _) = app("start-in-last");
    b.restore_state(&a.saved_state());
    assert_eq!(b.session.view, View::Folder { account: "sample".into(), folder: "Projects".into() });
    assert!(b.session.list.iter().all(|m| m.key.folder == "Projects"), "its mail listed");
    // Nothing said (settings from before): the first Inbox.
    let (mut c, _) = app("start-in-before");
    c.restore_state(&json!({"prefs": {"compact": true}}));
    assert_eq!(c.session.view, View::Folder { account: "sample".into(), folder: "INBOX".into() });
}

/// Issue #200: a search's heading, holding a long query, is cut short inside the list (the whole
/// of it on hover), and the list keeps its width: it grew as wide as it goes, and the heading
/// still ran past its edge.
#[test]
fn a_long_searchs_heading_stays_in_the_list() {
    let (mut a, _) = app("long-search-heading");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        drawn_text(&ctx, &mut a, size);
    }
    let (folders, list) = (a.ui.pane_sizes.folders.unwrap(), a.ui.pane_sizes.list.unwrap());
    let query = format!("subject:\"{}\"", "Re: the grading notes for reels two and three, warmer, and the sound mix ".repeat(3));
    a.run("search.run", json!({"query": query}));
    let mut heading = None;
    for _ in 0..4 {
        heading = drawn_text(&ctx, &mut a, size).into_iter().find(|d| d.text.starts_with("Results for"));
    }
    let heading = heading.expect("the search's heading");
    assert_eq!(a.ui.pane_sizes.list, Some(list), "the list keeps its width");
    assert!(heading.rect.right() <= folders + list, "{:?} runs past the list's edge at {}", heading.rect, folders + list);
}

/// The ribbon fitted to a window too narrow for all its words keeps its buttons where they are,
/// frame after frame: a menu button's arrow went with its words, the fit put them back for room
/// it hadn't, and the ribbon changed every frame (a click went to the wrong button).
#[test]
fn a_fitted_ribbon_holds_still() {
    let (mut a, _) = app("ribbon-still");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let k = first_message(&a);
    a.run("list.open", json!({"key": k}));
    // Every width from 900 to 1400: one where the fit is on the edge flips with each frame.
    for w in (900..=1400).step_by(10).map(|w| w as f32) {
        let size = egui::vec2(w, 800.0);
        for _ in 0..4 {
            sized_frame(&ctx, &mut a, size, vec![]);
        }
        let flag = |ctx: &egui::Context, a: &mut MailApp| named(ctx, a, size).into_iter().find(|n| n.name() == Some("Flag")).and_then(|n| n.rect);
        let first = flag(&ctx, &mut a);
        for _ in 0..3 {
            assert_eq!(flag(&ctx, &mut a), first, "{w}: Flag moved");
        }
    }
}

/// Discussion 618: lines between messages, when asked: one whole line at the foot of each row, as
/// wide as the list, in either list; off, as it starts, none.
#[test]
fn lines_are_shown_between_messages_when_asked() {
    let (mut a, _) = app("message-lines");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let lines = |ctx: &egui::Context, a: &mut MailApp| {
        let t = a.ui.tokens;
        let ink = crate::motion::mix(t.border, t.faint, 0.35);
        frame(ctx, a, vec![]);
        let out = sized_frame(ctx, a, size, vec![]);
        let line = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Rect(r) if r.fill == ink && r.rect.height() == 1.0 && s.clip_rect.contains_rect(r.rect) => Some(r.rect),
            _ => None,
        };
        out.shapes.iter().filter_map(line).filter(|r| r.width() > 250.0).count()
    };
    assert_eq!(lines(&ctx, &mut a), 0, "off as it starts");
    a.run("view.messageLines", json!({"on": true}));
    for single in [false, true] {
        a.run("view.singleLine", json!({"on": single}));
        assert!(lines(&ctx, &mut a) >= 5, "single-line {single}");
    }
    a.run("view.messageLines", json!({}));
    assert_eq!(lines(&ctx, &mut a), 0, "off again");
}

/// Shade every other message: on, the list's rows alternate with a light shade; off, as it
/// starts, no row has it.
#[test]
fn every_other_message_is_shaded_when_asked() {
    let (mut a, _) = app("striped-list");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let shaded = |ctx: &egui::Context, a: &mut MailApp| {
        let t = a.ui.tokens;
        let shade = crate::motion::mix(t.surface, t.border, 0.3);
        frame(ctx, a, vec![]);
        let out = sized_frame(ctx, a, size, vec![]);
        out.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == shade && r.rect.width() > 200.0)).count()
    };
    assert_eq!(shaded(&ctx, &mut a), 0, "off as it starts");
    a.run("view.stripedList", json!({"on": true}));
    assert!(a.session.prefs.striped_list);
    assert!(shaded(&ctx, &mut a) >= 2, "every other row shaded");
    a.run("view.stripedList", json!({"on": false}));
    assert_eq!(shaded(&ctx, &mut a), 0, "off again");
}
