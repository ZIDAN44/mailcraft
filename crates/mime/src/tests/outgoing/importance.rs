use super::*;

/// High and low importance, and a read receipt, go out as headers other mail programs read,
/// and come back as the message's importance.
#[test]
fn importance_and_read_receipts_round_trip() {
    let from = EmailAddress::new("Riley", "riley@studio.example");
    let k = key();
    for (importance, header, priority) in [(1, "Importance: high", "X-Priority: 1"), (-1, "Importance: low", "X-Priority: 5")] {
        let d = Draft { subject: "Hi".into(), body: "x".into(), importance, read_receipt: true, ..Default::default() };
        let raw = build(&d, &from, 1_700_000_000, "m@x").unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains(header) && text.contains(priority), "{text}");
        assert!(text.contains("Disposition-Notification-To: <riley@studio.example>"), "{text}");
        assert_eq!(summary_from_full(&raw, k.clone(), Flags::default(), 1, 0).importance, importance);
    }
    let plain = build(&Draft { subject: "Hi".into(), body: "x".into(), ..Default::default() }, &from, 1_700_000_000, "m@x").unwrap();
    let text = String::from_utf8_lossy(&plain);
    assert!(!text.contains("Importance") && !text.contains("Disposition-Notification-To"));
    // Other mail programs' ways of saying it.
    for (h, want) in [("X-Priority: 2 (High)", 1), ("X-Priority: 3", 0), ("Priority: non-urgent", -1), ("Importance: HIGH", 1)] {
        let raw = format!("From: a@b.example\r\nSubject: s\r\n{h}\r\n\r\nbody\r\n");
        assert_eq!(summary_from_full(raw.as_bytes(), k.clone(), Flags::default(), 1, 0).importance, want, "{h}");
    }
}

/// Only the topmost `Authentication-Results` is the receiving server's: one lower down may be
/// the sender's own, saying its forged address passed (it was the one read).
#[test]
fn a_forged_result_under_the_servers_is_not_read() {
    let raw = b"Authentication-Results: mx.studio.example; dmarc=fail header.from=bank.example\r\nReceived: from x\r\nAuthentication-Results: mx.studio.example; dmarc=pass header.from=bank.example\r\nFrom: Bank <alerts@bank.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(raw).unwrap().sender_check, SenderCheck::Failed);
}

/// A server that writes its results only in `ARC-Authentication-Results` (Zoho Mail does) has
/// them read, from above its `Received`; one under it came with the message and isn't.
#[test]
fn arc_results_the_server_wrote_are_read() {
    let zoho = b"ARC-Authentication-Results: i=2; mx.studio.example;\tdkim=pass;\tspf=pass (studio.example: domain of _spf.shop.example designates 192.0.2.1 as permitted sender)  smtp.mailfrom=news@shop.example;\tarc=pass (i=1 dmarc=pass fromdomain=shop.example);\tdmarc=pass header.from=<news@shop.example> (p=none dis=none)\r\nReceived: from mail.shop.example by mx.studio.example\r\nARC-Authentication-Results: i=1; mx.shop.example; arc=none\r\nFrom: Shop <news@shop.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(zoho).unwrap().sender_check, SenderCheck::Confirmed);
    let forged = b"Received: from mail.bank-alerts.example by mx.studio.example\r\nARC-Authentication-Results: i=1; mx.studio.example; dmarc=pass header.from=bank.example\r\nFrom: Bank <alerts@bank.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(forged).unwrap().sender_check, SenderCheck::Unknown);
    let failed = b"ARC-Authentication-Results: i=1; mx.studio.example; dmarc=fail header.from=bank.example\r\nReceived: from x by mx.studio.example\r\nFrom: Bank <alerts@bank.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(failed).unwrap().sender_check, SenderCheck::Failed);
    // With no Received at all no server took it (a file opened, a message put in a folder), so
    // nothing says a server wrote the ARC header.
    let untraced = b"ARC-Authentication-Results: i=1; mx.studio.example; dmarc=pass header.from=bank.example\r\nFrom: Bank <alerts@bank.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(untraced).unwrap().sender_check, SenderCheck::Unknown);
    // A result the sender wrote under the server's `Received`, saying its forged address passed,
    // doesn't outweigh the server's own ARC results above it.
    let spoofed = b"ARC-Authentication-Results: i=1; mx.studio.example; dmarc=fail header.from=<alerts@bank.example>\r\nReceived: from mail.bank-alerts.example by mx.studio.example\r\nAuthentication-Results: mx.studio.example; dmarc=pass header.from=bank.example\r\nFrom: Bank <alerts@bank.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(spoofed).unwrap().sender_check, SenderCheck::Failed);
    // A server's own results above its `Received` still come before its ARC ones; and with
    // neither there, the top one is read as before (Gmail's sits under a `Received` of its own).
    let both = b"Authentication-Results: mx.studio.example; dmarc=pass header.from=shop.example\r\nARC-Authentication-Results: i=1; mx.studio.example; dmarc=fail header.from=shop.example\r\nReceived: from x by mx.studio.example\r\nFrom: Shop <news@shop.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(both).unwrap().sender_check, SenderCheck::Confirmed);
    let gmail = b"Received: by 2002:a05:6000:1::1 with SMTP id x\r\nARC-Authentication-Results: i=1; mx.google.com; dmarc=pass header.from=shop.example\r\nReceived: from mail.shop.example by mx.google.com\r\nAuthentication-Results: mx.google.com; dmarc=pass header.from=shop.example\r\nFrom: Shop <news@shop.example>\r\nSubject: s\r\n\r\nbody\r\n";
    assert_eq!(parse(gmail).unwrap().sender_check, SenderCheck::Confirmed);
}

/// A reply keeps the `[tag]` a help desk matches answers on, and names what its parent answers
/// when the parent has no References.
#[test]
fn a_reply_keeps_tags_and_the_thread() {
    let raw = b"From: Desk <desk@studio.example>\r\nTo: ann@studio.example\r\nSubject: AW: [Ticket#123] Printer broken\r\nMessage-ID: <p1@x>\r\nIn-Reply-To: <p0@x>\r\n\r\nbody\r\n";
    let p = parse(raw).unwrap();
    let clock = mailcraft_model::dates::Clock::new(1_792_000_000, 0);
    let r = reply(&p, ReplyMode::Reply, &["ann@studio.example".to_string()], &clock, &QuoteWords::default(), "");
    assert_eq!(r.subject, "Re: [Ticket#123] Printer broken");
    assert_eq!(r.references, ["p0@x", "p1@x"]);
    assert_eq!(reply(&p, ReplyMode::Forward, &[], &clock, &QuoteWords::default(), "").subject, "Fwd: [Ticket#123] Printer broken");
}
