//! What a web form on a site mails (#419): each question a band across two columns, its answer
//! under it, set in by an empty cell. No row had words in two cells, so it wasn't laid out, and
//! its text drew the table in lines, rows of them between a question and its answer.

use super::*;

#[test]
fn a_web_forms_answers_are_laid_out_under_their_questions() {
    let field = |question: &str, answer: &str| {
        format!(
            r##"<tr bgcolor="#EAF2FA">
<td colspan="2"><font style="font-family: sans-serif; font-size:12px;"><strong>{question}</strong></font></td>
</tr>
<tr bgcolor="#FFFFFF">
<td width="20">&nbsp;</td>
<td><font style="font-family: sans-serif; font-size:12px;">{answer}</font></td>
</tr>"##
        )
    };
    let form = format!(
        r##"<html><body><table width="99%" border="0" cellpadding="1" cellspacing="0" bgcolor="#EAEAEA"><tr><td>
<table width="100%" border="0" cellpadding="5" cellspacing="0" bgcolor="#FFFFFF">{}{}</table></td></tr></table></body></html>"##,
        field("Name", "Zoe Park"),
        field("Passengers", "8")
    );
    let blocks = html_layout(&form);
    let [Block::Table(outer)] = &blocks[..] else { panic!("laid out: {blocks:?}") };
    let [Block::Table(t)] = &outer.rows[0][0].blocks[..] else { panic!("the form: {outer:?}") };
    let spans: Vec<Vec<u16>> = t.rows.iter().map(|r| r.iter().map(|c| c.span.max(1)).collect()).collect();
    assert_eq!(spans, [vec![2], vec![1, 1], vec![2], vec![1, 1]]);
    assert_eq!((t.rows[1][0].width, t.rows[1][0].blocks.len()), (Some(Width::Px(20)), 0), "set in by the empty cell");
}

proptest::proptest! {
    /// A table of any shape, cells empty or not, wide or not, one in another: laid out, or with no
    /// columns and its text drawn with no lines of a table's.
    #[test]
    fn no_small_table_is_drawn_in_lines(rows in proptest::collection::vec(proptest::collection::vec((0u8..6, 0u8..4, 1u8..4), 1..5), 1..6)) {
        let table = |inner: &str| {
            let cells = |row: &Vec<(u8, u8, u8)>| -> String {
                row.iter()
                    .map(|(what, width, span)| {
                        let width = ["", " width=\"20\"", " width=\"50%\"", " style=\"width:30px\""][usize::from(*width)];
                        let what = ["", "&nbsp;", " ", "<b>Zoe</b>", "<p>Ana</p><p>Lima</p>", inner][usize::from(*what)];
                        format!("<td colspan=\"{span}\"{width}>{what}</td>")
                    })
                    .collect()
            };
            format!("<table>{}</table>", rows.iter().map(|r| format!("<tr>{}</tr>", cells(r))).collect::<String>())
        };
        let html = format!("<p>Hello</p>{}", table(&table("8")));
        if html_layout(&html).is_empty() {
            let text: String = crate::html_to_rich(&html).iter().flatten().map(|s| s.text.as_str()).collect();
            proptest::prop_assert!(!text.contains(['─', '│']), "{html}
{text}");
        }
    }
}
