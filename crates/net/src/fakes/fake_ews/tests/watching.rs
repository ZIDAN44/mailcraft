//! Issue #145: an Exchange account's look for new mail between full syncs reads every folder the
//! server says changed, not the Inbox alone (mail an Inbox rule files elsewhere came only with
//! the next full sync, a quarter of an hour on); and its calendars and contacts, read a step at a
//! time, don't hold that look or Send / Receive up for the minutes they take.

use mailcraft_model::pim::{PIM_DOC, Pim};

use super::*;

/// How often these tests' accounts look for new mail (their full sync stays a quarter of an hour
/// away: what comes, the looks bring).
const LOOK: Duration = Duration::from_millis(150);

struct Mailbox {
    pool: crate::worker::Pool,
    data: Arc<Mutex<Data>>,
    store: Store,
    projects: String,
    _server: Server,
}

/// A mailbox with an Inbox, a Projects folder and an Archive, as `tweak` leaves it, its account
/// (`id`) online, its first full sync and calendars done. `shared`: calendars of others it opens.
fn mailbox(id: &str, shared: &[&str], tweak: impl FnOnce(&mut Data)) -> Mailbox {
    crate::worker::POLL_FOR.lock().unwrap().push((id.into(), LOOK));
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let projects = d.folder("Projects", None, None, "IPF.Note");
    d.folder("Archive", None, None, "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    tweak(&mut d);
    let server = serve(d);
    let data = server.data.clone();
    let store = Store::open(crate::data_files::scratch::scratch(&format!("ews-watch-{id}"))).unwrap();
    // Its calendars read before: read after the mail, as at every full sync but the first.
    let pim = Pim { dav_checked: Some(crate::worker::now()), shared: shared.iter().map(|s| s.to_string()).collect(), ..Default::default() };
    store.save_account_doc(id, PIM_DOC, &pim).unwrap();
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account(id, &server.url), password: Some(Secret(PASSWORD.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    Mailbox { pool, data, store, projects, _server: server }
}

fn mail(subject: &str) -> Vec<u8> {
    let id = subject.replace(' ', "-");
    format!("From: ana@contoso.example\r\nTo: riley@contoso.example\r\nSubject: {subject}\r\nMessage-ID: <{id}@contoso.example>\r\n\r\nHi\r\n")
        .into_bytes()
}

fn subjects(store: &Store, account: &str, folder: &str) -> Vec<String> {
    store.load_folder(account, folder).map(|f| f.messages.iter().map(|m| m.subject.clone()).collect()).unwrap_or_default()
}

/// The folder listings asked for: one at the start of each full sync.
fn listings(data: &Arc<Mutex<Data>>) -> usize {
    data.lock().unwrap().calls.iter().filter(|c| *c == "FindFolder").count()
}

#[test]
fn mail_a_rule_filed_comes_with_the_next_look() {
    let m = mailbox("watch-rule", &[], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let full_syncs = listings(&m.data);
    // An Inbox rule moved it into Projects as it came.
    m.data.lock().unwrap().deliver(&m.projects, &mail("Filed by a rule"), false, "2026-11-18T08:30:00Z");
    until(&m.pool, "Projects read again", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Projects"));
    eventually("the message in Projects", || subjects(&m.store, "watch-rule", "Projects").contains(&"Filed by a rule".to_string()));
    // By a look, not a full sync.
    assert_eq!(listings(&m.data), full_syncs);
    assert!(m.data.lock().unwrap().get_events_asked > 0);
}

/// Issue #388: an appointment made elsewhere (in OWA) comes with the next look, as mail does: the
/// subscription said the calendar changed, and it was read only with the next full sync, ten
/// minutes and more on.
#[test]
fn an_appointment_made_elsewhere_comes_with_the_next_look() {
    let m = mailbox("watch-calendar", &[], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    eventually("subscribed", || !m.data.lock().unwrap().subscriptions.is_empty());
    let full_syncs = listings(&m.data);
    {
        let mut d = m.data.lock().unwrap();
        let cal = d.by_name("Calendar").unwrap().id.clone();
        let item =
            parse("<t:CalendarItem><t:Subject>Made in OWA</t:Subject><t:Start>2026-12-04T09:00:00Z</t:Start><t:UID>owa-1</t:UID></t:CalendarItem>");
        d.pim.push(PimItem::new("OWA1", cal, item.kids[0].clone()));
    }
    let made = |e: &Event| matches!(e, Event::DavSynced { sync, .. } if sync.events.iter().any(|x| x.event.summary == "Made in OWA"));
    until(&m.pool, "the appointment read", made);
    assert_eq!(listings(&m.data), full_syncs, "by a look, not a full sync");
    // Read once: a pass that changes nothing there isn't news for the next look.
    std::thread::sleep(LOOK * 8);
    let after: Vec<Event> = std::iter::from_fn(|| m.pool.wait(Duration::ZERO)).collect();
    assert!(!after.iter().any(|e| matches!(e, Event::DavSynced { .. })), "{after:?}");
}

/// Issue #388, still in 0.46: an appointment made in OWA the server said nothing of (no notice for
/// a quarter of an hour) came with the next full sync. Each look at the Inbox asks what changed
/// last in the calendar.
#[test]
fn an_appointment_the_server_says_nothing_of_comes_with_a_look() {
    let m = mailbox("watch-unsaid", &[], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let full_syncs = listings(&m.data);
    {
        let mut d = m.data.lock().unwrap();
        let cal = d.by_name("Calendar").unwrap().id.clone();
        let item =
            parse("<t:CalendarItem><t:Subject>Made in OWA</t:Subject><t:Start>2026-12-04T09:00:00Z</t:Start><t:UID>owa-4</t:UID></t:CalendarItem>");
        d.pim.push(PimItem::new("OWA4", cal, item.kids[0].clone()));
        d.unnoticed();
    }
    let made = |e: &Event| matches!(e, Event::DavSynced { sync, .. } if sync.events.iter().any(|x| x.event.summary == "Made in OWA"));
    until(&m.pool, "the appointment read", made);
    assert_eq!(listings(&m.data), full_syncs, "by a look, not a full sync");
    std::thread::sleep(LOOK * 8);
    let after: Vec<Event> = std::iter::from_fn(|| m.pool.wait(Duration::ZERO)).collect();
    assert!(!after.iter().any(|e| matches!(e, Event::DavSynced { .. })), "read once: {after:?}");
}

/// A contact changed elsewhere as the subscription was lost is read once it's made again: the new
/// one tells only what changes after it.
#[test]
fn what_changed_as_the_subscription_was_lost_is_read() {
    let m = mailbox("watch-lost", &[], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    eventually("subscribed", || !m.data.lock().unwrap().subscriptions.is_empty());
    // Lost after it answered once: one lost before then is made again and reads nothing (on a
    // slow machine it went before its first look, and the contact never came).
    let asked = m.data.lock().unwrap().get_events_asked;
    eventually("a look answered", || m.data.lock().unwrap().get_events_asked > asked);
    {
        let mut d = m.data.lock().unwrap();
        let contacts = d.by_name("Contacts").unwrap().id.clone();
        d.pim.push(PimItem::new("C9", contacts, parse("<t:Contact><t:DisplayName>Max Stone</t:DisplayName></t:Contact>").kids[0].clone()));
        d.drop_subscriptions();
    }
    let met = |e: &Event| matches!(e, Event::DavSynced { sync, .. } if sync.cards.iter().any(|k| k.card.display() == "Max Stone"));
    until(&m.pool, "the contact read", met);
}

/// Mail marked read or unread in another program, in a folder a rule files into, changes here
/// with the next look too (the reporter's: it waited for the full sync, as new mail did).
#[test]
fn a_mark_made_elsewhere_comes_with_the_next_look() {
    let m = mailbox("watch-mark", &[], |d| {
        let projects = d.by_name("Projects").unwrap().id.clone();
        d.deliver(&projects, &mail("Read elsewhere"), false, "2026-11-18T08:00:00Z");
    });
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let seen = |store: &Store| -> Option<bool> {
        let f = store.load_folder("watch-mark", "Projects").ok()?;
        f.messages.iter().find(|s| s.subject == "Read elsewhere").map(|s| s.flags.seen)
    };
    assert_eq!(seen(&m.store), Some(false));
    let full_syncs = listings(&m.data);
    // Read in another program.
    m.data.lock().unwrap().items.iter_mut().filter(|i| i.folder == m.projects).for_each(|i| i.read = true);
    eventually("read here too", || seen(&m.store) == Some(true));
    assert_eq!(listings(&m.data), full_syncs, "by a look, not a full sync");
}

/// A subscription gone (it lapsed while the computer slept, the server restarted) is made again,
/// and what comes after it is told as before.
#[test]
fn a_subscription_gone_is_made_again() {
    let m = mailbox("watch-lapse", &[], |_| {});
    eventually("subscribed", || m.data.lock().unwrap().subscriptions.len() == 1);
    m.data.lock().unwrap().drop_subscriptions();
    eventually("subscribed again", || m.data.lock().unwrap().subscriptions.len() == 1);
    m.data.lock().unwrap().deliver(&m.projects, &mail("After the restart"), false, "2026-11-18T08:40:00Z");
    eventually("the message in Projects", || subjects(&m.store, "watch-lapse", "Projects").contains(&"After the restart".to_string()));
}

/// A server that won't subscribe to every folder at once (Exchange 2010 before its first service
/// pack) is subscribed to each by its id; one that tells its events a few at a time is asked for
/// the rest at once.
#[test]
fn a_server_that_says_less_at_a_time_is_followed() {
    let m = mailbox("watch-each", &[], |d| {
        d.subscribe_all_refused = true;
        d.events_per_answer = Some(1);
    });
    eventually("subscribed", || m.data.lock().unwrap().subscriptions.len() == 1);
    assert!(!m.data.lock().unwrap().subscriptions[0].folders.is_empty(), "to the folders by their ids");
    {
        let mut d = m.data.lock().unwrap();
        let (inbox, archive) = (d.by_name("Inbox").unwrap().id.clone(), d.by_name("Archive").unwrap().id.clone());
        let projects = m.projects.clone();
        d.deliver(&inbox, &mail("One"), false, "2026-11-18T08:50:00Z");
        d.deliver(&projects, &mail("Two"), false, "2026-11-18T08:50:00Z");
        d.deliver(&archive, &mail("Three"), false, "2026-11-18T08:50:00Z");
    }
    eventually("all three read", || {
        subjects(&m.store, "watch-each", "INBOX").contains(&"One".to_string())
            && subjects(&m.store, "watch-each", "Projects").contains(&"Two".to_string())
            && subjects(&m.store, "watch-each", "Archive").contains(&"Three".to_string())
    });
}

/// Calendars that take a while to read (two of colleagues', slow): new mail is looked at between
/// them, not after them all.
#[test]
fn new_mail_doesnt_wait_for_the_calendars() {
    let mut m = mailbox("watch-pim", &["ana@contoso.example", "ben@contoso.example"], |d| d.pim_slow = Some(Duration::from_millis(400)));
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    // The next full sync's calendars: begun at once by Send / Receive, mail coming meanwhile.
    m.pool.submit(Job::SyncAll { account: "watch-pim".into() });
    until(&m.pool, "online again", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let inbox = m.data.lock().unwrap().by_name("Inbox").unwrap().id.clone();
    m.data.lock().unwrap().deliver(&inbox, &mail("While the calendars are read"), false, "2026-11-18T09:00:00Z");
    let seen = until(&m.pool, "the calendars read again", |e| matches!(e, Event::DavSynced { .. }));
    assert!(
        subjects(&m.store, "watch-pim", "INBOX").contains(&"While the calendars are read".to_string()),
        "read before the calendars were done: {seen:?}"
    );
}

/// Issue #145, still four minutes in 0.42: the look's two minutes count from when the Inbox was
/// last read. Each thing asked meanwhile (a message opened, a colleague's times) started them
/// over, and an account in use looked only at its full sync.
#[test]
fn whats_asked_meanwhile_doesnt_put_the_look_off() {
    let mut m = mailbox("watch-busy", &[], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let inbox = m.data.lock().unwrap().by_name("Inbox").unwrap().id.clone();
    m.data.lock().unwrap().deliver(&inbox, &mail("While busy"), false, "2026-11-28T15:00:00Z");
    let (from, to) = (1_795_000_000, 1_795_086_400);
    let mut read = false;
    // Asked five times in a look's time, for twenty looks' time.
    for _ in 0..100 {
        m.pool.submit(Job::FreeBusy { account: "watch-busy".into(), people: vec!["ben@contoso.example".into()], from, to });
        std::thread::sleep(LOOK / 5);
        while m.pool.wait(Duration::ZERO).is_some() {}
        read = subjects(&m.store, "watch-busy", "INBOX").contains(&"While busy".to_string());
        if read {
            break;
        }
    }
    assert!(read, "the Inbox looked at while things were asked");
}

/// Issue #145: an Exchange account told which folders change asks what did four times between two
/// looks at its Inbox (every 30 seconds), and reads what the server names then, not the Inbox too.
#[test]
fn whats_changed_is_asked_between_looks_at_the_inbox() {
    // Its own times: the Inbox every four seconds, what changed asked every second.
    crate::worker::POLL_FOR.lock().unwrap().push(("watch-ask".into(), Duration::from_secs(4)));
    let m = mailbox("watch-ask", &[], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    m.data.lock().unwrap().deliver(&m.projects, &mail("Asked"), false, "2026-11-28T15:20:00Z");
    let seen = until(&m.pool, "Projects read", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Projects"));
    let inbox_read = seen.iter().any(|e| matches!(e, Event::Status { status: SyncStatus::Syncing { folder, .. }, .. } if folder == "INBOX"));
    assert!(!inbox_read, "read when asked, not with the Inbox's look: {seen:?}");
}

/// Issue #145: a full sync that takes a while (47 folders, a minute and more) looks at new mail
/// between its folders when the look is due; and the look after it counts from when it read the
/// Inbox, its first folder, not from its end (with the calendars after it, four minutes).
#[test]
fn a_long_full_sync_doesnt_hold_the_look_up() {
    let mut m = mailbox("watch-long", &[], |d| {
        for n in 0..8 {
            d.folder(&format!("Old {n}"), None, None, "IPF.Note");
        }
    });
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    m.data.lock().unwrap().mail_slow = Some(LOOK * 2);
    m.pool.submit(Job::SyncAll { account: "watch-long".into() });
    // The Inbox read, the rest of the folders to go: mail comes.
    until(&m.pool, "a folder past the Inbox", |e| matches!(e, Event::Status { status: SyncStatus::Syncing { folder, .. }, .. } if folder != "INBOX"));
    let inbox = m.data.lock().unwrap().by_name("Inbox").unwrap().id.clone();
    m.data.lock().unwrap().deliver(&inbox, &mail("During the full sync"), false, "2026-11-28T15:10:00Z");
    let done = |e: &Event| matches!(e, Event::Transfer { transfer, .. } if transfer.kind == mailcraft_model::job::TransferKind::Receiving && !transfer.state.is_open());
    until(&m.pool, "the full sync done", done);
    assert!(subjects(&m.store, "watch-long", "INBOX").contains(&"During the full sync".to_string()), "read before the full sync ended");
}

/// Send / Receive while the calendars are read: the mail read then (the status saying so), the
/// calendars going on after, not read all over again.
#[test]
fn send_receive_doesnt_wait_for_the_calendars() {
    let mut m = mailbox("watch-f9", &["ana@contoso.example", "ben@contoso.example", "cleo@contoso.example"], |d| {
        d.pim_slow = Some(Duration::from_millis(400));
    });
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    m.pool.submit(Job::SyncAll { account: "watch-f9".into() });
    until(&m.pool, "online again", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // The calendars are being read: Send / Receive now.
    m.data.lock().unwrap().deliver(&m.projects, &mail("Pressed F9"), false, "2026-11-18T09:10:00Z");
    m.pool.submit(Job::SyncAll { account: "watch-f9".into() });
    let seen = until(&m.pool, "the calendars read again", |e| matches!(e, Event::DavSynced { .. }));
    // Every folder read (said as it went, then done) before the calendars were.
    let syncing = seen.iter().position(|e| matches!(e, Event::Status { status: SyncStatus::Syncing { .. }, .. }));
    let online = seen.iter().position(|e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    assert!(syncing.is_some() && online.is_some() && syncing < online, "the mail's full sync, while the calendars were read: {seen:?}");
    assert!(subjects(&m.store, "watch-f9", "Projects").contains(&"Pressed F9".to_string()));
    // The calendars not read all over again after (a pass takes two seconds here).
    std::thread::sleep(Duration::from_secs(3));
    let after: Vec<Event> = std::iter::from_fn(|| m.pool.wait(Duration::ZERO)).collect();
    assert!(!after.iter().any(|e| matches!(e, Event::DavSynced { .. })), "{after:?}");
}

/// What a broken or hostile answer to `GetEvents` holds is taken as far as it makes sense.
#[test]
fn a_broken_events_answer_is_read_safely() {
    let ok = "<ResponseMessages><x ResponseClass=\"Success\"><ResponseCode>NoError</ResponseCode>";
    let events =
        |inner: &str| crate::ews::watch_events(&parse(&format!("<Body>{ok}<Notification>{inner}</Notification></x></ResponseMessages></Body>")));
    // Gromox's answer (its response message named `x`, no watermarks).
    let got = events(
        "<MoreEvents>false</MoreEvents><CreatedEvent><ItemId Id=\"I1\"/><ParentFolderId Id=\"F1\"/></CreatedEvent>\
         <ModifiedEvent><FolderId Id=\"F1\"/><ParentFolderId Id=\"ROOT\"/></ModifiedEvent>\
         <MovedEvent><ItemId Id=\"I2\"/><ParentFolderId Id=\"F2\"/><OldParentFolderId Id=\"F1\"/></MovedEvent>",
    )
    .unwrap();
    assert_eq!(got, crate::ews::WatchEvents { folders: vec!["F1".into(), "F2".into()], more: false, watermark: None });
    // An empty id, a huge one, and more than are kept.
    let many: String = (0..2000).map(|n| format!("<CreatedEvent><ParentFolderId Id=\"F{n}\"/></CreatedEvent>")).collect();
    let got = events(&format!("<MoreEvents>true</MoreEvents><CreatedEvent><ParentFolderId Id=\"\"/></CreatedEvent>{many}")).unwrap();
    assert_eq!((got.folders.len(), got.more), (crate::ews::WATCH_CHANGED_MAX, true));
    assert!(events(&format!("<CreatedEvent><ParentFolderId Id=\"{}\"/></CreatedEvent>", "x".repeat(5000))).unwrap().folders.is_empty());
    // Refused: the subscription gone.
    let gone = parse(
        "<Body><ResponseMessages><x ResponseClass=\"Error\"><ResponseCode>ErrorSubscriptionNotFound</ResponseCode></x></ResponseMessages></Body>",
    );
    assert!(crate::ews::watch_events(&gone).is_err());
    assert!(crate::ews::watch_events(&parse("")).is_err());
}

/// Issue #208: people opened while a long calendar pass is under way (a calendar group made) have
/// their calendars read between its steps, and their free/busy times asked then too: they came
/// after the pass, minutes later on a big mailbox. The pass goes on after, and its own result
/// isn't theirs alone.
#[test]
fn people_just_opened_dont_wait_for_the_calendars() {
    let mut m = mailbox("watch-people", &["ana@contoso.example", "ben@contoso.example", "cleo@contoso.example"], |d| {
        d.pim_slow = Some(Duration::from_millis(400));
        let item = parse(
            "<t:CalendarItem><t:Subject>Dana's review</t:Subject><t:Start>2026-11-20T09:00:00Z</t:Start><t:UID>dana-1</t:UID></t:CalendarItem>",
        );
        d.pim.push(PimItem::new("D1", "mailbox:dana@contoso.example", item.kids[0].clone()));
    });
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    m.pool.submit(Job::SyncAll { account: "watch-people".into() });
    until(&m.pool, "online again", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // The calendars are being read: Dana opened, as the engine opens her (kept, then asked for).
    let mut pim: Pim = m.store.load_account_doc("watch-people", PIM_DOC).unwrap();
    pim.shared.push("dana@contoso.example".into());
    m.store.save_account_doc("watch-people", PIM_DOC, &pim).unwrap();
    m.pool.submit(Job::ReadShared { account: "watch-people".into(), people: vec!["dana@contoso.example".into()] });
    let (from, to) = (1_795_000_000, 1_795_086_400);
    m.pool.submit(Job::FreeBusy { account: "watch-people".into(), people: vec!["ben@contoso.example".into()], from, to });
    let seen = until(&m.pool, "the whole pass", |e| matches!(e, Event::DavSynced { sync, .. } if !sync.people_only));
    let hers = seen.iter().position(|e| matches!(e, Event::DavSynced { sync, .. } if sync.people_only));
    let times = seen.iter().position(|e| matches!(e, Event::FreeBusy { .. }));
    assert!(hers.is_some() && times.is_some(), "both before the pass ended: {seen:?}");
    let Some(Event::DavSynced { sync, .. }) = hers.and_then(|i| seen.get(i)) else { panic!("{seen:?}") };
    let dana = mailcraft_model::pim::shared_calendar_id("dana@contoso.example");
    assert_eq!(sync.calendars.as_ref().map(|c| c.iter().map(|c| c.id.clone()).collect::<Vec<_>>()), Some(vec![dana.clone()]), "hers alone");
    assert_eq!(sync.synced_calendars, [dana]);
    assert_eq!(sync.events.iter().map(|e| e.event.summary.as_str()).collect::<Vec<_>>(), ["Dana's review"]);
}

/// Issue #208, still slow in 0.42: a pass asked for by a change made here (an event edited, a
/// reminder dismissed, Update Folder in the calendar) serves what's asked between its steps too.
/// It read every calendar with nothing else done, and a group made meanwhile waited for all of it,
/// a hundred seconds on the reporter's mailbox.
#[test]
fn people_just_opened_dont_wait_for_a_pass_asked_for_here() {
    let mut m = mailbox("watch-asked-pass", &["ana@contoso.example", "ben@contoso.example", "cleo@contoso.example"], |d| {
        d.pim_slow = Some(Duration::from_millis(400));
    });
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    m.pool.submit(Job::SyncDav { account: "watch-asked-pass".into() });
    let mut pim: Pim = m.store.load_account_doc("watch-asked-pass", PIM_DOC).unwrap();
    pim.shared.push("dana@contoso.example".into());
    m.store.save_account_doc("watch-asked-pass", PIM_DOC, &pim).unwrap();
    m.pool.submit(Job::ReadShared { account: "watch-asked-pass".into(), people: vec!["dana@contoso.example".into()] });
    let seen = until(&m.pool, "the whole pass", |e| matches!(e, Event::DavSynced { sync, .. } if !sync.people_only));
    assert!(seen.iter().any(|e| matches!(e, Event::DavSynced { sync, .. } if sync.people_only)), "hers before the pass ended: {seen:?}");
}

/// Issue #208: a colleague whose calendar is shared for their free/busy time alone, as a company's
/// usually are, is one ask (its rights were asked first: each ask took a second on a big
/// Exchange), and isn't asked about again at the next pass, but taken as that.
#[test]
fn a_calendar_shared_for_its_times_alone_is_asked_about_once() {
    let mut m = mailbox("watch-alone", &["erin@contoso.example"], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let asked = |m: &Mailbox| m.data.lock().unwrap().others_asked.iter().filter(|a| a.ends_with(" erin@contoso.example")).count();
    assert_eq!(m.data.lock().unwrap().others_asked, ["FindItem erin@contoso.example"], "her calendar asked for, not its rights");
    m.pool.submit(Job::SyncDav { account: "watch-alone".into() });
    let seen = until(&m.pool, "the calendars read again", |e| matches!(e, Event::DavSynced { .. }));
    assert_eq!(asked(&m), 1, "not asked again");
    let Some(Event::DavSynced { sync, .. }) = seen.last() else { panic!("{seen:?}") };
    let erin = mailcraft_model::pim::shared_calendar_id("erin@contoso.example");
    assert!(sync.calendars.iter().flatten().any(|c| c.id == erin && c.free_busy && c.read_only), "{:?}", sync.calendars);
    assert!(sync.synced_calendars.contains(&erin));
}

/// Issue #145: behind a load balancer, the subscription is kept by the mailbox server it was made
/// on, and the looks go there (affinity asked for, its cookie sent back): a look that reached the
/// other server was told it wasn't found, twice an hour, and the mail a rule filed meanwhile
/// waited for the next full sync.
#[test]
fn the_subscription_keeps_to_its_server() {
    let m = mailbox("watch-balanced", &[], |d| d.balanced = true);
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    eventually("subscribed", || !m.data.lock().unwrap().subscriptions.is_empty());
    let full_syncs = listings(&m.data);
    for n in 0..3 {
        let subject = format!("Filed by a rule {n}");
        m.data.lock().unwrap().deliver(&m.projects, &mail(&subject), false, "2026-11-18T08:30:00Z");
        eventually("the message in Projects", || subjects(&m.store, "watch-balanced", "Projects").contains(&subject));
    }
    assert_eq!(listings(&m.data), full_syncs, "by looks, not a full sync");
    assert_eq!(m.data.lock().unwrap().subscriptions.len(), 1, "never lost");
}

/// Issue #231: an Exchange account's Send / Receive says its folders as they're read, n of m, and
/// how it ended, and its Outbox's; the window said nothing was going on while they were read.
#[test]
fn send_receive_says_an_exchange_accounts_folders() {
    use mailcraft_model::job::{TransferKind, TransferState};
    let mut m = mailbox("watch-progress", &[], |_| {});
    m.pool.submit(Job::SyncAll { account: "watch-progress".into() });
    let ended = |e: &Event, kind: TransferKind| matches!(e, Event::Transfer { transfer, .. } if transfer.kind == kind && !transfer.state.is_open());
    let seen = until(&m.pool, "the folders read", |e| ended(e, TransferKind::Receiving));
    let receiving: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            Event::Transfer { transfer, .. } if transfer.kind == TransferKind::Receiving => Some(transfer.clone()),
            _ => None,
        })
        .collect();
    assert!(receiving.iter().any(|t| t.state == TransferState::Working && !t.folder.is_empty() && t.folders_total == 3), "{receiving:?}");
    let last = receiving.last().cloned().unwrap_or_default();
    assert_eq!((last.state, last.folders_done, last.folders_total), (TransferState::Done, 3, 3));
    let done_sending = seen.iter().any(|e| ended(e, TransferKind::Sending));
    assert!(done_sending || until(&m.pool, "the Outbox", |e| ended(e, TransferKind::Sending)).iter().any(|e| ended(e, TransferKind::Sending)));
}

/// Issue #388, still slow in 0.45: an appointment made in OWA came with a pass of every calendar
/// and address book, a minute and more on the reporter's mailbox (colleagues' calendars open),
/// and Send / Receive didn't bring it sooner. The server says which folder changed: that folder
/// alone is read.
#[test]
fn an_appointment_made_elsewhere_reads_the_calendar_alone() {
    let m = mailbox("watch-calendar-alone", &["ana@contoso.example", "ben@contoso.example"], |_| {});
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    eventually("subscribed", || !m.data.lock().unwrap().subscriptions.is_empty());
    {
        let mut d = m.data.lock().unwrap();
        let cal = d.by_name("Calendar").unwrap().id.clone();
        let item =
            parse("<t:CalendarItem><t:Subject>Made in OWA</t:Subject><t:Start>2026-12-04T09:00:00Z</t:Start><t:UID>owa-2</t:UID></t:CalendarItem>");
        d.pim.push(PimItem::new("OWA2", cal, item.kids[0].clone()));
    }
    let made = |e: &Event| matches!(e, Event::DavSynced { sync, .. } if sync.events.iter().any(|x| x.event.summary == "Made in OWA"));
    let seen = until(&m.pool, "the appointment read", made);
    let Some(Event::DavSynced { sync, .. }) = seen.iter().rev().find(|e| made(e)) else { panic!("{seen:?}") };
    assert_eq!(sync.synced_calendars, [crate::ews_pim::CALENDAR], "the colleagues' calendars not read");
    assert!(sync.synced_books.is_empty(), "nor the contacts");
}

/// Issue #385: an answer (or any change made here) is told as soon as Exchange has it, before the
/// pass goes on to read the calendars: an accepted invitation left the Inbox only once the whole
/// pass was done, a minute and more after.
#[test]
fn a_change_made_here_is_told_before_the_calendars_are_read() {
    use mailcraft_model::ical::CalEvent;
    use mailcraft_model::pim::{LOCAL, StoredEvent};
    let mut m = mailbox("watch-told-sent", &["ana@contoso.example"], |d| d.pim_slow = Some(Duration::from_millis(300)));
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let mut pim: Pim = m.store.load_account_doc("watch-told-sent", PIM_DOC).unwrap();
    let event = CalEvent { uid: "made-here".into(), summary: "Made here".into(), start: 1_795_000_000, end: 1_795_003_600, ..Default::default() };
    pim.events.push(StoredEvent { calendar: LOCAL.into(), event, dirty: true, ..Default::default() });
    m.store.save_account_doc("watch-told-sent", PIM_DOC, &pim).unwrap();
    m.pool.submit(Job::SyncDav { account: "watch-told-sent".into() });
    let seen = until(&m.pool, "the whole pass", |e| matches!(e, Event::DavSynced { sync, .. } if sync.calendars.is_some()));
    let told: Vec<&mailcraft_model::pim::DavSync> =
        seen.iter().filter_map(|e| if let Event::DavSynced { sync, .. } = e { Some(sync.as_ref()) } else { None }).collect();
    assert_eq!(told.len(), 2, "what was sent, then the pass: {told:?}");
    assert!(told[0].sent_only && told[0].calendars.is_none() && told[0].pushed_events.iter().any(|e| e.event.uid == "made-here"), "{:?}", told[0]);
}

/// Issue #388: Send / Receive while the calendars are being read reads the calendar again, in
/// that pass, when it was read already: an appointment made elsewhere came only with the next
/// pass, and Send / Receive didn't bring it sooner. Here the server never says it changed.
#[test]
fn send_receive_during_a_pass_reads_the_calendar_again() {
    let mut m = mailbox("watch-send-receive", &["ana@contoso.example", "ben@contoso.example", "cleo@contoso.example"], |d| {
        d.pim_slow = Some(Duration::from_millis(300));
    });
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let finds = |data: &Arc<Mutex<Data>>| data.lock().unwrap().calls.iter().filter(|c| *c == "FindItem").count();
    let before = finds(&m.data);
    m.pool.submit(Job::SyncDav { account: "watch-send-receive".into() });
    eventually("the calendar read", || finds(&m.data) > before);
    {
        let mut d = m.data.lock().unwrap();
        let cal = d.by_name("Calendar").unwrap().id.clone();
        let item =
            parse("<t:CalendarItem><t:Subject>Made in OWA</t:Subject><t:Start>2026-12-04T09:00:00Z</t:Start><t:UID>owa-3</t:UID></t:CalendarItem>");
        d.pim.push(PimItem::new("OWA3", cal, item.kids[0].clone()));
        d.unnoticed();
    }
    m.pool.submit(Job::SyncAll { account: "watch-send-receive".into() });
    let seen = until(&m.pool, "the pass", |e| matches!(e, Event::DavSynced { sync, .. } if sync.calendars.is_some() && !sync.people_only));
    let Some(Event::DavSynced { sync, .. }) = seen.last() else { panic!("{seen:?}") };
    assert!(sync.events.iter().any(|e| e.event.summary == "Made in OWA"), "read by the pass under way");
}

/// A subscription lost before it ever answered (a load balancer sending each look to another
/// server) is made again, and nothing more: what it could have missed is nothing. Each loss had
/// the calendars and contacts read whole, every half minute (found reviewing #388).
#[test]
fn a_subscription_that_never_answered_reads_nothing_when_lost() {
    let m = mailbox("watch-never", &[], |d| d.subscriptions_lost = true);
    until(&m.pool, "the calendars read", |e| matches!(e, Event::DavSynced { .. }));
    let asked = m.data.lock().unwrap().get_events_asked;
    let (mut read, end) = (0, Instant::now() + Duration::from_secs(20));
    while m.data.lock().unwrap().get_events_asked < asked + 4 && Instant::now() < end {
        if let Some(e) = m.pool.wait(Duration::from_millis(100)) {
            read += usize::from(matches!(e, Event::DavSynced { .. }));
        }
    }
    assert!(m.data.lock().unwrap().get_events_asked >= asked + 4, "lost again and again");
    assert_eq!(read, 0, "nothing read for a subscription that never answered");
}
