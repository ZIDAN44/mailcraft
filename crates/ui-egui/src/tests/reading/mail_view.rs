//! The message list and the reading pane as they read: a conversation's count, the follow-up
//! bar, the two headings' line, what a search found, the single-line list's columns, and To's
//! hint (audit M16 to M23).

use super::*;

mod box_margins;
mod box_rows;
mod conversation_folded;

/// The sample's Inbox, a frame drawn, `cmds` run first.
fn shown(name: &str, cmds: &[(&str, serde_json::Value)]) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    for (id, p) in cmds {
        a.run(id, p.clone());
    }
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// A message from Ana in the Inbox: its key, to open. A seal said as checked for her is shown
/// with it (a key is offered as the sender's shown only).
fn from_ana(a: &mut MailApp) -> String {
    let raw = "From: Ana Lima <ana@posteo.example>\r\nTo: sam@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
               Message-ID: <proof@posteo.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n";
    with_raw(a, 9820, raw.as_bytes()).to_id()
}

/// M16: a conversation's count is a badge after the sender, not "(2)" written into the name; the
/// reading pane lists its messages without a box of their own round them.
#[test]
fn a_conversations_count_is_a_badge() {
    let (mut a, ctx) = shown("count-badge", &[("view.conversations", json!({}))]);
    let texts = drawn_text(&ctx, &mut a, SIZE);
    assert!(texts.iter().any(|d| d.text == "Sam Okafor"), "the name alone");
    assert!(!texts.iter().any(|d| d.text.contains("(2)")), "no count in brackets: {:?}", texts.iter().map(|d| &d.text).collect::<Vec<_>>());
    let name = texts.iter().find(|d| d.text == "Sam Okafor").map(|d| d.rect).unwrap();
    assert!(
        texts.iter().any(|d| d.text == "2" && (d.rect.center().y - name.center().y).abs() < 4.0 && d.rect.left() > name.right()),
        "a badge after it"
    );
}

/// M19 and M20: the follow-up bar has no full stops; the reading pane's subject is on the list's
/// title's line.
#[test]
fn the_follow_up_bar_and_the_headings_line() {
    let (mut a, ctx) = shown("follow-up-bar", &[("list.open", json!({"key": "sample:1:1:INBOX"}))]);
    let texts = drawn_text(&ctx, &mut a, SIZE);
    assert!(texts.iter().any(|d| d.text.starts_with("Follow up")), "{:?}", texts.iter().map(|d| &d.text).collect::<Vec<_>>());
    assert!(!texts.iter().any(|d| d.text.starts_with("Follow up") && d.text.ends_with('.')), "no full stop");
    // The list's title: the biggest "Inbox" (the folder pane has one too).
    let title =
        texts.iter().filter(|d| d.text == "Inbox").map(|d| d.rect).max_by(|x, y| x.height().total_cmp(&y.height())).expect("the list's title");
    let subject = a.session.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.subject.clone()).unwrap_or_default();
    // The reading pane's: the biggest (the list's row has it too).
    let heading = texts.iter().filter(|d| d.text == subject).map(|d| d.rect).max_by(|x, y| x.height().total_cmp(&y.height())).expect("the subject");
    assert!((heading.top() - title.top()).abs() <= 2.0, "one line: the list's title at {}, the subject at {}", title.top(), heading.top());
}

/// S12: the reading pane writes its date as the list beside it writes a day (`Fri Nov 27 21:10`
/// beside `Nov 27`; it said `Fri 2026-11-27 21:10`).
#[test]
fn the_reading_panes_date_reads_as_the_lists() {
    let (mut a, ctx) = shown("date-style", &[("list.open", json!({"key": "sample:1:1:INBOX"}))]);
    let texts = drawn_text(&ctx, &mut a, SIZE);
    let date = a.session.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.date).unwrap_or_default();
    let clock = &a.session.clock;
    let short = crate::i18n::date(&mailcraft_engine::model::dates::when_text(date, clock));
    let whole = crate::i18n::date(&mailcraft_engine::model::dates::full_time(date, clock));
    assert_ne!(short, whole, "the sample's message is from this year");
    let all: Vec<&str> = texts.iter().map(|d| d.text.as_str()).collect();
    assert!(all.contains(&short.as_str()), "{short} in {all:?}");
    assert!(!all.contains(&whole.as_str()), "not {whole}");
}

/// M21: what a search found in a subject is tinted, its words in their own colour (black on solid
/// yellow, it was).
#[test]
fn a_search_hit_keeps_the_texts_colour() {
    let job =
        crate::reading::marked_job("Storyboard review", &[std::ops::Range { start: 0, end: 10 }], crate::theme::regular(14.0), egui::Color32::WHITE);
    // The second section: the text before the hit is empty, then the hit.
    let hit = job.sections.iter().find(|s| s.format.background != egui::Color32::TRANSPARENT).expect("the hit");
    assert_eq!(hit.format.color, egui::Color32::WHITE, "its own colour");
    assert!(hit.format.background.a() < 255, "a tint, not solid: {:?}", hit.format.background);
}

/// M18: on one line, the time is a column of its own: a file's clip before it lines up down the
/// list, whatever the time's width ("02:12", "Fri 21:37").
#[test]
fn the_single_line_lists_markers_line_up() {
    let (mut a, ctx) = shown("single-line-columns", &[("view.singleLine", json!({}))]);
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    let texts = texts_in(&out.shapes);
    // The times of the rows with a file, as the list writes them.
    let with_files: Vec<String> = a
        .session
        .list
        .iter()
        .filter(|m| m.has_attachments)
        .map(|m| crate::i18n::date(&mailcraft_engine::model::dates::list_time(m.when(), &a.session.clock)))
        .collect();
    // Each row with a file: the rightmost small drawing left of its time.
    let clips: Vec<f32> = texts
        .iter()
        .filter(|d| with_files.contains(&d.text))
        .filter_map(|time| {
            let row = time.rect.center().y;
            out.shapes
                .iter()
                .filter(|s| !matches!(s.shape, egui::Shape::Text(_)))
                .map(|s| s.shape.visual_bounding_rect())
                .filter(|r| {
                    r.is_finite() && r.width() < 16.0 && r.height() < 16.0 && (r.center().y - row).abs() < 6.0 && r.right() < time.rect.left()
                })
                .map(|r| r.right())
                .reduce(f32::max)
        })
        .collect();
    assert!(clips.len() >= 2, "rows with a file: {clips:?}");
    let (lo, hi) = clips.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), x| (l.min(*x), h.max(*x)));
    // Within a clip's and a flag's own drawing (the times' widths put them 30 apart).
    assert!(hi - lo <= 2.5, "clips at {clips:?}");
}

/// M23: To says what to do ("Add recipients"), not how addresses are written.
#[test]
fn to_says_add_recipients() {
    let (mut a, ctx) = shown("to-hint", &[("mail.new", json!({}))]);
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(texts.iter().any(|t| t == "Add recipients"), "{texts:?}");
}

/// GHSA-h8qq-2hj9-h9vg: an OpenPGP signature that holds by a key that only came with mail says
/// so (it read as a certificate's authority), and that the key isn't confirmed, with its
/// fingerprint to compare and Confirm key, which confirms that fingerprint for the sender.
#[test]
fn a_key_that_came_with_mail_is_said_so() {
    let (mut a, ctx) = shown("key-from-mail", &[]);
    ctx.enable_accesskit();
    let key = from_ana(&mut a);
    a.run("list.open", json!({"key": key}));
    let fingerprint = "0123456789ABCDEF0123456789ABCDEF01234567";
    let info = mailcraft_engine::pgp::KeyInfo {
        name: "Ana Lima".into(),
        emails: vec!["ana@posteo.example".into()],
        fingerprint: fingerprint.into(),
        ..Default::default()
    };
    let signed = mailcraft_engine::SignedBy {
        seal: mailcraft_engine::Seal::Untrusted(vec![mailcraft_engine::smime::Problem::UnknownIssuer]),
        cert: None,
        key: Some(info),
        at: None,
        weak: false,
        revocation: None,
    };
    if let Some(r) = a.session.reading.as_mut() {
        let checked_for = Some(("ana@posteo.example".into(), false));
        r.security = Some(mailcraft_engine::Security { signed: Some(signed), pgp: true, checked_for, ..Default::default() });
    }
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts: Vec<String> = drawn_text(&ctx, &mut a, SIZE).into_iter().map(|d| d.text).collect();
    let said = "but its key came with mail and isn't confirmed.";
    assert!(texts.iter().any(|t| t.starts_with("Signed by ") && t.ends_with(said)), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("0123 4567 89AB CDEF 0123 4567 89AB CDEF 0123 4567")), "the fingerprint: {texts:?}");
    // Confirm key confirms that fingerprint for Ana: here there's no key kept for her, which
    // the command says.
    click_named(&ctx, &mut a, "Confirm this as ana@posteo.example's key");
    frame(&ctx, &mut a, vec![]);
    let said: Vec<String> = a.session.notices.iter().map(|n| n.text.clone()).collect();
    assert!(said.iter().any(|t| t.contains("no OpenPGP key for `ana@posteo.example`")), "{said:?}");
}

/// GHSA-h8qq-2hj9-h9vg, found in the fresh review: a newer key from mail took the place of one
/// the user confirmed. Kept beside it, it's said on a seal that can't be checked, with its
/// fingerprint, and used once the user confirms it.
#[test]
fn another_key_than_the_one_confirmed_is_said() {
    let (mut a, ctx) = shown("key-offered", &[]);
    ctx.enable_accesskit();
    let public = |name: &str| {
        let armored = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(name)).unwrap();
        mailcraft_engine::pgp::public_keys(&armored).unwrap().remove(0)
    };
    let from_ana = |id: &str, key: &[u8]| {
        format!(
            "From: Ana Lima <ana@posteo.example>\r\nTo: sam@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
             Message-ID: <{id}>\r\n{}MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
            mailcraft_engine::pgp::autocrypt::header("ana@posteo.example", key, false)
        )
    };
    let key = with_raw(&mut a, 9801, from_ana("a1@posteo.example", &public("ana.asc")).as_bytes());
    a.run("list.open", json!({"key": key.to_id()}));
    let known = |a: &MailApp| a.session.pgp_settings("sample").known.get("ana@posteo.example").cloned().unwrap();
    a.run("pgp.confirmKnown", json!({"email": "ana@posteo.example", "fingerprint": known(&a).info.fingerprint}));
    let key = with_raw(&mut a, 9802, from_ana("f1@evil.example", &public("mallory.asc")).as_bytes());
    a.run("list.open", json!({"key": key.to_id()}));
    let other = known(&a).offered.map(|o| o.info).unwrap();
    // Signed with it: a seal that can't be checked, and the other key said.
    if let Some(r) = a.session.reading.as_mut() {
        let signed = mailcraft_engine::SignedBy {
            seal: mailcraft_engine::Seal::UnknownKey(other.key_id.clone()),
            cert: None,
            key: None,
            at: None,
            weak: false,
            revocation: None,
        };
        let checked_for = Some(("ana@posteo.example".into(), false));
        r.security = Some(mailcraft_engine::Security { signed: Some(signed), pgp: true, checked_for, ..Default::default() });
    }
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts: Vec<String> = drawn_text(&ctx, &mut a, SIZE).into_iter().map(|d| d.text).collect();
    let said = format!("Their mail brought another key than the one you confirmed, {}: it's used only once you confirm it.", other.spaced());
    assert!(texts.contains(&said), "{texts:?}");
    click_named(&ctx, &mut a, "Confirm this as ana@posteo.example's key");
    frame(&ctx, &mut a, vec![]);
    let now = known(&a);
    assert!(now.confirmed && now.info.fingerprint == other.fingerprint && now.offered.is_none());
}

/// Found in the fifth review: another key their mail brought beside one imported from a file was
/// kept, never said. It's said, as beside a confirmed one, and confirmed by the same button.
#[test]
fn another_key_than_the_one_imported_is_said() {
    let (mut a, ctx) = shown("key-offered-imported", &[]);
    ctx.enable_accesskit();
    let testdata = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata");
    a.run("pgp.importPublic", json!({"path": testdata.join("ana.asc").display().to_string()}));
    let mallory = mailcraft_engine::pgp::public_keys(&std::fs::read(testdata.join("mallory.asc")).unwrap()).unwrap().remove(0);
    let raw = format!(
        "From: Ana Lima <ana@posteo.example>\r\nTo: sam@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
         Message-ID: <f2@evil.example>\r\n{}MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
        mailcraft_engine::pgp::autocrypt::header("ana@posteo.example", &mallory, false)
    );
    let key = with_raw(&mut a, 9803, raw.as_bytes());
    a.run("list.open", json!({"key": key.to_id()}));
    let known = |a: &MailApp| a.session.pgp_settings("sample").known.get("ana@posteo.example").cloned().unwrap();
    let other = known(&a).offered.map(|o| o.info).unwrap();
    if let Some(r) = a.session.reading.as_mut() {
        let signed = mailcraft_engine::SignedBy {
            seal: mailcraft_engine::Seal::UnknownKey(other.key_id.clone()),
            cert: None,
            key: None,
            at: None,
            weak: false,
            revocation: None,
        };
        let checked_for = Some(("ana@posteo.example".into(), false));
        r.security = Some(mailcraft_engine::Security { signed: Some(signed), pgp: true, checked_for, ..Default::default() });
    }
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts: Vec<String> = drawn_text(&ctx, &mut a, SIZE).into_iter().map(|d| d.text).collect();
    let said = format!("Their mail brought another key than the one you imported, {}: it's used only once you confirm it.", other.spaced());
    assert!(texts.contains(&said), "{texts:?}");
    click_named(&ctx, &mut a, "Confirm this as ana@posteo.example's key");
    frame(&ctx, &mut a, vec![]);
    let now = known(&a);
    assert!(now.confirmed && now.info.fingerprint == other.fingerprint && now.offered.is_none());
}

/// Found in the fifth review: the key's confirm button didn't say whose key it confirmed, was
/// offered for a key made out to other addresses than the sender's, and the seal named the
/// key's first user ID, which may be someone else's. The button names the address; a key for
/// other addresses gets none; and the seal names the user ID for the address checked.
#[test]
fn confirming_a_key_says_whose_and_only_for_its_own_address() {
    let (mut a, ctx) = shown("key-confirm-whose", &[]);
    ctx.enable_accesskit();
    let key = from_ana(&mut a);
    a.run("list.open", json!({"key": key}));
    let show = |a: &mut MailApp, problems: Vec<mailcraft_engine::smime::Problem>| {
        let info = mailcraft_engine::pgp::KeyInfo {
            name: "Bo Reyes".into(),
            user_ids: vec!["Bo Reyes <bo@x.example>".into(), "Ana Lima <ana@posteo.example>".into()],
            emails: vec!["bo@x.example".into(), "ana@posteo.example".into()],
            fingerprint: "0123456789ABCDEF0123456789ABCDEF01234567".into(),
            ..Default::default()
        };
        let signed = mailcraft_engine::SignedBy {
            seal: mailcraft_engine::Seal::Untrusted(problems),
            cert: None,
            key: Some(info),
            at: None,
            weak: false,
            revocation: None,
        };
        if let Some(r) = a.session.reading.as_mut() {
            let checked_for = Some(("ana@posteo.example".into(), false));
            r.security = Some(mailcraft_engine::Security { signed: Some(signed), pgp: true, checked_for, ..Default::default() });
        }
    };
    use mailcraft_engine::smime::Problem;
    show(&mut a, vec![Problem::UnknownIssuer]);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts: Vec<String> = drawn_text(&ctx, &mut a, SIZE).into_iter().map(|d| d.text).collect();
    assert!(texts.iter().any(|t| t.starts_with("Signed by Ana Lima <ana@posteo.example>, but")), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Confirm this as ana@posteo.example's key"), "{texts:?}");
    show(&mut a, vec![Problem::OtherAddress(vec!["bo@x.example".into()]), Problem::UnknownIssuer]);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts: Vec<String> = drawn_text(&ctx, &mut a, SIZE).into_iter().map(|d| d.text).collect();
    assert!(texts.iter().any(|t| t.starts_with("Signed by ")), "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("Confirm this as")), "no confirming a key for others: {texts:?}");
}

/// Found in the sixth review: a key was offered to confirm as the key of the address its
/// signature was checked for, whoever the reading pane showed the message from. Only as the
/// sender's shown.
#[test]
fn a_key_is_offered_only_as_the_shown_senders() {
    let (mut a, ctx) = shown("key-offered-sender", &[]);
    ctx.enable_accesskit();
    let testdata = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata");
    let public = |name: &str| mailcraft_engine::pgp::public_keys(&std::fs::read(testdata.join(name)).unwrap()).unwrap().remove(0);
    let message = |from: &str, id: &str, key: &[u8]| {
        format!(
            "From: {from}\r\nTo: sam@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
             Message-ID: <{id}>\r\n{}MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
            mailcraft_engine::pgp::autocrypt::header("ana@posteo.example", key, false)
        )
    };
    let ana = "Ana Lima <ana@posteo.example>";
    let key = with_raw(&mut a, 9811, message(ana, "a1@posteo.example", &public("ana.asc")).as_bytes());
    a.run("list.open", json!({"key": key.to_id()}));
    let known = |a: &MailApp| a.session.pgp_settings("sample").known.get("ana@posteo.example").cloned().unwrap();
    a.run("pgp.confirmKnown", json!({"email": "ana@posteo.example", "fingerprint": known(&a).info.fingerprint}));
    let key = with_raw(&mut a, 9812, message(ana, "f1@evil.example", &public("mallory.asc")).as_bytes());
    a.run("list.open", json!({"key": key.to_id()}));
    let (hers, other) = (known(&a).info, known(&a).offered.map(|o| o.info).unwrap());
    // Bo's message, its signatures said as checked for Ana: neither key is offered.
    let key = with_raw(&mut a, 9813, message("Bo Berg <bo@studio.example>", "b1@studio.example", &public("bo.asc")).as_bytes());
    a.run("list.open", json!({"key": key.to_id()}));
    let seals = [
        (mailcraft_engine::Seal::UnknownKey(other.key_id.clone()), None, "Their mail brought another key"),
        (mailcraft_engine::Seal::Untrusted(vec![mailcraft_engine::smime::Problem::UnknownIssuer]), Some(hers), "Its key's fingerprint is"),
    ];
    for (seal, key, said) in seals {
        if let Some(r) = a.session.reading.as_mut() {
            let signed = mailcraft_engine::SignedBy { seal, cert: None, key, at: None, weak: false, revocation: None };
            let checked_for = Some(("ana@posteo.example".into(), false));
            r.security = Some(mailcraft_engine::Security { signed: Some(signed), pgp: true, checked_for, ..Default::default() });
        }
        for _ in 0..2 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts: Vec<String> = drawn_text(&ctx, &mut a, SIZE).into_iter().map(|d| d.text).collect();
        assert!(!texts.iter().any(|t| t.starts_with(said)), "{said}: {texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("Confirm this as")), "{texts:?}");
    }
}

/// Found in the fifteenth review: a key confirmed was trusted before every withdrawal was checked,
/// and stayed so when the check failed. It's confirmed once checked, the seal saying it's being
/// checked in place of its Confirm button meanwhile.
#[test]
fn a_key_confirmed_is_said_to_be_checked_until_it_is() {
    // `revoked.asc`, its owner's withdrawal after 1,100 false ones, as a MailCraft before this one
    // kept it from mail (as it came), not confirmed.
    let armored = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata/revoked.asc")).unwrap();
    let key = mailcraft_engine::pgp::public_keys(&armored).unwrap().remove(0);
    let raw = mailcraft_engine::pgp::testing::withdrawn_past(&key, 1100).unwrap();
    let info = mailcraft_engine::pgp::info(&mailcraft_engine::pgp::own_only_in_full(&raw).unwrap()).unwrap();
    let email = info.emails[0].to_lowercase();
    let dir = scratch("key-confirming");
    let store = scratch_store(Store::open(&dir).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let mut settings = mailcraft_engine::PgpSettings::default();
    settings.known.insert(email.clone(), mailcraft_engine::KnownKey { info: info.clone(), key: raw, ..Default::default() });
    store.save_account_doc("sample", mailcraft_engine::PGP_DOC, &settings).unwrap();
    let mut a = MailApp::new(Session::open(Some(store), Clock::new(NOW, 0)), Box::new(NullBackend), Box::new(NullServices(NOW)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let message = format!(
        "From: <{email}>\r\nTo: sam@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
         Message-ID: <confirming@posteo.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n"
    );
    let opened = with_raw(&mut a, 9830, message.as_bytes()).to_id();
    a.run("list.open", json!({"key": opened}));
    let seal = |a: &mut MailApp| {
        let signed = mailcraft_engine::SignedBy {
            seal: mailcraft_engine::Seal::Untrusted(vec![mailcraft_engine::smime::Problem::UnknownIssuer]),
            cert: None,
            key: Some(info.clone()),
            at: None,
            weak: false,
            revocation: None,
        };
        if let Some(r) = a.session.reading.as_mut() {
            let checked_for = Some((email.clone(), false));
            r.security = Some(mailcraft_engine::Security { signed: Some(signed), pgp: true, checked_for, ..Default::default() });
        }
        for _ in 0..2 {
            frame(&ctx, a, vec![]);
        }
        drawn_text(&ctx, a, SIZE).into_iter().map(|d| d.text).collect::<Vec<String>>()
    };
    let button = format!("Confirm this as {email}'s key");
    assert!(seal(&mut a).contains(&button));
    a.run("pgp.confirmKnown", json!({"account": "sample", "email": email, "fingerprint": info.fingerprint}));
    let texts = seal(&mut a);
    assert!(texts.iter().any(|t| t == "Checking…") && !texts.contains(&button), "{texts:?}");
    assert!(a.session.pgp_settings("sample").known.get(&email).is_some_and(|k| !k.confirmed), "not until it's checked");
}
