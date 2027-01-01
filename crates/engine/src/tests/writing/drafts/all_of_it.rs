//! Engine tests: what the first fix of drafts left as a gap. Lists, sides and spaces written in
//! the original of a reply, and those of a signature; empty lines alone beside a table or a
//! signature; and two spaces, or a tab, as who gets the message sees them.

use mailcraft_mime::rich::{Align, List, Para, Styles};

use super::as_written::{again, html, list, write};
use super::*;

/// Words with each kind of paragraph, double spaces, a tab and an empty line.
fn laid_out() -> (String, Styles) {
    let text = "To  do:\none\ntwo\n\nin\tthe side\nright".to_string();
    let mut st = Styles::plain(&text);
    st.paras[1] = list(List::Bullet, 0);
    st.paras[2] = list(List::Number, 1);
    st.paras[4].indent = 2;
    st.paras[5].align = Align::Right;
    (text, st)
}

/// What block `n` of the original under `c` says and how it's laid out, line by line.
fn block(c: &crate::Compose, n: usize) -> (String, Vec<Para>) {
    let (t, st) = c.quote.as_ref().unwrap().cell(n).unwrap();
    let lines = t.split('\n').count();
    (t, (0..lines).map(|l| st.para(l)).collect())
}

/// A list and the rest written in the original itself: in a cell, in text between its tables, in
/// two blocks at once, with the original quoted and not.
#[test]
fn what_is_written_in_the_original_comes_back() {
    for quoted in [false, true] {
        let mut s = sample_session(&format!("all-of-it-original-{quoted}"));
        s.run("options.replyQuoted", &json!({"on": quoted})).unwrap();
        super::super::quote::open_mill(&mut s);
        s.run("mail.reply", &json!({})).unwrap();
        let c = s.compose.as_mut().unwrap();
        let q = c.quote.clone().unwrap();
        assert_eq!(q.quoted, quoted);
        let of = |words: &str| (0..q.cells()).find(|n| q.cell(*n).unwrap().0.contains(words)).unwrap();
        let (outer, cell, side) = (of("We will"), of("A warning"), of("Mill"));
        for n in [outer, cell, side] {
            let (text, mut st) = laid_out();
            if n == outer {
                // One's own words from the second line on, the first and last the original's.
                st.paras.iter_mut().enumerate().for_each(|(i, p)| p.quote = quoted && (i == 0 || i == 5));
            }
            c.set_quote_cell(n, text, st);
        }
        let was = c.clone();
        let (told, sent, _) = was.bodies();
        assert!(sent.as_ref().is_some_and(|h| h.matches(">one</li>").count() == 3), "{sent:?}");
        for time in ["once", "twice"] {
            let c = again(&mut s, "Re: Invoice");
            assert_eq!((c.quote.as_ref().unwrap().cells(), c.quote.as_ref().unwrap().quoted), (q.cells(), quoted), "{time}");
            for n in 0..q.cells() {
                let (now, then) = (block(&c, n), block(&was, n));
                if [outer, cell, side].contains(&n) {
                    assert_eq!(now, then, "block {n}, {time}, quoted: {quoted}");
                } else {
                    assert_eq!(now.0, then.0, "block {n}, {time}, quoted: {quoted}");
                }
            }
            assert_eq!(c.bodies().0, told, "{time}, quoted: {quoted}");
            assert_eq!(c.bodies().1, sent, "{time}, quoted: {quoted}");
        }
    }
}

/// Mail from another MailCraft, its own changed original in it, is the original as it came: what
/// it has marked as written in isn't this reply's.
#[test]
fn what_another_mailcraft_wrote_in_is_the_originals() {
    let mut s = sample_session("all-of-it-theirs");
    super::super::quote::open_mill(&mut s);
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_mut().unwrap();
    let (text, st) = laid_out();
    c.set_quote_cell(0, text, st);
    let came = c.quote.as_ref().unwrap().html();
    let raw = format!("From: z@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{came}");
    let p = mailcraft_mime::parse(raw.as_bytes()).unwrap();
    let q = crate::Quote::of(Default::default(), p.clone(), &p, &[], &came).expect("a quote");
    assert!(came.contains("mailcraft-edit") && !q.html.contains("mailcraft-edit"), "{}", q.html);
}

/// A signature's list, its doubled spaces and its side, put into a message, sent, and opened
/// again; the signature's own text has the bullets.
#[test]
fn a_signatures_list_comes_back() {
    let mut s = sample_session("all-of-it-signature");
    let (text, st) = laid_out();
    let html_of = mailcraft_mime::rich::to_html(&text, &st);
    s.run("account.setSignature", &json!({"account": "sample", "signature": text, "html": html_of})).unwrap();
    let kept = s.default_signature("sample", false).unwrap();
    assert!(kept.html.contains("<li>one</li>") && kept.text.contains("• one"), "{kept:?}");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Signed"})).unwrap();
    let was = s.compose.clone().unwrap();
    assert!(was.body.ends_with(&text), "{:?}", was.body);
    let first = was.body.split('\n').count() - st.paras.len();
    assert_eq!(was.styles.paras.get(first..), Some(&st.paras[..]));
    assert!(html(&was).contains("<li>one</li>"));
    for time in ["once", "twice"] {
        let c = again(&mut s, "Signed");
        assert_eq!((c.body.as_str(), &c.styles.paras, html(&c)), (was.body.as_str(), &was.styles.paras, html(&was)), "{time}");
    }
}

/// Every way empty lines stand beside tables, and beside a signature that went in without its
/// `-- ` line: as many come back, and are sent, as were written.
#[test]
fn empty_lines_beside_a_table_come_back() {
    for i in 0..27 {
        let (before, between, after) = (i / 9, i / 3 % 3, i % 3);
        let subject = format!("Empty lines {i}");
        let mut s = sample_session(&format!("all-of-it-empty-{i}"));
        write(&mut s, &subject, "x", &[]);
        let c = s.compose.as_mut().unwrap();
        c.set_text(String::new());
        assert_eq!(c.insert_table(0..0, 1, 2), Some(0));
        let end = c.body.chars().count();
        c.body.push_str(&"\n".repeat(between + 1));
        c.styles.fit(&c.body);
        let at = end + between + 1;
        assert_eq!(c.insert_table(at..at, 2, 1), Some(1));
        let (mut body, mut styles) = ("\n".repeat(before), Styles::plain(&"\n".repeat(before)));
        mailcraft_mime::rich::append(&mut body, &mut styles, &c.body, &c.styles);
        mailcraft_mime::rich::append(&mut body, &mut styles, &"\n".repeat(after), &Styles::plain(&"\n".repeat(after)));
        (c.body, c.styles) = (body, styles);
        let was = c.clone();
        assert_eq!(was.table_places().len(), 2, "{:?}", was.body);
        assert_eq!(html(&was).matches("<br>").count(), before + between + after + 4, "each line, and the four empty cells");
        for time in ["once", "twice"] {
            let c = again(&mut s, &subject);
            assert_eq!((c.body.as_str(), c.table_places()), (was.body.as_str(), was.table_places()), "{before} {between} {after}, {time}");
            assert_eq!(html(&c), html(&was), "{before} {between} {after}, {time}");
        }
    }
}

#[test]
fn empty_lines_beside_a_signature_come_back() {
    for (i, body) in ["S", "\nS", "\n\nS", "S\n", "S\n\n", "\nS\n", "T\nS", "T\n\nS", "S\nT", "S\n\nT", "\nT\n\nS\n\nT\n"].into_iter().enumerate() {
        let subject = format!("Beside a signature {i}");
        let mut s = sample_session(&format!("all-of-it-signed-{i}"));
        let code = "<table><tr><td>Riley</td><td>Producer</td></tr></table>";
        s.run("account.setSignature", &json!({"account": "sample", "signature": "", "code": code})).unwrap();
        s.run("options.signatureLine", &json!({"on": false})).unwrap();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject})).unwrap();
        let c = s.compose.as_mut().unwrap();
        // The tables in the places of each `T`, the signature in that of `S`.
        c.body = body.replace('S', &c.signature).replace('T', "");
        c.styles = Styles::plain(&c.body);
        c.find_signature();
        let signature = c.signature.chars().count();
        let (mut at, mut tables) = (0, 0);
        for ch in body.chars() {
            match ch {
                'S' => at += signature,
                'T' => {
                    let had = c.body.chars().count();
                    assert_eq!(c.insert_table(at..at, 1, 2), Some(tables), "{body:?}");
                    (at, tables) = (at + c.body.chars().count() - had, tables + 1);
                }
                _ => at += 1,
            }
        }
        let was = c.clone();
        assert!(was.signature_at().is_some() && was.body.matches('\n').count() == body.matches('\n').count() + 1, "{body:?}: {:?}", was.body);
        let sent = |c: &crate::Compose| c.bodies_with(&c.signature_code).1.unwrap_or_default();
        // As many empty lines go as the editor shows.
        let empty = body.split('\n').filter(|l| l.is_empty()).count();
        let cells = was.table_places().len() * 2;
        assert_eq!(sent(&was).matches("<div><br></div>").count(), empty + cells, "{body:?}: {}", sent(&was));
        for time in ["once", "twice"] {
            let c = again(&mut s, &subject);
            assert_eq!((c.body.as_str(), c.table_places()), (was.body.as_str(), was.table_places()), "{body:?}, {time}");
            assert_eq!((c.signature_at(), sent(&c)), (was.signature_at(), sent(&was)), "{body:?}, {time}");
        }
    }
}

/// A line put at the left in a cell whose text is centred is at the left where it's sent, and when
/// it's opened again.
#[test]
fn a_line_at_the_left_of_a_centred_cell_stays_there() {
    let mut s = sample_session("all-of-it-left");
    write(&mut s, "Left", "x", &[]);
    let c = s.compose.as_mut().unwrap();
    c.set_text(String::new());
    let parts = mailcraft_mime::pasted_tables("<table><tr><td align=\"center\">a</td><td>b</td></tr></table>").unwrap();
    c.paste_parts(0..0, parts);
    c.in_table_cell(0, 0, |c| {
        assert_eq!(c.styles.para(0).align, Align::Center);
        c.body = "left\nmiddle".into();
        c.styles = Styles::plain(&c.body);
        c.styles.paras[1].align = Align::Center;
    })
    .unwrap();
    let sides = |c: &crate::Compose| {
        let mut out = Vec::new();
        c.clone().in_table_cell(0, 0, |c| out = c.styles.paras.iter().map(|p| p.align).collect());
        out
    };
    assert_eq!(sides(s.compose.as_ref().unwrap()), [Align::Left, Align::Center]);
    let sent = html(s.compose.as_ref().unwrap());
    assert!(sent.contains("text-align:left\">left<"), "{sent}");
    for _ in 0..2 {
        let c = again(&mut s, "Left");
        assert_eq!(sides(&c), [Align::Left, Align::Center]);
        assert_eq!(html(&c), sent);
    }
}

/// Layouts a review found drafts losing: a cell with nothing in
/// it, a box over a picture, struck words, text laid out by hand, a line around a cell.
const LAYOUTS: [&str; 8] = [
    "<p>Hi</p><table width=\"100%\"><tr><td>Hello Ann</td><td>&nbsp;</td></tr></table><p>Regards</p>",
    "<table><tr><td>&nbsp;</td><td>Hello Ann</td><td>&nbsp;</td></tr><tr><td>a</td><td></td><td>b</td></tr></table>",
    "<table align=\"center\"><tr><td>&nbsp;</td><td width=\"20\">a</td><td>b</td></tr></table>",
    "<p>Price <s>20</s> 15</p><table width=\"600\"><tr><td><s>old</s></td><td>new</td></tr></table>",
    "<div style=\"position:relative;width:300px\"><img src=\"cid:a@x\" width=\"300\"><div style=\"position:absolute;left:4px;top:10px\">over</div></div><p>After</p>",
    "<table align=\"right\" width=\"50%\"><tr><td style=\"border:1px solid #000\">word</td><td>&nbsp;</td></tr></table>",
    "<pre>a  b\n c</pre><ul><li>one<ul><li>two</li></ul></li></ul><dl><dt>x</dt><dd>y</dd></dl>",
    "<p>One line alone</p>",
];

/// Each message of the snapshots and each of [`LAYOUTS`], one text of its original written in, or
/// all of them: every text is where it was, and as it was, time after time, and so is what's sent.
#[test]
fn every_kind_of_mail_written_in_comes_back() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui-egui/src/tests/snapshots/mail");
    let mails = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "html"));
    let mut all: Vec<String> = mails.map(|p| std::fs::read_to_string(p).unwrap()).collect();
    assert!(all.len() > 5, "{dir:?}");
    all.extend(LAYOUTS.map(str::to_string));
    let mut written_in = 0;
    for html in all {
        let raw = format!("From: z@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
        let p = mailcraft_mime::parse(raw.as_bytes()).unwrap();
        let q = crate::Quote::of(Default::default(), p.clone(), &p, &[], &html).expect("an original");
        // Each text alone (the first few, and the last), then all of them.
        let n = q.cells();
        let alone = (0..n.min(4)).chain(n.checked_sub(1)).map(|i| vec![i]);
        for which in alone.chain([(0..n).collect()]) {
            for quoted in [false, true] {
                let ctx = format!("{which:?}, {quoted}: {}", html.chars().take(300).collect::<String>());
                let q = crate::Quote { quoted, ..q.clone() };
                let outer = q.outer();
                let mut c = crate::Compose { quote: Some(std::sync::Arc::new(q)), ..Default::default() };
                c.set_quote_cells(
                    which
                        .iter()
                        .map(|&n| {
                            let (text, mut st) = laid_out();
                            st.set_quoted(quoted && outer[n]);
                            // A paragraph quoted where it came from, pasted into a cell or under.
                            st.paras[2].quote = true;
                            (n, format!("{text}{n}"), st)
                        })
                        .collect(),
                );
                let was = c.quote.as_deref().unwrap();
                let (sent, said, texts) = (was.html(), was.text(), was.cell_texts());
                let mut html = sent.clone();
                for _ in 0..3 {
                    let back = crate::Quote::reopened(Default::default(), &p, html);
                    assert_eq!((back.quoted, back.cells(), back.outer()), (quoted, n, outer.clone()), "{ctx}");
                    for (i, (now, then)) in back.cell_texts().iter().zip(&texts).enumerate() {
                        assert_eq!(now.0, then.0, "text {i}, {ctx}");
                        let lines = now.0.split('\n').count();
                        assert!((0..lines).all(|l| now.1.para(l) == then.1.para(l)), "text {i}, {ctx}: {:?}\n{:?}", now.1.paras, then.1.paras);
                    }
                    html = back.html();
                    assert_eq!((&html, back.text()), (&sent, said.clone()), "{ctx}");
                }
                assert!(!sent.contains('\u{336}'), "{ctx}");
                written_in += which.len();
            }
        }
    }
    assert!(written_in > 200, "{written_in}");
}

/// What servers were seen to do to a message's HTML, and what the HTML allows them.
fn rewritten(html: &str, how: usize) -> String {
    match how {
        0 => html.replace('\n', "\r\n"),
        1 => format!(
            "<html>\r\n<head>\r\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\">\r\n\
             <style type=\"text/css\">P {{margin-top:0}}</style></head>\r\n<body dir=\"ltr\">\r\n{html}</body>\r\n</html>\r\n"
        ),
        2 => html.replace("&nbsp;", "\u{a0}"),
        3 => html.replace("&nbsp;", "&#160;").replace('\u{a0}', "&#xA0;"),
        // Its long lines broken where there's a space, in a tag too.
        4 => {
            let mut at = 0;
            let fold = |c: char| {
                at = if c == '\n' { 0 } else { at + 1 };
                if c == ' ' && at > 60 {
                    at = 0;
                    return "\r\n ".to_string();
                }
                c.to_string()
            };
            html.chars().map(fold).collect()
        }
        // Its text alone folded, at 76 as quoted-printable and some servers do.
        5 => {
            let (mut out, mut at, mut tag) = (String::new(), 0, false);
            for c in html.chars() {
                tag = (tag || c == '<') && c != '>';
                at = if c == '\n' { 0 } else { at + 1 };
                if c == ' ' && at > 40 && !tag {
                    at = 0;
                    out.push_str("\r\n");
                } else {
                    out.push(c);
                }
            }
            out
        }
        // Laid out in lines, each block's content on one of its own.
        _ => {
            let mut out = String::new();
            let mut rest = html;
            while let Some((before, tag)) = rest.split_once('<') {
                let (tag, after) = tag.split_once('>').unwrap();
                let block = ["div", "li", "ul", "ol", "hr"].iter().any(|b| tag.trim_start_matches('/').split(' ').next() == Some(b));
                let line = if block { "\r\n    " } else { "" };
                out.push_str(&format!("{before}{line}<{tag}>{line}"));
                rest = after;
            }
            out + rest
        }
    }
}

/// Drafts of every kind of part in any order (text in lists and not, empty lines, tables, the
/// signature with its line and without), each saved and opened twice, and as servers give them
/// back ([`rewritten`]): the same each time.
#[test]
fn any_mix_of_parts_comes_back() {
    let mut s = sample_session("all-of-it-mix");
    let code = "<table><tr><td>Riley</td><td>Producer</td></tr></table>";
    s.run("account.setSignature", &json!({"account": "sample", "signature": "", "code": code})).unwrap();
    // (A generator of its own, the same each run.)
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut pick = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n).unwrap()
    };
    for round in 0..120 {
        let subject = format!("Mix {round}");
        s.run("options.signatureLine", &json!({"on": pick(2) == 0})).unwrap();
        s.run("options.composeFont", &json!({"font": ([None, Some("Georgia")][pick(2)])})).unwrap();
        s.run("options.composeSize", &json!({"size": ([11, 14][pick(2)])})).unwrap();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject})).unwrap();
        let c = s.compose.as_mut().unwrap();
        let signature = c.signature.clone();
        let (mut body, mut styles) = (String::new(), Styles::plain(""));
        let parts = 1 + pick(7);
        let signed = pick(parts as u64 + 1);
        let mut tables = Vec::new();
        for i in 0..parts {
            let words = match (i == signed, pick(7)) {
                (true, _) => signature.clone(),
                (_, 0) => String::new(),
                (_, 1) => {
                    tables.push(body.chars().count() + usize::from(i > 0));
                    String::new()
                }
                (_, n) => ["one  two", " three\tfour \u{a0} 10\u{a0}000", "--", "\u{a0}x", "-- "][n - 2].to_string(),
            };
            let mut st = Styles::plain(&words);
            if i != signed && !words.is_empty() {
                st.paras[0] = Para { list: [List::None, List::Bullet, List::Number][pick(3)], indent: pick(3) as u8, ..Default::default() };
            }
            if i > 0 {
                mailcraft_mime::rich::append(&mut body, &mut styles, "\n", &Styles::plain("\n"));
            }
            mailcraft_mime::rich::append(&mut body, &mut styles, &words, &st);
        }
        (c.body, c.styles) = (body, styles);
        c.find_signature();
        for at in tables.into_iter().rev() {
            assert_eq!(c.insert_table(at..at, 1, 2), Some(0));
        }
        let was = c.clone();
        let sent = |c: &crate::Compose| c.bodies_with(&c.signature_code).1.unwrap_or_default();
        for time in ["once", "twice"] {
            let c = again(&mut s, &subject);
            let ctx = format!("{subject}, {time}: {:?}\n{}", was.body, sent(&was));
            assert_eq!(c.body, was.body, "{ctx}");
            assert_eq!(c.styles.paras, was.styles.paras, "{ctx}");
            assert_eq!(c.table_places(), was.table_places(), "{ctx}");
            assert_eq!(sent(&c), sent(&was), "{ctx}");
        }
        let key = draft_key(&mut s, &subject);
        // (One with nothing formatted goes as plain text.)
        for how in (0..7).filter(|_| !sent(&was).is_empty()) {
            let html = rewritten(&sent(&was), how);
            let raw = format!("From: me@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
            let c = s.compose_from_saved("sample", &key, raw.as_bytes()).unwrap();
            let ctx = format!("{subject}, {how}: {:?}\n{html}", was.body);
            // (A space that ends a line shows nowhere: one laid out in lines loses it.)
            let trimmed = |b: &str| b.split('\n').map(|l| l.trim_end_matches(' ').to_string()).collect::<Vec<_>>();
            let same = if how == 6 { trimmed(&c.body) == trimmed(&was.body) } else { c.body == was.body };
            assert!(same, "{:?}\n{ctx}", c.body);
            assert_eq!(c.styles.paras, was.styles.paras, "{ctx}");
            assert_eq!((c.font.as_deref(), c.size), (was.font.as_deref(), was.size.filter(|z| *z != 11)), "{ctx}");
            assert_eq!(c.signature_at().is_some(), was.signature_at().is_some(), "{ctx}");
            assert_eq!(c.table_places().len(), was.table_places().len(), "{ctx}");
        }
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// A draft in plain text keeps each space and empty line in it: it was read as the reading pane
/// shows one, tidied.
#[test]
fn plain_text_comes_back_as_it_was() {
    let mut s = sample_session("all-of-it-plain");
    let bodies = [
        "a ",
        "a\n",
        "a\n\n\n",
        "\n\n a",
        "a\n ",
        "a\t",
        "a  b",
        "\n",
        "-- \n",
        "a\n\n\n\nb \nc",
        ">y\n.\nFrom x",
        "x\u{a0}\u{a0}y\u{a0}",
        "a\n-- \nRiley\n\n",
    ];
    for (i, body) in bodies.iter().enumerate() {
        let subject = format!("Plain {i}");
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject, "body": body})).unwrap();
        for _ in 0..2 {
            assert_eq!(again(&mut s, &subject).body, *body, "{body:?}");
        }
        // Without what says MailCraft wrote it, as some servers keep a message.
        let key = draft_key(&mut s, &subject);
        let raw = s.readable_raw(&key).unwrap();
        let raw: Vec<u8> = String::from_utf8_lossy(&raw).replace("X-Mailer: ", "X-Gone: ").into_bytes();
        assert_eq!(s.compose_from_saved("sample", &key, &raw).unwrap().body, *body, "{body:?}");
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// A server that gives a plain-text draft back with a page it made of it (found with grommunio):
/// the text as it was written.
#[test]
fn plain_text_a_server_made_a_page_of_comes_back() {
    let mut s = sample_session("all-of-it-made");
    let raw = "From: riley@studio.example\r\nSubject: Made\r\nX-Mailer: MailCraft 0.47.0\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=Z\r\n\r\n--Z\r\nContent-Type: text/plain\r\n\r\na  b \r\n\r\n\r\nc\t\r\n\r\n--Z\r\nContent-Type: text/html\r\n\r\n<html><head></head>\r\n<body>\r\n<pre>a  b \r\n\r\n\r\nc\t\r\n</pre>\r\n</body></html>\r\n--Z--\r\n";
    let formatted = raw.replace("<pre>a", "<pre><b>a</b>").replace("Subject: Made", "Subject: Formatted");
    for (uid, raw, body) in [(9_001, raw.to_string(), "a  b \n\n\nc\t"), (9_002, formatted, "a  b\n\nc")] {
        let key = mailcraft_model::MessageKey { account: "sample".into(), folder: "Drafts".into(), validity: 1, uid };
        let key = file_whole(&mut s, key, raw.as_bytes());
        s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
        assert_eq!(s.compose.as_ref().unwrap().body, body);
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// A signature with a line drawn in it (found in review: taken for the one over a reply's original,
/// the signature's code wasn't sent, and another put in went beside it), as HTML and as code.
#[test]
fn a_line_in_a_signature_is_the_signatures() {
    let text = "Riley\n\nProducer";
    let mut st = Styles::plain(text);
    st.paras[1].rule = true;
    let html = mailcraft_mime::rich::to_html(text, &st);
    assert!(html.contains("<hr"));
    for as_code in [false, true] {
        for reply in [false, true] {
            let mut s = sample_session(&format!("all-of-it-rule-{as_code}-{reply}"));
            let given = if as_code {
                json!({"account": "sample", "signature": "", "code": html})
            } else {
                json!({"account": "sample", "signature": "", "html": html})
            };
            s.run("account.setSignature", &given).unwrap();
            let subject = if reply {
                super::super::quote::open_mill(&mut s);
                s.run("mail.reply", &json!({})).unwrap();
                "Re: Invoice"
            } else {
                s.run("mail.new", &json!({})).unwrap();
                s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Ruled"})).unwrap();
                "Ruled"
            };
            let was = s.compose.clone().unwrap();
            // (A message's lines end CR LF, and so do those of the code read from it.)
            let sent = |c: &crate::Compose| c.bodies_with(&c.signature_code).1.unwrap_or_default().replace("\r\n", "\n");
            assert!(was.signature_at().is_some(), "{:?}", was.body);
            assert_eq!(sent(&was).matches("<hr").count(), 1 + usize::from(reply), "{}", sent(&was));
            // Put in again, it takes its own place.
            s.run("compose.insertSignature", &json!({})).unwrap();
            assert_eq!(s.compose.as_ref().unwrap().body, was.body, "{as_code}, {reply}");
            let c = again(&mut s, subject);
            assert_eq!((c.body.as_str(), sent(&c)), (was.body.as_str(), sent(&was)), "{as_code}, {reply}");
            // (One that isn't code is the message's own text once it's opened again: whole still.)
            s.run("compose.insertSignature", &json!({})).unwrap();
            let body = &s.compose.as_ref().unwrap().body;
            assert!(if as_code { *body == was.body } else { body.contains("-- \nRiley\n\nProducer") }, "{body:?}");
        }
    }
}

/// The message's own typeface and size, for its empty lines and what's written on in it.
#[test]
fn the_messages_own_font_comes_back() {
    let mut s = sample_session("all-of-it-font");
    s.run("options.composeFont", &json!({"font": "Georgia"})).unwrap();
    s.run("options.composeSize", &json!({"size": 14})).unwrap();
    write(&mut s, "In Georgia", "one\n\ntwo", &[]);
    s.compose.as_mut().unwrap().insert_table(0..0, 1, 2).unwrap();
    let was = html(s.compose.as_ref().unwrap());
    s.run("options.composeFont", &json!({"font": null})).unwrap();
    for _ in 0..2 {
        let c = again(&mut s, "In Georgia");
        assert_eq!((c.font.as_deref(), c.size), (Some("Georgia"), Some(14)));
        assert_eq!(html(&c), was);
    }
}

/// What wasn't changed in an original that was written in goes as harmless as one that wasn't: its
/// pictures under the message's own names, no script, no link but to the web or an address.
#[test]
fn the_rest_of_an_original_stays_harmless() {
    let html = "<p onclick=\"a()\">First</p><table width=\"600\" background=\"cid:back@x\"><tr><td><a href=\"javascript:alert(1)\">bad</a> \
        <a href=\"https://a.example/?x=1&amp;y=2\">good</a><img src=\"cid:logo@x\" width=\"40\" height=\"20\"></td>\
        <td><script>alert(2)</script><img src=\"file:///c:/secret.png\">&lt;script&gt;alert(3)&lt;/script&gt;</td></tr></table>";
    let raw = format!("From: z@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
    let p = mailcraft_mime::parse(raw.as_bytes()).unwrap();
    let given = [("cid:logo@x".to_string(), "mine1@y".to_string()), ("cid:back@x".to_string(), "mine2@y".to_string())];
    let renamed = mailcraft_mime::parse(raw.replace("logo@x", "mine1@y").as_bytes()).unwrap();
    for quoted in [false, true] {
        let q = crate::Quote::of(Default::default(), p.clone(), &renamed, &given, html).expect("an original");
        let mut c = crate::Compose { quote: Some(std::sync::Arc::new(crate::Quote { quoted, ..q })), ..Default::default() };
        let (text, st) = laid_out();
        c.set_quote_cells(vec![(0, text, st)]);
        let sent = c.quote.as_deref().unwrap().html();
        let back = crate::Quote::reopened(Default::default(), &renamed, sent.clone()).html();
        assert_eq!(back, sent);
        assert!(sent.contains("cid:mine1@y") && sent.contains("cid:mine2@y") && !sent.contains("@x"), "{sent}");
        assert!(sent.contains("href=\"https://a.example/?x=1&amp;y=2\"") && sent.contains(">good"), "{sent}");
        for bad in ["javascript:", "onclick", "<script", "file:", "alert(2)"] {
            assert!(!sent.contains(bad), "{bad}: {sent}");
        }
    }
}

/// A line drawn first or last in a signature is part of it (found in review: only one between its
/// lines was).
#[test]
fn a_line_at_an_end_of_a_signature_stays() {
    for (text, rule) in [("\nRiley", 0), ("Riley\n", 1)] {
        let mut st = Styles::plain(text);
        st.paras[rule].rule = true;
        let (back, styles, _) = mailcraft_mime::signature_html(&mailcraft_mime::rich::to_html(text, &st));
        assert_eq!(back, text);
        assert!(styles.para(rule).rule);
    }
}

/// A table put in on a list's line is no item of it: the plain copy numbered it, till the draft
/// was opened again.
#[test]
fn a_table_put_in_on_a_lists_line_is_no_item() {
    let mut s = sample_session("all-of-it-table-list");
    write(&mut s, "On a list", "\na", &[(0, list(List::Number, 0)), (1, list(List::Number, 0))]);
    s.compose.as_mut().unwrap().insert_table(0..0, 1, 2).unwrap();
    let was = s.compose.clone().unwrap();
    assert_eq!(was.styles.paras[0], Para::default());
    let c = again(&mut s, "On a list");
    assert_eq!((c.bodies().0, html(&c)), (was.bodies().0, html(&was)));
}

/// A code signature in a draft of MailCraft 0.46, which had an empty line more on each side of it
/// than the text, and no-break spaces as they are; and one with its own line trimmed by a server.
#[test]
fn a_draft_of_an_earlier_version_opens_as_it_was() {
    let mut s = sample_session("all-of-it-earlier");
    write(&mut s, "Earlier", "x", &[]);
    again(&mut s, "Earlier");
    let key = draft_key(&mut s, "Earlier");
    let open = "<div style=\"font-family: Aptos, Calibri, 'Segoe UI', Arial, sans-serif; font-size: 11pt\">";
    let code = "<table><tr><td>Riley</td></tr></table>";
    let old = format!("{open}\n<div>Hi\u{a0} there</div>\n<div><br></div>\n<div>-- </div>\n</div>\n<div class=\"mailcraft-signature\">{code}</div>");
    let bare = format!("{open}\n<div>Hi</div>\n<div><br></div>\n</div>\n<div class=\"mailcraft-signature\">{code}</div>");
    let new = format!("{open}\n<div>Hi</div>\n<div>--</div>\n</div>\n{}", mailcraft_mime::mark_signature(code, true));
    for (html, text) in [(old, "Hi\u{a0} there\n\n-- \nRiley"), (bare, "Hi\nRiley"), (new, "Hi\n-- \nRiley")] {
        let raw =
            format!("From: me@x.example\r\nX-Mailer: MailCraft 0.46.0\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
        let c = s.compose_from_saved("sample", &key, raw.as_bytes()).unwrap();
        assert_eq!((c.body.as_str(), c.signature_code.as_str()), (text, code));
        assert!(c.signature_at().is_some());
    }
}

/// An original nobody wrote in, quoted, is byte for byte the same each time; one whose addresses
/// have the character that marks a text keeps what's written in it.
#[test]
fn an_original_stays_as_long_as_it_is() {
    let page = "<table background=\"https://x.example/\u{E006}0\u{E006}\"><tr><td>a</td><td>b</td></tr></table>";
    let raw = format!("From: z@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{page}");
    let p = mailcraft_mime::parse(raw.as_bytes()).unwrap();
    let q = crate::Quote::of(Default::default(), p.clone(), &p, &[], page).expect("an original");
    let q = crate::Quote { quoted: true, ..q };
    let sent = q.html();
    let twice = crate::Quote::reopened(Default::default(), &p, crate::Quote::reopened(Default::default(), &p, sent.replace('\n', "\r\n")).html());
    assert_eq!(twice.html().replace("\r\n", "\n"), sent);
    let mut c = crate::Compose { quote: Some(std::sync::Arc::new(q)), ..Default::default() };
    let (text, st) = laid_out();
    c.set_quote_cells(vec![(1, text.clone(), st.clone())]);
    let back = crate::Quote::reopened(Default::default(), &p, c.quote.as_deref().unwrap().html());
    assert_eq!(back.cell_texts()[1].0, text);
    assert_eq!(back.cell_texts()[1].1.paras[0].list, st.paras[0].list);
}

/// Plain text taken back from the Outbox keeps the empty lines it ends in, each time (only a
/// draft's last line was ended: one went each time it was taken back).
#[test]
fn plain_text_taken_back_from_the_outbox_is_as_it_was() {
    let mut s = sample_session("all-of-it-outbox");
    let key = mailcraft_model::MessageKey { account: "sample".into(), folder: crate::session::OUTBOX.into(), validity: 1, uid: 1 };
    for body in ["a", "a\n\n", "\n"] {
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Waits", "body": body})).unwrap();
        let mut c = s.compose.clone().unwrap();
        for _ in 0..3 {
            let d = s.draft_of(&c, false).unwrap();
            let (raw, _) = s.compose_bytes(&c, &d).unwrap();
            c = s.compose_from_saved("sample", &key, &raw).unwrap();
            assert_eq!(c.body, body);
        }
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// A message of tables alone keeps its typeface and size, which its cells are written in.
#[test]
fn a_message_of_tables_alone_keeps_its_font() {
    let mut s = sample_session("all-of-it-tables-font");
    s.run("options.composeFont", &json!({"font": "Georgia"})).unwrap();
    s.run("options.composeSize", &json!({"size": 14})).unwrap();
    write(&mut s, "Tables", "", &[]);
    s.compose.as_mut().unwrap().insert_table(0..0, 1, 2).unwrap();
    let was = html(s.compose.as_ref().unwrap());
    assert!(was.contains("Georgia"));
    s.run("options.composeFont", &json!({"font": null})).unwrap();
    for _ in 0..2 {
        let c = again(&mut s, "Tables");
        assert_eq!((c.font.as_deref(), c.size, html(&c)), (Some("Georgia"), Some(14), was.clone()));
    }
}

/// What a server puts between the parts of an original isn't read into who wrote which: one's own
/// words came back as the sender's.
#[test]
fn ones_own_words_stay_ones_own_however_they_are_laid_out() {
    let raw = "From: z@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<div>theirs</div><div>more</div>";
    let p = mailcraft_mime::parse(raw.as_bytes()).unwrap();
    let q = crate::Quote::of(Default::default(), p.clone(), &p, &[], "<div>theirs</div><div>more</div>").expect("an original");
    let mut c = crate::Compose { quote: Some(std::sync::Arc::new(crate::Quote { quoted: true, ..q })), ..Default::default() };
    let text = "theirs\nmine\nmore".to_string();
    let mut st = Styles::plain(&text);
    (st.paras[0].quote, st.paras[2].quote) = (true, true);
    c.set_quote_cells(vec![(0, text, st)]);
    let sent = c.quote.as_deref().unwrap().html();
    assert!(sent.contains("<div class=\"mailcraft-own\">"), "{sent}");
    for gap in ["", "\r\n", "  "] {
        let back = crate::Quote::reopened(
            Default::default(),
            &p,
            sent.replace("<div class=\"mailcraft-own\">", &format!("{gap}<div class=\"mailcraft-own\">")),
        );
        let quoted: Vec<bool> = back.cell_texts()[0].1.paras.iter().map(|p| p.quote).collect();
        assert_eq!(quoted, [true, false, true], "{gap:?}");
    }
}
