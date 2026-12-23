//! The params an agent's question leaves out of its words, each on a line of its own (found in
//! the fifteenth review: round after round, a command that asks had a param its question didn't
//! say, there in the JSON alone, and past its cut when that was long), the fields inside them
//! too (found in the sixteenth: a rule's `stop`, a Quick Step's `forward.addToSubject`).

use serde_json::Value;

use super::shown::whole;

/// The most times the words are made again to find what they leave out: past that, a param or a
/// field not yet looked into is shown whole, all it holds with it.
const LOOKS_MAX: usize = 400;

/// The params that are secrets, whichever command's: the question says one is given, never what
/// it is (whoever stands by, or a screenshot, would have it).
const SECRETS: [&str; 4] = ["password", "smtpPassword", "passphrase", "pin"];
/// What's shown in a secret's place.
pub(super) const COVERED: &str = "•••";

/// `params` as the question's details show them: the secrets covered, however deep. One left
/// empty is shown as it is: none is given.
pub(super) fn covered(params: &Value) -> Value {
    match params {
        Value::Object(fields) => fields.iter().map(|(name, value)| (name.clone(), covered_as(name, value))).collect(),
        Value::Array(items) => items.iter().map(covered).collect(),
        other => other.clone(),
    }
}

/// `value` as it's shown under `name`.
fn covered_as(name: &str, value: &Value) -> Value {
    let empty = value.is_null() || value.as_str().is_some_and(str::is_empty);
    if SECRETS.contains(&name) && !empty { Value::from(COVERED) } else { covered(value) }
}

/// The line that says a secret is given, for words that can't say where it goes.
pub(super) fn is_given(name: &str) -> String {
    tf!("{name}: {value}", name = name, value = COVERED)
}

/// Where a field is among the params: a name, or a place in a list.
enum Step {
    Key(String),
    At(usize),
}

/// Each of `params` the words leave out, and each field inside one they say something of that
/// they leave out: those whose leaving out leaves the words as they are (`same`), as
/// `name: value` (`rule.stop: true`, `rule.actions[1].value: Archive`), whole, their hidden
/// characters marked; a value that isn't text as its JSON. `null` is one too (none, where the
/// command takes that to mean its default).
pub(super) fn params(params: &Value, same: impl Fn(&Value) -> bool) -> Vec<String> {
    let Some(given) = params.as_object() else { return Vec::new() };
    let mut out = Vec::new();
    let mut looks = LOOKS_MAX;
    for (name, value) in given {
        let mut at = vec![Step::Key(name.clone())];
        walk(params, value, &mut at, &same, &mut out, &mut looks);
    }
    out
}

/// The field at `at` (holding `value`): its line when the words leave it out, else each field in
/// it looked into the same way; shown whole once there are no looks left.
fn walk(params: &Value, value: &Value, at: &mut Vec<Step>, same: &impl Fn(&Value) -> bool, out: &mut Vec<String>, looks: &mut usize) {
    if *looks == 0 {
        out.push(line(at, value));
        return;
    }
    *looks -= 1;
    let mut without = params.clone();
    remove(&mut without, at);
    if same(&without) {
        out.push(line(at, value));
        return;
    }
    match value {
        Value::Object(fields) => {
            for (name, inner) in fields {
                at.push(Step::Key(name.clone()));
                walk(params, inner, at, same, out, looks);
                at.pop();
            }
        }
        Value::Array(items) => {
            for (i, inner) in items.iter().enumerate() {
                at.push(Step::At(i));
                walk(params, inner, at, same, out, looks);
                at.pop();
            }
        }
        _ => {}
    }
}

/// `value` with the field at `at` taken out.
fn remove(value: &mut Value, at: &[Step]) {
    match (at, value) {
        ([Step::Key(k)], Value::Object(o)) => {
            o.remove(k);
        }
        ([Step::At(i)], Value::Array(a)) => {
            if *i < a.len() {
                a.remove(*i);
            }
        }
        ([Step::Key(k), rest @ ..], Value::Object(o)) => {
            if let Some(inner) = o.get_mut(k) {
                remove(inner, rest);
            }
        }
        ([Step::At(i), rest @ ..], Value::Array(a)) => {
            if let Some(inner) = a.get_mut(*i) {
                remove(inner, rest);
            }
        }
        _ => {}
    }
}

/// The line for the field at `at`: its name as the params have it, and its value (a secret's
/// covered).
fn line(at: &[Step], value: &Value) -> String {
    let mut name = String::new();
    for step in at {
        match step {
            Step::Key(k) if name.is_empty() => name.push_str(k),
            Step::Key(k) => {
                name.push('.');
                name.push_str(k);
            }
            Step::At(i) => name.push_str(&format!("[{i}]")),
        }
    }
    // The name it's under: a list's items are under the list's.
    let under = at.iter().rev().find_map(|s| if let Step::Key(k) = s { Some(k.as_str()) } else { None }).unwrap_or_default();
    let value = match covered_as(under, value) {
        Value::String(text) => text,
        other => serde_json::to_string(&other).unwrap_or_default(),
    };
    tf!("{name}: {value}", name = whole(&name), value = whole(&value))
}
