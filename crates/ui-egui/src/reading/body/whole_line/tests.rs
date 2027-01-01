//! Justified lines (#607): their rows filled, and nothing else about them changed.

use mailcraft_engine::mime::layout::html_layout;

use super::*;

/// `text` laid out as it flows, and filled, `width` wide.
fn both(ctx: &egui::Context, job: &LayoutJob, width: f32) -> (Arc<Galley>, Option<Arc<Galley>>) {
    let mut out = None;
    let mut done = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut flowing = job.clone();
        flowing.wrap.max_width = width;
        let of = Of { justified: true, ..Default::default() };
        out = Some((ui.fonts_mut(|f| f.layout_job(flowing)), whole(&mut Filled::default(), ui, job, &of, width)));
    });
    done.textures_delta.clear();
    out.unwrap()
}

fn words(parts: &[(&str, f32)]) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (text, size) in parts {
        job.append(text, 0.0, TextFormat::simple(egui::FontId::proportional(*size), Color32::BLACK));
    }
    job
}

/// Where a row's letters start and end, without the spaces it starts with and those it ends with
/// that give way (not `&nbsp;`s).
fn edges(row: &egui::epaint::text::PlacedRow) -> (f32, f32) {
    let text: Vec<_> = row.glyphs.iter().collect();
    let last = text.iter().rposition(|g| !g.chr.is_whitespace() || g.chr == '\u{a0}').unwrap_or(0);
    let first = text.iter().position(|g| !g.chr.is_whitespace()).unwrap_or(0).min(last);
    text[first..=last].iter().fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(row.pos.x + g.pos.x), r.max(row.pos.x + g.max_x())))
}

/// As much as a row may be off its width: each letter is put on a whole pixel, a point wide here,
/// and each row, a right-to-left one's twice (with GitHub's fonts a Hebrew one was 1.9 over).
const ROUNDED: f32 = 3.0;

/// Every row breaks where it did, each that wraps is as wide as the room, the last is as it was,
/// and no letter moves from the one beside it in a word.
#[test]
fn rows_are_filled_by_their_spaces_alone() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let hebrew = "שלום לכולם, הפגישה השבועית תתקיים ביום חמישי בשעה 10 בחדר הישיבות abc def בקומה השנייה של הבניין החדש.";
    let texts: [&[(&str, f32)]; 6] = [
        &[("Several words in their ordinary style need space to run over several lines, double  spaces and all, here.", 14.0)],
        &[
            ("Several words ", 14.0),
            ("in a bigger size", 20.0),
            (" and a few", 11.0),
            (" joined", 14.0),
            ("together run over several lines here.", 14.0),
        ],
        &[("See https://l.example/a-very-long-address-that-has-no-space-in-it/at-all/and-goes-on-for-long and more after it.", 14.0)],
        &[("well-known half-open re-opened co-operative sign-in log-out set-up run-up far-off well-kept", 14.0)],
        &[(hebrew, 14.0)],
        &[("one two\nthree four five six seven eight nine ten eleven twelve", 14.0)],
    ];
    let mut wrapped = 0;
    for parts in texts {
        let job = words(parts);
        for width in [90.0, 133.0, 196.5, 240.0, 333.3] {
            let (flowing, full) = both(&ctx, &job, width);
            let Some(full) = full else {
                assert_eq!(flowing.rows.len(), 1);
                continue;
            };
            let counts = |g: &Galley| g.rows.iter().map(|r| (r.glyphs.len(), r.ends_with_newline)).collect::<Vec<_>>();
            assert_eq!(counts(&flowing), counts(&full), "{parts:?} {width}");
            assert_eq!(full.text(), flowing.text());
            assert!(full.size().x <= width.max(flowing.size().x) + ROUNDED, "{} {width}", full.size().x);
            for (n, (was, is)) in flowing.rows.iter().zip(&full.rows).enumerate() {
                let (w, i) = (edges(was), edges(is));
                let one_word = was.glyphs.iter().collect::<Vec<_>>();
                let inside = one_word.iter().take(one_word.iter().rposition(|g| !g.chr.is_whitespace()).unwrap_or(0)).any(|g| g.chr.is_whitespace());
                if n + 1 < flowing.rows.len() && !was.ends_with_newline && inside {
                    assert!(i.0.abs() < ROUNDED && (i.1 - width).abs() < ROUNDED, "{parts:?} {width} row {n}: {i:?}");
                    wrapped += 1;
                } else {
                    assert!(((i.1 - i.0) - (w.1 - w.0)).abs() < ROUNDED, "{parts:?} {width} row {n}: {w:?} {i:?}");
                }
                for (a, b) in was.glyphs.windows(2).zip(is.glyphs.windows(2)) {
                    if a.iter().all(|g| !g.chr.is_whitespace()) {
                        assert!(((a[1].pos.x - a[0].pos.x) - (b[1].pos.x - b[0].pos.x)).abs() < 1.5, "{parts:?} {width}: {:?}", a[0].chr);
                    }
                }
            }
        }
    }
    assert!(wrapped > 60, "{wrapped}");
}

/// Found in review: a word at a row's end went to a row of its own, where the row began with a
/// space (`&nbsp;`) or the spaces it ended with and what rounding adds came to more than a point:
/// every row ends where it did, at any width and on any screen.
#[test]
fn no_word_is_pushed_off_its_row() {
    let text = "Several words in their ordinary style need space to run over several lines. \u{a0}Then more of them, south gate of the park at nine, to be sure of it.";
    let texts = [
        text.to_string(),
        format!("\u{a0}\u{a0}\u{a0}\u{a0} {text}"),
        text.replace(' ', "\u{a0}\u{a0}\u{a0} "),
        text.replace(' ', " \u{a0}"),
        "שלום לכולם, הפגישה השבועית תתקיים ביום חמישי בשעה 10 בחדר הישיבות abc def בקומה השנייה של הבניין.".replace(' ', " \u{a0}"),
    ];
    for scale in [1.0, 1.25, 1.5] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        theme::install_fonts(&ctx, &theme::UiFont::default());
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        for (text, size) in texts.iter().zip([14.5, 14.0, 13.0, 16.0, 14.5]).chain(texts.iter().zip([11.0, 14.5, 14.5, 14.5, 12.0])) {
            let job = words(&[(text, size)]);
            for step in 0..120u16 {
                let width = 150.0 + f32::from(step) * 1.75;
                let (flowing, full) = both(&ctx, &job, width);
                let full = full.unwrap();
                let counts = |g: &Galley| g.rows.iter().map(|r| r.glyphs.len()).collect::<Vec<_>>();
                assert_eq!(counts(&flowing), counts(&full), "{scale} {size} {width} {text}");
                for row in full.rows.iter().take(full.rows.len() - 1).filter(|r| r.glyphs.iter().any(|g| g.chr == ' ')) {
                    let (left, right) = edges(row);
                    let full = if text.contains('ש') { left.abs() < 3.0 } else { left > -1.0 };
                    assert!((right - width).abs() < 3.0 && full, "{scale} {size} {width} {text}: {left} {right}");
                }
            }
        }
    }
}

/// Found in review: raised text went to the top of a row a picture makes tall.
#[test]
fn raised_text_stays_beside_its_word() {
    for (j, height) in [("justify", 100), ("justify", 24), ("left", 100)] {
        let html = format!(
            r#"<table width="300" cellpadding="0" cellspacing="0"><tr><td><p dir="ltr" style="text-align:{j}">Our offer<sup>1</sup> is this: <img src="https://p.example/a.png" width="100" height="{height}"> and a few words after it {}</p></td></tr></table>"#,
            if j == "left" { "שלום" } else { "" }
        );
        let (texts, _, _) = drawn(&html, 380.0);
        let Some((_, g)) = texts.iter().find(|(_, g)| g.text().starts_with("Our offer1")) else {
            assert_eq!(j, "left", "a line with a picture and right-to-left words isn't laid out whole");
            continue;
        };
        let y = |c: char| g.rows[0].glyphs.iter().find(|g| g.chr == c).map(|g| g.pos.y).unwrap();
        assert!((2.0..8.0).contains(&(y('r') - y('1'))), "{height}: {} {}", y('r'), y('1'));
    }
}

/// Found in review: a form's blank (`&nbsp;`s with a background) that filled a row of its own was a
/// point tall, and one at a row's end was gone.
#[test]
fn a_blank_keeps_its_rows() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let blank = |r: &egui::epaint::text::PlacedRow| r.glyphs.iter().filter(|g| g.chr == '\u{a0}').map(|g| g.advance_width).sum::<f32>();
    for blanks in [30, 90, 118, 300] {
        for (before, after) in [
            ("Name of the person who signs this: ", " and the date of it, with the place it was signed in by them."),
            ("שם החותם: ", " ותאריך החתימה, עם המקום שבו נחתם המסמך על ידי החותם."),
        ] {
            let job = words(&[(before, 14.0), (&"\u{a0}".repeat(blanks), 14.0), (after, 14.0)]);
            for width in [150.0, 273.0, 400.0] {
                let (flowing, full) = both(&ctx, &job, width);
                let rows = |g: &Galley| g.rows.iter().map(|r| (r.glyphs.len(), r.height(), blank(r))).collect::<Vec<_>>();
                let (plain, full) = (rows(&flowing), rows(&full.unwrap()));
                assert_eq!(plain.len(), full.len(), "{blanks} {width}");
                for (a, b) in plain.iter().zip(&full) {
                    assert!(a.0 == b.0 && (a.1 - b.1).abs() < 0.5 && b.2 > a.2 - 0.5, "{blanks} {width}: {plain:?} {full:?}");
                }
            }
        }
    }
}

/// Found in review: raised text over more than a row was lowered in all of them as in its first.
#[test]
fn raised_text_over_rows_is_beside_its_words_in_each() {
    let note = "a long note that is raised and goes on over several rows of the line";
    let big = r#"<span style="font-size:40px">BIG</span>"#;
    for (before, after) in [(big, ""), ("", big)] {
        let html = format!(
            r#"<table width="130" cellpadding="0" cellspacing="0"><tr><td><p dir="rtl">שלום {before} xy <sup>{note}</sup> {after} xy</p></td></tr></table>"#
        );
        let (texts, _, _) = drawn(&html, 380.0);
        let (_, g) = texts.iter().find(|(_, g)| g.text().contains(note)).unwrap();
        assert!(g.rows.len() > 2);
        for row in &g.rows {
            let tall = row.glyphs.iter().any(|g| matches!(g.chr, 'B' | 'I' | 'G'));
            assert!(tall || row.height() < 18.0, "{:?}", g.rows.iter().map(|r| r.height()).collect::<Vec<_>>());
            let y = |of: &dyn Fn(char) -> bool| row.glyphs.iter().find(|g| of(g.chr)).map(|g| g.pos.y);
            // (`a` to `w` are only in the note, `x` and `y` only beside it.)
            if let Some((word, note)) = y(&|c| matches!(c, 'x' | 'y')).zip(y(&|c| c.is_ascii_lowercase() && c < 'x')) {
                assert!((2.0..8.0).contains(&(word - note)), "{word} {note}");
            }
        }
    }
}

/// Found in review: a letter of more lines than were kept had them all arranged again in each
/// frame.
#[test]
fn every_line_of_a_long_letter_is_kept() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let of = Of { justified: true, ..Default::default() };
    let jobs: Vec<_> = (0..2 * KEPT + 100).map(|n| words(&[(&format!("{n} several words to run over two rows"), 14.0)])).collect();
    let mut kept = Filled::default();
    let mut drawn: Vec<Vec<Arc<Galley>>> = Vec::new();
    for _ in 0..3 {
        let all = |ui: &mut Ui| drawn.push(jobs.iter().map(|job| whole(&mut kept, ui, job, &of, 150.0).unwrap()).collect());
        ctx.run_ui(egui::RawInput::default(), all).textures_delta.clear();
    }
    assert_eq!(kept.lines.len(), jobs.len());
    assert!(drawn[1].iter().zip(&drawn[2]).all(|(a, b)| Arc::ptr_eq(a, b)));
    // Those no longer shown go in the end.
    for n in 0..4 {
        let other = |ui: &mut Ui| {
            for job in &jobs {
                whole(&mut kept, ui, job, &of, 120.0 + n as f32);
            }
        };
        ctx.run_ui(egui::RawInput::default(), other).textures_delta.clear();
    }
    assert!(kept.lines.len() <= 4 * jobs.len(), "{}", kept.lines.len());
}

/// Found in review: two long Hebrew words, each on a row, were at the left.
#[test]
fn right_to_left_rows_of_a_word_are_at_the_right() {
    let long = "והתאחדויותיהםוהתאחדויותיהם";
    for j in ["justify", "start"] {
        let (texts, _, _) = drawn(
            &format!(
                r#"<table width="230" cellpadding="0" cellspacing="0"><tr><td><p dir="rtl" style="text-align:{j}">{long} {long}</p></td></tr></table>"#
            ),
            380.0,
        );
        let (pos, g) = texts.iter().find(|(_, g)| g.text().starts_with(long)).unwrap();
        assert!(g.rows.len() > 1);
        assert!((pos.x + g.rect.right() - 230.0).abs() < 2.0, "{j}: {} {:?}", pos.x, g.rect);
    }
}

/// A line is arranged once, not in each frame, and again at another width.
#[test]
fn a_filled_line_is_kept() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let job = words(&[("Several words in their ordinary style need space to run over several lines.", 14.0)]);
    let of = Of { justified: true, ..Default::default() };
    let mut kept = Filled::default();
    let mut drawn = Vec::new();
    for width in [200.0, 200.0, 150.0, 200.0] {
        ctx.run_ui(egui::RawInput::default(), |ui| drawn.push(whole(&mut kept, ui, &job, &of, width).unwrap())).textures_delta.clear();
    }
    assert!(Arc::ptr_eq(&drawn[0], &drawn[1]) && drawn[2].rows.len() > drawn[1].rows.len());
    assert_eq!(drawn[3].rows.len(), drawn[0].rows.len());
    assert!((2..=3).contains(&kept.lines.len()), "{}", kept.lines.len());
}

/// Japanese, with no spaces: filled between its letters.
#[test]
fn a_line_with_no_spaces_is_filled_between_its_letters() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let job = words(&[("春の講習会は来週の木曜日から始まります。手帳と地図を用意してお待ちしています。", 14.0)]);
    let (flowing, full) = both(&ctx, &job, 205.0);
    let full = full.unwrap();
    assert_eq!(flowing.rows.len(), full.rows.len());
    for row in full.rows.iter().take(full.rows.len() - 1) {
        assert!((edges(row).1 - 205.0).abs() < 1.5, "{:?}", edges(row));
    }
}

/// What's drawn of `html`, `width` wide: its text runs, where each is.
fn drawn(html: &str, width: f32) -> (Vec<(egui::Pos2, Arc<Galley>)>, Vec<egui::Rect>, Vec<String>) {
    fn all(shape: &egui::Shape, texts: &mut Vec<(egui::Pos2, Arc<Galley>)>, boxes: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| all(s, texts, boxes)),
            egui::Shape::Text(t) => texts.push((t.pos, t.galley.clone())),
            egui::Shape::Rect(r) if r.stroke.width > 0.0 => boxes.push(r.rect),
            _ => {}
        }
    }
    let blocks = html_layout(html);
    let session = Session::open(None, mailcraft_engine::model::dates::Clock::new(0, 0));
    let key = MessageKey { account: "a".into(), folder: "INBOX".into(), validity: 1, uid: 1 };
    let parsed = mime::Parsed::default();
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx, &theme::UiFont::default());
    let mut st = UiState::default();
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 900.0))), ..Default::default() };
    let (mut shown, mut acts) = (Vec::new(), Vec::new());
    let mut out = ctx.run_ui(input, |ui| {
        let mut body = Body { s: &session, key: &key, p: &parsed, allowed: false, shown: &mut shown, acts: &mut acts, cells: None, held: None };
        body.blocks(&mut st, ui, &blocks, width, [255; 3], mime::layout::Align::Left, 0);
    });
    out.textures_delta.clear();
    let (mut texts, mut boxes) = (Vec::new(), Vec::new());
    out.shapes.iter().for_each(|s| all(&s.shape, &mut texts, &mut boxes));
    shown.dedup();
    (texts, boxes, shown)
}

#[test]
fn justified_newsletter_text_fills_wrapped_rows_but_not_the_last() {
    let (texts, _, _) = drawn(
        r#"<table width="196" cellpadding="0" cellspacing="0"><tr><td><p style="text-align:justify">Several words <b>in bold</b> and a few in their ordinary style need space to run over several lines here.</p></td></tr></table>"#,
        380.0,
    );
    let (_, galley) = texts.iter().find(|(_, g)| g.text().starts_with("Several words")).expect("one laid-out paragraph");
    let (last, wrapped) = galley.rows.split_last().expect("rows");
    assert!(galley.text().contains("in bold"));
    assert!(wrapped.len() > 1 && wrapped.iter().all(|row| (edges(row).1 - 196.0).abs() < 1.5));
    assert!(edges(last).1 < 190.0);
}

/// Every row of a long paragraph but its last is filled: each 2,000 letters one in the middle
/// wasn't.
#[test]
fn a_long_paragraph_is_filled_to_its_last_row() {
    let words = "several words of it ".repeat(300);
    let (texts, _, _) = drawn(
        &format!(r#"<table width="300" cellpadding="0" cellspacing="0"><tr><td><p style="text-align:justify">{words}</p></td></tr></table>"#),
        380.0,
    );
    let rows: Vec<_> = texts.iter().filter(|(_, g)| g.text().contains("several")).flat_map(|(_, g)| g.rows.iter()).collect();
    let (_, wrapped) = rows.split_last().expect("rows");
    assert!(wrapped.len() > 50);
    for (n, row) in wrapped.iter().enumerate() {
        assert!((edges(row).1 - 300.0).abs() < ROUNDED, "row {n} of {}: {:?}", rows.len(), edges(row));
    }
}

/// In a centred box, justified words still start at its left.
#[test]
fn a_justified_line_in_a_centred_box_starts_at_its_start() {
    let (texts, _, _) = drawn(
        r#"<table width="300" cellpadding="0" cellspacing="0"><tr><td align="center"><p>Title</p><p style="text-align:justify">Short.</p></td></tr></table>"#,
        380.0,
    );
    let at = |t: &str| texts.iter().find(|(_, g)| g.text() == t).map(|(p, _)| p.x).expect(t);
    assert!(at("Title") > at("Short.") + 80.0, "{} {}", at("Title"), at("Short."));
}

/// A paragraph lined up in the middle or at the right that wrapped was at the left, and one with a
/// picture among its words: each row is where the paragraph is lined up.
#[test]
fn each_row_of_a_centred_paragraph_is_centred() {
    let words = "Several words, <b>some of them</b> bold, which need space to run over several lines here";
    let hebrew = "שלום לכולם, הפגישה השבועית תתקיים ביום חמישי בשעה עשר בחדר הישיבות בקומה השנייה של הבניין החדש";
    let picture = r#"<img src="https://p.example/a.png" width="40" height="30">"#;
    for text in [
        words.to_string(),
        format!("{words} {picture} and after it"),
        format!("{picture} {words}"),
        hebrew.to_string(),
        format!("{hebrew} {picture}"),
    ] {
        for (align, at) in [("center", 0.5), ("right", 1.0)] {
            let html = format!(r#"<table width="196" cellpadding="0" cellspacing="0"><tr><td align="{align}"><p>{text}</p></td></tr></table>"#);
            let (texts, boxes, _) = drawn(&html, 380.0);
            let (pos, galley) = texts.iter().max_by_key(|(_, g)| g.text().len()).expect("one run");
            assert!(galley.rows.len() > 2, "{html}");
            for row in &galley.rows {
                // (A picture's place is a wide space.)
                let seen = row.glyphs.iter().filter(|g| !g.chr.is_whitespace() || g.advance_width > 20.0);
                let (l, r) = seen.fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(row.pos.x + g.pos.x), r.max(row.pos.x + g.max_x())));
                let (before, room) = (pos.x + l, 196.0 - (r - l));
                assert!((before - room * at).abs() < ROUNDED, "{before} of {room}: {html}");
            }
            for b in boxes.iter().filter(|b| (b.width() - 40.0).abs() < 1.5) {
                assert!(b.left() > -1.0 && b.right() < 197.5, "{b:?}: {html}");
            }
        }
    }
}

/// A centred line was as tall as a button, seven pixels more than one at the left.
#[test]
fn a_centred_line_is_as_tall_as_one_at_the_left() {
    let step = |align: &str| {
        let html = format!(r#"<table width="300" cellpadding="0" cellspacing="0"><tr><td align="{align}">One<br>Two<br>Three</td></tr></table>"#);
        let (texts, _, _) = drawn(&html, 380.0);
        let y = |t: &str| texts.iter().find(|(_, g)| g.text() == t).map(|(p, _)| p.y).expect(t);
        (y("Two") - y("One"), y("Three") - y("Two"))
    };
    assert_eq!(step("center"), step("left"));
    assert_eq!(step("right"), step("left"));
}

/// A picture among justified words keeps its place and its room, its row as tall as it is.
#[test]
fn a_picture_among_justified_words_keeps_its_room() {
    let html = r#"<table width="300" cellpadding="0" cellspacing="0"><tr><td><p style="text-align:justify">Several words before it <img src="https://p.example/a.png" width="40" height="30"> and a few after, which need space to run over several lines, and then <img src="https://p.example/b.png" width="60" height="50"> another one to end with.</p></td></tr></table>"#;
    let (texts, boxes, shown) = drawn(html, 380.0);
    let (pos, galley) = texts.iter().find(|(_, g)| g.text().starts_with("Several words")).expect("one run");
    assert_eq!(shown, ["https://p.example/a.png", "https://p.example/b.png"]);
    let boxes: Vec<_> = boxes.into_iter().filter(|b| [40.0, 60.0].iter().any(|w| (b.width() - w).abs() < 1.5)).collect();
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    assert!(galley.rows.len() > 2);
    in_their_rows(*pos, galley, &boxes, 300.0);
}

/// Each of `boxes` is in one row of `galley` (drawn at `pos`), which is as tall, with no letter
/// under it; and the rows that wrap are `width` wide.
fn in_their_rows(pos: egui::Pos2, galley: &Galley, boxes: &[egui::Rect], width: f32) {
    for b in boxes {
        assert!(b.left() >= pos.x - 1.0 && b.right() <= pos.x + width + 1.5, "{b:?}");
        let rows = galley.rows.iter().map(|r| (r, r.rect().translate(pos.to_vec2())));
        let at: Vec<_> = rows.filter(|(_, r)| r.top() < b.bottom() - 2.0 && b.top() + 2.0 < r.bottom()).collect();
        let [(row, rect)] = at.as_slice() else { panic!("{b:?} is in {} rows", at.len()) };
        assert!(rect.height() >= b.height() - 1.0, "its row is as tall");
        let letters = row.glyphs.iter().filter(|g| !g.chr.is_whitespace()).map(|g| pos.x + row.pos.x + g.pos.x + g.advance_width / 2.0);
        assert!(letters.into_iter().all(|x| x < b.left() || x > b.right()), "no letter under it");
    }
    let (last, wrapped) = galley.rows.split_last().unwrap();
    for row in wrapped {
        // From the first thing in it to the last, a picture too (a wide space).
        let seen = row.glyphs.iter().filter(|g| !g.chr.is_whitespace() || g.advance_width > 20.0);
        let (left, right) = seen.fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(row.pos.x + g.pos.x), r.max(row.pos.x + g.max_x())));
        assert!((right - left - width).abs() < 3.0, "{left} {right}");
    }
    assert!(last.rect().width() < width + 3.0);
}

/// Found in review: a justified paragraph with right-to-left words and a picture wasn't filled.
#[test]
fn a_picture_among_right_to_left_words_keeps_its_room() {
    let hebrew = "שלום לכולם, הפגישה השבועית תתקיים ביום חמישי";
    for (text, rtl) in [
        (format!("{hebrew} PIC בשעה עשר בחדר הישיבות בקומה השנייה של הבניין החדש, ואחריה PIC ארוחה."), true),
        ("PIC שלום PIC".to_string(), true),
        (format!("PICPIC {hebrew}"), true),
        (format!("{hebrew} abc PIC def PIC"), true),
        ("Several words to דנה before it PIC and a few after, which need space to run over several lines, and PIC another.".to_string(), false),
    ] {
        let html = text.replacen("PIC", r#"<img src="https://p.example/a.png" width="40" height="30">"#, 1).replacen(
            "PIC",
            r#"<img src="https://p.example/b.png" width="60" height="50">"#,
            1,
        );
        let dir = if rtl { "rtl" } else { "ltr" };
        for width in (150..320).step_by(7) {
            let html = format!(
                r#"<table width="{width}" cellpadding="0" cellspacing="0"><tr><td><p dir="{dir}" style="text-align:justify">{html}</p></td></tr></table>"#
            );
            let (texts, boxes, shown) = drawn(&html, 380.0);
            assert_eq!(shown.len(), 2);
            let boxes: Vec<_> = boxes.into_iter().filter(|b| [40.0, 60.0].iter().any(|w| (b.width() - w).abs() < 1.5)).collect();
            assert_eq!(boxes.len(), 2, "{boxes:?}");
            let (pos, galley) = texts.iter().find(|(_, g)| g.text().len() > 8).expect("one run");
            in_their_rows(*pos, galley, &boxes, width as f32);
            if rtl {
                // The last row ends at the right, whatever it starts with.
                let row = galley.rows.last().unwrap();
                let seen = row.glyphs.iter().filter(|g| !g.chr.is_whitespace() || g.advance_width > 20.0);
                let right = seen.map(|g| pos.x + row.pos.x + g.max_x()).fold(0.0, f32::max);
                assert!((right - width as f32).abs() < 2.0, "{width}: {right}");
            }
        }
    }
}

/// Found in review: a picture not shown that says no size (its description is written) left its
/// paragraph as it was.
#[test]
fn a_description_among_justified_words_keeps_its_room() {
    for alt in ["", "Map", "A map of the way there"] {
        let html = format!(
            r#"<table width="300" cellpadding="0" cellspacing="0"><tr><td><p style="text-align:justify">Several words before it <img src="https://p.example/a.png" alt="{alt}"> and a few after, which need space to run over several lines here.</p></td></tr></table>"#
        );
        let (texts, _, shown) = drawn(&html, 380.0);
        assert_eq!(shown, ["https://p.example/a.png"]);
        let (pos, galley) = texts.iter().find(|(_, g)| g.text().starts_with("Several words")).expect("one run");
        let (at, said) = texts.iter().find(|(_, g)| g.text().starts_with('[')).expect("its description");
        assert!(said.text().ends_with(']') && said.rows.len() == 1 && galley.rows.len() > 2, "{}", said.text());
        in_their_rows(*pos, galley, &[said.rect.translate(at.to_vec2())], 300.0);
    }
}
