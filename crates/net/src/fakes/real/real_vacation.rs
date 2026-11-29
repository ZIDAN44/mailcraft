//! Issue #330: automatic replies as real servers keep them (in Docker; never a real account),
//! run by hand, one server at a time:
//!
//! ```text
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//!   cargo test -p mailcraft-net real_vacation_ews -- --ignored --nocapture
//! ```
//!
//! EWS: grommunio (`setup/grommunio.sh`). Replies are set first as Outlook sets them (from a day
//! and a time, formatted), then saved from MailCraft.

use mailcraft_model::job::Vacation;

/// What Outlook writes: Friday 14:00 to Monday 08:30, formatted, a link in it.
const OUTLOOK_HTML: &str = "<html><body><p><b>Away</b> until <a href=\"https://example.org/back\">Monday</a></p><p>Ann</p></body></html>";

fn ews() -> Option<(String, String, String)> {
    let v = std::env::var("MAILCRAFT_REAL_EWS").ok()?;
    let mut parts = v.split_whitespace().map(str::to_string);
    Some((parts.next()?, parts.next()?, parts.next()?))
}

/// The replies' settings as the server answers for them: state, start, end and the two messages.
fn ews_oof(c: &crate::ews::Client, user: &str) -> (String, String, String, String, String) {
    let doc =
        c.call(&format!("<m:GetUserOofSettingsRequest><t:Mailbox><t:Address>{user}</t:Address></t:Mailbox></m:GetUserOofSettingsRequest>")).unwrap();
    let s = doc.find("OofSettings").unwrap();
    let text = |n: &str| s.find(n).map(|e| e.text.clone()).unwrap_or_default();
    let message = |n: &str| s.find(n).and_then(|r| r.child("Message")).map(|m| m.text.clone()).unwrap_or_default();
    (text("OofState"), text("StartTime"), text("EndTime"), message("InternalReply"), message("ExternalReply"))
}

#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_vacation_ews_keeps_times_and_formatting() {
    let Some((url, user, password)) = ews() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = crate::ews::Client::connect(&url, &user, &password, &user).unwrap();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    c.call(&format!(
        "<m:SetUserOofSettingsRequest><t:Mailbox><t:Address>{user}</t:Address></t:Mailbox><t:UserOofSettings>\
         <t:OofState>Scheduled</t:OofState><t:ExternalAudience>All</t:ExternalAudience>\
         <t:Duration><t:StartTime>2026-12-04T14:00:00Z</t:StartTime><t:EndTime>2026-12-07T08:30:00Z</t:EndTime></t:Duration>\
         <t:InternalReply><t:Message>{0}</t:Message></t:InternalReply><t:ExternalReply><t:Message>{0}</t:Message></t:ExternalReply>\
         </t:UserOofSettings></m:SetUserOofSettingsRequest>",
        esc(OUTLOOK_HTML)
    ))
    .unwrap();
    let read = c.vacation().unwrap();
    eprintln!("read: {read:?}");
    assert_eq!((read.starts.as_deref(), read.ends.as_deref()), (Some("2026-12-04T14:00:00Z"), Some("2026-12-07T08:30:00Z")));
    assert!(read.formatted, "{read:?}");
    // Off, then on again, as the dialog saves them: times and formatting as Outlook left them.
    c.set_vacation(&Vacation { enabled: false, ..read.clone() }).unwrap();
    assert_eq!(ews_oof(&c, &user).0, "Disabled");
    c.set_vacation(&read).unwrap();
    let (state, start, end, inside, outside) = ews_oof(&c, &user);
    eprintln!("saved: {state} {start} {end}\n{inside}\n{outside}");
    assert_eq!(state, "Scheduled");
    assert_eq!((crate::jmap::utc_date(&start), crate::jmap::utc_date(&end)), (Some(1_796_392_800), Some(1_796_632_200)));
    assert_eq!((inside.as_str(), outside.as_str()), (OUTLOOK_HTML, OUTLOOK_HTML), "the formatting kept");
    // The words changed: written as the text, the times still kept.
    c.set_vacation(&Vacation { text: "Back on Tuesday".into(), ..read }).unwrap();
    let (_, start, _, inside, _) = ews_oof(&c, &user);
    assert_eq!((crate::jmap::utc_date(&start), inside.as_str()), (Some(1_796_392_800), "Back on Tuesday"));
    c.set_vacation(&Vacation::default()).unwrap();
}

/// Sieve: the script MailCraft writes for replies with times of day, every address of the account
/// and never to lists, which the server compiles (a script it can't is refused), read back as
/// written.
///
/// ```text
/// MAILCRAFT_REAL_SIEVE_VACATION="127.0.0.1:34190 ann@dv.test pw [alias]" \
///   cargo test -p mailcraft-net real_vacation_sieve -- --ignored --nocapture
/// ```
///
/// The ManageSieve server (plain text: Dovecot's `setup/dovecot.sh`, Mailcow, or Stalwart with
/// plain-text sign-in allowed), a user (an address) and password, and an address of theirs
/// besides.
#[test]
#[ignore = "needs a real ManageSieve server in MAILCRAFT_REAL_SIEVE_VACATION"]
fn real_vacation_sieve_scripts_are_compiled() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_SIEVE_VACATION") else {
        eprintln!("MAILCRAFT_REAL_SIEVE_VACATION not set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let (addr, user, password, alias) = match p.as_slice() {
        [a, u, pw] => (*a, *u, *pw, "alias@studio.example"),
        [a, u, pw, alias] => (*a, *u, *pw, *alias),
        _ => panic!("MAILCRAFT_REAL_SIEVE_VACATION: host:port user password [alias]"),
    };
    let server = super::real_servers::at(addr);
    let mut c = crate::sieve::Client::connect_trusting(&server, server.port, crate::stream::Trusted { certificates: &[], authorities: &[] }).unwrap();
    c.login(user, password).unwrap();
    c.addresses = vec![user.to_string(), alias.to_string()];
    let away = Vacation {
        enabled: true,
        subject: "Away".into(),
        text: "Back on Monday".into(),
        from: Some("2026-12-04".into()),
        until: Some("2026-12-07".into()),
        starts: Some("2026-12-04T14:00:00Z".into()),
        ends: Some("2026-12-07T08:30:00Z".into()),
        ..Default::default()
    };
    c.set_vacation(&away).unwrap();
    let ours = c.get(crate::sieve::SCRIPT).unwrap();
    eprintln!("{ours}");
    assert!(ours.contains(r#"currentdate :zone "+0000" :value "ge" "time" "14:00:00""#), "{ours}");
    assert!(ours.contains(&format!("vacation :days 7 :addresses [\"{user}\", \"{alias}\"]")), "{ours}");
    assert!(ours.contains("not anyof(exists \"list-id\""), "{ours}");
    assert_eq!(c.vacation().unwrap(), away);
    c.set_vacation(&Vacation { enabled: false, ..away.clone() }).unwrap();
    // Another program's filters, run first: its reply turned on there after MailCraft's is said.
    c.put("theirs330", "require [\"fileinto\"];\r\n").unwrap();
    c.activate("theirs330").unwrap();
    let plain = Vacation { starts: None, ends: None, from: None, until: None, ..away };
    c.set_vacation(&plain).unwrap();
    c.put("theirs330", "require [\"vacation\"];\r\nvacation :days 3 \"Out of the office\";\r\n").unwrap();
    let both = c.vacation().unwrap();
    eprintln!("{both:?}");
    assert_eq!((both.enabled, both.also.as_deref()), (true, Some("theirs330")));
    c.set_vacation(&Vacation { enabled: false, ..plain }).unwrap();
    // Theirs, which runs again now, sends nothing, and none runs.
    c.put("theirs330", "require [\"fileinto\"];\r\n").unwrap();
    c.activate("").unwrap();
    c.logout();
}
