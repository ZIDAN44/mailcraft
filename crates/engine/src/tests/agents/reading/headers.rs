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
