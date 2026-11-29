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
