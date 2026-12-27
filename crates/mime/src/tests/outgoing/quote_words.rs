use super::*;

/// The words a German window gives a reply, as the UI fills them from its catalog (Outlook
/// writes the original's header in the user's language).
fn german() -> QuoteWords {
    fn date(s: &str) -> String {
        s.replace("Wed", "Mi")
    }
    let s = |x: &str| x.to_string();
    QuoteWords { from: s("Von:"), sent: s("Gesendet:"), to: s("An:"), cc: s("Cc:"), subject: s("Betreff:"), date, ..Default::default() }
}

fn simple() -> Parsed {
    let raw = b"From: Zoe Park <zoe@studio.example>\r\nTo: Ann <ann@studio.example>\r\nCc: Kim <kim@studio.example>\r\nSubject: Plans\r\n\
Date: Wed, 14 Oct 2026 09:30:00 +0000\r\nMessage-ID: <m1@studio.example>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello team,\r\n";
    parse(raw).unwrap()
}

/// A reply in a German window: who sent the original to whom and when under its rule in
/// German, the date as German writes it, the labels bold as English ones are when it's sent.
#[test]
fn a_reply_quotes_the_original_in_the_windows_language() {
    let clock = Clock::new(1_792_000_000, 0)
        .styled(mailcraft_model::dates::DateStyle { order: mailcraft_model::dates::DateOrder::DayMonthYearDots, ..Default::default() });
    let r = reply(&simple(), ReplyMode::Reply, &[], &clock, &german(), "-- \nAnn");
    let tail = &r.body[r.body.find(markup::RULE).unwrap()..];
    assert_eq!(
        tail,
        format!(
            "{}\nVon: Zoe Park <zoe@studio.example>\nGesendet: Mi 14.10.2026 09:30\nAn: Ann <ann@studio.example>\nCc: Kim <kim@studio.example>\nBetreff: Plans\n\nHello team,",
            markup::RULE
        ),
    );
    assert!(r.body.starts_with("\n\n-- \nAnn\n\n"), "the signature over it: {:?}", r.body);
    assert_eq!(r.subject, "Re: Plans", "the subject's prefix is the standard one, not the label");
    let html = markup::to_html(&r.body);
    for label in ["Von:", "Gesendet:", "An:", "Cc:", "Betreff:"] {
        assert!(html.contains(&format!("<b>{label}</b>")), "{label} bold: {html}");
    }
    // The styles to edit have them bold too, and nothing else.
    let (d, styles) = reply_doc(&simple(), ReplyMode::Forward, &[], &clock, &german(), "");
    let at = d.body.find("Gesendet:").unwrap();
    let at = d.body[..at].chars().count();
    assert!(styles.style(at).bold && styles.style(at + "Gesendet".len()).bold && !styles.style(at + "Gesendet: ".len()).bold);
}

/// A label left empty, or with a line break in it, can't break the header: English's, or its
/// first line, goes in.
#[test]
fn a_broken_label_keeps_the_header_whole() {
    let words = QuoteWords { from: " ".into(), subject: "Betreff:\nx".into(), ..german() };
    let r = reply(&simple(), ReplyMode::Forward, &[], &Clock::default(), &words, "");
    assert!(r.body.contains("\nFrom: Zoe Park") && r.body.contains("\nBetreff: Plans\n"), "{:?}", r.body);
}

/// In Hebrew (or Arabic) each line of the header ends with a left-to-right mark, so an address
/// read from the right keeps its `>` at its end; a German or English header has none.
#[test]
fn a_header_read_from_the_right_keeps_its_addresses_whole() {
    let s = |x: &str| x.to_string();
    let hebrew = QuoteWords { from: s("מאת:"), sent: s("נשלח:"), to: s("אל:"), cc: s("עותק:"), subject: s("נושא:"), ..german() };
    let r = reply(&simple(), ReplyMode::Reply, &[], &Clock::default(), &hebrew, "");
    let header: Vec<&str> = r.body.lines().skip_while(|l| *l != markup::RULE).skip(1).take_while(|l| !l.is_empty()).collect();
    assert_eq!(header.len(), 5, "{header:?}");
    assert!(header.iter().all(|l| l.ends_with('\u{200e}')), "{header:?}");
    assert_eq!(header.first().copied(), Some("מאת: Zoe Park <zoe@studio.example>\u{200e}"));
    assert_eq!(markup::header_lines(&r.body).iter().filter(|h| **h).count(), 5, "read back the same");
    let de = reply(&simple(), ReplyMode::Reply, &[], &Clock::default(), &german(), "");
    assert!(!de.body.contains('\u{200e}'));
}

/// The labels of a quote in any language set the header off after the rule: a German one, an
/// English one (a reply written before, or someone else's), a French one with its space.
#[test]
fn quoted_headers_are_read_in_any_language() {
    for (text, label) in [
        ("x\n____________\nVon: a\nGesendet: b\nAn: c\nBetreff: d\n\nbody", "Von:"),
        ("x\n____________\nFrom: a\nSent: b\nTo: c\nSubject: d\n\nbody", "From:"),
        ("x\n____________\nDe : a\nEnvoyé : b\nÀ : c\nObjet : d\n\nbody", "De :"),
        ("x\n____________\nמאת: a\nנשלח: b\nאל: c\nנושא: d\n\nbody", "מאת:"),
    ] {
        assert_eq!(markup::header_lines(text), [false, false, true, true, true, true, false, false], "{text}");
        assert!(markup::to_html(text).contains(&format!("<b>{label}</b> a")), "{text}");
    }
}
