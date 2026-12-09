//! Values written in an older version's encoding, as the version written has them (issue #421):
//! vCard 4.0 has no `ENCODING` or `CHARSET` at all, and 3.0 only `ENCODING=b`. A card read before
//! its version was kept, or imported from a 2.1 file, has such lines, and Nextcloud refuses a card
//! that holds one (HTTP 415).

use super::reading::{charset_of, quoted_printable, quoted_printable_line, split_line};

/// A content line as a 3.0 (`v3`) or a 4.0 card may hold it: as it is but for its encoding.
pub(super) fn fitting(line: String, v3: bool) -> String {
    let Some((head, value)) = split_line(&line) else { return line };
    let mut params = head.split(';');
    let name = params.next().unwrap_or_default();
    let params: Vec<(&str, &str)> =
        params.map(|p| p.split_once('=').map_or((p.trim(), ""), |(k, v)| (k.trim(), v.trim().trim_matches('"')))).collect();
    // Said with its name, or (2.1) bare.
    let encoding = params.iter().find_map(|(k, v)| match *v {
        v if k.eq_ignore_ascii_case("ENCODING") => Some(v),
        "" => ["BASE64", "QUOTED-PRINTABLE", "8BIT", "7BIT"].into_iter().find(|e| k.eq_ignore_ascii_case(e)),
        _ => None,
    });
    let charset = params.iter().any(|(k, _)| k.eq_ignore_ascii_case("CHARSET"));
    if (encoding.is_none() && !charset) || (v3 && !charset && encoding.is_some_and(|e| e.eq_ignore_ascii_case("b"))) {
        return line;
    }
    // Not one that's an address whatever it says (`ENCODING=b` left on a `data:` URI).
    let base64 = encoding.is_some_and(|e| e.eq_ignore_ascii_case("b") || e.eq_ignore_ascii_case("base64")) && !value.contains(':');
    // What's left of its parameters, as written; with base64 in 4.0, its type and that it's
    // binary are the `data:` URI's to say, and a bare one (2.1's `JPEG`) can't be.
    let inline = base64 && !v3;
    let kept: String = head
        .split(';')
        .skip(1)
        .zip(&params)
        .filter(|(_, (k, v))| {
            let is = |names: &[&str]| names.iter().any(|n| k.eq_ignore_ascii_case(n));
            !(is(&["ENCODING", "CHARSET"])
                || (v.is_empty() && is(&["BASE64", "QUOTED-PRINTABLE", "8BIT", "7BIT"]))
                || (inline && (v.is_empty() || is(&["TYPE", "VALUE"]))))
        })
        .map(|(p, _)| format!(";{p}"))
        .collect();
    if base64 {
        let data: String = value.chars().filter(|c| !c.is_whitespace()).collect();
        if v3 {
            return format!("{name};ENCODING=b{kept}:{data}");
        }
        return format!("{name}{kept}:data:{};base64\\,{data}", media_type(name, &params, &data));
    }
    if quoted_printable_line(head) {
        let text = quoted_printable(value, charset_of(head));
        return format!("{name}{kept}:{}", text.replace("\r\n", "\\n").replace(['\r', '\n'], "\\n"));
    }
    format!("{name}{kept}:{value}")
}

/// What a property's base64 value is: its type as it says it (`TYPE=JPEG`, 2.1's bare `JPEG`,
/// `TYPE=image/png`), else a picture's by how its data starts.
fn media_type(name: &str, params: &[(&str, &str)], data: &str) -> String {
    let name = name.rsplit('.').next().unwrap_or(name).to_ascii_uppercase();
    let said = params
        .iter()
        .filter_map(|(k, v)| if v.is_empty() { Some(*k) } else { k.eq_ignore_ascii_case("TYPE").then_some(*v) })
        .flat_map(|v| v.split(','))
        .map(|v| v.trim().trim_matches('"').to_ascii_lowercase())
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.' | '/')))
        .find(|v| !matches!(v.as_str(), "base64" | "b" | "home" | "work" | "pref" | "internet"));
    let family = match name.as_str() {
        "PHOTO" | "LOGO" => "image",
        "SOUND" => "audio",
        _ => "application",
    };
    match said.as_deref() {
        Some(v) if v.contains('/') => v.to_string(),
        Some("jpg") => "image/jpeg".into(),
        Some("pgp") => "application/pgp-keys".into(),
        Some("x509") => "application/pkix-cert".into(),
        Some(v) => format!("{family}/{v}"),
        None if family == "image" => {
            let starts = [("iVBOR", "image/png"), ("R0lG", "image/gif"), ("UklG", "image/webp")];
            starts.into_iter().find(|(s, _)| data.starts_with(s)).map_or("image/jpeg", |(_, t)| t).into()
        }
        None => "application/octet-stream".into(),
    }
}
