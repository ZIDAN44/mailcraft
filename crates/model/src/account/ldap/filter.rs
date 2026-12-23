//! A search filter of the user's own (RFC 4515), which narrows who a directory finds: read into
//! its parts, so what's sent is made of them and never of its text. How long it may be and how
//! deep it nests are capped.

/// The longest filter read, in characters.
pub const FILTER_MAX: usize = 1_000;
/// How deep its brackets go at most.
const DEPTH_MAX: usize = 12;

/// Why a filter can't be read, as the user is told.
pub const FILTER_TOO_LONG: &str = "the search filter is too long";
pub const FILTER_TOO_DEEP: &str = "the search filter has too many brackets inside one another";
pub const FILTER_BRACKETS: &str = "the search filter's brackets don't match";
pub const FILTER_CONDITION: &str = "the search filter can't be read: each part of it is like (department=Sales)";

/// A filter, by its parts (RFC 4511 §4.5.1.7). Values are bytes, as `\e9` can write any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LdapFilter {
    And(Vec<LdapFilter>),
    Or(Vec<LdapFilter>),
    Not(Box<LdapFilter>),
    Equal(String, Vec<u8>),
    AtLeast(String, Vec<u8>),
    AtMost(String, Vec<u8>),
    Like(String, Vec<u8>),
    Present(String),
    /// What the value starts with, has in it in this order, and ends with.
    Parts(String, Option<Vec<u8>>, Vec<Vec<u8>>, Option<Vec<u8>>),
    /// By a matching rule (`memberOf:1.2.840.113556.1.4.1941:=cn=…`), `dn` counting the entry's
    /// own name too.
    Rule {
        field: String,
        rule: String,
        dn: bool,
        value: Vec<u8>,
    },
}

impl LdapFilter {
    /// Read `text`; one condition may go without its brackets (`department=Sales`).
    pub fn parse(text: &str) -> Result<LdapFilter, &'static str> {
        let text = text.trim();
        if text.chars().count() > FILTER_MAX {
            return Err(FILTER_TOO_LONG);
        }
        if !text.starts_with('(') {
            return condition(text);
        }
        let (filter, rest) = LdapFilter::bracketed(text, DEPTH_MAX)?;
        if rest.trim().is_empty() { Ok(filter) } else { Err(FILTER_BRACKETS) }
    }

    /// The filter in the brackets `text` starts with, and what follows them; `deeper`, how many
    /// more may open inside.
    fn bracketed(text: &str, deeper: usize) -> Result<(LdapFilter, &str), &'static str> {
        let inside = text.strip_prefix('(').ok_or(FILTER_CONDITION)?.trim_start();
        let deeper = deeper.checked_sub(1).ok_or(FILTER_TOO_DEEP)?;
        let (filter, rest) = match inside.chars().next() {
            Some(how @ ('&' | '|')) => {
                let mut rest = inside.get(1..).unwrap_or_default().trim_start();
                let mut all = Vec::new();
                while rest.starts_with('(') {
                    let (one, after) = LdapFilter::bracketed(rest, deeper)?;
                    all.push(one);
                    rest = after.trim_start();
                }
                if all.is_empty() {
                    return Err(FILTER_CONDITION);
                }
                (if how == '&' { LdapFilter::And(all) } else { LdapFilter::Or(all) }, rest)
            }
            Some('!') => {
                let (one, rest) = LdapFilter::bracketed(inside.get(1..).unwrap_or_default().trim_start(), deeper)?;
                (LdapFilter::Not(Box::new(one)), rest.trim_start())
            }
            // Its value may have any other character: a bracket in it is written `\28` or `\29`.
            _ => {
                let end = inside.find(['(', ')']).ok_or(FILTER_BRACKETS)?;
                let (one, rest) = inside.split_at_checked(end).ok_or(FILTER_BRACKETS)?;
                (condition(one)?, rest)
            }
        };
        Ok((filter, rest.strip_prefix(')').ok_or(FILTER_BRACKETS)?))
    }
}

/// A field, how it's compared and the value: `field=value`.
fn condition(text: &str) -> Result<LdapFilter, &'static str> {
    let (field, value) = text.split_once('=').ok_or(FILTER_CONDITION)?;
    let field = field.trim();
    let how = field.chars().next_back().unwrap_or_default();
    if let '>' | '<' | '~' | ':' = how {
        let field = field.strip_suffix(how).unwrap_or(field).trim_end();
        let value = plain(value)?;
        return match how {
            ':' => by_rule(field, value),
            _ if !names_field(field) => Err(FILTER_CONDITION),
            '>' => Ok(LdapFilter::AtLeast(field.into(), value)),
            '<' => Ok(LdapFilter::AtMost(field.into(), value)),
            _ => Ok(LdapFilter::Like(field.into(), value)),
        };
    }
    if !names_field(field) {
        return Err(FILTER_CONDITION);
    }
    let field = field.to_string();
    if !value.contains('*') {
        return Ok(LdapFilter::Equal(field, plain(value)?));
    }
    // Stars part the value: what's before the first, between them and after the last.
    let mut parts = value.split('*').map(plain).collect::<Result<Vec<_>, _>>()?.into_iter();
    let some = |v: Option<Vec<u8>>| v.filter(|v| !v.is_empty());
    let (start, end) = (some(parts.next()), some(parts.next_back()));
    let middle: Vec<Vec<u8>> = parts.filter(|v| !v.is_empty()).collect();
    Ok(if start.is_none() && end.is_none() && middle.is_empty() { LdapFilter::Present(field) } else { LdapFilter::Parts(field, start, middle, end) })
}

/// `field:dn:rule`, each but one of the field and the rule there or not.
fn by_rule(text: &str, value: Vec<u8>) -> Result<LdapFilter, &'static str> {
    let mut parts = text.split(':').map(str::trim);
    let field = parts.next().unwrap_or_default();
    let mut rest: Vec<&str> = parts.collect();
    let dn = rest.first().is_some_and(|p| p.eq_ignore_ascii_case("dn"));
    if dn {
        rest.remove(0);
    }
    let rule = match rest.as_slice() {
        [] if !field.is_empty() => "",
        [rule] if names_field(rule) => rule,
        _ => return Err(FILTER_CONDITION),
    };
    if !field.is_empty() && !names_field(field) {
        return Err(FILTER_CONDITION);
    }
    Ok(LdapFilter::Rule { field: field.into(), rule: rule.into(), dn, value })
}

/// Whether `s` can name a field or a rule: its name or number, with options (`cn;lang-de`).
fn names_field(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphanumeric()) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ';'))
}

/// A value, with what's written as `\2a` read as what it stands for.
fn plain(value: &str) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes().iter();
    while let Some(&b) = rest.next() {
        match b {
            b'\\' => {
                let digit = |d: Option<&u8>| d.and_then(|d| char::from(*d).to_digit(16)).and_then(|d| u8::try_from(d).ok());
                let (Some(high), Some(low)) = (digit(rest.next()), digit(rest.next())) else { return Err(FILTER_CONDITION) };
                out.push((high << 4) | low);
            }
            0 | b'(' | b')' | b'*' => return Err(FILTER_CONDITION),
            b => out.push(b),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::LdapFilter::*;
    use super::*;

    fn eq(field: &str, value: &str) -> LdapFilter {
        Equal(field.into(), value.into())
    }

    #[test]
    fn filters_are_read_by_their_parts() {
        let read = |t: &str| LdapFilter::parse(t).unwrap_or_else(|e| panic!("{t}: {e}"));
        assert_eq!(read("department=Sales"), eq("department", "Sales"));
        assert_eq!(read(" ( department=Sales & Co ) "), eq("department", "Sales & Co "));
        assert_eq!(
            read("(&(objectClass=person)(|(l=Oslo)(l=Bergen))(!(title=*bot*)))"),
            And(vec![
                eq("objectClass", "person"),
                Or(vec![eq("l", "Oslo"), eq("l", "Bergen")]),
                Not(Box::new(Parts("title".into(), None, vec![b"bot".to_vec()], None))),
            ])
        );
        assert_eq!(read("(mail=*)"), Present("mail".into()));
        assert_eq!(read("(cn=A**b*c)"), Parts("cn".into(), Some(b"A".to_vec()), vec![b"b".to_vec()], Some(b"c".to_vec())));
        assert_eq!(read("(uidNumber>=1000)"), AtLeast("uidNumber".into(), b"1000".to_vec()));
        assert_eq!(read("(uidNumber<=1000)"), AtMost("uidNumber".into(), b"1000".to_vec()));
        assert_eq!(read("(cn;lang-de~=Rileigh)"), Like("cn;lang-de".into(), b"Rileigh".to_vec()));
        // A value's own brackets, stars and bytes are written by their numbers.
        assert_eq!(read(r"(cn=\28\2a\29 \c3\89)"), eq("cn", "(*) \u{c9}"));
        assert_eq!(read(r"(objectGUID=\ff\00)"), Equal("objectGUID".into(), vec![0xff, 0]));
        // A group's groups too, as Active Directory has it.
        assert_eq!(
            read("(memberOf:1.2.840.113556.1.4.1941:=cn=Staff,dc=example,dc=org)"),
            Rule { field: "memberOf".into(), rule: "1.2.840.113556.1.4.1941".into(), dn: false, value: b"cn=Staff,dc=example,dc=org".to_vec() }
        );
        assert_eq!(read("(ou:dn:=Sales)"), Rule { field: "ou".into(), rule: String::new(), dn: true, value: b"Sales".to_vec() });
        assert_eq!(read("(:dn:2.5.13.2:=x)"), Rule { field: String::new(), rule: "2.5.13.2".into(), dn: true, value: b"x".to_vec() });
    }

    #[test]
    fn what_is_no_filter_says_why() {
        for (text, why) in [
            ("", FILTER_CONDITION),
            ("Sales", FILTER_CONDITION),
            ("(=Sales)", FILTER_CONDITION),
            ("(a b=c)", FILTER_CONDITION),
            ("(&)", FILTER_CONDITION),
            ("(!)", FILTER_CONDITION),
            (r"(cn=\2)", FILTER_CONDITION),
            (r"(cn=\+1)", FILTER_CONDITION),
            ("(:=x)", FILTER_CONDITION),
            ("(cn:a:b:=x)", FILTER_CONDITION),
            ("(cn=a*b>=)c", FILTER_BRACKETS),
            ("(cn=a", FILTER_BRACKETS),
            ("(&(cn=a)", FILTER_BRACKETS),
            ("(cn=a))", FILTER_BRACKETS),
            ("(cn=a)(cn=b)", FILTER_BRACKETS),
            ("(!(cn=a)(cn=b))", FILTER_BRACKETS),
            ("cn=a)(uid=*", FILTER_CONDITION),
        ] {
            assert_eq!(LdapFilter::parse(text), Err(why), "{text}");
        }
        let deep = |n: usize| format!("{}(cn=a){}", "(!".repeat(n), ")".repeat(n));
        assert!(LdapFilter::parse(&deep(DEPTH_MAX - 1)).is_ok());
        assert_eq!(LdapFilter::parse(&deep(DEPTH_MAX)), Err(FILTER_TOO_DEEP));
        assert_eq!(LdapFilter::parse(&"(&".repeat(FILTER_MAX / 2)), Err(FILTER_TOO_DEEP), "not a stack's worth");
        assert_eq!(LdapFilter::parse(&format!("(cn={})", "a".repeat(FILTER_MAX))), Err(FILTER_TOO_LONG));
    }

    proptest! {
        /// Anything typed is read or refused, and a value written by its numbers reads back.
        #[test]
        fn any_text_ends(text in r"[()&|!=*\\<>~: a-c0-9é]{0,60}", value: Vec<u8>) {
            let _ = LdapFilter::parse(&text);
            let value: Vec<u8> = value.into_iter().take(200).collect();
            let written: String = value.iter().map(|b| format!("\\{b:02x}")).collect();
            prop_assert_eq!(LdapFilter::parse(&format!("(cn={written})")), Ok(Equal("cn".into(), value)));
        }
    }
}
