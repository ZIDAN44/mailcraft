use super::*;

fn cells(html: &str) -> TableCells {
    let parts = pasted_tables(html).expect("a table");
    let [Pasted::Table(t)] = &parts[..] else { panic!("{parts:?}") };
    TableCells::of(t).expect("laid out")
}

/// The table as a grid of what's over each place, `.` where nothing is.
fn grid(t: &TableCells) -> Vec<String> {
    let Block::Table(table) = &t.blocks()[0] else { panic!("a table") };
    let mut texts = t.texts().iter().map(|(t, _)| if t.is_empty() { "_".to_string() } else { t.clone() });
    let rows: Vec<Vec<Whole>> =
        table.rows.iter().map(|r| r.iter().map(|c| (c.clone(), vec![(texts.next().unwrap(), Styles::plain(""))])).collect()).collect();
    let at = starts(&rows);
    let wide = columns(&rows, &at);
    let over = |r: usize, c: usize| covering(&rows, &at, r, c).map_or(".".to_string(), |(r, i)| rows[r][i].1[0].0.clone());
    (0..rows.len()).map(|r| (0..wide).map(|c| over(r, c)).collect::<Vec<_>>().join(" ")).collect()
}

const PLAIN: &str = "<table border=1><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>";
/// `a` over two columns, `c` over two rows.
const MERGED: &str =
    "<table border=1><tr><td colspan=2>a</td><td>b</td></tr><tr><td rowspan=2>c</td><td>d</td><td>e</td></tr><tr><td>f</td><td>g</td></tr></table>";

/// Written in, the table goes out with the words and keeps its look; its text too.
#[test]
fn a_cell_is_written_in() {
    let mut t = cells("<table><tr><td style=\"background:#ffff00\"><b>Item</b></td><td>Due</td></tr><tr><td>Ink</td><td></td></tr></table>");
    assert_eq!(t.texts().len(), 4, "an empty cell is one to write in");
    let (_, styles) = t.texts()[0].clone();
    t.set_text(0, "Tool".into(), styles);
    t.set_text(3, "12\n30".into(), Styles::plain("12\n30"));
    let kept = t.table().expect("kept");
    assert_eq!(kept.text, "Tool\tDue\nInk\t12 30");
    assert!(kept.code.contains("#ffff00") && kept.code.contains("<b>Tool</b>"), "{}", kept.code);
    let again = TableCells::of(&kept).unwrap();
    assert_eq!(again.texts().iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["Tool", "Due", "Ink", "12\n30"]);
    assert_eq!(again.table().unwrap(), kept, "read again, the same table");
}

/// Everything taken out of it, it stands in the message still, and is a table again.
#[test]
fn an_empty_table_is_kept() {
    let kept = TableCells::blank(2, 3).table().expect("kept");
    assert_eq!(kept.text, "\u{a0}");
    let again = TableCells::of(&kept).unwrap();
    assert_eq!(grid(&again), ["_ _ _", "_ _ _"]);
    assert_eq!(kept_table(&kept.code).unwrap(), again.table().unwrap());
}

#[test]
fn rows_and_columns_go_in_and_out() {
    use TableChange as C;
    let after = |n: usize, change: C| {
        let mut t = cells(PLAIN);
        let on = t.change(n, change);
        (grid(&t), on)
    };
    assert_eq!(after(2, C::RowAbove), (vec!["a b".into(), "_ _".into(), "c d".into()], Some(2)));
    assert_eq!(after(1, C::RowBelow), (vec!["a b".into(), "_ _".into(), "c d".into()], Some(3)));
    assert_eq!(after(1, C::ColumnLeft), (vec!["a _ b".into(), "c _ d".into()], Some(1)));
    assert_eq!(after(3, C::ColumnRight), (vec!["a b _".into(), "c d _".into()], Some(5)));
    assert_eq!(after(1, C::DeleteRow), (vec!["c d".into()], Some(1)));
    assert_eq!(after(3, C::DeleteColumn), (vec!["a".into(), "c".into()], Some(1)));
    // The last row or column: nothing is left to write in.
    let mut t = cells("<table border=1><tr><td>a</td><td>b</td></tr></table>");
    assert_eq!(t.change(0, C::DeleteRow), None);
}

/// Cells over several rows or columns grow with what's put in inside them, and shrink with what
/// goes; one that starts in a row taken out starts in the next.
#[test]
fn merged_cells_follow() {
    use TableChange as C;
    let after = |n: usize, change: C| {
        let mut t = cells(MERGED);
        let on = t.change(n, change);
        assert!(on.is_some());
        grid(&t)
    };
    assert_eq!(after(0, C::DeleteColumn), ["b", "e", "g"], "both of its columns");
    assert_eq!(after(3, C::RowBelow), ["a a b", "c d e", "c _ _", "c f g"]);
    assert_eq!(after(3, C::DeleteRow), ["a a b", "c f g"]);
    assert_eq!(after(3, C::ColumnLeft), ["a a a b", "c _ d e", "c _ f g"]);
    assert_eq!(after(2, C::DeleteRow), ["a a b"], "every row it's over");
    assert_eq!(after(2, C::RowBelow), ["a a b", "c d e", "c f g", "_ _ _"]);
}

/// Any run of changes leaves a table whose cells fill it, none over another, read again as it is.
#[test]
fn many_changes_keep_the_grid_whole() {
    use TableChange as C;
    let all = [C::RowAbove, C::RowBelow, C::ColumnLeft, C::ColumnRight, C::DeleteRow, C::DeleteColumn];
    let mut seed = 7u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).unwrap() % n
    };
    for html in [PLAIN, MERGED] {
        for _ in 0..60 {
            let mut t = cells(html);
            for _ in 0..12 {
                let (n, change) = (next(t.texts().len()), all[next(all.len())]);
                let Some(on) = t.change(n, change) else { break };
                assert!(on < t.texts().len());
                let shown = grid(&t);
                assert!(!shown.iter().any(|r| r.contains('.')), "{change:?} left a hole: {shown:?}");
                let kept = t.table().expect("kept");
                assert_eq!(grid(&TableCells::of(&kept).unwrap()), shown, "after {change:?}");
            }
        }
    }
}

/// What's written in a cell is there again once the table is laid out anew (a row put in, Undo, a
/// picture): lists, lines lined up on their own, empty lines, spaces, typefaces (found in review:
/// a row more made text of the lists in every cell).
#[test]
fn a_cell_keeps_what_its_code_doesnt_tell() {
    use rich::{Align, List, Para};
    type Look<'a> = &'a dyn Fn(&mut Para);
    let looks: [(&str, Look); 12] = [
        ("one\ntwo", &|_| {}),
        ("one\n\n", &|_| {}),
        ("\none", &|_| {}),
        ("a\n\nb", &|_| {}),
        ("  one  two ", &|_| {}),
        ("a\tb", &|_| {}),
        ("one\ntwo", &|p| p.list = List::Bullet),
        ("", &|p| p.list = List::Number),
        ("one\ntwo", &|p| p.quote = true),
        ("one\ntwo", &|p| p.indent = 2),
        ("one\ntwo", &|p| p.align = Align::Center),
        ("", &|p| p.rule = true),
    ];
    let mut t = TableCells::blank(4, 4);
    let big = |s: &rich::Style| rich::Style { size: Some(20), font: Some("Tahoma".into()), underline: true, ..s.clone() };
    let mut last = Styles::plain("big");
    last.restyle("big", 0..3, big);
    t.set_text(15, "big".into(), last.clone());
    for (n, (text, look)) in looks.iter().enumerate() {
        let mut styles = Styles::plain(text);
        styles.relayout(text, 0..text.chars().count(), look);
        t.set_text(n, text.to_string(), styles);
    }
    let was = t.texts().to_vec();
    let kept = t.table().expect("kept");
    let mut again = TableCells::of(&kept).unwrap();
    assert_eq!(again.texts(), was);
    assert_eq!(again.table().unwrap(), kept);
    // A row put in over it all: each goes down with its cell.
    again.change(0, TableChange::RowAbove);
    assert_eq!(TableCells::of(&again.table().unwrap()).unwrap().texts()[4..], was);
    // From a draft on the server, its code alone: the typeface and size, as the message's text.
    let opened = TableCells::of(&kept_table(&kept.code).unwrap()).unwrap();
    let (text, styles) = &opened.texts()[15];
    assert_eq!((text.as_str(), styles.style(0).size, styles.style(0).font.as_deref()), ("big", Some(20), Some("Tahoma")));
    assert!(opened.texts()[8].1.has_quoted(), "a quoted line too");
    // And its lists, indents, lines lined up on their own, empty lines and spaces.
    for (n, ((t, s), (was, looked))) in opened.texts().iter().zip(&was).enumerate() {
        assert_eq!((n, t, &s.paras), (n, was, &looked.paras));
    }
}

/// Found as lines lined up apart from their cell were given their own place in a message: in a
/// table being written they stay one text, or each cell after took the text of the one before.
#[test]
fn lines_lined_up_apart_stay_one_text() {
    use rich::{Align, Para};
    let mut t = TableCells::blank(2, 2);
    let words = "left\nmiddle\nright\nleft again";
    let mut styles = Styles::plain(words);
    for (line, align) in [(5, Align::Center), (12, Align::Right)] {
        styles.relayout(words, line..line + 1, |p: &mut Para| p.align = align);
    }
    t.set_text(1, words.into(), styles);
    t.set_text(2, "next".into(), Styles::plain("next"));
    let was = t.texts().to_vec();
    let kept = t.table().expect("kept");
    for again in [TableCells::of(&kept).unwrap(), TableCells::of(&kept_table(&kept.code).unwrap()).unwrap()] {
        let of = |t: &[(String, Styles)]| t.iter().map(|(t, s)| (t.clone(), s.paras.iter().map(|p| p.align).collect::<Vec<_>>())).collect::<Vec<_>>();
        assert_eq!(of(again.texts()), of(&was));
    }
    // Pasted from elsewhere, too.
    let pasted = cells("<table border=1><tr><td><p>a</p><p align=center>b</p><p align=right>c</p></td><td align=right>d</td></tr></table>");
    let texts: Vec<(&str, Vec<Align>)> = pasted.texts().iter().map(|(t, s)| (t.as_str(), s.paras.iter().map(|p| p.align).collect())).collect();
    assert_eq!(texts.iter().map(|(t, _)| t.replace('\n', "")).collect::<Vec<_>>(), ["abc", "d"]);
    assert_eq!((texts[0].1.first(), texts[0].1.last(), texts[0].1.contains(&Align::Center)), (Some(&Align::Left), Some(&Align::Right), true));
}

/// Spaces alone in a cell with a table of its own leave every other cell its words, read again
/// (they were each in the place of the one before: found in review of #603).
#[test]
fn spaces_beside_a_table_in_a_cell_move_nothing() {
    let nested = "<table border=1><tr><td>in</td><td>in2</td></tr></table>";
    let cell = |t: &str| format!("<table border=1><tr><td>{t}</td><td>next</td></tr><tr><td>p</td><td>q</td></tr></table>");
    for html in [cell(&format!("intro{nested}")), cell(&format!("{nested}intro")), cell(&format!("intro{nested}outro"))] {
        for blank in ["", " ", "\n", "\u{a0}", " \n ", "\t", "\u{200b}", "\u{2003}\n"] {
            let mut t = cells(&html);
            let at = |t: &TableCells, word: &str| t.texts().iter().position(|(x, _)| x == word).unwrap();
            t.set_text(at(&t, "intro"), blank.into(), Styles::plain(blank));
            t.set_text(at(&t, "next"), "two  spaces".into(), Styles::plain("two  spaces"));
            let words = |t: &TableCells| t.texts().iter().map(|(x, _)| x.clone()).collect::<Vec<_>>();
            let kept = t.table().unwrap();
            assert_eq!(words(&TableCells::of(&kept).unwrap()), words(&t), "{blank:?} in {html}");
            // From Drafts, where only the code is kept, none moves either.
            assert_eq!(words(&TableCells::of(&kept_table(&kept.code).unwrap()).unwrap()).len(), t.texts().len(), "{blank:?} in {html}");
        }
    }
}

/// A draft's table in the message's own typeface and size comes back in them.
#[test]
fn a_table_sent_in_a_font_comes_back_in_it() {
    let mut t = cells(PLAIN);
    let text = "ab".to_string();
    let mut styles = Styles::plain(&text);
    styles.restyle(&text, 0..1, |s| rich::Style { size: Some(11), ..s.clone() });
    t.set_text(0, text.clone(), styles);
    let sent = rich::table_in_font(&t.table().unwrap().code, Some("Georgia"), Some(14));
    let back = TableCells::of(&kept_table(&sent).unwrap()).unwrap();
    let (again, styles) = &back.texts()[0];
    assert_eq!(*again, text);
    assert_eq!((styles.style(0).size, styles.style(1).size, styles.style(1).font.as_deref()), (Some(11), Some(14), Some("Georgia")));
}

/// A column of a table with many rows left empty by it goes without looking at every cell for
/// each of them (16 KB of a pasted table took 13 seconds).
#[test]
fn a_column_of_a_ragged_table_goes_in_time() {
    let ragged = |rows: usize| {
        let head: String = (0..200).map(|_| "<td colspan=50>h</td>").collect();
        cells(&format!("<table border=1><tr><td>a</td>{head}</tr>{}</table>", "<tr><td>x</td></tr>".repeat(rows)))
    };
    let mut t = ragged(600);
    let start = std::time::Instant::now();
    let same = t.clone().table();
    let ordinary = start.elapsed();
    let start = std::time::Instant::now();
    t.change(0, TableChange::DeleteColumn);
    assert!(start.elapsed() < ordinary * 20 + std::time::Duration::from_millis(200), "{:?}, written in {ordinary:?}", start.elapsed());
    assert!(same.is_some());
}

/// Rows left empty by a column taken out go, but one a cell above goes on into.
#[test]
fn an_empty_row_under_a_tall_cell_stays() {
    let html =
        "<table border=1><tr><td>a</td><td rowspan=2>tall</td></tr><tr><td>b</td></tr><tr><td>c</td></tr><tr><td>d</td><td>e</td></tr></table>";
    let mut t = cells(html);
    t.change(0, TableChange::DeleteColumn);
    let Block::Table(table) = &t.blocks()[0] else { panic!("a table") };
    assert_eq!(table.rows.iter().map(Vec::len).collect::<Vec<_>>(), [1, 0, 1], "{:?}", t.texts());
}

/// A draft's table comes back from its server with mail's line ends, its cells lined up as they
/// were, in MailCraft's own font or another: a column of prices went to the left. One too big
/// with a font said in each of its cells is a table all the same.
#[test]
fn a_draft_opened_again_has_its_cells_lined_up() {
    let html = "<table border=1><tr><td>Paper</td><td align=right>12.50</td></tr><tr><td>Ink</td><td></td></tr></table>";
    let t = cells(html);
    let kept = t.table().unwrap();
    for (font, size) in [(None, None), (Some("Georgia"), None), (Some("Georgia"), Some(14)), (None, Some(14))] {
        let sent = rich::table_in_font(&kept.code, font, size).replace('\n', "\r\n");
        let back = TableCells::of(&kept_table(&sent).unwrap()).unwrap();
        let price = &back.texts()[1];
        assert_eq!((price.0.as_str(), price.1.paras[0].align), ("12.50", rich::Align::Right), "{font:?} {size:?}");
        assert_eq!((price.1.style(0).font.as_deref(), price.1.style(0).size), (font, size));
        if (font, size) == (None, None) {
            assert_eq!(kept_table(&sent).unwrap(), kept, "as it was");
        }
    }
    let row = format!("<tr>{}</tr>", "<td align=right>1</td>".repeat(4));
    let rows = 900;
    let long = cells(&format!("<table border=1>{}</table>", row.repeat(rows))).table();
    let sent = rich::table_in_font(&long.unwrap().code, Some("A Typeface With A Long Name"), Some(14));
    let back = TableCells::of(&kept_table(&sent).expect("a table still")).unwrap();
    assert_eq!((back.texts().len(), back.texts()[0].1.paras[0].align), (rows * 4, rich::Align::Right));
}

/// So does one just pasted, whose empty cells have no text written; written in since, each has.
#[test]
fn a_pasted_tables_empty_cells_leave_the_others_their_font() {
    for last in ["", "&nbsp;", "<ul><li></li></ul>", "<ul><li>one</li></ul>"] {
        for other in ["", "&nbsp;"] {
            let html =
                format!("<table border=1><tr><td>Paper</td><td></td><td>{other}</td></tr><tr><td>Ink</td><td>8.00</td><td>{last}</td></tr></table>");
            let parts = pasted_tables(&html).expect("a table");
            let code = parts.into_iter().find_map(|p| if let Pasted::Table(t) = p { Some(t.code) } else { None }).expect("a table");
            let back = TableCells::of(&kept_table(&rich::table_in_font(&code, Some("Georgia"), Some(14))).unwrap()).unwrap();
            let looks: Vec<_> =
                back.texts().iter().filter(|(t, _)| ["Paper", "Ink", "8.00"].contains(&t.as_str())).map(|(_, s)| s.style(0).size).collect();
            assert_eq!(looks, [Some(14); 3], "{last:?} and {other:?}: {code}");
            let mut cells = TableCells::of(&kept_table(&code).unwrap()).unwrap();
            cells.set_text(3, String::new(), rich::Styles::default());
            assert_eq!(rich::blocks_written(&cells.table().unwrap().code).len(), 6);
        }
    }
}

/// Found in review: a cell's text of 14 points and more came back from a draft bold, with empty
/// lines put in and its lists as text (its layout takes it for a heading), and a struck word with
/// a mark after each letter, from the table's own code too.
#[test]
fn a_cells_big_and_struck_text_comes_back() {
    use rich::{List, Style};
    type Look = fn(&Style) -> Style;
    let struck: Look = |s| Style { strike: true, ..s.clone() };
    let both: Look = |s| Style { strike: true, size: Some(14), ..s.clone() };
    let looks: [Look; 5] = [|s| s.clone(), |s| Style { size: Some(14), ..s.clone() }, |s| Style { size: Some(20), ..s.clone() }, struck, both];
    for text in ["one two", "one\ntwo", "one  two\n\nthree", "one \ntwo"] {
        for list in [List::None, List::Bullet, List::Number] {
            for (i, look) in looks.iter().enumerate() {
                let mut styles = Styles::plain(text);
                let all = 0..text.chars().count();
                styles.relayout(text, all.clone(), |p| p.list = list);
                styles.restyle(text, all.clone(), look);
                let mut t = cells("<table border=1><tr><td>a</td><td>12.50</td></tr></table>");
                t.set_text(0, text.into(), styles.clone());
                let kept = t.table().unwrap();
                let drafts = kept_table(&kept.code).unwrap();
                for again in [&kept, &drafts, &kept_table(&drafts.code).unwrap()] {
                    let again = TableCells::of(again).unwrap();
                    let (back, st) = &again.texts()[0];
                    assert_eq!((back.as_str(), &st.paras), (text, &styles.paras), "{list:?} {i}");
                    // (A line break has no look of its own.)
                    let same = |(n, c): (usize, char)| c == '\n' || st.style(n) == styles.style(n);
                    assert!(text.chars().enumerate().all(same), "{text:?} {list:?} {i}: {st:?}");
                    assert_eq!(again.texts()[1].0, "12.50");
                }
            }
        }
    }
}

/// Any mix of paragraphs lined up, listed and set in, in any cell, is as it was once the table is
/// kept and read again, from its code alone too. Found in review: a title in the middle over words
/// at the left put them all in the middle, and one set in was there twice.
#[test]
fn a_cells_paragraphs_come_back_as_they_were() {
    use rich::{Align, List, Para};
    let mut seed = 7u64;
    let mut any = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    type Seen = Vec<Vec<(String, Para)>>;
    let seen = |t: &TableCells| -> Seen {
        let of = |(t, s): &(String, Styles)| {
            let lines = t.split('\n').zip(s.paras.iter().copied()).map(|(l, p)| (l.replace('\u{a0}', " ").trim_end().to_string(), p));
            lines.filter(|(l, _)| !l.is_empty()).collect()
        };
        t.texts().iter().map(of).collect()
    };
    for _ in 0..1_500 {
        let mut t = TableCells::blank(2, 2);
        for c in 0..4 {
            let lines: Vec<String> = (0..any(5))
                .map(|i| match any(6) {
                    0 => String::new(),
                    1 => " ".into(),
                    _ => format!("w{c}{i}"),
                })
                .collect();
            let text = lines.join("\n");
            let mut styles = Styles::plain(&text);
            for p in &mut styles.paras {
                let align = [Align::Left, Align::Center, Align::Right].get(any(3) as usize).copied().unwrap_or_default();
                let list = [List::Bullet, List::Number].get(any(8) as usize).copied().unwrap_or(List::None);
                *p = Para { align, list, indent: u8::from(any(6) == 0), ..Default::default() };
            }
            t.set_text(c, text, styles);
        }
        let kept = t.table().expect("kept");
        assert_eq!(seen(&TableCells::of(&kept).unwrap()), seen(&t), "{}", kept.code);
        assert_eq!(seen(&TableCells::of(&kept_table(&kept.code).unwrap()).unwrap()), seen(&t), "from its code: {}", kept.code);
    }
}
