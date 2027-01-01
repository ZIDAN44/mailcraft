//! Engine tests: a table pasted into a message (issue #268), by its command.

use super::*;

/// `compose.pasteHtml` pastes as the editor does: a table in HTML stays a table, and the message
/// goes with it; HTML with no table is its text.
#[test]
fn a_table_is_pasted_by_its_command() {
    let mut s = sample_session("paste-table");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Prices", "body": "Prices below"})).unwrap();
    let html = "<table><tr><td>Paper</td><td>12.50</td></tr><tr><td>Ink</td><td>8.00</td></tr></table>";
    let answer = s.run("compose.pasteHtml", &json!({"html": html})).unwrap();
    assert_eq!(answer["tables"], 1);
    let c = s.compose.clone().unwrap();
    assert_eq!(c.body, "Prices below\nPaper\t12.50\nInk\t8.00");
    assert!(c.bodies().1.is_some_and(|h| h.contains(mailcraft_mime::TABLE_CLASS)));
    let answer = s.run("compose.pasteHtml", &json!({"html": "<p>Thanks, <b>Riley</b></p>", "at": 0})).unwrap();
    assert_eq!((answer["at"].as_u64(), answer["tables"].as_u64()), (Some(13), Some(1)));
    assert!(s.compose.as_ref().unwrap().body.starts_with("Thanks, Riley"));
    assert!(s.run("compose.pasteHtml", &json!({})).is_err(), "html is needed");
}

/// `compose.insertTable` puts in an empty table to write in (issue #603), of a size that makes
/// sense, and in no plain-text message.
#[test]
fn an_empty_table_is_inserted_by_its_command() {
    let mut s = sample_session("insert-table");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Prices", "body": "Before\nAfter"})).unwrap();
    assert_eq!(s.run("compose.insertTable", &json!({"rows": 2, "columns": 3, "at": 6})).unwrap(), json!({"table": 0}));
    let c = s.compose.clone().unwrap();
    assert_eq!(c.table_places(), [(0, 7..8)], "{:?}", c.body);
    assert_eq!(c.bodies().1.unwrap().matches("<td").count(), 6);
    for wrong in [json!({"rows": 0, "columns": 2}), json!({"rows": 2}), json!({"rows": 2, "columns": 51}), json!({"rows": 1_000_000, "columns": 2})] {
        assert!(s.run("compose.insertTable", &wrong).is_err(), "{wrong}");
    }
    s.compose.as_mut().unwrap().plain = true;
    assert!(s.run("compose.insertTable", &json!({"rows": 2, "columns": 2})).is_err());
}

/// A picture in a table's cell is resized by its command too (found in review: only one in the
/// text was found), and one put in where a table ends the message has a line of its own.
#[test]
fn a_picture_in_a_cell_is_resized() {
    let mut s = sample_session("table-picture");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Prices", "body": "Before"})).unwrap();
    s.run("compose.insertTable", &json!({"rows": 2, "columns": 2})).unwrap();
    let png = crate::sample::sample_png();
    let cid = s.run("compose.insertPicture", &json!({"name": "a.png", "data": png, "tableCell": [0, 2]})).unwrap()["cid"].clone();
    s.run("compose.resizePicture", &json!({"cid": cid, "width": 240})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.tables[0].code.contains("width=\"240\""), "{}", c.tables[0].code);
    assert!(s.run("compose.resizePicture", &json!({"cid": "nope@x", "width": 240})).is_err());
    let end = c.body.chars().count();
    let put = s.run("compose.insertPicture", &json!({"name": "b.png", "data": png, "at": end})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!((c.table_places().len(), put["end"].as_u64()), (1, Some(c.body.chars().count() as u64)));
    assert!(c.body.ends_with(&format!("\n{}", mailcraft_mime::rich::PICTURE)), "{:?}", c.body);
}
