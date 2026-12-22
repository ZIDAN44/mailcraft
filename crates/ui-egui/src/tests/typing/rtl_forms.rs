//! Forms, lists and boxes from the right in Arabic and Hebrew: a form's labels and their values,
//! the rows drawn by hand in dialogs, and where a text box's words start.

use super::*;

/// Draw `dialog` in `lang` a few frames, then where each text's letters are. Each in a folder of
/// its own: two tests of one dialog run at once.
fn dialog_texts(lang: &str, dialog: Dialog) -> (MailApp, egui::Context, Vec<Drawn>) {
    static DRAWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = DRAWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (mut a, _) = app(&format!("rtl-form-{lang}-{}-{n}", dialog_name(&dialog)));
    a.ui.language = lang.into();
    a.ui.dialog = Some(dialog);
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..4 {
        drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    (a, ctx, texts)
}

fn dialog_name(d: &Dialog) -> String {
    format!("{d:?}").chars().take_while(|c| c.is_alphanumeric()).collect()
}

/// Where `label` is drawn (the last, the dialog's over the window's).
fn ink(texts: &[Drawn], label: &str) -> egui::Rect {
    texts
        .iter()
        .rev()
        .find(|d| d.text == label)
        .map(|d| d.ink)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", texts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>()))
}

/// In Arabic and Hebrew a form's labels are at its right, their values left of them, as the
/// dialog's title (egui's grid put the labels at the left whatever the language): Folder
/// properties and Word count.
#[test]
fn a_forms_labels_start_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
        let folder = Dialog::FolderProperties {
            name: "Inbox".into(),
            account: "riley@studio.example".into(),
            location: "INBOX".into(),
            total: 7,
            unread: 3,
            size: 20_480,
            count: Default::default(),
            archive: None,
        };
        let (_, _, texts) = dialog_texts(lang, folder);
        let title = ink(&texts, &tf!("{folder} properties", folder = "Inbox"));
        let (label, value) = (ink(&texts, tl!("Location")), ink(&texts, "INBOX"));
        assert_eq!(label.center().x > value.center().x, rtl, "{lang}: Location's label at the start: {label:?} {value:?}");
        let (start, other) = if rtl { (title.max.x, label.max.x) } else { (title.min.x, label.min.x) };
        assert!((start - other).abs() < 2.0, "{lang}: the labels from the title's side: {title:?} {label:?}");
        // The values one column: each starts where the others do.
        let messages = ink(&texts, "7");
        let (a, b) = if rtl { (value.max.x, messages.max.x) } else { (value.min.x, messages.min.x) };
        assert!((a - b).abs() < 2.0, "{lang}: the values lined up: {value:?} {messages:?}");

        let counts = crate::rich_edit::Counts { words: 248, chars: 1_412, chars_no_spaces: 1_170, paragraphs: 6, lines: 21 };
        let (_, _, texts) = dialog_texts(lang, Dialog::WordCount(counts, false));
        let (label, value) = (ink(&texts, tl!("Words")), ink(&texts, "248"));
        assert_eq!(label.center().x > value.center().x, rtl, "{lang}: Words' label at the start: {label:?} {value:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A form's box from the right in Hebrew is where it's clicked: the rule's name typed into.
#[test]
fn a_forms_box_takes_what_is_typed_where_it_is_drawn() {
    let mut rule = Dialog::rule_from("ana@example.com", None);
    if let Dialog::EditRule(f) = &mut rule {
        f.name.clear();
    }
    let (mut a, ctx, texts) = dialog_texts("he", rule);
    let label = ink(&texts, tl!("Name"));
    // The box is left of its label, past the widest label (When mail).
    let at = egui::pos2(label.min.x - 150.0, label.center().y);
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![Event::Text("שלום".into())]);
    let Some(Dialog::EditRule(f)) = &a.ui.dialog else { panic!("the rule's dialog") };
    assert_eq!(f.name, "שלום");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In Arabic and Hebrew the lists drawn row by row in dialogs start at the right: a category's
/// name by the dialog's right edge (its colour before it), a rule's too (its switch before it),
/// and what's done with the list (New, Import, Export) from the right, Export at the far end.
#[test]
fn the_categories_and_rules_lists_start_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
        let (a, _, texts) = dialog_texts(lang, Dialog::Categories);
        let title = ink(&texts, tl!("Categories"));
        let first = a.session.prefs.categories.first().map(|c| crate::i18n::category(&c.name).to_string()).expect("a category");
        let name = ink(&texts, &first);
        let edge = if rtl { title.max.x - name.max.x } else { name.min.x - title.min.x };
        assert!((0.0..40.0).contains(&edge), "{lang}: the category's name at the start: {name:?} {title:?}");
        let (new, export) = (ink(&texts, tl!("New category…")), ink(&texts, tl!("Export…")));
        assert_eq!(new.center().x > export.center().x, rtl, "{lang}: New at the start, Export at the end: {new:?} {export:?}");

        let mut with_rule = app(&format!("rtl-rules-{lang}")).0;
        let Dialog::EditRule(f) = Dialog::rule_from("zoe@studio.example", None) else { panic!("a rule's form") };
        with_rule.run("rules.set", json!({"rules": [f.to_rule().expect("a rule")]}));
        let rule = with_rule.session.rules.first().map(|r| r.name.clone()).expect("a rule");
        with_rule.ui.language = lang.into();
        with_rule.ui.dialog = Some(Dialog::Rules);
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..4 {
            drawn_text(&ctx, &mut with_rule, size);
        }
        let texts = drawn_text(&ctx, &mut with_rule, size);
        let title = ink(&texts, tl!("Rules"));
        // The name and what it does, one line.
        let name = texts.iter().rev().find(|d| d.text.starts_with(&rule)).map(|d| d.ink).expect("the rule's line");
        let edge = if rtl { title.max.x - name.max.x } else { name.min.x - title.min.x };
        assert!((0.0..50.0).contains(&edge), "{lang}: the rule's name at the start: {name:?} {title:?}");
        let (new, export) = (ink(&texts, tl!("New rule…")), ink(&texts, tl!("Export…")));
        assert_eq!(new.center().x > export.center().x, rtl, "{lang}: New rule at the start: {new:?} {export:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Select names draws its columns from the start: in Hebrew the names right of the addresses,
/// under their heading.
#[test]
fn select_names_runs_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (_, _, texts) = dialog_texts(lang, Dialog::names_for(crate::dialogs::NamesFor::Calendars, ""));
        let (name, email) = (ink(&texts, "Zoe Park"), ink(&texts, "zoe@studio.example"));
        assert_eq!(name.center().x > email.center().x, rtl, "{lang}: the name first: {name:?} {email:?}");
        let (head, address) = (ink(&texts, tl!("Name")), ink(&texts, tl!("Email address")));
        assert_eq!(head.center().x > address.center().x, rtl, "{lang}: the headings: {head:?} {address:?}");
        let (start, other) = if rtl { (head.max.x, name.max.x) } else { (head.min.x, name.min.x) };
        assert!((start - other).abs() < 2.0, "{lang}: the names under their heading: {head:?} {name:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A message's alert reads from the right in Hebrew: its title (MailCraft) and what's wrong from
/// the right, after its sign.
#[test]
fn a_messages_alert_reads_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = app(&format!("rtl-alert-{lang}"));
        a.ui.language = lang.into();
        a.run("mail.new", json!({}));
        a.alert_over_this(crate::reading::ComposeAlert::NoRecipient);
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..4 {
            drawn_text(&ctx, &mut a, size);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        let title = ink(&texts, "MailCraft");
        let said = ink(&texts, tl!("Add at least one name in To, Cc or Bcc before sending."));
        let (start, other) = if rtl { (title.max.x, said.max.x) } else { (title.min.x, said.min.x) };
        assert!((start - other).abs() < 2.0, "{lang}: the title over what's wrong, from the start: {title:?} {said:?}");
        assert_eq!(title.center().x > said.center().x, rtl, "{lang}: from the start: {title:?} {said:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A dialog's rows run from where the interface's text starts: one laid out from a fixed side
/// (Categories' and Rules' rows, a row's end) stayed as in English in Arabic and Hebrew. They
/// are `bidi::row_from_start` and `row_from_end`.
#[test]
fn dialogs_rows_follow_the_direction() {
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
    let mut files = vec![src.join("dialogs.rs"), src.join("rich_edit/links.rs"), src.join("reading/compose/alert.rs")];
    walk(&src.join("dialogs"), &mut files);
    let mut found = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for (i, line) in text.lines().enumerate() {
            let fixed = ["Layout::left_to_right(", "Layout::right_to_left(", "top_down_justified(egui::Align::Min)"];
            if fixed.iter().any(|f| line.contains(f)) {
                found.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "rows from a fixed side in a dialog:\n{}", found.join("\n"));
}

/// In Hebrew a form's boxes have their words at their right, by their labels, an address typed in
/// Latin letters too (they were at the boxes' left): Edit rule's name and address end together.
#[test]
fn a_forms_boxes_start_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (_, _, texts) = dialog_texts(lang, Dialog::rule_from("ana@example.com", None));
        let typed = ink(&texts, "ana@example.com");
        let name = texts.iter().rev().find(|d| d.text.ends_with("ana@example.com") && d.text != "ana@example.com").map(|d| d.ink);
        let name = name.unwrap_or_else(|| panic!("{lang}: the rule's name drawn"));
        let (a, b) = if rtl { (typed.max.x, name.max.x) } else { (typed.min.x, name.min.x) };
        assert!((a - b).abs() < 2.0, "{lang}: the boxes' words from the start: {typed:?} {name:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A conversation's messages under the one read run from the right in Hebrew, as the message
/// list does: who at the right, the first words left of them (they were as in English).
#[test]
fn a_conversations_rows_run_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = app(&format!("rtl-conversation-{lang}"));
        a.ui.language = lang.into();
        a.run("view.conversations", json!({}));
        a.run("list.open", json!({"key": "sample:1:1:INBOX"}));
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..4 {
            drawn_text(&ctx, &mut a, size);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        let said = tf!("{n} messages in this conversation", n = 2);
        let (caption, pane) = texts.iter().find(|d| d.text == said).map(|d| (d.ink, d.clip)).unwrap_or_else(|| panic!("{lang}: no caption"));
        // The first row under the caption, in the reading pane: who, and the first words.
        let under = |d: &&Drawn| d.ink.min.y > caption.max.y && d.ink.min.y < caption.max.y + 26.0 && pane.x_range().contains(d.ink.center().x);
        let row: Vec<&Drawn> = texts.iter().filter(under).collect();
        let who = row.iter().find(|d| d.text == "Zoe Park" || d.text == "Sam Okafor").map(|d| d.ink);
        let words = row.iter().find(|d| d.text.split(' ').count() > 3).map(|d| d.ink);
        let (Some(who), Some(words)) = (who, words) else { panic!("{lang}: the row: {row:?}") };
        assert_eq!(who.center().x > words.center().x, rtl, "{lang}: who first: {who:?} {words:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Check Names' people start at the list's right in Hebrew, as Select names' do (they were at its
/// left).
#[test]
fn check_names_lists_people_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let ask = crate::dialogs::CheckNamesForm {
            asks: vec![crate::dialogs::NameChoice {
                field: "to".into(),
                typed: "ana".into(),
                people: vec![("Ana Lima".into(), "ana@soundlab.example".into()), (String::new(), "ana.r@studio.example".into())],
            }],
            picked: None,
        };
        let (_, _, texts) = dialog_texts(lang, Dialog::CheckNames(Box::new(ask)));
        let (first, second) = (ink(&texts, "Ana Lima  <ana@soundlab.example>"), ink(&texts, "ana.r@studio.example"));
        let (a, b) = if rtl { (first.max.x, second.max.x) } else { (first.min.x, second.min.x) };
        assert!((a - b).abs() < 2.0, "{lang}: the people from the start: {first:?} {second:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// The notes run from the right in Hebrew, as the window does: the first at the right, the next
/// left of it, their count at the left over them (they ran from the left, as in English), with
/// the folder pane minimized (open, it says the count).
#[test]
fn the_notes_run_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = app(&format!("rtl-notes-{lang}"));
        a.ui.language = lang.into();
        a.run("view.module", json!({"name": "notes"}));
        a.run("view.folderPane", json!({"minimized": true}));
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..4 {
            drawn_text(&ctx, &mut a, size);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        let note = |title: &str| texts.iter().find(|d| d.text.starts_with(title)).map(|d| d.ink).unwrap_or_else(|| panic!("{lang}: {title:?} drawn"));
        let (first, second) = (note("Festival poster"), note("Sound mix v3"));
        assert_eq!(first.center().x > second.center().x, rtl, "{lang}: the first note at the start: {first:?} {second:?}");
        let count = ink(&texts, &tf!("{n} notes", n = 3));
        assert_eq!(count.center().x < first.center().x, rtl, "{lang}: the count at the end: {count:?} {first:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A drop-down list's choices start at its right in Hebrew, as a menu's items do, and at its left
/// in English: the list opened from Text size in Options.
#[test]
fn a_lists_choices_start_from_the_right_in_hebrew() {
    for lang in ["en", "he"] {
        let (mut a, _) = app(&format!("rtl-list-{lang}"));
        a.ui.language = lang.into();
        a.act(crate::Action::Backstage(crate::backstage::Page::Options));
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 1400.0);
        for _ in 0..3 {
            drawn_text(&ctx, &mut a, size);
        }
        let at = ink(&drawn_text(&ctx, &mut a, size), "100%").center();
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
            drawn_with(&ctx, &mut a, size, events);
        }
        for _ in 0..4 {
            drawn_text(&ctx, &mut a, size);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        // One narrower than the other, so only one side of them lines up.
        let (short, long) = (ink(&texts, "90%"), ink(&texts, "150%"));
        assert!(long.width() > short.width() + 2.0, "{lang}: {short:?} {long:?}");
        let edge = |r: egui::Rect| if lang == "he" { r.right() } else { r.left() };
        assert!((edge(short) - edge(long)).abs() < 2.0, "{lang}: {short:?} {long:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A line being written that mixes Hebrew and English words reads in the right order, plain or
/// with one of its words bold (each style is laid out as a piece of its own).
#[test]
fn a_mixed_line_being_written_reads_in_order() {
    // Each line's words as they're seen, left to right.
    for (line, seen) in [
        ("שלום Riley hello עולם", ["עולם", "Riley", "hello", "שלום"]),
        ("שלום Riley **hello** עולם", ["עולם", "Riley", "hello", "שלום"]),
        ("**שלום** Riley hello עולם", ["עולם", "Riley", "hello", "שלום"]),
        ("Riley שלום עולם hello", ["Riley", "עולם", "שלום", "hello"]),
        ("Riley שלום **עולם** hello", ["Riley", "עולם", "שלום", "hello"]),
    ] {
        let (mut a, _) = app("rtl-mixed");
        a.run("mail.new", json!({}));
        a.run("compose.update", json!({"body": line, "marks": true}));
        let ctx = egui::Context::default();
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            sized_frame(&ctx, &mut a, size, vec![]);
        }
        let text = line.replace('*', "");
        let out = sized_frame(&ctx, &mut a, size, vec![]);
        let galley = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text.starts_with(&text) => Some(t.galley.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("not drawn: {text}"));
        // Where a word is: the middle of its letters' places.
        let x = |word: &str| {
            let from = text.find(word).map(|b| text[..b].chars().count()).unwrap();
            let place = |i: usize| galley.pos_from_cursor(egui::text::CCursor::new(i)).center().x;
            let n = word.chars().count();
            (1..n).map(|i| place(from + i)).sum::<f32>() / (n - 1) as f32
        };
        let mut order = seen;
        order.sort_by(|a, b| x(a).total_cmp(&x(b)));
        assert_eq!(order, seen, "{line}");
    }
}

/// The File pages start from the right in Hebrew: each one's title, and its first card's title at
/// the end of the card's rows. They were at the left, the rows' names alone at the right.
#[test]
fn the_file_pages_start_from_the_right_in_hebrew() {
    use crate::backstage::Page;
    for lang in ["en", "he"] {
        let (mut a, _) = app(&format!("rtl-file-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        let size = egui::vec2(1600.0, 900.0);
        for (page, title, card) in [
            (Page::Info, "Account information", "Account settings"),
            (Page::Open, "Open & Export", "Open a data file"),
            (Page::Options, "General", "General"),
            (Page::About, "About MailCraft", "How MailCraft works"),
        ] {
            a.act(crate::Action::Backstage(page));
            for _ in 0..4 {
                drawn_text(&ctx, &mut a, size);
            }
            let texts = drawn_text(&ctx, &mut a, size);
            let said = |label: &'static str| crate::i18n::tr(crate::i18n::current(), label).to_string();
            // The page's title is the tallest of that name (the rail names pages too).
            let tall = |label: &'static str| {
                let found = texts.iter().filter(|d| d.text == said(label)).max_by(|x, y| x.ink.height().total_cmp(&y.ink.height()));
                found.unwrap_or_else(|| panic!("{lang}: no {label}")).ink
            };
            let title = tall(title);
            // The rail is on the side the text starts on, at most 360 wide.
            let from_edge = |r: egui::Rect| if lang == "he" { size.x - r.right() } else { r.left() };
            assert!((200.0..400.0).contains(&from_edge(title)), "{lang}: {page:?}: {title:?}");
            let card = texts.iter().filter(|d| d.text == said(card)).map(|d| from_edge(d.ink) - from_edge(title)).find(|x| (15.0..30.0).contains(x));
            assert!(card.is_some(), "{lang}: {page:?}: its card isn't under its title");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
