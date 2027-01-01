//! An AI agent's params in the one form everything reads alike (GHSA-j6hp-9m89-5m2c, found in
//! the twenty-eighth review: a command takes `1.0` for 1 and `1.9` for 1, what's asked about it
//! took neither for a number. `rules.run` with `"index": 1.0` was asked about as every rule on,
//! and ran the one, even turned off); and a message's key in the one spelling it's given out in
//! (`042` and `+42` read as 42 too).

use std::borrow::Cow;

use mailcraft_model::MessageKey;
use serde_json::Value;

/// Those that really are fractions: a column's width, in points.
const FRACTIONS: [(&str, &str); 1] = [("view.listColumns", "width")];

/// The largest whole number every float below it is told from its neighbours by.
const WHOLE_MAX: f64 = 9_007_199_254_740_992.0;

/// As deep as JSON is read.
const DEEPEST: usize = 128;

/// `params` of the command `id` with each whole number an integer (`1.0` is 1), in lists and
/// objects too, and each message's key (`key`, `keys`) as [`MessageKey::to_id`] spells it: what's
/// asked about, tied to and run. A fraction is refused where none is meant, rather than cut to a
/// whole number by one reader and left out by another.
pub fn agents_params<'a>(id: &str, params: &'a Value) -> Result<Cow<'a, Value>, String> {
    let floats = has_floats(params, 0)?;
    let spelt = |v: &Value| v.as_str().and_then(respelt);
    let keys = |v: &Value| v.get("keys").and_then(Value::as_array).is_some_and(|l| l.iter().any(|k| spelt(k).is_some()));
    if !floats && !params.get("key").is_some_and(|k| spelt(k).is_some()) && !keys(params) {
        return Ok(Cow::Borrowed(params));
    }
    let mut out = params.clone();
    let named = out.get_mut("key").map(std::slice::from_mut).unwrap_or_default().iter_mut();
    named.for_each(respell);
    out.get_mut("keys").and_then(Value::as_array_mut).into_iter().flatten().for_each(respell);
    match &mut out {
        Value::Object(o) => {
            for (k, v) in o.iter_mut().filter(|(k, _)| !FRACTIONS.contains(&(id, k.as_str()))) {
                whole(v, k)?;
            }
        }
        v => whole(v, "")?,
    }
    Ok(Cow::Owned(out))
}

/// The message's key `key` names, as it's given out, when it's spelt another way.
fn respelt(key: &str) -> Option<String> {
    MessageKey::from_id(key).map(|k| k.to_id()).filter(|id| id != key)
}

fn respell(v: &mut Value) {
    if let Some(id) = v.as_str().and_then(respelt) {
        *v = Value::from(id);
    }
}

fn has_floats(v: &Value, deep: usize) -> Result<bool, String> {
    if deep > DEEPEST {
        return Err("the params are nested too deep".into());
    }
    let mut within: Box<dyn Iterator<Item = &Value>> = match v {
        Value::Number(n) => return Ok(n.is_f64()),
        Value::Array(list) => Box::new(list.iter()),
        Value::Object(o) => Box::new(o.values()),
        _ => return Ok(false),
    };
    within.try_fold(false, |found, v| Ok(has_floats(v, deep + 1)? || found))
}

/// The floats in `v` made integers; `name` is the param they're in.
fn whole(v: &mut Value, name: &str) -> Result<(), String> {
    match v {
        Value::Number(n) if n.is_f64() => {
            let given = n.as_f64().unwrap_or(f64::NAN);
            if given.fract() != 0.0 || given.abs() > WHOLE_MAX {
                let name: String = name.chars().take(40).collect();
                return Err(format!("`{name}` takes a whole number, not {n}"));
            }
            *v = Value::from(given as i64);
            Ok(())
        }
        Value::Array(list) => list.iter_mut().try_for_each(|v| whole(v, name)),
        Value::Object(o) => o.iter_mut().try_for_each(|(k, v)| whole(v, k)),
        _ => Ok(()),
    }
}
