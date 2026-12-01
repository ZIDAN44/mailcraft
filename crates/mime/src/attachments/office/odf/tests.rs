use super::super::tests::zip;
use super::*;

const DOC: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0">
  <office:automatic-styles>
    <style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
    <style:style style:name="T2" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
    <style:style style:name="P1" style:family="paragraph" style:parent-style-name="Quote"/>
  </office:automatic-styles>
  <office:body>
    <office:text>
      <text:h text:outline-level="1">Agenda</text:h>
      <text:p>Plain, <text:span text:style-name="T1">bold</text:span> and
        <text:span text:style-name="T2">italic &amp; more</text:span>.</text:p>
      <text:p>Two<text:s text:c="3"/>gaps<text:tab/>a tab<text:line-break/>next line</text:p>
      <text:p text:style-name="P1">Quoted, <text:span text:style-name="Strong">strong</text:span></text:p>
      <text:list>
        <text:list-item><text:p>First</text:p></text:list-item>
        <text:list-item><text:p>Second<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>A footnote</text:p></text:note-body></text:note></text:p></text:list-item>
      </text:list>
      <table:table table:name="T">
        <table:table-column table:number-columns-repeated="3"/>
        <table:table-row>
          <table:table-cell><text:p>Who</text:p></table:table-cell>
          <table:table-cell/>
          <table:table-cell><text:p>When</text:p><text:p>and where</text:p></table:table-cell>
        </table:table-row>
        <table:table-row>
          <table:table-cell table:number-columns-spanned="2"><text:p>Both</text:p></table:table-cell>
          <table:covered-table-cell/>
          <table:table-cell><table:table><table:table-row><table:table-cell><text:p>inner</text:p></table:table-cell></table:table-row></table:table></table:table-cell>
        </table:table-row>
      </table:table>
      <text:p><office:annotation><text:p>A comment</text:p></office:annotation>After the comment</text:p>
      <text:p/>
      <text:p>   </text:p>
    </office:text>
  </office:body>
</office:document-content>"#;

const STYLES: &str = r#"<office:document-styles><office:styles>
  <style:style style:name="Quote" style:family="paragraph"><style:text-properties fo:font-style="italic"/></style:style>
  <style:style style:name="Strong" style:family="text"><style:text-properties fo:font-weight="700"/></style:style>
</office:styles></office:document-styles>"#;

fn run(text: &str, bold: bool, italic: bool) -> Run {
    Run { text: text.into(), bold, italic }
}

fn para(runs: Vec<Run>) -> Block {
    Block::Paragraph { runs, heading: false, list: false }
}

#[test]
fn a_text_document() {
    let file = zip(&[("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", DOC), ("styles.xml", STYLES)]);
    let Some(Preview::Document(blocks)) = preview("Agenda.odt", "", &file) else { panic!("no preview") };
    assert_eq!(
        blocks,
        vec![
            Block::Paragraph { runs: vec![run("Agenda", false, false)], heading: true, list: false },
            para(vec![
                run("Plain, ", false, false),
                run("bold", true, false),
                run(" and ", false, false),
                run("italic & more", false, true),
                run(".", false, false)
            ]),
            para(vec![run("Two   gaps\ta tab\nnext line", false, false)]),
            para(vec![run("Quoted, ", false, true), run("strong", true, true)]),
            Block::Paragraph { runs: vec![run("First", false, false)], heading: false, list: true },
            Block::Paragraph { runs: vec![run("Second", false, false)], heading: false, list: true },
            Block::Table(vec![vec!["Who".into(), String::new(), "When\nand where".into()], vec!["Both".into(), String::new(), "inner".into()]]),
            para(vec![run("After the comment", false, false)]),
        ]
    );
}

#[test]
fn a_spreadsheet_with_its_empty_rest_written_as_repeats() {
    let content = r#"<office:document-content><office:body><office:spreadsheet>
      <table:table table:name="Budget">
        <table:table-column table:number-columns-repeated="16384"/>
        <table:table-row>
          <table:table-cell office:value-type="string"><text:p>Item</text:p></table:table-cell>
          <table:table-cell table:number-columns-repeated="2"/>
          <table:table-cell office:value-type="float" office:value="12.5"><text:p>12,50 €</text:p></table:table-cell>
          <table:table-cell table:number-columns-repeated="16380"/>
        </table:table-row>
        <table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>
        <table:table-row table:number-rows-repeated="3">
          <table:table-cell table:number-columns-repeated="2"><text:p>x</text:p></table:table-cell>
        </table:table-row>
        <table:table-row table:number-rows-repeated="1048570"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>
        <table:table-row table:number-rows-repeated="5"><table:table-cell table:number-columns-repeated="16384"><text:p>everywhere</text:p></table:table-cell></table:table-row>
      </table:table>
      <table:table table:name="Second"><table:table-row><table:table-cell><text:p>b</text:p></table:table-cell></table:table-row></table:table>
      <table:table><table:table-row/><table:table-row><table:table-cell><text:p>c</text:p></table:table-cell></table:table-row></table:table>
    </office:spreadsheet></office:body></office:document-content>"#;
    let Some(Preview::Workbook(sheets)) = preview("budget.ods", "", &zip(&[("content.xml", content)])) else { panic!("no preview") };
    let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Budget", "Second", "Sheet3"]);
    let first = &sheets[0].1;
    // Laid out as far as the preview shows: rows repeated past it, and cells past its columns,
    // are left out.
    assert_eq!(first.len(), 6);
    assert_eq!(first[0], ["Item", "", "", "12,50 €"]);
    assert!(first[1].is_empty() && first[2].is_empty());
    for row in &first[3..6] {
        assert_eq!(row, &["x", "x"]);
    }
    assert_eq!(sheets[1].1, [["b"]]);
    assert_eq!(sheets[2].1, vec![vec![], vec!["c".to_string()]]);

    // A row a million times over with text in it stops at the rows shown, its cells at the columns.
    let wide = r#"<office:document-content><office:body><office:spreadsheet><table:table table:name="S">
      <table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384"><text:p>z</text:p></table:table-cell></table:table-row>
    </table:table></office:spreadsheet></office:body></office:document-content>"#;
    let Some(Preview::Workbook(sheets)) = preview("wide.ods", "", &zip(&[("content.xml", wide)])) else { panic!("no preview") };
    assert_eq!(sheets[0].1.len(), MAX_ROWS);
    assert!(sheets[0].1.iter().all(|r| r.len() == MAX_COLS));
}

#[test]
fn a_presentation_without_its_notes() {
    let content = r#"<office:document-content><office:body><office:presentation>
      <draw:page draw:name="page1">
        <draw:frame><draw:text-box><text:p>Welcome</text:p></draw:text-box></draw:frame>
        <draw:frame><draw:text-box><text:list><text:list-item><text:p>One point</text:p></text:list-item></text:list><text:p> </text:p></draw:text-box></draw:frame>
        <presentation:notes><draw:frame><draw:text-box><text:p>Only for the speaker</text:p></draw:text-box></draw:frame></presentation:notes>
      </draw:page>
      <draw:page draw:name="page2"/>
      <draw:page draw:name="page3"><draw:frame><draw:text-box><text:p>The end</text:p></draw:text-box></draw:frame></draw:page>
    </office:presentation></office:body></office:document-content>"#;
    let p = preview("talk.odp", "", &zip(&[("content.xml", content)]));
    assert_eq!(p, Some(Preview::Slides(vec![vec!["Welcome".into(), "One point".into()], vec![], vec!["The end".into()]])));
}

#[test]
fn kinds_by_name_or_type() {
    assert_eq!(kind("Plan.ODT", ""), Some(Kind::OpenDocumentText));
    assert_eq!(kind("letter.ott", ""), Some(Kind::OpenDocumentText));
    assert_eq!(kind("x", "application/vnd.oasis.opendocument.spreadsheet"), Some(Kind::OpenDocumentSpreadsheet));
    assert_eq!(kind("x", "application/vnd.oasis.opendocument.presentation"), Some(Kind::OpenDocumentPresentation));
    assert_eq!(kind("drawing.odg", "application/vnd.oasis.opendocument.graphics"), None);
    // Read by its type when its name says nothing.
    let file = zip(&[("content.xml", "<office:text><text:p>hi</text:p></office:text>")]);
    assert_eq!(
        preview("attachment", "application/vnd.oasis.opendocument.text", &file),
        Some(Preview::Document(vec![para(vec![run("hi", false, false)])]))
    );
}

#[test]
fn encrypted_or_broken_files_have_no_preview() {
    let manifest = r#"<manifest:manifest><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"><manifest:encryption-data manifest:checksum-type="SHA1/1K"/></manifest:file-entry></manifest:manifest>"#;
    let encrypted = zip(&[("META-INF/manifest.xml", manifest), ("content.xml", "\u{1}\u{2}garbled")]);
    for name in ["a.odt", "a.ods", "a.odp"] {
        assert_eq!(preview(name, "", &encrypted), None, "{name}");
        assert_eq!(preview(name, "", &zip(&[("styles.xml", STYLES)])), None, "{name}");
        assert_eq!(preview(name, "", b"not a zip"), None, "{name}");
    }
    // Broken anywhere, cut off anywhere: nothing panics.
    let messy = [
        "<text:p><text:span text:style-name=\"T1\">open",
        "</text:span></text:p></table:table></table:table-cell><text:p>x",
        "<table:table><table:table-cell table:number-columns-repeated=\"18446744073709551615\"><text:p>a</text:p></table:table-cell></table:table-row>",
        "<table:table><table:table-row table:number-rows-repeated=\"-3\"><text:s text:c=\"99999999999999999999\"/></table:table-row>",
        "<style:style style:name=\"A\" style:family=\"text\" style:parent-style-name=\"A\"/><text:p><text:span text:style-name=\"A\">loop</text:span></text:p>",
        "<draw:page><text:p><text:p><text:p>deep</text:p>",
    ];
    for xml in messy {
        for name in ["a.odt", "a.ods", "a.odp"] {
            let _ = preview(name, "", &zip(&[("content.xml", xml), ("styles.xml", xml)]));
        }
    }
    let good = zip(&[("content.xml", DOC), ("styles.xml", STYLES)]);
    for n in 0..good.len() {
        let _ = preview("a.odt", "", &good[..n]);
    }
    for n in 0..DOC.len() {
        if let Some(cut) = DOC.get(..n) {
            let _ = preview("a.odt", "", &zip(&[("content.xml", cut)]));
        }
    }
}

/// The text a preview holds, and its cells, in all.
fn size(p: &Preview) -> (usize, usize) {
    let grid = |rows: &Vec<Vec<String>>| rows.iter().fold((0, 0), |(t, c), r| (t + r.iter().map(String::len).sum::<usize>(), c + r.len().max(1)));
    match p {
        Preview::Document(blocks) => blocks.iter().fold((0, 0), |(t, c), b| match b {
            Block::Paragraph { runs, .. } => (t + runs.iter().map(|r| r.text.len()).sum::<usize>(), c),
            Block::Table(rows) => {
                let (gt, gc) = grid(rows);
                (t + gt, c + gc)
            }
        }),
        Preview::Workbook(sheets) => sheets.iter().fold((0, 0), |(t, c), (_, rows)| {
            let (gt, gc) = grid(rows);
            (t + gt, c + gc)
        }),
        Preview::Slides(slides) => (slides.iter().flatten().map(String::len).sum(), 0),
    }
}

#[test]
fn repeats_and_spaces_cant_grow_a_preview_past_its_budget() {
    // One long cell, repeated across every column and down every row of every sheet.
    let long = "x".repeat(60_000);
    let sheet = format!(
        r#"<table:table><table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384"><text:p>{long}</text:p></table:table-cell></table:table-row></table:table>"#
    );
    let ods = format!("<office:spreadsheet>{}</office:spreadsheet>", sheet.repeat(MAX_SHEETS + 5));
    let Some(p) = preview("a.ods", "", &zip(&[("content.xml", &ods)])) else { panic!("no preview") };
    let (text, cells) = size(&p);
    assert!(text <= MAX_TEXT && cells <= MAX_CELLS, "{text} bytes, {cells} cells");

    // Spaces a thousand at a time: each paragraph stops at its own limit, the whole at the budget.
    let spaces = r#"<text:s text:c="1000"/>"#.repeat(200);
    let para = format!("<text:p>a{spaces}b</text:p>");
    let odt = format!("<office:text>{}</office:text>", para.repeat(400));
    let Some(Preview::Document(blocks)) = preview("a.odt", "", &zip(&[("content.xml", &odt)])) else { panic!("no preview") };
    assert!(blocks.iter().all(|b| matches!(b, Block::Paragraph { runs, .. } if runs.iter().map(|r| r.text.len()).sum::<usize>() <= MAX_LINE)));
    assert!(size(&Preview::Document(blocks)).0 <= MAX_TEXT);
    let odp = format!("<office:presentation><draw:page>{}</draw:page></office:presentation>", para.repeat(400));
    let Some(p) = preview("a.odp", "", &zip(&[("content.xml", &odp)])) else { panic!("no preview") };
    assert!(size(&p).0 <= MAX_TEXT);

    // Thousands of small tables in a text, each a million empty rows wide and long.
    let table = r#"<table:table><table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384"/></table:table-row></table:table>"#;
    let odt = format!("<office:text>{}</office:text>", table.repeat(3_000));
    let Some(p) = preview("a.odt", "", &zip(&[("content.xml", &odt)])) else { panic!("no preview") };
    assert!(size(&p).1 <= MAX_CELLS, "{} cells", size(&p).1);
}

#[test]
fn rows_past_the_grid_leave_the_next_sheet_its_budget() {
    // The first sheet's grid filled, then cells past it whose text is all the budget there is:
    // the next sheet's cell still shows, as they aren't laid out.
    let mut first = String::from(
        r#"<table:table table:name="A"><table:table-row table:number-rows-repeated="500"><table:table-cell><text:p>a</text:p></table:table-cell></table:table-row>"#,
    );
    let mut left = MAX_TEXT - MAX_ROWS;
    while left > 0 {
        let n = left.min(MAX_LINE);
        first.push_str(&format!("<table:table-row><table:table-cell><text:p>{}</text:p></table:table-cell></table:table-row>", "x".repeat(n)));
        left -= n;
    }
    first.push_str("</table:table>");
    let second = r#"<table:table table:name="B"><table:table-row><table:table-cell><text:p>second</text:p></table:table-cell></table:table-row></table:table>"#;
    let ods = format!("<office:spreadsheet>{first}{second}</office:spreadsheet>");
    let Some(Preview::Workbook(sheets)) = preview("a.ods", "", &zip(&[("content.xml", &ods)])) else { panic!("no preview") };
    assert_eq!(sheets[0].1.len(), MAX_ROWS);
    assert_eq!(sheets[1], ("B".to_string(), vec![vec!["second".to_string()]]));
}

#[test]
fn text_after_a_frames_paragraph_starts_a_line_of_its_own() {
    // A picture's caption, or a text box, in a paragraph: its own line, and what follows the
    // frame another (LibreOffice's letter template ran "here" into "<Sender's name>").
    let frame = "Before<draw:frame><draw:text-box><text:p>Caption</text:p></draw:text-box></draw:frame>After";
    let odt = format!(
        "<office:text><text:p>{frame}</text:p><text:p><draw:frame><draw:text-box><text:p>Logo</text:p></draw:text-box></draw:frame>Name</text:p></office:text>"
    );
    let Some(Preview::Document(blocks)) = preview("a.odt", "", &zip(&[("content.xml", &odt)])) else { panic!("no preview") };
    assert_eq!(blocks, vec![para(vec![run("Before\nCaption\nAfter", false, false)]), para(vec![run("Logo\nName", false, false)])]);
    // A sheet's cell, and a page: the text after the frame is kept, on its own line.
    let ods = format!(
        "<office:spreadsheet><table:table table:name=\"S\"><table:table-row><table:table-cell><text:p>{frame}</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet>"
    );
    let Some(Preview::Workbook(sheets)) = preview("a.ods", "", &zip(&[("content.xml", &ods)])) else { panic!("no preview") };
    assert_eq!(sheets[0].1, [["Before\nCaption\nAfter"]]);
    let odp = format!("<office:presentation><draw:page><text:p>{frame}</text:p></draw:page></office:presentation>");
    assert_eq!(preview("a.odp", "", &zip(&[("content.xml", &odp)])), Some(Preview::Slides(vec![vec!["Before\nCaption\nAfter".into()]])));
}

#[test]
fn spans_past_the_deepest_kept_still_close_their_own() {
    // Seventy spans inside a bold one: the inner ones past the 64 followed are closed in turn,
    // so the text after them is still the bold span's.
    let styles = r#"<office:automatic-styles><style:style style:name="B" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style></office:automatic-styles>"#;
    let deep = format!("{}inner{}", r#"<text:span text:style-name="N">"#.repeat(70), "</text:span>".repeat(70));
    let odt = format!(
        r#"<office:document-content>{styles}<office:body><office:text><text:p><text:span text:style-name="B">{deep}tail</text:span> plain</text:p></office:text></office:body></office:document-content>"#
    );
    let p = preview("a.odt", "", &zip(&[("content.xml", &odt)]));
    assert_eq!(p, Some(Preview::Document(vec![para(vec![run("innertail", true, false), run(" plain", false, false)])])));
}

#[test]
fn a_texts_table_keeps_its_repeated_rows() {
    let content = r#"<office:text><table:table>
      <table:table-row table:number-rows-repeated="3"><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row>
      <table:table-row><table:table-cell><text:p>y</text:p></table:table-cell></table:table-row>
    </table:table></office:text>"#;
    let p = preview("a.odt", "", &zip(&[("content.xml", content)]));
    assert_eq!(p, Some(Preview::Document(vec![Block::Table(vec![vec!["x".into()], vec!["x".into()], vec!["x".into()], vec!["y".into()]])])));
}

#[test]
fn a_sheets_cell_with_only_a_typed_value_shows_it() {
    let content = r#"<office:spreadsheet><table:table table:name="S"><table:table-row>
      <table:table-cell office:value-type="float" office:value="12.5"/>
      <table:table-cell office:value-type="date" office:date-value="2026-11-30"/>
      <table:table-cell office:value-type="boolean" office:boolean-value="true"/>
      <table:table-cell office:value-type="string" office:string-value="a &amp; b"/>
      <table:table-cell office:value-type="currency" office:value="12.5"><text:p>12,50 €</text:p></table:table-cell>
      <table:table-cell office:value-type="float"/>
    </table:table-row></table:table></office:spreadsheet>"#;
    let Some(Preview::Workbook(sheets)) = preview("a.ods", "", &zip(&[("content.xml", content)])) else { panic!("no preview") };
    // What a paragraph shows comes first; the attribute only stands in for a cell without one.
    assert_eq!(sheets[0].1, [["12.5", "2026-11-30", "true", "a & b", "12,50 €"]]);
}

#[test]
fn a_manifest_that_only_mentions_encryption_isnt_encrypted() {
    // Its parts are encrypted when the manifest has an `encryption-data` element for one; the
    // words in a comment, or as a file's name, are not one.
    let manifest = r#"<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><!-- no encryption-data here --><manifest:file-entry manifest:full-path="encryption-data.txt" manifest:media-type="text/plain"/></manifest:manifest>"#;
    let file = zip(&[("META-INF/manifest.xml", manifest), ("content.xml", "<office:text><text:p>hi</text:p></office:text>")]);
    assert_eq!(preview("a.odt", "", &file), Some(Preview::Document(vec![para(vec![run("hi", false, false)])])));
}

#[test]
fn a_pictures_alt_text_isnt_the_documents() {
    // A picture's title and description (its alt text, `svg:title` and `svg:desc`) aren't text
    // the document shows; a title field (`text:title`, the document's title) is.
    let frame = r#"<draw:frame><svg:title>Logo</svg:title><svg:desc>The company's logo</svg:desc><draw:image/></draw:frame>"#;
    let odt = format!(r#"<office:text><text:p>Before{frame}After <text:title>Plan</text:title></text:p></office:text>"#);
    let p = preview("a.odt", "", &zip(&[("content.xml", &odt)]));
    assert_eq!(p, Some(Preview::Document(vec![para(vec![run("BeforeAfter Plan", false, false)])])));
    let odp = format!(
        "<office:presentation><draw:page>{frame}<draw:frame><draw:text-box><text:p>Hi</text:p></draw:text-box></draw:frame></draw:page></office:presentation>"
    );
    assert_eq!(preview("a.odp", "", &zip(&[("content.xml", &odp)])), Some(Preview::Slides(vec![vec!["Hi".into()]])));
}
