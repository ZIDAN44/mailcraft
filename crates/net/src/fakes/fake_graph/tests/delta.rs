//! Issue #460: a Microsoft 365 folder brought up to date by Graph's delta queries: a sync asks
//! what changed since the last one, not the whole window again (minutes at each start on a big
//! mailbox).

use mailcraft_store::Store;

use super::*;

/// A server whose Inbox holds `n` messages, a day apart (`Note 0` the oldest), and a folder
/// beside it: the server, the Inbox's id, the other's and the messages'.
fn inbox_of(n: u32) -> (Server, String, String, Vec<String>) {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let other = d.folder("Kept", None, None);
    let ids =
        (0..n).map(|i| d.deliver(&inbox, &mail(&format!("Note {i}"), &format!("n{i}")), false, &format!("2024-03-{:02}T09:00:00Z", i + 1))).collect();
    (serve(d), inbox, other, ids)
}

/// Signed in, the folders listed: the client, its state and a store.
fn signed_in(server: &Server, name: &str) -> (crate::graph::Client, crate::jmap::State, Store) {
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    (c, st, crate::fake::store(name))
}

fn options(window: usize) -> crate::sync::SyncOptions {
    crate::sync::SyncOptions { window, prefetch: 0, ..Default::default() }
}

/// The Inbox synced: what it changed, and the requests it made.
fn sync(
    server: &Server,
    (c, st, store): &mut (crate::graph::Client, crate::jmap::State, Store),
    window: usize,
) -> (crate::sync::SyncReport, Vec<String>) {
    server.data.lock().unwrap().calls.clear();
    let r = crate::graph::sync_folder(c, st, store, "a1", "INBOX", &options(window)).unwrap();
    (r, server.data.lock().unwrap().calls.clone())
}

fn subjects(store: &Store) -> Vec<String> {
    store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.subject.clone()).collect()
}

/// Whether a request listed the folder's messages (not what changed in it).
fn listing(call: &str) -> bool {
    // Not the sticky notes', which the calendar's sync asks for.
    call.contains("/messages?$top=") && !call.contains("$skip=") && !call.contains("/notes/")
}

/// After the first sync, a sync asks what changed and nothing else: mail read elsewhere,
/// deleted, moved out and come in shows; nothing changed, two requests (what changed, and the
/// folder's counts).
#[test]
fn a_sync_after_the_first_asks_only_what_changed() {
    let (server, inbox, other, ids) = inbox_of(5);
    let mut s = signed_in(&server, "graph-delta");
    let (first, calls) = sync(&server, &mut s, 1000);
    assert_eq!(first.new, 5);
    assert!(calls.iter().any(|c| c.contains("/messages/delta?")), "{calls:?}");
    assert!(!calls.iter().any(|c| listing(c)), "{calls:?}");
    assert!(s.1.deltas.contains_key(&inbox), "its link kept: {:?}", s.1.deltas);
    {
        let mut d = server.data.lock().unwrap();
        d.messages.iter_mut().filter(|m| m.id == ids[4]).for_each(|m| m.read = true);
        d.messages.retain(|m| m.id != ids[3]);
        d.messages.iter_mut().filter(|m| m.id == ids[2]).for_each(|m| m.folder = other.clone());
        d.deliver(&inbox, &mail("Fresh", "fresh"), false, "2024-04-01T09:00:00Z");
    }
    let (r, calls) = sync(&server, &mut s, 1000);
    assert_eq!((r.new, r.changed, r.removed, r.total, r.unread), (1, 1, 2, 4, 3), "{calls:?}");
    assert_eq!(subjects(&s.2), ["Fresh", "Note 4", "Note 1", "Note 0"]);
    let read = s.2.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Note 4").map(|m| m.flags.seen);
    assert_eq!(read, Some(true));
    assert!(!calls.iter().any(|c| listing(c) || c.contains("$skip=")), "not listed again: {calls:?}");
    let (quiet, calls) = sync(&server, &mut s, 1000);
    assert!(!quiet.touched(), "{quiet:?}");
    assert_eq!(calls.len(), 2, "what changed, and the counts: {calls:?}");
    assert!(server.data.lock().unwrap().violations.is_empty());
}

/// The first sync of a folder fuller than the window brings in the newest window alone (from
/// when the window's oldest came); asked to keep more (Show more), the folder is listed again.
#[test]
fn the_first_round_is_the_newest_window_and_a_bigger_one_lists_again() {
    let (server, _, _, _) = inbox_of(6);
    let mut s = signed_in(&server, "graph-delta-window");
    let (first, calls) = sync(&server, &mut s, 3);
    assert_eq!(first.new, 3);
    assert!(calls.iter().any(|c| c.contains("/messages/delta?") && c.contains("$filter=receivedDateTime%20ge%202024-03-04T09")), "{calls:?}");
    assert_eq!(subjects(&s.2), ["Note 5", "Note 4", "Note 3"]);
    let (more, _) = sync(&server, &mut s, 6);
    assert_eq!(more.new, 3);
    assert_eq!(subjects(&s.2).len(), 6);
    let (quiet, calls) = sync(&server, &mut s, 6);
    assert!(!quiet.touched() && calls.len() == 2, "{quiet:?} {calls:?}");
}

/// A delta link Graph no longer knows (410 Gone): the folder is listed again through a new
/// round, what went meanwhile gone, and the next sync asks what changed again.
#[test]
fn a_link_graph_forgot_lists_the_folder_again() {
    let (server, inbox, _, ids) = inbox_of(4);
    let mut s = signed_in(&server, "graph-delta-gone");
    sync(&server, &mut s, 1000);
    let link = s.1.deltas.get(&inbox).cloned();
    {
        let mut d = server.data.lock().unwrap();
        d.delta_gone = true;
        d.messages.retain(|m| m.id != ids[0]);
    }
    let (r, calls) = sync(&server, &mut s, 1000);
    assert_eq!((r.new, r.removed), (0, 1), "{calls:?}");
    assert!(calls.iter().any(|c| c.contains("$skip=")), "a first round again: {calls:?}");
    assert_ne!(s.1.deltas.get(&inbox), link.as_ref(), "a new link");
    server.data.lock().unwrap().deliver(&inbox, &mail("Later", "later"), false, "2024-05-01T09:00:00Z");
    let (r, calls) = sync(&server, &mut s, 1000);
    assert_eq!(r.new, 1);
    assert!(!calls.iter().any(|c| listing(c) || c.contains("$skip=")), "what changed asked again: {calls:?}");
}

/// A server that doesn't take delta queries: its folders are listed whole, as before, without
/// asking again on this run.
#[test]
fn a_server_without_delta_queries_is_listed_whole() {
    let (server, inbox, _, ids) = inbox_of(3);
    server.data.lock().unwrap().delta_refused = true;
    let mut s = signed_in(&server, "graph-delta-refused");
    let (first, calls) = sync(&server, &mut s, 1000);
    assert_eq!(first.new, 3);
    assert!(calls.iter().any(|c| listing(c)), "{calls:?}");
    assert!(s.1.delta_refused && s.1.deltas.is_empty());
    server.data.lock().unwrap().messages.retain(|m| m.id != ids[1]);
    let (r, calls) = sync(&server, &mut s, 1000);
    assert_eq!(r.removed, 1);
    assert!(!calls.iter().any(|c| c.contains("/messages/delta?")), "not asked again: {calls:?}");
    assert!(calls.iter().any(|c| c.contains(&inbox)));
}

/// A forgotten link answered with another 40X than 410 (Microsoft's documentation says "a
/// 40X-series error" with a code such as `syncStateNotFound`): the folder is listed again, where
/// the sync of it failed, at every sync.
#[test]
fn a_link_graph_forgot_with_a_404_lists_the_folder_again() {
    let (server, inbox, _, ids) = inbox_of(3);
    let mut s = signed_in(&server, "graph-delta-gone-404");
    sync(&server, &mut s, 1000);
    {
        let mut d = server.data.lock().unwrap();
        (d.delta_gone, d.delta_gone_status) = (true, Some(404));
        d.messages.retain(|m| m.id != ids[0]);
    }
    let (r, calls) = sync(&server, &mut s, 1000);
    assert_eq!((r.new, r.removed), (0, 1), "{calls:?}");
    assert!(s.1.deltas.contains_key(&inbox), "a new link");
}

/// A window past what a filtered delta query says (5,000): the folder is listed whole, as
/// before, and never asked to skip more than it holds; back to a smaller window, what changed is
/// asked again.
#[test]
fn a_window_past_what_a_delta_query_says_is_listed_whole() {
    let (server, inbox, _, _) = inbox_of(4);
    let mut s = signed_in(&server, "graph-delta-past");
    let (r, calls) = sync(&server, &mut s, 5_001);
    assert!(!calls.iter().any(|c| c.contains("/messages/delta?") || c.contains("$skip=")), "{calls:?}");
    assert!(calls.iter().any(|c| listing(c)), "{calls:?}");
    assert_eq!(subjects(&s.2).len(), 4, "{r:?}");
    assert!(!s.1.deltas.contains_key(&inbox));
    let (_, calls) = sync(&server, &mut s, 1000);
    assert!(calls.iter().any(|c| c.contains("/messages/delta?")), "{calls:?}");
}

/// Issue #499: Keep all messages (no window) was listed whole at every sync and every start:
/// half an hour for 57,000 messages. Its first round is the whole folder, by a delta query with
/// no date to filter by (nor a message to skip to); then what changed is asked, and nothing else.
#[test]
fn keep_all_messages_asks_only_what_changed_too() {
    let (server, inbox, _, ids) = inbox_of(4);
    let mut s = signed_in(&server, "graph-delta-all");
    let (first, calls) = sync(&server, &mut s, usize::MAX);
    assert_eq!(first.new, 4, "{calls:?}");
    assert!(calls.iter().any(|c| c.contains("/messages/delta?") && !c.contains("receivedDateTime%20ge")), "unfiltered: {calls:?}");
    assert!(!calls.iter().any(|c| listing(c) || c.contains("$skip=")), "{calls:?}");
    assert!(s.1.deltas.contains_key(&inbox), "its link kept");
    {
        let mut d = server.data.lock().unwrap();
        d.messages.retain(|m| m.id != ids[0]);
        d.deliver(&inbox, &mail("Fresh", "fresh"), false, "2024-04-01T09:00:00Z");
    }
    let (r, calls) = sync(&server, &mut s, usize::MAX);
    assert_eq!((r.new, r.removed), (1, 1), "{calls:?}");
    assert!(!calls.iter().any(|c| listing(c) || c.contains("$skip=")), "not listed again: {calls:?}");
    assert_eq!(subjects(&s.2), ["Fresh", "Note 3", "Note 2", "Note 1"]);
    let (quiet, calls) = sync(&server, &mut s, usize::MAX);
    assert!(!quiet.touched(), "{quiet:?}");
    assert_eq!(calls.len(), 2, "what changed, and the counts: {calls:?}");
    assert!(server.data.lock().unwrap().violations.is_empty());
}

/// Issue #463: after a message is sent, Sent Items is read at once and again as Graph files the
/// copy; each read asks what changed. Each listed the folder's newest thousand again, and a big
/// Sent Items said "Updating Sent Items…" a long while after every message sent.
#[test]
fn reading_sent_items_after_a_send_asks_only_what_changed() {
    let mut d = Data { file_late: true, ..Default::default() };
    d.folder("Inbox", None, Some("inbox"));
    let sent = d.folder("Sent Items", None, Some("sentitems"));
    for i in 0..1500 {
        d.deliver(&sent, &mail(&format!("Sent {i}"), &format!("s{i}")), true, "2024-03-01T09:00:00Z");
    }
    let server = serve(d);
    let store = crate::fake::store("graph-delta-sent");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    server.data.lock().unwrap().calls.clear();
    pool.submit(Job::Send {
        account: "a1".into(),
        id: 1,
        raw: mail("Poster", "poster"),
        from: "me@contoso.example".into(),
        recipients: vec!["zoe@contoso.example".into()],
        sent_folder: Some("Sent Items".into()),
    });
    until(&pool, "sent", |e| matches!(e, Event::Sent { .. }));
    eventually("the copy in Sent Items", || store.load_folder("a1", "Sent Items").is_ok_and(|f| f.messages.iter().any(|m| m.subject == "Poster")));
    let calls = server.data.lock().unwrap().calls.clone();
    assert!(calls.iter().filter(|c| c.contains("/messages/delta?")).count() >= 2, "read at once and again: {calls:?}");
    assert!(!calls.iter().any(|c| listing(c) || c.contains("$skip=")), "not listed again: {calls:?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Asked to keep fewer after Keep all messages, the folder is listed again: the link of the whole
/// folder, asked, would keep every message it had.
#[test]
fn keeping_fewer_after_keep_all_messages_lists_the_window_again() {
    let (server, inbox, _, _) = inbox_of(4);
    let mut s = signed_in(&server, "graph-delta-all-then-fewer");
    sync(&server, &mut s, usize::MAX);
    let link = s.1.deltas.get(&inbox).cloned();
    let (r, calls) = sync(&server, &mut s, 2);
    assert_eq!(r.removed, 2, "{calls:?}");
    assert_eq!(subjects(&s.2), ["Note 3", "Note 2"]);
    assert!(calls.iter().any(|c| c.contains("receivedDateTime%20ge")), "a filtered first round: {calls:?}");
    assert_ne!(s.1.deltas.get(&inbox), link.as_ref(), "a new link");
}

/// A sync that keeps more stopping after the new list is saved (its downloads failing) leaves no
/// link of the smaller window: the next asks the whole folder again, not what changed in the
/// newest messages alone, and a change to an older one shows.
#[test]
fn a_sync_keeping_more_that_stops_leaves_no_link_of_the_smaller_window() {
    let (server, inbox, _, ids) = inbox_of(6);
    let mut s = signed_in(&server, "graph-delta-widen-stops");
    sync(&server, &mut s, 3);
    assert!(s.1.deltas.contains_key(&inbox));
    server.data.lock().unwrap().unreadable = ids.clone();
    let (c, st, store) = &mut s;
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: usize::MAX, ..Default::default() };
    assert!(crate::graph::sync_folder(c, st, store, "a1", "INBOX", &opts).is_err(), "its downloads failed");
    assert_eq!(subjects(store).len(), 6, "the new list saved");
    {
        let mut d = server.data.lock().unwrap();
        d.unreadable.clear();
        d.messages.iter_mut().filter(|m| m.id == ids[0]).for_each(|m| m.read = true);
    }
    sync(&server, &mut s, usize::MAX);
    let read = s.2.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Note 0").map(|m| m.flags.seen);
    assert_eq!(read, Some(true), "the oldest read elsewhere");
}

/// A new message whose headers the server is too busy to give, past every retry, is listed from
/// what the delta round said of it: the link goes past it, and no later round would say it again.
#[test]
fn a_new_message_the_server_is_too_busy_to_give_is_listed_still() {
    let (server, inbox, _, _) = inbox_of(2);
    let mut s = signed_in(&server, "graph-delta-busy-headers");
    sync(&server, &mut s, 1000);
    {
        let mut d = server.data.lock().unwrap();
        d.deliver(&inbox, &mail("Fresh", "fresh"), false, "2024-04-01T09:00:00Z");
        d.at_once = Some(0);
    }
    let (r, calls) = sync(&server, &mut s, 1000);
    assert_eq!(r.new, 1, "{calls:?}");
    assert_eq!(subjects(&s.2), ["Fresh", "Note 1", "Note 0"]);
    server.data.lock().unwrap().at_once = None;
    let (quiet, _) = sync(&server, &mut s, 1000);
    assert!(!quiet.touched(), "{quiet:?}");
    assert_eq!(subjects(&s.2), ["Fresh", "Note 1", "Note 0"]);
}

/// An Inbox of `n` messages, `Note 1` the oldest; the server and its id.
fn big_inbox(n: u32) -> (Server, String) {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    super::offline_all::notes(&mut d, &inbox, n);
    (serve(d), inbox)
}

/// What a sync shows as it goes: how many messages the list had each time, and its newest; it's
/// cancelled once it showed `stop_at` times.
struct Seen<'a> {
    store: &'a Store,
    lists: Vec<(usize, String)>,
    stop_at: usize,
}

impl<'a> Seen<'a> {
    fn new(store: &'a Store, stop_at: usize) -> Seen<'a> {
        Seen { store, lists: Vec::new(), stop_at }
    }
}

impl crate::sync::Midway for Seen<'_> {
    fn waiting(&mut self, _: &mut mailcraft_store::FolderState) {}
    fn saved(&mut self) {}
    fn shown(&mut self) {
        let list = subjects(self.store);
        self.lists.push((list.len(), list.first().cloned().unwrap_or_default()));
    }
    fn going_on(&self) -> bool {
        self.lists.len() < self.stop_at
    }
}

/// [`sync`] with every message kept, seen as it goes and cancelled once it showed `stop_at` times.
fn sync_seen(
    server: &Server,
    (c, st, store): &mut (crate::graph::Client, crate::jmap::State, Store),
    stop_at: usize,
) -> (Vec<(usize, String)>, Vec<String>) {
    server.data.lock().unwrap().calls.clear();
    let mut seen = Seen::new(store, stop_at);
    crate::graph::sync_folder_as(c, st, store, "a1", "INBOX", &options(usize::MAX), 0, &mut seen).unwrap();
    (seen.lists, server.data.lock().unwrap().calls.clone())
}

/// Whether a request began a delta round (not its next page, nor a link).
fn begins(call: &str) -> bool {
    call.contains("/messages/delta?$select=")
}

/// The first sync of a big folder that keeps every message shows its newest at once, and the
/// rest as they come: nothing showed till its round was whole, half an hour for a big Inbox.
#[test]
fn a_whole_folders_first_round_shows_as_it_comes() {
    let (server, inbox) = big_inbox(3500);
    let mut s = signed_in(&server, "graph-delta-whole-shown");
    let (lists, calls) = sync_seen(&server, &mut s, usize::MAX);
    assert_eq!(lists.first(), Some(&(1000, "Note 3500".to_string())), "the newest first");
    let counts: Vec<usize> = lists.iter().map(|l| l.0).collect();
    assert!(counts.iter().any(|n| (1001..3500).contains(n)), "some of the rest on the way: {counts:?}");
    assert_eq!(subjects(&s.2).len(), 3500);
    assert_eq!(calls.iter().filter(|c| begins(c)).count(), 1);
    assert!(s.1.deltas.contains_key(&inbox), "its link kept");
    let (_, calls) = sync(&server, &mut s, usize::MAX);
    assert_eq!(calls.len(), 2, "then what changed, and the counts: {calls:?}");
}

/// One cancelled on the way keeps what came and goes on from there at the next sync, taking out
/// what left the server meanwhile.
#[test]
fn a_whole_folders_round_cancelled_goes_on_from_there() {
    let (server, inbox) = big_inbox(3500);
    let mut s = signed_in(&server, "graph-delta-whole-cancelled");
    let (lists, first) = sync_seen(&server, &mut s, 2);
    let came = lists.last().map_or(0, |l| l.0);
    assert!((1001..3500).contains(&came), "stopped on the way: {lists:?}");
    assert!(!s.1.deltas.contains_key(&inbox), "no link yet");
    server.data.lock().unwrap().messages.remove(0);
    let (_, rest) = sync_seen(&server, &mut s, usize::MAX);
    assert!(!rest.iter().any(|c| begins(c) || listing(c)), "not begun again: {rest:?}");
    let pages = |calls: &[String]| calls.iter().filter(|c| c.contains("/messages/delta?")).count();
    assert_eq!(pages(&first) + pages(&rest), 70, "each page of 50 once");
    assert!(s.1.deltas.contains_key(&inbox));
    sync(&server, &mut s, usize::MAX);
    assert_eq!(subjects(&s.2).len(), 3499, "all but the one gone meanwhile");
}

/// The connection lost on the way (here the token refused): gone on from there too.
#[test]
fn a_whole_folders_round_that_failed_goes_on_from_there() {
    let (server, _) = big_inbox(3500);
    let mut s = signed_in(&server, "graph-delta-whole-failed");
    server.data.lock().unwrap().token_after = Some(("$skiptoken=0-3000".into(), "t2".into()));
    let (c, st, store) = &mut s;
    assert!(crate::graph::sync_folder(c, st, store, "a1", "INBOX", &options(usize::MAX)).is_err());
    assert!(subjects(store).len() > 1000, "what came is kept");
    server.data.lock().unwrap().token = None;
    let (_, calls) = sync(&server, &mut s, usize::MAX);
    assert!(!calls.iter().any(|c| begins(c)), "not begun again: {calls:?}");
    assert_eq!(subjects(&s.2).len(), 3500);
}

/// The folder's list cleared since the round stopped: begun again, as what it said is no longer
/// there and wouldn't be said again.
#[test]
fn a_round_stopped_on_the_way_whose_list_went_is_begun_again() {
    let (server, _) = big_inbox(3500);
    let mut s = signed_in(&server, "graph-delta-whole-cleared");
    sync_seen(&server, &mut s, 2);
    s.2.clear_folder("a1", "INBOX").unwrap();
    let (_, calls) = sync_seen(&server, &mut s, usize::MAX);
    assert!(calls.iter().any(|c| begins(c)), "{calls:?}");
    assert_eq!(subjects(&s.2).len(), 3500);
}

/// MailCraft closed (or crashed) after the list was saved with its new window, all its messages
/// numbered before: the start after finds no link of the old window on disk, which would say
/// what changed in the newest messages alone.
#[test]
fn a_link_of_another_window_is_gone_from_disk_before_the_list_is_saved() {
    let (server, inbox, _, ids) = inbox_of(6);
    let mut s = signed_in(&server, "graph-delta-link-on-disk");
    for window in [usize::MAX, 3] {
        sync(&server, &mut s, window);
        s.1.save(&s.2, "a1").unwrap();
    }
    assert!(crate::jmap::State::load(&s.2, "a1").deltas.contains_key(&inbox));
    server.data.lock().unwrap().unreadable = ids;
    let (c, st, store) = &mut s;
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: usize::MAX, ..Default::default() };
    assert!(crate::graph::sync_folder(c, st, store, "a1", "INBOX", &opts).is_err(), "its downloads failed");
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().window, usize::MAX, "the new list saved");
    assert!(!crate::jmap::State::load(store, "a1").deltas.contains_key(&inbox), "no link of the 3 newest left");
}

/// A folder shown more of (Show more) than is asked for after a restart still asks only what
/// changed, and keeps what it has.
#[test]
fn a_folder_with_more_than_asked_for_asks_what_changed() {
    let (server, _, _, _) = inbox_of(6);
    let mut s = signed_in(&server, "graph-delta-more-kept");
    sync(&server, &mut s, 5);
    let (r, calls) = sync(&server, &mut s, 3);
    assert!(!r.touched(), "{r:?}");
    assert_eq!(calls.len(), 2, "what changed, and the counts: {calls:?}");
}

/// The worker brings a folder in whole by one round, then downloads its messages a batch at a
/// time, each batch's sync asking only what changed.
#[test]
fn the_worker_downloads_a_whole_folder_after_one_round() {
    let (server, _) = big_inbox(1200);
    let store = crate::fake::store("graph-delta-whole-worker");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(TOKEN.into())) });
    crate::waiting::until_within(&pool, std::time::Duration::from_secs(300), "every message downloaded", |_| {
        store.load_folder("a1", "INBOX").is_ok_and(|f| f.messages.len() == 1200 && f.messages.iter().all(|m| store.has_body(&m.key)))
    });
    pool.submit(Job::Remove { account: "a1".into() });
    let calls = server.data.lock().unwrap().calls.clone();
    assert_eq!(calls.iter().filter(|c| begins(c)).count(), 1, "one round");
    assert_eq!(calls.iter().filter(|c| listing(c)).count(), 1, "the newest listed once");
}

/// A round gone on with after a pause leaves what was read meanwhile read: it put back the marks
/// its pages had before it, till the sync after.
#[test]
fn a_round_gone_on_with_puts_no_old_marks_back() {
    let (server, _) = big_inbox(3500);
    let mut s = signed_in(&server, "graph-delta-whole-marks");
    sync_seen(&server, &mut s, 2);
    let newest = |s: &Store| s.load_folder("a1", "INBOX").unwrap().messages.first().map(|m| (m.subject.clone(), m.flags.seen));
    server.data.lock().unwrap().messages.iter_mut().for_each(|m| m.read |= m.received.ends_with("T00:58:20Z"));
    let mut fs = s.2.load_folder("a1", "INBOX").unwrap();
    fs.messages.iter_mut().take(1).for_each(|m| mailcraft_model::SharedSummary::make_mut(m).flags.seen = true);
    s.2.save_folder("a1", "INBOX", &fs).unwrap();
    sync_seen(&server, &mut s, usize::MAX);
    assert_eq!(newest(&s.2), Some(("Note 3500".to_string(), true)));
}

/// What a whole folder's newest, listed first, changed is told of when the server then refuses
/// its round and the folder is listed whole.
#[test]
fn what_changed_before_a_refused_round_is_told_of() {
    let (server, _) = big_inbox(1100);
    let mut s = signed_in(&server, "graph-delta-whole-refused");
    sync(&server, &mut s, usize::MAX);
    s.1.deltas.clear();
    {
        let mut d = server.data.lock().unwrap();
        d.delta_refused = true;
        d.messages.iter_mut().rev().take(1).for_each(|m| m.read = true);
    }
    let (r, _) = sync(&server, &mut s, usize::MAX);
    assert_eq!((r.new, r.changed, r.total), (0, 1, 1100), "{r:?}");
}

/// A link that couldn't be forgotten on disk (a full disk) isn't forgotten here either, so the
/// next sync does it before the new list is saved.
#[test]
fn a_link_not_forgotten_on_disk_is_forgotten_at_the_next_sync() {
    let (server, inbox, _, _) = inbox_of(6);
    let mut s = signed_in(&server, "graph-delta-link-unsaved");
    sync(&server, &mut s, 3);
    s.1.save(&s.2, "a1").unwrap();
    let file = walk_for(s.2.root(), "jmap.json").expect("the state's file");
    let aside = file.with_extension("aside");
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    std::fs::write(file.join("in the way"), b"x").unwrap();
    let (c, st, store) = &mut s;
    assert!(crate::graph::sync_folder(c, st, store, "a1", "INBOX", &options(usize::MAX)).is_err(), "the state can't be written");
    assert!(st.deltas.contains_key(&inbox), "still to forget");
    std::fs::remove_dir_all(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    sync(&server, &mut s, usize::MAX);
    assert_eq!(subjects(&s.2).len(), 6);
}

/// The file called `name` somewhere under `dir`.
fn walk_for(dir: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find_map(|p| match p.is_dir() {
        true => walk_for(&p, name),
        false => p.file_name().is_some_and(|f| f == name).then_some(p),
    })
}
