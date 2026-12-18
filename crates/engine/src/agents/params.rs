//! An AI agent's params in the one form everything reads alike (GHSA-j6hp-9m89-5m2c, found in
//! the twenty-eighth review: a command takes `1.0` for 1 and `1.9` for 1, what's asked about it
//! took neither for a number. `rules.run` with `"index": 1.0` was asked about as every rule on,
//! and ran the one, even turned off).

use std::borrow::Cow;

use serde_json::Value;

/// Those that really are fractions: a column's width, in points.
const FRACTIONS: [(&str, &str); 1] = [("view.listColumns", "width")];

/// The largest whole number every float below it is told from its neighbours by.
const WHOLE_MAX: f64 = 9_007_199_254_740_992.0;

/// As deep as JSON is read.
const DEEPEST: usize = 128;

/// `params` of the command `id` with each whole number an integer (`1.0` is 1), in lists and
/// objects too: what's asked about, tied to and run. A fraction is refused where none is meant,
/// rather than cut to a whole number by one reader and left out by another.
pub fn agents_params<'a>(id: &str, params: &'a Value) -> Result<Cow<'a, Value>, String> {
    if !has_floats(params, 0)? {
        return Ok(Cow::Borrowed(params));
    }
    let mut out = params.clone();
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
