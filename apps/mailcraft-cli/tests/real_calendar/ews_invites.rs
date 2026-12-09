//! A meeting invitation arriving on an Exchange account (issue #364), against grommunio in Docker
//! (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//! MAILCRAFT_REAL_EWS_PEOPLE="bob@gro.test" \
//!   cargo test -p mailcraft-cli --test real_calendar real_ews_invitation -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The first of `MAILCRAFT_REAL_EWS_PEOPLE` organizes, signing in with the same password (the
//! setup script, `setup/grommunio.sh`, gives every user one). grommunio, as Exchange, puts the
//! invitation it delivers in the guest's calendar itself.

use mailcraft_net::ews::esc;
use serde_json::json;

use super::servers::{App, now};

/// The server, the guest's address and password, and the organizer's address.
fn given() -> Option<(String, String, String, String)> {
    let (Ok(v), Ok(people)) = (std::env::var("MAILCRAFT_REAL_EWS"), std::env::var("MAILCRAFT_REAL_EWS_PEOPLE")) else {
        eprintln!("MAILCRAFT_REAL_EWS or MAILCRAFT_REAL_EWS_PEOPLE isn't set: skipped");
        return None;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    let organizer = people.split_whitespace().next().expect("MAILCRAFT_REAL_EWS_PEOPLE: the organizer").to_string();
    Some((url.to_string(), user.to_string(), password.to_string(), organizer))
}

/// How many copies of the meeting `summary` the account's calendars have.
fn copies(app: &App, id: &str, summary: &str) -> usize {
    app.s.pim.get(id).map_or(0, |p| p.events.iter().filter(|e| e.event.summary == summary && e.event.recurrence_id.is_none()).count())
}

/// Issue #364: the invitation arrives in the guest's Inbox while the server has put the meeting
/// in the guest's calendar already. The calendar has it once, here and on the server: MailCraft
/// made a copy of its own beside it as the invitation arrived, and wrote it to the server.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_invitation_is_in_the_calendar_once() {
    let Some((url, user, password, organizer)) = given() else { return };
    let summary = format!("Grade review {}", std::process::id());
    // The guest, its Inbox read once, so that the invitation is seen arriving.
    let mut guest = App::open("ews-invite-guest", &password);
    let gid = guest.add(json!({"email": user, "username": user, "password": password, "ews": url}));
    guest.sync_dav(&gid);
    guest.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: gid.clone(), folder: "INBOX".into() });
    guest.settle(5);

    // The organizer's meeting, the guest invited, as Outlook makes it: the server sends the
    // invitation, and puts it in the guest's calendar as it delivers it.
    let org = mailcraft_net::ews::Client::connect(&url, &organizer, &password, &organizer).unwrap();
    let day = 86_400;
    let start = (now() / day + 10) * day + 13 * 3600;
    let at = |t: i64| {
        let (y, m, d) = mailcraft_engine::model::dates::civil_from_days(t / day);
        format!("{y:04}-{m:02}-{d:02}T{:02}:00:00Z", t % day / 3600)
    };
    let made = org
        .call(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToAllAndSaveCopy\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>{}</t:Subject><t:Start>{}</t:Start><t:End>{}</t:End>\
             <t:RequiredAttendees><t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee></t:RequiredAttendees>\
             <t:StartTimeZone Id=\"W. Europe Standard Time\"/><t:EndTimeZone Id=\"W. Europe Standard Time\"/>\
             </t:CalendarItem></m:Items></m:CreateItem>",
            esc(&summary),
            at(start),
            at(start + 3600),
            esc(&user)
        ))
        .unwrap();
    let made_id = made.find("ItemId").and_then(|i| i.attr("Id")).map(str::to_string).expect("the meeting made");

    // The invitation arrives; the calendar is read as it would be, twice, so that anything
    // written to the server meanwhile is read back.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !guest.s.folder_state(&gid, "INBOX").messages.iter().any(|m| m.subject.contains(&summary)) {
        assert!(std::time::Instant::now() < end, "the invitation didn't come");
        guest.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: gid.clone(), folder: "INBOX".into() });
        guest.settle(2);
    }
    guest.settle(3);
    guest.sync_dav(&gid);
    guest.settle(3);
    guest.sync_dav(&gid);
    let n = copies(&guest, &gid, &summary);
    eprintln!("{summary}: {n} in the guest's calendar");
    assert_eq!(n, 1, "the meeting once, the server's");
    assert!(guest.s.pim[&gid].events.iter().any(|e| e.event.summary == summary && !e.href.is_empty() && !e.dirty), "the server's copy");

    // Answered from the invitation: on the server's copy, which stays the one.
    let key = guest.s.folder_state(&gid, "INBOX").messages.iter().find(|m| m.subject.contains(&summary)).map(|m| m.key.clone()).unwrap();
    guest.s.run("folder.open", &json!({"account": gid, "folder": "INBOX"})).unwrap();
    guest.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    guest.pump(60, "the invitation read", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
    guest.s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    // Issue #385, 0.46: out of the Inbox as soon as the server has the answer, before the pass
    // that gave it reads the calendars (it waited for all of it).
    let mut read = false;
    let inbox = |s: &mut mailcraft_engine::Session| s.folder_state(&gid, "INBOX").messages.iter().any(|m| m.subject.contains(&summary));
    guest.pump(120, "the invitation out of the Inbox", |s, e| {
        read |= matches!(e, mailcraft_engine::model::Event::DavSynced { sync, .. } if !sync.sent_only);
        !inbox(s)
    });
    assert!(!read, "out of the Inbox before the calendars were read");
    guest.sync_dav(&gid);
    guest.settle(3);
    guest.sync_dav(&gid);
    assert_eq!(copies(&guest, &gid, &summary), 1, "still once, answered");
    // Issue #385: the invitation answered goes to Deleted Items, as the setting says (it's
    // Outlook's way, a new install's): it stayed in the Inbox.
    let errors: Vec<String> = guest.s.notices.iter().filter(|n| n.error).map(|n| n.text.clone()).collect();
    let inbox = guest.s.folder_state(&gid, "INBOX").messages.iter().any(|m| m.subject.contains(&summary));
    assert!(!inbox, "the invitation left the Inbox (notices: {errors:?})");
    let trash = guest.s.account(&gid).and_then(|a| a.folder(mailcraft_engine::model::FolderRole::Trash)).map(|f| f.path.clone()).unwrap();
    assert!(guest.s.folder_state(&gid, &trash).messages.iter().any(|m| m.subject.contains(&summary)), "in {trash}");

    let _ = org.call(&format!(
        "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
        esc(&made_id)
    ));
}
