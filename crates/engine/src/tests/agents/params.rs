//! An AI agent's params in one form, for what's asked about and what runs to be the same
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-eighth review).

use super::*;
use crate::agents_params;

fn formed(id: &str, params: Value) -> Result<Value, String> {
    agents_params(id, &params).map(|p| p.into_owned())
}

/// A whole number sent as a float is that number, in lists and objects too; a fraction, or one
/// too large to be told from the next, is refused, but a column's width, which is one.
#[test]
fn a_whole_number_is_one_however_its_written() {
    let given = json!({"index": 1.0, "by": -0.0, "indices": [0.0, 2], "followUp": {"due": 86_400.0}, "name": "1.0", "on": true, "none": null});
    let same = json!({"index": 1, "by": 0, "indices": [0, 2], "followUp": {"due": 86_400}, "name": "1.0", "on": true, "none": null});
    assert_eq!(formed("rules.run", given), Ok(same.clone()));
    assert_eq!(formed("rules.run", same.clone()), Ok(same));
    for bad in [json!({"index": 1.9}), json!({"index": 1e300}), json!({"indices": [0, 0.5]}), json!({"a": {"b": 1.5}})] {
        assert!(formed("rules.run", bad.clone()).is_err_and(|e| e.contains("whole number")), "{bad}");
    }
    assert_eq!(formed("view.listColumns", json!({"column": "from", "width": 120.5})), Ok(json!({"column": "from", "width": 120.5})));
    assert!(formed("view.listColumns", json!({"column": 1.5})).is_err());
    let deep = (0..200).fold(json!(1.0), |v, _| json!([v]));
    assert!(formed("rules.run", json!({"a": deep})).is_err());
}

/// The review's case: `"index": 1.0` ran the one rule, turned off, under a question about every
/// rule on. The run takes it as 1, as the question does now, and `1.9` runs nothing; the user's
/// own commands take what they took.
#[test]
fn a_run_takes_the_number_its_asked_about() {
    let mut s = sample_session("agents-params-run");
    for name in ["One", "Two"] {
        s.run(
            "rules.add",
            &json!({"rule": {"name": name, "enabled": false, "conditions": [{"if": "from", "value": name}], "actions": [{"do": "markRead"}]}}),
        )
        .unwrap();
    }
    let whole = s.agent_rules_binding("rules.run", &json!({"index": 1, "inbox": true}));
    let as_float = formed("rules.run", json!({"index": 1.0, "inbox": true})).unwrap();
    assert_eq!(s.agent_rules_binding("rules.run", &as_float), whole);
    assert!(s.run_for_agent("rules.delete", &json!({"index": 0.5})).is_err());
    assert_eq!(s.rules.len(), 2);
    s.run_for_agent("rules.delete", &json!({"index": 1.0})).unwrap();
    assert_eq!(s.rules.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["One"]);
}

/// A message's key is spelt one way from here on, whatever way an agent gave it: compared as it's
/// written by one reader and as the message it names by another, it would be two. What isn't a
/// message's key (a reminder's, an account's) stays as given.
#[test]
fn a_messages_key_is_spelt_one_way() {
    assert_eq!(formed("list.open", json!({"key": "a1:+1:0042:IN:BOX"})), Ok(json!({"key": "a1:1:42:IN:BOX"})));
    let keys = json!({"keys": ["a1:1:42:INBOX", "a1:1:042:INBOX", "a1:01:42:INBOX", "nonsense", 7]});
    assert_eq!(formed("mail.move", keys), Ok(json!({"keys": ["a1:1:42:INBOX", "a1:1:42:INBOX", "a1:1:42:INBOX", "nonsense", 7]})));
    for same in [json!({"key": "a1|uid-007|1700000000"}), json!({"key": "a1:x:042:INBOX"}), json!({"key": null, "keys": "a1:1:042:INBOX"}), json!({})]
    {
        assert_eq!(formed("reminders.dismiss", same.clone()), Ok(same));
    }
}
