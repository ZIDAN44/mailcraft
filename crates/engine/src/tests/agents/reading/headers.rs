//! What `read_message` says of where a message sits in a conversation and where replies go: its
//! ids, its Reply-To and its Bcc, as the message has them.

use super::*;

/// `headers` and a short body as a message in the sample Inbox, read as an agent does.
fn read(s: &mut Session, uid: u32, headers: &str) -> Value {
    let raw = format!(
        "From: Ana <ana@soundlab.example>\r\nTo: Riley <riley@studio.example>\r\nSubject: Mix\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n{headers}\r\nhi\r\n"
    );
    let key = mailcraft_model::MessageKey { uid, ..next_key(s, "sample", "INBOX") };
    let key = file_whole(s, key, raw.as_bytes());
    s.agent_read("read_message", &json!({"key": key.to_id()})).unwrap()
}

#[test]
fn a_message_read_says_its_ids_where_replies_go_and_its_bcc() {
    let mut s = sample_session("agents-headers");
    let all = "Reply-To: Desk <desk@elsewhere.example>\r\nCc: kim@studio.example\r\nBcc: Boss <boss@studio.example>\r\nMessage-ID: <m2@soundlab.example>\r\nIn-Reply-To: <m1@soundlab.example>\r\nReferences: <m0@soundlab.example> <m1@soundlab.example>\r\n";
    let m = read(&mut s, 9401, all);
    assert_eq!(m["messageId"], "m2@soundlab.example", "{m}");
    assert_eq!(m["inReplyTo"], "m1@soundlab.example", "{m}");
    assert_eq!(m["references"], json!(["m0@soundlab.example", "m1@soundlab.example"]), "{m}");
    assert_eq!(m["replyTo"], "Desk <desk@elsewhere.example>", "{m}");
    assert_eq!(m["bcc"], "Boss <boss@studio.example>", "{m}");
    let m = read(&mut s, 9402, "");
    assert_eq!(
        (m["messageId"].as_str(), m["inReplyTo"].as_str(), m["replyTo"].as_str(), m["bcc"].as_str()),
        (Some(""), Some(""), Some(""), Some("")),
        "{m}"
    );
    assert_eq!(m["references"], json!([]), "{m}");
}

#[test]
fn a_long_references_header_is_cut_to_its_last_ids() {
    let mut s = sample_session("agents-references");
    let ids: Vec<String> = (0..500).map(|n| format!("<m{n}@soundlab.example>")).collect();
    let m = read(&mut s, 9403, &format!("References: {}\r\n", ids.join(" ")));
    let kept = m["references"].as_array().unwrap();
    assert_eq!(kept.len(), 50, "{m}");
    assert_eq!((&kept[0], &kept[49]), (&json!("m450@soundlab.example"), &json!("m499@soundlab.example")), "the last ones");
}

/// Listed and not downloaded, its ids are known; where replies go isn't, and isn't said to be nowhere.
#[test]
fn a_message_not_downloaded_says_its_ids_and_not_where_replies_go() {
    let mut s = sample_session("agents-headers-listed");
    let raw = b"From: Ana <ana@soundlab.example>\r\nReply-To: Desk <desk@elsewhere.example>\r\nSubject: Mix\r\nMessage-ID: <m2@soundlab.example>\r\nIn-Reply-To: <m1@soundlab.example>\r\nReferences: <m1@soundlab.example>\r\n\r\nhi\r\n";
    let key = next_key(&s, "sample", "INBOX");
    let summary = mailcraft_mime::summary_from_full(raw, key, mailcraft_model::Flags::default(), 0, NOW);
    let key = file_in(&mut s, summary, None);
    let m = s.agent_read("read_message", &json!({"key": key.to_id()})).unwrap();
    assert_eq!(
        (&m["downloaded"], &m["messageId"], &m["inReplyTo"]),
        (&json!(false), &json!("m2@soundlab.example"), &json!("m1@soundlab.example")),
        "{m}"
    );
    assert_eq!(m["references"], json!(["m1@soundlab.example"]), "{m}");
    assert!(m.get("replyTo").is_none() && m.get("bcc").is_none(), "{m}");
}

/// Microsoft 365 lists a folder's mail without what each message answers: that isn't said to be
/// nothing, as it would be of a message that starts a conversation.
#[test]
fn what_an_undownloaded_message_answers_isnt_said_when_it_isnt_known() {
    let mut s = sample_session("agents-headers-unknown");
    let raw = b"From: Ana <ana@soundlab.example>\r\nSubject: Re: Mix\r\nMessage-ID: <m2@soundlab.example>\r\n\r\nhi\r\n";
    let key = next_key(&s, "sample", "INBOX");
    let summary = mailcraft_mime::summary_from_full(raw, key, mailcraft_model::Flags::default(), 0, NOW);
    let key = file_in(&mut s, summary, None);
    let m = s.agent_read("read_message", &json!({"key": key.to_id()})).unwrap();
    assert_eq!((&m["downloaded"], &m["messageId"]), (&json!(false), &json!("m2@soundlab.example")), "{m}");
    assert!(m.get("inReplyTo").is_none() && m.get("references").is_none(), "{m}");
    // Downloaded, it's known to answer none.
    let m = read(&mut s, 9404, "Message-ID: <m3@soundlab.example>\r\n");
    assert_eq!((&m["inReplyTo"], &m["references"]), (&json!(""), &json!([])), "{m}");
}

/// Nothing took the ids a message read gives: the message it answers couldn't be found by them.
/// Every copy is, however the id is written, and none of an account kept from agents.
#[test]
fn messages_are_found_by_their_ids() {
    let mut s = sample_session("agents-by-ids");
    for (uid, folder, id) in
        [(9501, "INBOX", "m1@soundlab.example"), (9502, "Archive", "m1@soundlab.example"), (9503, "INBOX", "m2@soundlab.example")]
    {
        let raw = format!("From: Ana <ana@soundlab.example>\r\nSubject: Mix {uid}\r\nMessage-ID: <{id}>\r\n\r\nhi\r\n");
        let key = mailcraft_model::MessageKey { uid, ..next_key(&s, "sample", folder) };
        file_whole(&mut s, key, raw.as_bytes());
    }
    let find = |s: &mut Session, args: Value| s.agent_read("search_mail", &args);
    let subjects = |r: &Value| r["messages"].as_array().unwrap().iter().map(|m| m["subject"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let r = find(&mut s, json!({"messageIds": ["m1@soundlab.example", "<gone@x.example>"]})).unwrap();
    let mut both = subjects(&r);
    both.sort();
    assert_eq!((both, &r["found"], &r["notFound"]), (vec!["Mix 9501".into(), "Mix 9502".into()], &json!(2), &json!(["gone@x.example"])), "{r}");
    let r = find(&mut s, json!({"messageIds": [" <m1@soundlab.example>"], "account": "sample", "folder": "INBOX"})).unwrap();
    assert_eq!(subjects(&r), ["Mix 9501"]);
    let r = find(&mut s, json!({"messageIds": ["m1@soundlab.example", "m2@soundlab.example"], "limit": 1, "offset": 2})).unwrap();
    assert_eq!((&r["found"], subjects(&r).len()), (&json!(3), 1), "a page at a time");
    // One or the other, and a list of ids alone.
    for args in [
        json!({}),
        json!({"query": "mix", "messageIds": ["m1@soundlab.example"]}),
        json!({"messageIds": []}),
        json!({"messageIds": "m1@soundlab.example"}),
        json!({"messageIds": ["m1@soundlab.example", 7]}),
        json!({"messageIds": vec!["x@y"; 52]}),
    ] {
        assert!(find(&mut s, args.clone()).is_err(), "{args}");
    }
    // An id no message has: not every message without one.
    assert_eq!(find(&mut s, json!({"messageIds": ["<>"]})).unwrap()["found"], 0);
    s.prefs.agents_hidden = vec!["sample".into()];
    let r = find(&mut s, json!({"messageIds": ["m1@soundlab.example"]})).unwrap();
    assert_eq!((&r["found"], &r["notFound"]), (&json!(0), &json!(["m1@soundlab.example"])), "as if it weren't there");
    let r = s.agent_read("search_mail", &json!({"messageIds": ["<>", "gone@x.example"]})).unwrap();
    assert_eq!(r["notFound"], json!(["<>", "gone@x.example"]), "one that names nothing is said too");
}
