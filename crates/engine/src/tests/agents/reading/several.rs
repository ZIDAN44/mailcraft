//! `read_messages`: several messages in one call, each as `read_message` gives it.

use super::*;

/// The keys of the Inbox's `n` newest messages.
fn inbox_keys(s: &mut Session, n: usize) -> Vec<String> {
    let inbox = s.agent_read("list_messages", &json!({"limit": n})).unwrap();
    inbox["messages"].as_array().unwrap().iter().map(|m| m["key"].as_str().unwrap().to_string()).collect()
}

/// The key of a message that isn't there, in the folder of `key`.
fn missing_from(key: &str) -> String {
    let mut k = mailcraft_model::MessageKey::from_id(key).unwrap();
    k.uid = 987_654;
    k.to_id()
}

/// The messages' items, by key.
fn items(r: &Value) -> Vec<(String, Value)> {
    r["messages"].as_array().unwrap().iter().map(|m| (m["key"].as_str().unwrap().to_string(), m.clone())).collect()
}

#[test]
fn read_messages_gives_each_as_read_message_does_in_the_order_asked() {
    let mut s = sample_session("agents-several");
    let keys = inbox_keys(&mut s, 3);
    let missing = missing_from(&keys[0]);
    s.take_jobs();
    let before = shown(&mut s);

    // The second of the three first, one twice (the second time is the same message), and what
    // isn't a key, isn't there, or isn't text, beside them.
    let asked = json!([keys[1], "nonsense", keys[0], keys[1], missing, 7, format!(" {} ", keys[2])]);
    let r = s.agent_read("read_messages", &json!({"keys": asked})).unwrap();
    let order: Vec<&Value> = r["messages"].as_array().unwrap().iter().map(|m| &m["key"]).collect();
    assert_eq!(order, [&json!(keys[1]), &json!("nonsense"), &json!(keys[0]), &json!(missing), &json!(7), &json!(keys[2])], "{r}");
    assert!(r.get("notRead").is_none(), "{r}");
    for (n, key) in [(0, &keys[1]), (2, &keys[0]), (5, &keys[2])] {
        let one = s.agent_read("read_message", &json!({"key": key})).unwrap();
        assert_eq!(r["messages"][n], one, "{key}");
    }
    for n in [1, 3, 4] {
        let item = r["messages"][n].as_object().unwrap();
        assert!(item.len() == 2 && item["error"].is_string(), "{r}");
    }
    assert_eq!(r["messages"][4]["error"], "say which message (its key)");

    assert_eq!(shown(&mut s), before, "none marked read, the window as it was");
    assert!(s.take_jobs().is_empty(), "nothing asked of a server");
}

#[test]
fn read_messages_takes_one_to_twenty_keys() {
    let mut s = sample_session("agents-several-count");
    let key = inbox_keys(&mut s, 1).remove(0);
    for args in [json!({}), json!({"keys": []}), json!({"keys": "x"}), json!({"keys": key})] {
        assert!(s.agent_read("read_messages", &args).is_err(), "{args}");
    }
    // Twenty are read (one message, twenty times: once), twenty-one are refused, even so.
    let r = s.agent_read("read_messages", &json!({"keys": vec![&key; 20]})).unwrap();
    assert_eq!(r["messages"].as_array().map(Vec::len), Some(1), "{r}");
    let refused = s.agent_read("read_messages", &json!({"keys": vec![&key; 21]})).unwrap_err();
    assert!(refused.contains("20"), "{refused}");
    let tool = crate::agents::AGENT_TOOLS.iter().find(|t| t.name == "read_messages").unwrap();
    let keys = &(tool.schema)()["properties"]["keys"];
    assert_eq!((&keys["minItems"], &keys["maxItems"]), (&json!(1), &json!(20)));
}

/// A message in an account kept from agents is told as one that isn't there, as `read_message`
/// tells it, in the same item as any other that can't be read.
#[test]
fn read_messages_tells_an_account_kept_as_a_message_that_isnt_there() {
    let mut s = sample_session("agents-several-kept");
    let keys = inbox_keys(&mut s, 2);
    let gone = missing_from(&keys[0]);
    let alone = s.agent_read("read_message", &json!({"key": gone})).unwrap_err();
    assert_eq!(alone, format!("no message `{gone}`"));
    s.run("options.agentsAccount", &json!({"account": "sample", "on": false})).unwrap();
    let r = s.agent_read("read_messages", &json!({"keys": [keys[0], gone, "nonsense"]})).unwrap();
    let [kept, missing, bad] = r["messages"].as_array().unwrap().as_slice() else { panic!("{r}") };
    // The same item for both: only the key it names tells them apart.
    assert_eq!(kept, &json!({"key": keys[0], "error": format!("no message `{}`", keys[0])}));
    assert_eq!(missing, &json!({"key": gone, "error": alone}));
    assert!(bad["error"].is_string() && bad.as_object().map(|o| o.len()) == Some(2), "{r}");
    assert_eq!(s.agent_read("read_message", &json!({"key": keys[0]})).unwrap_err(), kept["error"].as_str().unwrap());
}

/// What one answer holds of text is `TEXT_MAX` characters: the first message is read whatever
/// it holds, and the keys left once it's spent are listed for another call.
#[test]
fn read_messages_holds_the_texts_to_the_most_and_lists_what_is_left() {
    let mut s = sample_session("agents-several-text");
    let keys = inbox_keys(&mut s, 5);
    let store = s.store.clone().unwrap();
    let body = |key: &str, chars: usize| {
        let key = mailcraft_model::MessageKey::from_id(key).unwrap();
        store.write_body(&key, format!("Subject: Long\r\n\r\n{}", "a".repeat(chars)).as_bytes()).unwrap();
    };
    let half = crate::agents::TEXT_MAX * 2 / 5;
    for key in &keys[..3] {
        body(key, half);
    }
    body(&keys[3], 30);
    // Two fit, the third doesn't: it and what follows aren't read, a short one after it too.
    let r = s.agent_read("read_messages", &json!({"keys": &keys[..4]})).unwrap();
    assert_eq!(items(&r).iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), [keys[0].as_str(), keys[1].as_str()], "{}", r.to_string().len());
    assert_eq!(r["notRead"], json!([keys[2], keys[3]]));
    let spent: usize = r["messages"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap().chars().count()).sum();
    assert!(spent <= crate::agents::TEXT_MAX, "{spent}");
    // Asked for again, they are read.
    let rest = s.agent_read("read_messages", &json!({"keys": r["notRead"]})).unwrap();
    assert!(rest.get("notRead").is_none() && rest["messages"].as_array().map(Vec::len) == Some(2), "{}", rest.to_string().len());

    // One longer than the most is read, as the first, cut as `read_message` cuts it; nothing
    // else is read after it. An error before it doesn't make it a later one.
    body(&keys[4], crate::agents::TEXT_MAX + 500);
    let r = s.agent_read("read_messages", &json!({"keys": ["nonsense", keys[4], keys[3]]})).unwrap();
    assert_eq!(r["messages"][1], s.agent_read("read_message", &json!({"key": keys[4]})).unwrap());
    assert!(r["messages"][1]["text"].as_str().unwrap().ends_with("[…]"));
    assert_eq!((r["messages"].as_array().map(Vec::len), &r["notRead"]), (Some(2), &json!([keys[3]])));
}

/// A message can be addressed to any number of people: what they take, cut to so many, counts as
/// its text does, or twenty such messages made an answer of any size.
#[test]
fn read_messages_counts_the_recipients_too() {
    let mut s = sample_session("agents-several-recipients");
    let keys = inbox_keys(&mut s, 8);
    let store = s.store.clone().unwrap();
    let to = (0..4_000).map(|n| format!("person{n}@studio.example")).collect::<Vec<_>>().join(", ");
    for key in &keys {
        let key = mailcraft_model::MessageKey::from_id(key).unwrap();
        store.write_body(&key, format!("To: {to}\r\nSubject: All\r\n\r\nHi").as_bytes()).unwrap();
    }
    let r = s.agent_read("read_messages", &json!({"keys": keys})).unwrap();
    let read = r["messages"].as_array().map_or(0, Vec::len);
    assert!((2..8).contains(&read) && r.to_string().chars().count() <= crate::agents::TEXT_MAX + 5_000, "{read} {}", r.to_string().len());
    assert_eq!(r["notRead"], json!(keys[read..]));
    assert!(r["messages"][0]["to"].as_str().unwrap().ends_with("[…]"));
}

/// Everything of a message counts, its files' names as well as its text.
#[test]
fn read_messages_counts_the_files_names_too() {
    let mut s = sample_session("agents-several-files");
    let keys = inbox_keys(&mut s, 4);
    let store = s.store.clone().unwrap();
    let files: String = (0..400).map(|n| format!("--b\r\nContent-Type: application/zip; name=\"{n}{}.zip\"\r\n\r\nx\r\n", "a".repeat(200))).collect();
    for key in &keys {
        let key = mailcraft_model::MessageKey::from_id(key).unwrap();
        let raw = format!("Subject: Files\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n{files}--b--\r\n");
        store.write_body(&key, raw.as_bytes()).unwrap();
    }
    let r = s.agent_read("read_messages", &json!({"keys": keys})).unwrap();
    assert_eq!(r["messages"].as_array().map(Vec::len), Some(2), "{}", r.to_string().len());
    assert_eq!(r["notRead"], json!([keys[2], keys[3]]));
    let m = &r["messages"][0];
    assert_eq!((m["attachments"].as_array().map(Vec::len), &m["attachmentsLeftOut"]), (Some(200), &json!(200)));
}

/// A key's numbers can be spelt more than one way (`042`, `+42`): it's still one message.
#[test]
fn read_messages_reads_a_key_spelt_two_ways_once() {
    let mut s = sample_session("agents-several-spelt");
    let key = inbox_keys(&mut s, 1).remove(0);
    let [account, validity, uid, folder] = key.splitn(4, ':').collect::<Vec<_>>().try_into().unwrap();
    let other = format!("{account}:{validity}:00{uid}:{folder}");
    assert_eq!(s.agent_read("read_message", &json!({"key": other})).unwrap()["key"], json!(key), "the same message");
    let r = s.agent_read("read_messages", &json!({"keys": [key, other]})).unwrap();
    assert_eq!((r["messages"].as_array().map(Vec::len), r.get("notRead")), (Some(1), None), "{r}");
}

/// What can't be read says its key again, and so does what's left: they count too, and keys of
/// any length made an answer of any size.
#[test]
fn read_messages_counts_what_cant_be_read_and_refuses_keys_too_long() {
    let mut s = sample_session("agents-several-long-keys");
    let key = inbox_keys(&mut s, 1).remove(0);
    let store = s.store.clone().unwrap();
    let body = format!("Subject: Long\r\n\r\n{}", "a".repeat(crate::agents::TEXT_MAX - 2_000));
    store.write_body(&mailcraft_model::MessageKey::from_id(&key).unwrap(), body.as_bytes()).unwrap();
    let bad = "x".repeat(1_500);
    let r = s.agent_read("read_messages", &json!({"keys": [key, bad]})).unwrap();
    assert_eq!((r["messages"].as_array().map(Vec::len), &r["notRead"]), (Some(1), &json!([bad])), "{}", r.to_string().len());
    // Asked for again, it's told; and before the message, both are.
    let r = s.agent_read("read_messages", &json!({"keys": r["notRead"]})).unwrap();
    assert!(r["messages"][0]["error"].is_string() && r.get("notRead").is_none());
    let r = s.agent_read("read_messages", &json!({"keys": [bad, key]})).unwrap();
    assert_eq!((r["messages"].as_array().map(Vec::len), r.get("notRead")), (Some(2), None), "{}", r.to_string().len());

    let long: Vec<String> = (0..20).map(|n| format!("{n}{}", "x".repeat(6_000))).collect();
    let refused = s.agent_read("read_messages", &json!({"keys": long})).unwrap_err();
    assert!(refused.contains("too long") && refused.len() < 200, "{refused}");
}
