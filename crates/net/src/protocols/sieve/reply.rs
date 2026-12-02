//! How our script sends the automatic replies (issue #330): when, to the second, in UTC; how
//! often to one sender; and for which of the account's addresses.

use mailcraft_model::job::Vacation;

use super::sieve_str;

/// Days before a sender is answered again (RFC 5230 `:days`: its default, and SOGo's). It was one,
/// a reply a day to someone writing every day.
pub(super) const DAYS: u32 = 7;

/// The most addresses named.
const MAX_ADDRESSES: usize = 50;

/// The `vacation` action: its interval, the account's `addresses` (mail to any is answered: the
/// server answers only mail naming the address it was delivered to otherwise, so an alias's got
/// none), its subject and its text.
pub(super) fn action(v: &Vacation, addresses: &[String]) -> String {
    let mut named: Vec<String> = Vec::new();
    for a in addresses.iter().map(|a| a.trim().to_ascii_lowercase()) {
        let fits = a.contains('@') && !a.chars().any(|c| c.is_control() || c.is_whitespace());
        if fits && !named.contains(&a) && named.len() < MAX_ADDRESSES {
            named.push(a);
        }
    }
    let addresses =
        if named.is_empty() { String::new() } else { format!(":addresses [{}] ", named.iter().map(|a| sieve_str(a)).collect::<Vec<_>>().join(", ")) };
    let subject = if v.subject.trim().is_empty() { String::new() } else { format!(":subject {} ", sieve_str(v.subject.trim())) };
    format!("vacation :days {DAYS} {addresses}{subject}{};\r\n", sieve_str(&v.text))
}

/// A test that the moment `t` has come (`after`), or hasn't yet: `currentdate` in UTC (RFC 5260,
/// `:zone "+0000"`), its day, then its time on that day (`date` and `time` compare as text).
pub(super) fn moment_test(t: i64, after: bool) -> String {
    let day = sieve_str(&mailcraft_model::dates::day_string(t.div_euclid(86_400)));
    let s = t.rem_euclid(86_400);
    let time = sieve_str(&format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60));
    let (beyond, on) = if after { ("gt", "ge") } else { ("lt", "lt") };
    let now = "currentdate :zone \"+0000\"";
    format!("anyof({now} :value \"{beyond}\" \"date\" {day}, allof({now} \"date\" {day}, {now} :value \"{on}\" \"time\" {time}))")
}

#[cfg(test)]
mod tests {
    use super::super::{KeptRules, script};
    use mailcraft_model::job::Vacation;

    /// Friday 14:00 to Monday 08:30 (UTC): the day after the first, or that day from its time;
    /// the day before the last, or that day before its time.
    #[test]
    fn times_of_day_are_tested_to_the_second_in_utc() {
        let v = Vacation {
            enabled: true,
            text: "Away".into(),
            from: Some("2026-12-04".into()),
            until: Some("2026-12-07".into()),
            starts: Some("2026-12-04T14:00:00Z".into()),
            ends: Some("2026-12-07T08:30:05Z".into()),
            ..Default::default()
        };
        let s = script(&v, &KeptRules::default(), None, &[]);
        assert!(s.contains(r#"require ["vacation", "date", "relational"];"#), "{s}");
        assert!(
            s.contains(
                r#"anyof(currentdate :zone "+0000" :value "gt" "date" "2026-12-04", allof(currentdate :zone "+0000" "date" "2026-12-04", currentdate :zone "+0000" :value "ge" "time" "14:00:00"))"#
            ),
            "{s}"
        );
        assert!(
            s.contains(
                r#"anyof(currentdate :zone "+0000" :value "lt" "date" "2026-12-07", allof(currentdate :zone "+0000" "date" "2026-12-07", currentdate :zone "+0000" :value "lt" "time" "08:30:05"))"#
            ),
            "{s}"
        );
        assert!(!s.contains(r#":value "ge" "date""#), "the days aren't tested as well: {s}");
        // A moment that isn't one is left out, the day tested instead.
        let odd = Vacation { starts: Some("2026-12-04T14:00:00\" ; discard".into()), ..v };
        let s = script(&odd, &KeptRules::default(), None, &[]);
        assert!(s.contains(r#"currentdate :value "ge" "date" "2026-12-04""#) && !s.contains("discard;"), "{s}");
    }

    /// A sender answered once a week, not every day; mail to any of the account's addresses
    /// answered (each once, junk left out); a list's, bulk mail and mail sent automatically never.
    #[test]
    fn replies_go_weekly_to_every_address_and_never_to_lists() {
        let v = Vacation { enabled: true, subject: "Away".into(), text: "Back on Monday".into(), ..Default::default() };
        let addresses = ["ann@mc31.test".to_string(), " Alias@MC31.test ".into(), "ann@mc31.test".into(), "not an address".into(), String::new()];
        let s = script(&v, &KeptRules::default(), None, &addresses);
        assert!(s.contains(r#"vacation :days 7 :addresses ["ann@mc31.test", "alias@mc31.test"] :subject "Away" "Back on Monday";"#), "{s}");
        assert!(s.contains(r#"if allof(not anyof(exists "list-id", exists "list-unsubscribe""#), "{s}");
        let none = script(&v, &KeptRules::default(), None, &[]);
        assert!(none.contains(r#"vacation :days 7 :subject "Away""#), "{none}");
        // An address can't break out of its string.
        let evil = script(&v, &KeptRules::default(), None, &["a\"@x;discard".to_string()]);
        assert!(evil.contains(r#":addresses ["a\"@x;discard"]"#), "{evil}");
    }

    /// Another program's filters, which ours include, turn a reply of their own on (a webmail
    /// editing its script without making it the one that runs): said, as the server would send
    /// neither (Pigeonhole stops the script). Turned off there, nothing's said.
    #[test]
    fn another_programs_reply_beside_ours_is_said() {
        use super::super::tests::{Fake, connect, serve};
        let (port, st) = serve(Fake {
            scripts: vec![("roundcube".into(), "require \"fileinto\";\r\n".into())],
            active: Some("roundcube".into()),
            sieve: "fileinto vacation include",
            log: Vec::new(),
        });
        let mut c = connect(port);
        let away = Vacation { enabled: true, text: "Away".into(), ..Default::default() };
        c.set_vacation(&away).unwrap();
        assert_eq!(c.vacation().unwrap(), away, "nothing to say yet");
        {
            let mut f = st.lock().unwrap();
            let theirs = f.scripts.iter_mut().find(|(n, _)| n == "roundcube").unwrap();
            theirs.1 = "require [\"vacation\"];\r\nvacation :days 3 \"Out of the office\";\r\n".into();
        }
        let v = c.vacation().unwrap();
        assert_eq!((v.enabled, v.text.as_str(), v.also.as_deref(), v.sent_by.as_deref()), (true, "Away", Some("roundcube"), None));
        c.logout();
    }
}
