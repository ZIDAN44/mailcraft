use super::*;

/// A table copied from another program, its text a row a line.
fn table(rows: &[&[&str]]) -> mime::Pasted {
    let html: String = rows.iter().map(|r| format!("<tr>{}</tr>", r.iter().map(|c| format!("<td>{c}</td>")).collect::<String>())).collect();
    let parts = mime::pasted_tables(&format!("<table border=1>{html}</table>")).expect("a table");
    parts.into_iter().find(|p| matches!(p, mime::Pasted::Table(_))).expect("a table")
}

fn written(body: &str) -> Compose {
    Compose { body: body.into(), styles: rich::Styles::plain(body), ..Default::default() }
}

/// A table pasted mid-line starts a line of its own; its text stands for it, and the message
/// goes out with the table in its place and the text either side, no empty lines added; its
/// plain text has the table's text.
#[test]
fn a_pasted_table_goes_out_in_its_place() {
    let mut c = written("Prices below\nThanks");
    let at = c.paste_parts(12..12, vec![table(&[&["Paper", "12.50"], &["Ink", "8.00"]])]);
    assert_eq!(c.body, "Prices below\nPaper\t12.50\nInk\t8.00\nThanks");
    assert_eq!(at, 33, "the cursor after it");
    assert_eq!(c.table_places(), vec![(0, 13..33)]);
    let (text, html, _) = c.bodies();
    assert!(text.contains("Paper\t12.50\nInk\t8.00"), "{text}");
    let html = html.expect("HTML: it has a table");
    let (before, rest) = html.split_once(&format!("<div class=\"{}\"><table", mime::TABLE_CLASS)).expect("the table in its place");
    assert!(before.contains("Prices below") && !before.contains("Paper"), "{before}");
    assert!(rest.contains("Paper") && rest.contains("12.50") && rest.ends_with("</div>\n</div>\n") || rest.contains("Thanks"), "{rest}");
    assert!(!html.contains("<div><br></div>"), "no empty lines added: {html}");
    // Plain text: its text alone.
    c.plain = true;
    assert_eq!((c.table_places(), c.bodies().1), (vec![], None));
}

/// A table whose text was changed is that text; one taken out is gone; two alike are two, each
/// where it stands; pasted over, a table goes.
#[test]
fn a_table_stands_where_its_text_is() {
    let mut c = written("");
    c.paste_parts(0..0, vec![table(&[&["A", "1"]]), mime::Pasted::Text("between".into(), rich::Styles::plain("between")), table(&[&["A", "1"]])]);
    assert_eq!(c.body, "A\t1\nbetween\nA\t1");
    assert_eq!(c.table_places(), vec![(0, 0..3), (1, 12..15)]);
    // The first one's text changed: the second stays a table.
    c.body = c.body.replacen("A\t1", "A\t2", 1);
    assert_eq!(c.table_places(), vec![(1, 12..15)]);
    let html = c.bodies().1.unwrap_or_default();
    assert_eq!(html.matches(mime::TABLE_CLASS).count(), 1, "{html}");
    // Pasted over: the table under it goes, the new one is kept in its place.
    let n = c.body.chars().count();
    c.paste_parts(12..n, vec![table(&[&["B", "2"]])]);
    assert_eq!(c.body, "A\t2\nbetween\nB\t2");
    assert_eq!(c.tables.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["B\t2"]);
    // Text alone typed like a table's is text.
    let mut typed = written("B\t2");
    typed.tables = Vec::new();
    assert!(typed.table_places().is_empty());
}

/// A draft keeps its tables: the HTML it's saved as, opened again, has the same text and the
/// same tables; what the server keeps is written again as MailCraft writes a table, nothing of
/// it sent as it came.
#[test]
fn a_draft_opened_again_has_its_tables() {
    let mut c = written("Hello\nThanks");
    c.paste_parts(6..6, vec![table(&[&["Paper", "12.50"]])]);
    let html = c.bodies().1.expect("HTML");
    let mut tables = Vec::new();
    let (text, _) = text_with_tables(&html, &mut tables);
    assert_eq!(text, c.body);
    assert_eq!(tables, c.tables);
    // A table changed on the server: what goes out is MailCraft's writing of it.
    let tampered =
        format!("<div class=\"{}\"><table><tr><td onclick=\"x()\">A<script>x()</script></td><td>B</td></tr></table></div>", mime::TABLE_CLASS);
    let mut tables = Vec::new();
    let (text, _) = text_with_tables(&tampered, &mut tables);
    assert_eq!(text, "A	B");
    assert!(!tables[0].code.contains("script") && !tables[0].code.contains("onclick"), "{}", tables[0].code);
    // One left with a single cell is one still; what isn't a table any more is its text.
    for (inside, kept) in [("<table><tr><td>Only</td></tr></table>", 1), ("<p>Only</p>", 0)] {
        let one = format!("<div class=\"{}\">{inside}</div>", mime::TABLE_CLASS);
        let mut tables = Vec::new();
        assert_eq!((text_with_tables(&one, &mut tables).0.as_str(), tables.len()), ("Only", kept));
    }
}

/// Tables past the most kept are pasted as their text.
#[test]
fn tables_past_the_most_are_their_text() {
    let mut c = written("");
    let parts: Vec<mime::Pasted> = (0..TABLES_MAX + 3).map(|i| table(&[&[&format!("Row {i}"), "x"]])).collect();
    c.paste_parts(0..0, parts);
    assert_eq!(c.tables.len(), TABLES_MAX);
    assert_eq!(c.table_places().len(), TABLES_MAX);
    assert!(c.body.contains(&format!("Row {}\tx", TABLES_MAX + 2)), "the rest as text");
}

/// A signature's code and a table both stand in the HTML in their places.
#[test]
fn a_table_and_a_signatures_code_go_out_together() {
    let mut c = written("Hello\n\n-- \nRiley");
    c.signature = "-- \nRiley".into();
    c.signature_code = "<table><tr><td>Riley Moreno</td><td>Studio</td></tr></table>".into();
    c.find_signature();
    c.paste_parts(6..6, vec![table(&[&["Paper", "12.50"]])]);
    let html = c.bodies_with(&c.signature_code.clone()).1.expect("HTML");
    let table_at = html.find(mime::TABLE_CLASS).expect("the table");
    let signature_at = html.find(mime::SIGNATURE_CLASS).expect("the signature's code");
    assert!(table_at < signature_at, "{html}");
    assert!(html.contains("Riley Moreno") && html.contains("12.50"), "{html}");
}

/// A table made from nothing and written in, a row added (issue #603): it stands where it was
/// put, goes out as it is with the picture put in a cell, and is a table to write in when the
/// draft is opened again, empty as well. Taken out, nothing of it stays.
#[test]
fn a_table_is_made_and_written_in() {
    let again = |c: &Compose| {
        let mut tables = Vec::new();
        let (text, _) = text_with_tables(&c.bodies().1.expect("HTML"), &mut tables);
        (text, tables)
    };
    let mut c = written("Before\nAfter");
    assert_eq!(c.insert_table(6..6, 2, 2), Some(0));
    assert_eq!(c.body, "Before\n\u{a0}\nAfter");
    let (body, tables) = again(&c);
    assert_eq!((body.as_str(), tables.len()), ("Before\n\u{a0}\nAfter", 1), "an empty one is kept");
    c.inline.push(mime::InlinePicture { cid: "logo@here".into(), name: "logo.png".into(), mime: "image/png".into(), data: vec![1, 2, 3] });
    let mut t = mime::TableCells::of(&c.tables[0]).unwrap();
    for (n, text) in ["Item", "Due", "Ink", "12"].into_iter().enumerate() {
        t.set_text(n, text.into(), Styles::plain(text));
    }
    assert_eq!(t.change(3, mime::TableChange::RowBelow), Some(5));
    let picture = rich::PICTURE.to_string();
    let mut styles = Styles::plain(&picture);
    styles.restyle(&picture, 0..1, |s| rich::Style { picture: Some("logo@here".into()), ..s.clone() });
    t.set_text(4, picture, styles);
    assert!(c.set_table(0, t.table()));
    assert!(c.body.starts_with("Before\nItem\tDue\nInk\t12\n") && c.body.ends_with("\nAfter"), "{:?}", c.body);
    assert_eq!(c.table_places().len(), 1);
    assert_eq!(c.bodies().2.len(), 1, "the cell's picture goes with it");
    let (body, tables) = again(&c);
    assert!(body.starts_with("Before\nItem\tDue\nInk\t12\n") && body.ends_with("\nAfter"), "{body:?}");
    assert!(tables[0].code.contains("cid:logo@here"), "and comes back: {}", tables[0].code);
    // A second one before it: the first keeps its place.
    assert_eq!(c.insert_table(0..0, 1, 2), Some(0));
    assert_eq!(c.table_places().iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 1]);
    assert!(c.set_table(1, None) && c.set_table(0, None));
    assert!(c.tables.is_empty() && !c.body.contains("Ink"), "{:?}", c.body);
    assert!(!c.set_table(0, None), "there's none");
}

/// A line that reads as a table does isn't the table, above it or below (found in review: the
/// table jumped onto the line, and wrote over it).
#[test]
fn a_table_is_never_a_line_that_reads_the_same() {
    let mut c = written("Hi\n\nbye");
    assert_eq!(c.insert_table(3..3, 2, 1), Some(0));
    for typed in ["H", "Hi", "Hi!"] {
        let mut cells = mime::TableCells::of(&c.tables[0]).unwrap();
        cells.set_text(0, typed.into(), Styles::plain(typed));
        assert!(c.set_table(0, cells.table()));
        assert_eq!(c.body, format!("Hi\n{typed}\nbye"));
        assert_eq!(c.table_places(), [(0, 3..3 + typed.chars().count())]);
    }
    // An empty line's no-break space is no empty table.
    let mut c = written("Hello\n\u{a0}\nMiddle\n");
    c.insert_table(15..15, 2, 2);
    assert_eq!(c.table_places(), [(0, 15..16)], "{:?}", c.body);
    // Of two empty ones, the one whose text goes is the one gone.
    let mut c = written("A\nB\nC");
    assert_eq!((c.insert_table(1..1, 2, 2), c.insert_table(5..5, 3, 5)), (Some(0), Some(1)));
    assert_eq!(c.body, "A\n\u{a0}\nB\n\u{a0}\nC");
    rich::splice(&mut c.body, &mut c.styles, 1..3, "", &Styles::plain(""));
    c.settle_tables();
    assert_eq!((c.tables.len(), c.table_places()), (1, vec![(0, 4..5)]), "{:?}", c.body);
    assert_eq!(c.tables[0].code.matches("<td").count(), 15);
    // The line that reads as the table taken out: the table stays.
    let mut c = written("A\t1\n");
    c.paste_parts(4..4, vec![table(&[&["A", "1"]])]);
    let was = c.body.clone();
    c.body = "A\t1".into();
    let now = c.body.clone();
    c.styles.edit_at(&was, &now, &rich::Style::default(), Some(0));
    assert_eq!(c.table_places(), [(0, 0..3)]);
}

/// The text set whole, or a message kept by a MailCraft that marked no tables: each stands where
/// its text is, on lines of its own.
#[test]
fn a_text_without_marks_has_its_tables_found() {
    let mut c = written("Before\nAfter");
    c.paste_parts(6..6, vec![table(&[&["A", "1"]])]);
    c.set_text("See A\t1 or\nA\t1\nThanks".into());
    assert_eq!(c.table_places(), [(0, 11..14)]);
    c.set_text("Nothing of it".into());
    assert!(c.table_places().is_empty());
}

/// Text at a table's end or start, on its line, goes to a line of its own (found in review: a
/// letter typed after a table that ended the message made text of it).
#[test]
fn what_is_written_beside_a_table_has_its_own_line() {
    let mut c = written("x");
    c.paste_parts(1..1, vec![table(&[&["A", "1"]])]);
    let splice = |c: &mut Compose, at: std::ops::Range<usize>, text: &str| rich::splice(&mut c.body, &mut c.styles, at, text, &Styles::plain(text));
    splice(&mut c, 5..5, "Z");
    assert!(c.bodies().1.is_some_and(|h| h.contains("<table") && h.contains('Z')), "sent as it is");
    assert_eq!((c.part_tables(6), c.body.as_str()), (7, "x\nA\t1\nZ"));
    assert_eq!(c.table_places(), [(0, 2..5)]);
    // The line before joined to it, the cursor where it was.
    splice(&mut c, 1..2, "");
    assert_eq!((c.part_tables(1), c.body.as_str()), (1, "x\nA\t1\nZ"));
    // One that ends the message is given a line to go to; one that doesn't has it.
    splice(&mut c, 5..7, "");
    assert_eq!((c.line_after_table(5), c.body.as_str()), (6, "x\nA\t1\n"));
    assert_eq!((c.line_after_table(5), c.body.as_str()), (6, "x\nA\t1\n"));
    assert_eq!(c.line_after_table(1), 1, "no table there");
    // Two that meet are two still.
    c.paste_parts(6..6, vec![table(&[&["B", "2"]])]);
    splice(&mut c, 5..6, "");
    assert_eq!(c.table_places().len(), 2);
    c.part_tables(0);
    assert_eq!(c.body, "x\nA\t1\nB\t2");
}

/// An empty table after a signature written as HTML comes back with the draft (found in review:
/// its no-break space was taken for no text, and the table left out).
#[test]
fn an_empty_table_after_the_signature_comes_back() {
    let mut c = written("Hello\n\n-- \nRiley\n");
    c.signature = "-- \nRiley".into();
    c.signature_code = "<table><tr><td>Riley Moreno</td><td>Studio</td></tr></table>".into();
    let end = c.body.chars().count();
    assert_eq!(c.insert_table(end..end, 2, 3), Some(0));
    let html = c.bodies_with(&c.signature_code.clone()).1.expect("HTML");
    let mut again = Compose::default();
    super::super::reopen::own_text(&mut again, &html);
    assert_eq!((again.tables.len(), again.table_places().len()), (1, 1), "{:?}", again.body);
}

/// Cut and pasted back, a table is one still, where it was and beside another copy of it; its text
/// typed isn't one (found in review of #603).
#[test]
fn a_table_copied_is_pasted_as_one() {
    let mut c = written("Hi\nBye");
    c.paste_parts(3..3, vec![table(&[&["A", "1"], &["B", "2"]])]);
    let was = c.clone();
    let n = c.body.chars().count();
    assert!(c.copied(0..2).is_none());
    let copied = c.copied(0..n).unwrap();
    rich::splice(&mut c.body, &mut c.styles, 0..n, "", &Styles::plain(""));
    c.part_tables(0);
    assert!(c.tables.is_empty(), "one cut is kept no more");
    assert_eq!(c.paste_copied(0..0, &copied), n);
    assert_eq!((&c.body, &c.tables, c.table_places()), (&was.body, &was.tables, was.table_places()));
    // Again, in the middle of a line: on lines of its own, and both are there.
    let one = c.copied(c.table_places()[0].1.clone()).unwrap();
    c.paste_copied(1..1, &one);
    assert!(c.body.starts_with("H\nA\t1\nB\t2\ni\n"), "{:?}", c.body);
    assert_eq!((c.table_places().len(), c.tables.len()), (2, 2));
    // Of the text alone, no table; and in a message with all it can have, its text.
    let mut typed = written(&was.body);
    assert!(typed.copied(0..n).is_none());
    for _ in 0..TABLES_MAX {
        typed.paste_copied(0..0, &one);
    }
    typed.paste_copied(0..0, &one);
    assert_eq!(typed.tables.len(), TABLES_MAX);
}

/// What's put in at a place inside a table goes after it, and beside one on a line of its own.
#[test]
fn nothing_goes_in_the_middle_of_a_table() {
    let mut c = written("Hi\nBye");
    c.paste_parts(3..3, vec![table(&[&["A", "1"], &["B", "2"]])]);
    let (_, r) = c.table_places()[0].clone();
    assert_eq!((c.clear_of_tables(r.start), c.clear_of_tables(r.start + 2), c.clear_of_tables(r.end)), (r.start, r.end, r.end));
    assert_eq!(c.clear_of_tables(1), 1);
}

/// Out of a table another follows, the cursor stops between the two.
#[test]
fn the_cursor_stops_between_two_tables() {
    let mut c = written("");
    c.paste_parts(0..0, vec![table(&[&["A", "1"]]), table(&[&["B", "2"]])]);
    let places = c.table_places();
    assert_eq!(places.len(), 2);
    assert_eq!(c.line_after_table(places[0].1.end), places[0].1.end);
    assert_eq!(c.line_after_table(places[1].1.end), places[1].1.end + 1);
}

/// A picture in a table's cell is the message's own: it isn't one without a file.
#[test]
fn a_picture_in_a_cell_is_the_writers() {
    let mut c = written("Hi");
    let i = c.insert_table(2..2, 1, 2).unwrap();
    assert!(!c.own_pictures());
    c.inline.push(mime::InlinePicture { cid: "p1@x".into(), name: "p.png".into(), mime: "image/png".into(), data: vec![1] });
    c.in_table_cell(i, 0, |c| crate::cmd::insert_picture_at(c, 0, "p1@x", None)).unwrap();
    assert_eq!(c.tables.len(), 1);
    assert!(c.own_pictures());
}

/// Words that name a picture's address are no picture: such a table pastes in another message.
#[test]
fn words_with_cid_in_them_are_no_picture() {
    let mut c = written("");
    c.paste_parts(0..0, vec![table(&[&["Acid: 5%", "src=\"cid:x\""]])]);
    let copied = c.copied(0..c.body.chars().count()).expect("a table");
    assert!(!copied.has_pictures(), "{}", c.tables[0].code);
}
