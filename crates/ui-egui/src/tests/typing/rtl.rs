//! Typing right-to-left text into MailCraft's boxes: egui 0.37 lays a Hebrew or Arabic run out
//! with more places than it has letters ("שלום", four letters, ended at seven: emilk/egui#8576),
//! and Ctrl+Backspace or Alt+Left from there ran a count under zero. The Craft apps' egui fork
//! counts right (the fix of emilk/egui#8698).

use super::*;

/// Hebrew in the search box, then End and Ctrl+Backspace: the last word goes, nothing panics
/// (it did in debug builds; release builds took the whole box).
#[test]
fn deleting_a_word_after_hebrew_takes_one_word() {
    let (mut a, _) = app("rtl-search");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let word = if cfg!(target_os = "macos") { Modifiers::ALT } else { Modifiers::CTRL };
    for (typed, left) in [("hello world", "hello "), ("שלום עולם", "שלום "), ("مرحبا بكم", "مرحبا ")] {
        a.ui.search_text.clear();
        // The box takes the focus, the words are typed, End, then a word deleted and a word moved over.
        a.ui.focus_search = true;
        for _ in 0..2 {
            frame(&ctx, &mut a, vec![]);
        }
        frame(&ctx, &mut a, vec![Event::Text(typed.into())]);
        assert_eq!(a.ui.search_text, typed, "typed into the search box");
        frame(&ctx, &mut a, vec![key(Key::End, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![key(Key::Backspace, word)]);
        assert_eq!(a.ui.search_text, left, "one word deleted from {typed:?}");
        frame(&ctx, &mut a, vec![key(Key::End, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![key(Key::ArrowLeft, word)]);
    }
}

/// A Hebrew subject too long for the list keeps its start, on the right, and loses its end ("…"
/// on the left): it was laid against the left and cut on the right, its first words gone.
#[test]
fn a_long_hebrew_subject_keeps_its_start() {
    let (mut a, _) = app("rtl-subject");
    let subject = "שלום לכולם, זהו נושא ארוך מאוד בעברית שלא נכנס בשורה אחת של הרשימה בשום אופן";
    let messages = vec![Summary {
        key: MessageKey { account: "sample".into(), folder: "Archive".into(), validity: 1, uid: 1 },
        subject: subject.into(),
        date: NOW - 3600,
        ..Default::default()
    }];
    archive_of(&mut a, messages);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    let shown: Vec<_> = texts.iter().filter(|d| d.text == subject).collect();
    assert_eq!(shown.len(), 1, "{texts:?}");
    let (ink, clip) = (shown[0].ink, shown[0].clip);
    // Within the list (nothing cut by the clip), its start against the right of the room.
    assert!(clip.min.x <= ink.min.x && ink.max.x <= clip.max.x, "{ink:?} in {clip:?}");
}

/// Folder names in the narrowest folder pane stay on one line, "…" where they don't fit (they
/// wrapped: two or three lines in a row of one), in every language.
#[test]
fn folder_names_stay_on_one_line() {
    for lang in ["ar", "he", "de", "ru", "en"] {
        let (a, _) = app(&format!("rtl-folders-{lang}"));
        crate::i18n::set_current(crate::i18n::Lang::from_code(lang).unwrap_or(crate::i18n::Lang::EN));
        let ctx = egui::Context::default();
        let t = crate::theme::Tokens::light();
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            ui.allocate_ui(egui::vec2(158.0, 800.0), |ui| crate::nav::show(&a.session, &t, ui, false, &mut acts));
        });
        out.textures_delta.clear();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                assert_eq!(t.galley.rows.len(), 1, "{lang}: {:?} on one line", t.galley.job.text);
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In Arabic the main window is mirrored: File is the rightmost tab, a folder's count is left of
/// its name, a message's time left of its subject; in English they're the other way round.
#[test]
fn a_right_to_left_interface_is_mirrored() {
    for (lang, file, view, inbox) in [("ar", "ملف", "عرض", "علبة الوارد"), ("en", "File", "View", "Inbox")] {
        let (mut a, _) = app(&format!("rtl-mirror-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let at = |name: &str| texts.iter().find(|d| d.text == name).map(|d| d.ink).unwrap_or_else(|| panic!("{lang}: no {name:?} in {texts:?}"));
        let rtl = lang == "ar";
        assert_eq!(at(file).center().x > at(view).center().x, rtl, "{lang}: File and View");
        // The Inbox among the favourites: its unread count beside it.
        let name = at(inbox);
        let number = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let count = texts.iter().filter(|d| number(&d.text) && (d.ink.center().y - name.center().y).abs() < 4.0).map(|d| d.ink).next();
        let count = count.unwrap_or_else(|| panic!("{lang}: no count by the Inbox"));
        assert_eq!(count.center().x < name.center().x, rtl, "{lang}: the count's side");
        // The first message: its subject, under its sender, and its time on one line.
        let who = at("Sam Okafor").translate(egui::vec2(0.0, 20.0));
        let time = texts
            .iter()
            .filter(|d| d.text.contains(':') && d.text.len() <= 12 && (d.ink.center().y - who.center().y).abs() < 4.0)
            .map(|d| d.ink)
            .next();
        let time = time.unwrap_or_else(|| panic!("{lang}: no time by the subject"));
        assert_eq!(time.center().x < who.center().x, rtl, "{lang}: the time's side");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// The search field's text starts at the reading edge in Mail and People.
/// Measure against the actual TextEdit response rect recorded by the app in test builds:
/// egui clips drawn text tightly to the glyphs, so the glyph clip is not the field rect.
#[test]
fn top_search_query_follows_interface_direction() {
    const QUERY: &str = "R7Q";
    for module in ["mail", "people"] {
        for (lang, rtl) in [("en", false), ("he", true)] {
            let (mut a, _) = app(&format!("rtl-search-edge-{module}-{lang}"));
            a.ui.language = lang.into();
            if module == "people" {
                a.run("view.module", json!({"name": "people"}));
                a.ui.people_query = QUERY.into();
            } else {
                // Searched for, as typing it does: words in the box with no search behind them
                // go (issue #187).
                a.run("search.run", json!({"query": QUERY}));
            }
            let ctx = egui::Context::default();
            let size = egui::vec2(1280.0, 800.0);
            for _ in 0..3 {
                drawn_text(&ctx, &mut a, size);
            }
            let texts = drawn_text(&ctx, &mut a, size);
            let field: Vec<_> = texts.iter().filter(|d| d.text == QUERY).collect();
            assert_eq!(field.len(), 1, "{module} {lang}: search input missing or duplicated: {texts:?}");
            let ink = field[0].ink;
            let rect = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("mailcraft-top-search-input-rect")))
                .expect("top search TextEdit rect recorded by the app");
            let space_left = ink.left() - rect.left();
            let space_right = rect.right() - ink.right();
            assert!(space_left.is_finite() && space_right.is_finite(), "{module} {lang}: invalid search text geometry");
            assert_eq!(space_right < space_left, rtl, "{module} {lang}: text should start at the reading edge, ink={ink:?}, field={rect:?}");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A right-to-left ribbon too wide for the window starts at its right, New mail in view, and
/// what doesn't fit can be scrolled to (it ran off the left edge, out of reach).
#[test]
fn a_narrow_right_to_left_ribbon_scrolls() {
    let (mut a, _) = app("rtl-ribbon");
    a.ui.language = "ar".into();
    let ctx = egui::Context::default();
    let size = egui::vec2(480.0, 700.0);
    for _ in 0..4 {
        drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    let new_mail = texts.iter().find(|d| d.text == "بريد جديد").map(|d| d.ink);
    let new_mail = new_mail.unwrap_or_else(|| panic!("no New mail in {texts:?}"));
    assert!(new_mail.max.x <= size.x && new_mail.min.x > size.x / 2.0, "New mail at the right, in view: {new_mail:?}");
    // The ribbon's content starts within reach: nothing laid out left of the window.
    let ribbon_y = new_mail.center().y;
    let left_of_window = texts.iter().filter(|d| (d.ink.center().y - ribbon_y).abs() < 12.0 && d.ink.min.x < -1.0).count();
    assert_eq!(left_of_window, 0, "{texts:?}");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Gap 2: a message's Hebrew and Arabic text is selected with the pointer, as it reads, and copied
/// whole (with stock egui 0.37's count, a selection there copied nothing, so it couldn't be
/// selected at all), Latin names, times and dates inside it included. Dragged from the start of
/// the line on the right to its end on the left. (A line ending in a number or Latin word reads it
/// left to right at the far left, so its left edge is that run's start, as in any bidi layout.)
#[test]
fn right_to_left_text_is_selected_and_copied() {
    for text in ["שלום עולם, מה שלומך?", "مرحبا بكم في البريد", "שלום Riley, הפגישה ב-14:30 ביום שלישי"]
    {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 200.0));
        let rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let run = |events: Vec<Event>| {
            let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    rect.set(crate::bidi::selectable_label(ui, text, egui::FontId::proportional(16.0), egui::Color32::BLACK).rect);
                });
            });
            out.textures_delta.clear();
            out.platform_output.commands
        };
        run(vec![]);
        run(vec![]);
        let rect = rect.get();
        let (start, end) = (egui::pos2(rect.right() - 1.0, rect.center().y), egui::pos2(rect.left() + 1.0, rect.center().y));
        let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        run(vec![Event::PointerMoved(start), button(start, true)]);
        run(vec![Event::PointerMoved(rect.center())]);
        run(vec![Event::PointerMoved(end)]);
        run(vec![button(end, false)]);
        let copied: Vec<String> = run(vec![Event::Copy])
            .into_iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(copied, [text.to_string()], "dragged across {text:?}");
    }
}

/// The calendar's search results are mirrored in Arabic: a result's date column is right of
/// its subject, and All is the rightmost switch; in English the other way round. And a message
/// source's bar starts on the right: Whole message right of Header only.
#[test]
fn calendar_results_and_the_source_bar_are_mirrored() {
    for (lang, all, past, whole, header) in
        [("ar", "الكل", "السابقة", "الرسالة كاملة", "الترويسة فقط"), ("en", "All", "Past", "Whole message", "Header only")]
    {
        let (mut a, _) = app(&format!("rtl-found-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        a.run("view.module", json!({"name": "calendar"}));
        a.ui.cal_search.query = "stand-up".into();
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let at = |name: &str| texts.iter().find(|d| d.text == name).map(|d| d.ink).unwrap_or_else(|| panic!("{lang}: no {name:?} in {texts:?}"));
        let rtl = lang == "ar";
        assert_eq!(at(all).center().x > at(past).center().x, rtl, "{lang}: the switches");
        let title = at("Team stand-up");
        // The date: the other text on the title's line.
        let date = texts.iter().filter(|d| d.text != "Team stand-up" && (d.ink.center().y - title.center().y).abs() < 6.0).map(|d| d.ink).next();
        let date = date.unwrap_or_else(|| panic!("{lang}: no date by the result in {texts:?}"));
        assert_eq!(date.center().x > title.center().x, rtl, "{lang}: the date's side");
        // A message's source: its bar from the interface's start.
        a.ui.cal_search = Default::default();
        a.run("view.module", json!({"name": "mail"}));
        let k = a.session.list[0].key.clone();
        a.act(crate::Action::Run("message.source", json!({"key": k.to_id()})));
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let at = |name: &str| texts.iter().find(|d| d.text == name).map(|d| d.ink).unwrap_or_else(|| panic!("{lang}: no {name:?} in {texts:?}"));
        assert_eq!(at(whole).center().x > at(header).center().x, rtl, "{lang}: the source's bar");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In the People module, the A-Z index belongs at the interface end, and the
/// contact table starts at the reading edge (first column rightmost in Hebrew).
#[test]
fn people_navigation_and_table_follow_interface_direction() {
    for (lang, rtl, full_name, company) in
        [("en", false, "Full name", "Company"), ("he", true, "שם מלא", "חברה"), ("ar", true, "الاسم الكامل", "الشركة")]
    {
        let (mut a, _) = app(&format!("rtl-people-views-{lang}"));
        a.ui.language = lang.into();
        a.run("view.module", json!({"name": "people"}));
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for view in [crate::people::PeopleView::People, crate::people::PeopleView::Phone] {
            a.ui.people_view = view;
            for _ in 0..3 {
                drawn_text(&ctx, &mut a, size);
            }
            let texts = drawn_text(&ctx, &mut a, size);
            let x = |label: &str| {
                texts.iter().find(|d| d.text == label).map(|d| d.ink.center().x).unwrap_or_else(|| {
                    panic!("{lang} {view:?}: missing {label:?}; shapes: {:?}", texts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>())
                })
            };
            match view {
                crate::people::PeopleView::People => {
                    assert_eq!(x("Zoe Park") > x("z"), rtl, "{lang}: list must precede A-Z index on reading side");
                }
                crate::people::PeopleView::Phone => {
                    assert_eq!(x(&format!("{full_name} ↑")) > x(company), rtl, "{lang}: first table column must be at reading side");
                    assert_eq!(x("Zoe Park") > x("Studio Lantern"), rtl, "{lang}: table cells must follow header order");
                    // Clicking a mirrored header must still sort the intended column.
                    let header = texts.iter().find(|d| d.text == company).unwrap().ink.center();
                    click(&ctx, &mut a, header);
                    assert_eq!(a.ui.people_list.sort, Some(crate::people::Column::Company), "{lang}: Company header click sorts Company");
                }
                // The cards aren't looked at here.
                crate::people::PeopleView::Cards => {}
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Long Latin contact names and email addresses must be shortened before they are
/// anchored to the right edge; otherwise their *beginnings* disappear in RTL.
#[test]
fn long_latin_contact_details_stay_inside_rtl_navigation() {
    const NAME: &str = "Alexandria Maximilian Turing with an exceptionally long and descriptive contact display name";
    const EMAIL: &str = "extremely.long.contact.address.with.many.names.and.extra.details@really-long-example-domain.example";
    for lang in ["he", "ar"] {
        let (mut a, _) = app(&format!("rtl-long-contact-{lang}"));
        let mut f = crate::pim_dialogs::ContactForm { name: NAME.into(), ..Default::default() };
        f.emails[0] = EMAIL.into();
        a.ui.dialog = Some(Dialog::new_contact());
        a.act(crate::Action::Submit("contact.create", f.params()));
        assert!(a.session.people("").iter().any(|p| p.card.display() == NAME), "synthetic contact inserted");
        a.ui.language = lang.into();
        a.run("view.module", json!({"name": "people"}));
        a.ui.people_view = crate::people::PeopleView::People;
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            drawn_text(&ctx, &mut a, size);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        for label in [NAME, EMAIL] {
            let found = texts.iter().find(|d| d.text == label && d.clip.width() < 400.0);
            let (ink, clip) = found.map(|d| (d.ink, d.clip)).unwrap_or_else(|| panic!("{lang}: no nav shape for {label:?}"));
            assert!(
                ink.min.x >= clip.min.x - 1.0 && ink.max.x <= clip.max.x + 1.0,
                "{lang}: long Latin contact text extends beyond nav clip: {ink:?} in {clip:?}"
            );
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In Arabic and Hebrew a dialog reads from the right, as the window does: its title and a
/// field's label against its right edge, its buttons at its left, the main one first from the
/// right on Windows (last elsewhere). They were laid out as in English.
#[test]
fn a_dialog_reads_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
        let (mut a, _) = app(&format!("rtl-dialog-{lang}"));
        a.ui.language = lang.into();
        a.ui.dialog = Some(Dialog::new_folder("sample", None));
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..4 {
            drawn_text(&ctx, &mut a, size);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        let at = |label: &str| {
            // Where its letters are (a right-to-left galley's rect starts at its right).
            texts
                .iter()
                .rev()
                .find(|d| d.text == label)
                .map(|d| d.ink)
                .unwrap_or_else(|| panic!("{lang}: no {label:?} in {:?}", texts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>()))
        };
        let (title, label) = (at(tl!("New folder")), at(tl!("Folder name")));
        let (create, cancel) = (at(tl!("Create")), at(tl!("Cancel")));
        let (start, other) = if rtl { (title.max.x, label.max.x) } else { (title.min.x, label.min.x) };
        assert!((start - other).abs() < 1.0, "{lang}: the title and the label from the same side: {title:?} {label:?}");
        // At the dialog's edge, its row of buttons as wide as it (a column against the right
        // made the dialog the window's width, its words past its buttons).
        let row = texts.iter().rev().find(|d| d.text == tl!("Cancel")).map_or(egui::Rect::NOTHING, |d| d.clip);
        let edge = if rtl { row.max.x - title.max.x } else { title.min.x - row.min.x };
        assert!((0.0..10.0).contains(&edge), "{lang}: the title at the dialog's edge: {title:?} {row:?}");
        for button in [create, cancel] {
            assert_eq!(button.center().x < title.center().x, rtl, "{lang}: the buttons at the end: {button:?} {title:?}");
        }
        let main_right = create.center().x > cancel.center().x;
        assert_eq!(main_right, rtl == crate::dialogs::MAIN_FIRST, "{lang}: the system's order: {create:?} {cancel:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In Hebrew the Signatures dialog's parts all start at its right edge, as its title does: its
/// two pickers side by side (the second was a letter wide), its formatting bar (it ran past the
/// edge) and the line over it.
#[test]
fn the_signatures_dialog_lines_up_from_the_right() {
    let (mut a, _) = app("rtl-signatures");
    a.ui.language = "he".into();
    a.ui.dialog = Some(Dialog::Signature(Box::new(crate::dialogs::SignatureForm::new(&a.session, "sample", false))));
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..4 {
        drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    let at = |w: &str| texts.iter().rev().find(|d| d.text == w).map(|d| d.ink).unwrap_or_else(|| panic!("{w} drawn"));
    let edge = at(tl!("Signatures")).max.x;
    let hint = at(tl!("Paste one from Outlook or Word and it keeps its look; Ctrl+B, Ctrl+I and Ctrl+U format it."));
    let (new, replies) = (at(tl!("New messages")), at(tl!("Replies and forwards")));
    for (what, r) in [("the line over the bar", hint), ("New messages", new)] {
        assert!((r.max.x - edge).abs() < 2.0, "{what} at the edge {edge}: {r:?}");
    }
    assert!(replies.max.x < new.min.x && replies.height() < 20.0, "the second picker beside the first, one line: {replies:?} {new:?}");
    // The bar's first box (its size, with no fonts here), not past the edge.
    let first = at("11");
    assert!(first.max.x <= edge && first.max.x > edge - 60.0, "the bar from the edge {edge}: {first:?}");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A dialog's rows run from the right in Arabic and Hebrew, and egui's `ui.vertical` in one is
/// against the left, taking the row from there: the Signatures dialog's second picker was a
/// letter wide, its label one letter a line. Its columns are `bidi::vertical`.
#[test]
fn dialogs_columns_follow_the_direction() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("dialogs.rs")];
    walk(&src.join("dialogs"), &mut files);
    assert!(files.len() > 30, "the dialogs' code found: {}", files.len());
    let mut found = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for (i, line) in text.lines().enumerate() {
            if line.contains("ui.vertical(") {
                found.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "columns against the left in a dialog:\n{}", found.join("\n"));
}

/// A menu's items start at its right in Hebrew, those that open a submenu and those that don't,
/// and at its left in English: in Hebrew only the first were at the right.
#[test]
fn a_menus_items_start_from_the_right_in_hebrew() {
    for lang in ["en", "he"] {
        let (mut a, _) = app(&format!("rtl-menu-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            drawn_text(&ctx, &mut a, size);
        }
        let at = drawn_text(&ctx, &mut a, size).iter().find(|d| d.text == "Sam Okafor").unwrap().ink.center();
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            drawn_with(&ctx, &mut a, size, events);
        }
        for _ in 0..4 {
            drawn_text(&ctx, &mut a, size);
        }
        let drawn = drawn_text(&ctx, &mut a, size);
        // (Reply and Delete are icons in a row over them, issue #439.)
        let items: Vec<egui::Rect> = ["Quick print", "Follow up", "Move to…", "Junk", "Report junk", "Find related"]
            .iter()
            .map(|label| {
                let said = crate::i18n::tr(crate::i18n::current(), label);
                // The menu isn't cut to a pane.
                drawn
                    .iter()
                    .rfind(|d| d.text == said && d.clip.width() > 1200.0 && d.ink.center().y > 100.0)
                    .map(|d| d.ink)
                    .unwrap_or_else(|| panic!("{lang}: no {said}"))
            })
            .collect();
        let edge = |r: &egui::Rect| if lang == "he" { r.right() } else { r.left() };
        assert!(items.iter().all(|r| (edge(r) - edge(&items[0])).abs() < 2.0), "{lang}: {items:?}");
        // No wider than its words need: a menu is as wide as its widest item.
        let (left, right) = items.iter().fold((f32::MAX, f32::MIN), |(l, r), i| (l.min(i.left()), r.max(i.right())));
        assert!(right - left < 200.0, "{lang}: {left}..{right}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
