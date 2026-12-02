use super::*;

/// Issue #337: each calendar in the colour its server gives it, run by hand with
/// `MAILCRAFT_REAL_COLOURS="<server> <user> <password>"` (the user `address` or
/// `address=sign-in name`, as `MAILCRAFT_REAL_TASKS`; the servers its setup scripts make):
/// - Radicale: `http://127.0.0.1:25232 riley@studio.example pw`;
/// - Stalwart: `http://127.0.0.1:23080 ann@st.test <password>`;
/// - Nextcloud: `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann <password>`;
/// - SOGo (Mailcow): `http://127.0.0.1:22080/SOGo/dav ann@mc31.test <password>`.
///
/// Calendars made on the server with a colour each, as another program makes them (Apple's
/// `#RRGGBBAA` among them), and one's colour changed there: each is drawn in its own, as the
/// server says it; a colour chosen in MailCraft stays on this computer, the server's unchanged.
/// The calendars made are deleted after, whatever happened.
#[test]
#[ignore = "needs a real CalDAV server in MAILCRAFT_REAL_COLOURS"]
fn real_caldav_calendar_colours() {
    use mailcraft_engine::model::pim::{is_server_calendar, server_color};
    let Ok(v) = std::env::var("MAILCRAFT_REAL_COLOURS") else {
        eprintln!("MAILCRAFT_REAL_COLOURS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_COLOURS: server user password") };
    let (email, login) = user.split_once('=').unwrap_or((user, user));
    let auth = format!("{login}:{password}");
    let mut app = App::open("colours", password);
    app.watch = watch;
    let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
    app.sync_dav(&id);
    let home = app.s.pim[&id].caldav_home.clone().expect("the server's calendars found");
    eprintln!("calendars at {home}");

    // As the server says a calendar's colour, asked of it apart.
    let said = |href: &str| -> Option<String> {
        let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:a="http://apple.com/ns/ical/"><d:prop><a:calendar-color/></d:prop></d:propfind>"#;
        let r = http("PROPFIND", href, &[("Authorization", &basic(&auth)), ("Depth", "0"), ("Content-Type", "application/xml")], body.as_bytes());
        assert_eq!(r.status, 207, "PROPFIND {href}: {}", r.text());
        let text = r.text();
        let open = text.find("calendar-color")?;
        let rest = text.get(open..)?;
        between(rest, ">", "<").filter(|c| !c.trim().is_empty())
    };
    let set = |href: &str, colour: &str| {
        let body = format!(
            r#"<?xml version="1.0"?><d:propertyupdate xmlns:d="DAV:" xmlns:a="http://apple.com/ns/ical/"><d:set><d:prop><a:calendar-color>{colour}</a:calendar-color></d:prop></d:set></d:propertyupdate>"#
        );
        let r = http("PROPPATCH", href, &[("Authorization", &basic(&auth)), ("Content-Type", "application/xml")], body.as_bytes());
        assert_eq!(r.status, 207, "PROPPATCH {href}: {}", r.text());
    };
    // Synced until `done` says what's waited for is there (a sync can end in the second it was
    // asked in, and be one begun before the change: `App::sync_dav` counts in seconds).
    let settle = |app: &mut App, done: &dyn Fn(&App) -> bool| {
        for _ in 0..5 {
            app.sync_dav(&id);
            if done(app) {
                return;
            }
        }
        panic!("not after five syncs");
    };
    // The calendars made go when the test ends, passed or not.
    struct Made(Vec<String>, String);
    impl Drop for Made {
        fn drop(&mut self) {
            for href in &self.0 {
                let r = http("DELETE", href, &[("Authorization", &basic(&self.1))], b"");
                eprintln!("DELETE {href}: {}", r.status);
            }
        }
    }
    let mut made = Made(Vec::new(), auth.clone());
    // Three calendars made, as another program makes them, each given its colour.
    let tag = std::process::id();
    let colours = ["#FF2968FF", "#0082c9", "#7B4F2C"];
    for (i, colour) in colours.iter().enumerate() {
        let href = format!("{}/colours-{tag}-{i}/", home.trim_end_matches('/'));
        let body = format!(
            r#"<?xml version="1.0"?><c:mkcalendar xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:set><d:prop><d:displayname>Colours {i}</d:displayname></d:prop></d:set></c:mkcalendar>"#
        );
        let r = http("MKCALENDAR", &href, &[("Authorization", &basic(&auth)), ("Content-Type", "application/xml")], body.as_bytes());
        assert!((200..300).contains(&r.status), "MKCALENDAR {href}: {} {}", r.status, r.text());
        made.0.push(href.clone());
        set(&href, colour);
    }
    let ours = |app: &App, href: &str| app.s.pim[&id].calendars.iter().find(|c| c.id.trim_end_matches('/') == href.trim_end_matches('/')).cloned();
    let made_hrefs = made.0.clone();
    settle(&mut app, &|app| made_hrefs.iter().all(|h| ours(app, h).is_some()));
    // Every calendar's colour, as the server says it: those made, the account's own too.
    for c in app.s.pim[&id].calendars.iter().filter(|c| is_server_calendar(&c.id)) {
        let theirs = said(&c.id);
        eprintln!("{}: the server says {theirs:?}, MailCraft has {:?}", c.name, c.server_color);
        assert_eq!(c.server_color, theirs.as_deref().and_then(server_color), "{}", c.name);
    }
    for (href, colour) in made.0.iter().zip(colours) {
        let c = ours(&app, href).unwrap_or_else(|| panic!("{href} listed"));
        assert_eq!(c.server_color, server_color(colour), "{} set {colour}", c.name);
    }
    // Changed there, as its web page would: changed here at a sync after.
    let first = made.0[0].clone();
    set(&first, "#2E7D32");
    settle(&mut app, &|app| ours(app, &first).and_then(|c| c.server_color) == Some([0x2E, 0x7D, 0x32]));
    // Chosen here: drawn so, and the server's left as it is.
    let second = ours(&app, &made.0[1]).expect("listed").id;
    app.s.run("calendar.color", &json!({"account": id, "calendar": second, "color": 6})).unwrap();
    let chosen = app.s.shown_calendars().into_iter().find(|c| c.1 == second).map(|c| c.3);
    assert_eq!(chosen, Some(mailcraft_engine::CalColor::Palette(6)));
    app.sync_dav(&id);
    assert_eq!(said(&second).as_deref().and_then(server_color), Some([0x00, 0x82, 0xC9]), "not written to the server");
    assert_eq!(ours(&app, &second).and_then(|c| app.s.pim[&id].chosen_colors.get(&c.id).copied()), Some(6), "kept through a sync");
}
