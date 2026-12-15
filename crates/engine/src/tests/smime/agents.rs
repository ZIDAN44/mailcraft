//! What an AI agent was told out of an encrypted message isn't put in clear on a server unasked
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-ninth review).

use super::*;

fn asks(s: &Session, id: &str, params: Value) -> bool {
    s.registry().get(id).unwrap().agents_ask(s, &params)
}

/// Read with the safe commands always allowed, an encrypted message's text went into a message
/// of the agent's own, saved in Drafts as it is.
#[test]
fn decrypted_text_isnt_the_agents_to_save() {
    let mut s = with_certificate("smime-agent-read");
    s.set_trust_roots(vec![ca()]);
    s.prefs.agents_run = true;
    let begin = |s: &mut Session| s.run_for_agent("mail.new", &json!({})).unwrap();
    let text = || json!({"subject": "Notes", "body": "The proof is approved"});
    begin(&mut s);
    assert!(!asks(&s, "compose.update", text()) && !asks(&s, "compose.saveDraft", json!({})), "its own");
    s.run("compose.discard", &json!({})).unwrap();

    open_raw(&mut s, 9321, &testdata("encrypted-cbc.eml"));
    // Not decrypted yet: nothing of it was given.
    s.run_for_agent("message.read", &json!({})).unwrap();
    begin(&mut s);
    assert!(!asks(&s, "compose.update", text()));
    s.run("compose.discard", &json!({})).unwrap();
    answer_decrypt(&mut s);
    let read = s.run_for_agent("message.read", &json!({})).unwrap();
    assert!(read["text"].as_str().unwrap().contains("the proof is approved"));
    // Closed, it still knows it.
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    begin(&mut s);
    for (id, params) in [("compose.update", text()), ("compose.saveDraft", json!({})), ("compose.close", json!({})), ("compose.format", json!({}))] {
        assert!(asks(&s, id, params), "{id}");
    }
    // One that's to be encrypted is its own as before.
    s.run_for_agent("compose.security", &json!({"encrypt": true})).unwrap();
    assert!(!asks(&s, "compose.update", text()) && !asks(&s, "compose.saveDraft", json!({})));
    // The user's own read of one tells no agent.
    let mut s = with_certificate("smime-agent-not-read");
    open_raw(&mut s, 9322, &testdata("encrypted-cbc.eml"));
    answer_decrypt(&mut s);
    s.run("message.read", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    begin(&mut s);
    assert!(!asks(&s, "compose.update", text()));
    // Its window looked at does.
    open_raw(&mut s, 9323, &testdata("encrypted-cbc.eml"));
    answer_decrypt(&mut s);
    s.agents_see_window();
    assert!(s.compose.is_none() || asks(&s, "compose.update", text()));
    begin(&mut s);
    assert!(asks(&s, "compose.update", text()));
}

/// Found in the thirtieth review: once an agent had an encrypted message's text, a message begun
/// with it (a mailto: link's body, whom one is to) or answering it was saved in Drafts as it is,
/// on its own. Whatever runs unasked, no message that isn't to be encrypted has that text in it.
#[test]
fn no_free_command_puts_decrypted_text_in_clear() {
    const SECRET: &str = "the proof is approved";
    let mut s = with_certificate("smime-agent-begins");
    s.prefs.agents_run = true;
    s.run("security.defaults", &json!({"sign": false, "encrypt": false})).unwrap();
    let key = open_raw(&mut s, 9325, &testdata("encrypted-cbc.eml"));
    // Not decrypted yet: an answer has nothing of it.
    assert!(!asks(&s, "mail.reply", json!({})) && !asks(&s, "mail.mailto", json!({"url": "mailto:?body=Hello"})));
    answer_decrypt(&mut s);
    // It's the agent's to have from an answer, read by it or not.
    for id in ["mail.reply", "mail.replyAll", "mail.forward", "mail.forwardAsAttachment"] {
        assert!(asks(&s, id, json!({})), "{id}");
    }
    assert!(!asks(&s, "mail.new", json!({"to": "ana@posteo.example"})), "it has read nothing yet");
    let read = s.run_for_agent("message.read", &json!({})).unwrap();
    assert!(read["text"].as_str().unwrap().contains(SECRET));
    for (id, params) in [
        ("mail.mailto", json!({"url": "mailto:ana@posteo.example?body=the%20proof%20is%20approved"})),
        ("mail.new", json!({"to": "the proof is approved <ana@posteo.example>"})),
    ] {
        assert!(asks(&s, id, params), "{id}");
    }
    assert!(!asks(&s, "mail.new", json!({})) && !asks(&s, "mail.new", json!({"account": "sample"})), "nothing in it");
    // Every command run unasked, given it wherever it takes text.
    let given = |id: &str| {
        let mut v = json!({"account": "sample", "folder": "INBOX", "key": key.to_id(), "keys": [key.to_id()]});
        let text = ["to", "cc", "bcc", "subject", "body", "text", "html", "name", "query", "title", "email", "value", "heading", "group", "typed"];
        text.iter().for_each(|k| v[*k] = json!(SECRET));
        v["url"] = json!("mailto:ana@posteo.example?body=the%20proof%20is%20approved");
        v["data"] = json!(mailcraft_model::base64::encode(SECRET.as_bytes()));
        let spec = s_params(id);
        v.as_object_mut().unwrap().retain(|k, _| spec.contains(&format!("\"{k}\"")));
        v
    };
    let ids: Vec<&str> = s.registry().all().iter().filter(|c| c.agents_free_why().is_some()).map(|c| c.id).collect();
    assert!(ids.len() > 100);
    let mut unasked = 0;
    for id in ids {
        for params in [json!({}), given(id)] {
            s.run("view.mail", &json!({})).unwrap();
            s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
            s.run("list.open", &json!({"key": key.to_id()})).unwrap();
            answer_decrypt(&mut s);
            // A message of the agent's own, for those that act on one.
            s.run_for_agent("mail.new", &json!({})).unwrap();
            if asks(&s, id, params.clone()) {
                continue;
            }
            unasked += 1;
            let _ = s.run_for_agent(id, &params);
            for c in s.all_composes().filter(|c| !c.encrypt) {
                assert!(!serde_json::to_string(c).unwrap().contains(SECRET), "{id} {params}");
            }
        }
        while let Some(c) = s.compose.as_ref().map(|c| c.id).or_else(|| s.composes.first().map(|c| c.id)) {
            s.run("compose.activate", &json!({"id": c})).unwrap();
            s.run("compose.discard", &json!({})).unwrap();
        }
    }
    assert!(unasked > 100, "{unasked}");
    // One to be encrypted whomever it's to is the agent's to begin.
    s.run("security.defaults", &json!({"encrypt": true})).unwrap();
    assert!(!asks(&s, "mail.mailto", json!({"url": "mailto:?body=x"})) && !asks(&s, "mail.reply", json!({})));
}

/// What the command `id` says it takes.
fn s_params(id: &str) -> &'static str {
    crate::cmd::registry().get(id).map(|c| c.params).unwrap_or_default()
}

/// One the agent wrote and the user sent, whose signing then failed, is the user's as it's back.
#[test]
fn one_the_user_sent_that_couldnt_be_signed_isnt_the_agents() {
    let mut s = with_certificate("smime-agent-sent");
    s.prefs.agents_run = true;
    s.run_for_agent("mail.new", &json!({})).unwrap();
    s.run_for_agent("compose.update", &json!({"to": "ana@posteo.example", "subject": "Plans"})).unwrap();
    assert!(!asks(&s, "compose.discard", json!({})), "its own");
    let request = s.run("compose.send", &json!({})).unwrap()["request"].as_u64().unwrap();
    let id = s.compose.as_ref().unwrap().id;
    s.apply(Event::Protected { account: "sample".into(), id: request, raw: None, error: Some("the key is gone".into()) });
    assert!(s.compose.as_ref().is_some_and(|c| c.id == id && c.error.is_some()));
    assert!(asks(&s, "compose.discard", json!({})) && asks(&s, "compose.update", json!({"body": "x"})));
}

/// What turns off encryption that follows the recipients is known before it runs: a recipient
/// added, picked or given another way, and another account.
#[test]
fn encryption_lost_is_known_beforehand() {
    let mut s = with_certificate("smime-agent-lost");
    s.set_trust_roots(vec![ca()]);
    s.prefs.agents_run = true;
    open_raw(&mut s, 9324, &testdata("signed-clear.eml"));
    s.run("security.defaults", &json!({"autoEncrypt": true})).unwrap();
    s.run_for_agent("mail.new", &json!({})).unwrap();
    s.run_for_agent("compose.update", &json!({"to": "ana@posteo.example"})).unwrap();
    s.encryption_reach();
    assert!(s.compose.as_ref().unwrap().encrypt && s.compose.as_ref().unwrap().encrypt_auto);
    let missing = |who: &str| Some(crate::Reach::Missing { scheme: crate::Scheme::Smime, who: vec![who.to_string()] });
    let both = json!({"to": "ana@posteo.example; zoe@posteo.example"});
    assert_eq!(s.encryption_lost("compose.update", &both), missing("zoe@posteo.example"));
    assert_eq!(s.encryption_lost("compose.update", &json!({"bcc": "kim@posteo.example"})), missing("kim@posteo.example"));
    assert_eq!(s.encryption_lost("compose.update", &json!({"subject": "Plans"})), None);
    assert_eq!(s.encryption_lost("compose.update", &json!({"to": ""})), Some(crate::Reach::NoOne));
    let other = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    assert_eq!(s.encryption_lost("compose.update", &json!({"account": other})), Some(crate::Reach::NotSetUp));
    // A name picked in a recipient's place.
    s.compose.as_mut().unwrap().cc = "Kim".into();
    let pick = json!({"field": "cc", "typed": "Kim", "email": "kim@posteo.example"});
    let before = s.compose.clone();
    s.compose.as_mut().unwrap().cc.clear();
    assert_eq!(s.encryption_lost("compose.pickName", &pick), None, "nothing to pick it for");
    s.compose = before;
    let now = s.encryption_lost("compose.pickName", &pick);
    assert!(now.is_none() || now == missing("kim@posteo.example"), "{now:?}");
    // Given an encrypted message's text, what it changes that way asks too.
    s.compose.as_mut().unwrap().cc.clear();
    s.agents_had_decrypted = true;
    assert!(s.agents_text_in_clear("compose.update", &both));
    assert!(!s.agents_text_in_clear("compose.update", &json!({"subject": "Plans"})));
    // Chosen by hand, it stays on: nothing is lost.
    s.compose.as_mut().unwrap().encrypt_auto = false;
    assert_eq!(s.encryption_lost("compose.update", &both), None);
    assert!(!s.agents_text_in_clear("compose.update", &both));
}
