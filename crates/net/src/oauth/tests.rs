use super::*;

/// The organisation's own registration (issue #245): its client id, and sign-in at its
/// directory, else at any work or school account's; only for the accounts of its domains.
#[test]
fn microsoft_through_the_organisations_registration() {
    let app = |domains: &[&str], id: &str, tenant: Option<&str>| OrganisationApp {
        domains: domains.iter().map(|d| d.to_string()).collect(),
        client_id: id.into(),
        tenant: tenant.map(str::to_string),
    };
    let apps = [app(&["contoso.example"], "0f1e2d3c-aaaa-bbbb-cccc-111122223333", Some("contoso.example")), app(&["fabrikam.example"], "0f1e", None)];
    let p = microsoft_for(&apps, "Riley@Contoso.example").unwrap();
    assert_eq!(p.client_id, "0f1e2d3c-aaaa-bbbb-cccc-111122223333");
    assert_eq!(p.auth_url, "https://login.microsoftonline.com/contoso.example/oauth2/v2.0/authorize");
    assert!(p.token_url.starts_with("https://login.microsoftonline.com/contoso.example/"));
    let any = microsoft_for(&apps, "zoe@fabrikam.example").unwrap();
    assert!(any.client_id == "0f1e" && any.auth_url.contains("/organizations/"));
    // Another domain's account, a personal one among them: MailCraft's own registration,
    // where this build has one (none in a test build), never the organisation's.
    assert!(microsoft_for(&apps, "me@outlook.example").is_none_or(|p| p.auth_url.contains("/common/") && !p.client_id.starts_with("0f1e")));
    // No account yet: MailCraft's own, else the organisation's, so sign-in is offered.
    assert!(microsoft_for(&apps, "").is_some());
}

/// A Graph account's scope takes the .Shared permissions when (and only when) it has shared
/// mailboxes: Microsoft's delegate access refuses the mailbox without them.
#[test]
fn graph_scope_takes_the_shared_permissions_with_shared_mailboxes() {
    // A registration through the organisation's app (issue #245), as no build of the tests
    // carries MailCraft's own.
    set_organisation_apps(vec![OrganisationApp {
        domains: vec!["contoso.example".into()],
        client_id: "0f1e2d3c-aaaa-bbbb-cccc-111122223333".into(),
        tenant: Some("contoso.example".into()),
    }]);
    let mut a = mailcraft_model::AccountConfig {
        email: "riley@contoso.example".into(),
        oauth: Some("microsoft".into()),
        graph: Some(mailcraft_model::GRAPH_URL.into()),
        ..Default::default()
    };
    let plain = provider_for_account(&a).unwrap();
    assert!(
        plain.scope.contains("Mail.ReadWrite ") && !plain.scope.contains("Mail.ReadWrite.Shared") && !plain.scope.contains("Mail.Send.Shared"),
        "no shared mailboxes, no .Shared mail permissions: {}",
        plain.scope
    );
    a.shared_mailboxes = vec!["help@contoso.example".into()];
    let shared = provider_for_account(&a).unwrap();
    assert!(shared.scope.contains("Mail.ReadWrite.Shared"), "{}", shared.scope);
    assert!(shared.scope.contains("Mail.Send.Shared"), "{}", shared.scope);
    assert!(shared.scope.contains("Tasks.ReadWrite"), "{}", shared.scope);
    assert!(shared.scope.contains("offline_access"), "{}", shared.scope);
    // Exchange Online through EWS: EWS's permission, IMAP's and SMTP's not asked for.
    let ews = mailcraft_model::AccountConfig { graph: None, ews: Some("https://outlook.office365.com/EWS/Exchange.asmx".into()), ..a };
    assert_eq!(provider_for_account(&ews).unwrap().scope, "https://outlook.office365.com/EWS.AccessAsUser.All offline_access");
}

/// Issue #476: a Graph account signed in before Microsoft To Do was asked for keeps its mail.
/// Its refresh, refused with To Do's permission, is asked again without it; a refresh token
/// refused both ways is refused as before, and another account's refresh is asked once.
#[test]
fn a_sign_in_from_before_to_do_still_refreshes() {
    assert!(GRAPH_SCOPE.split(' ').any(|s| s == TASKS_PERMISSION), "{GRAPH_SCOPE}");
    let json = |status: &str, body: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    };
    let not_consented = r#"{"error":"invalid_grant","error_description":"AADSTS65001: The user or administrator has not consented"}"#;
    let (base, seen) = crate::http::tests::serve(vec![
        json("400 Bad Request", not_consented),
        json("200 OK", r#"{"access_token":"mail-only","expires_in":3600}"#),
        json("400 Bad Request", not_consented),
        json("400 Bad Request", r#"{"error":"invalid_grant","error_description":"AADSTS70008: expired"}"#),
        json("400 Bad Request", r#"{"error":"invalid_grant"}"#),
    ]);
    let graph = Provider { scope: GRAPH_SCOPE.into(), ..local(&format!("{base}/token")) };
    assert_eq!(refresh(&graph, "r1").unwrap().access, "mail-only");
    assert!(matches!(refresh(&graph, "r2"), Err(NetError::Auth(m)) if m.contains("AADSTS65001")));
    assert!(matches!(refresh(&local(&format!("{base}/token")), "r3"), Err(NetError::Auth(_))));
    let seen = seen.join().unwrap();
    let tasks = crate::http::pct(TASKS_PERMISSION);
    let asked: Vec<bool> = seen.iter().map(|r| r.contains(&tasks)).collect();
    assert_eq!(asked, [true, false, true, false, false], "{seen:?}");
    assert!(seen[1].contains(&crate::http::pct("https://graph.microsoft.com/Mail.ReadWrite")), "{}", seen[1]);
}

/// Issue #476: a Graph sign-in refused with To Do's permission (an organisation that approved
/// MailCraft before it and lets no one else approve it) is asked again without it, and signs
/// in; refused again, it's refused. A sign-in that asks for no To Do is asked once.
#[test]
fn a_sign_in_refused_with_to_do_is_asked_again_without_it() {
    let json = |body: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes();
    let (base, seen) = crate::http::tests::serve(vec![json(r#"{"access_token":"mail-only","refresh_token":"r1","expires_in":3600}"#)]);
    let graph = Provider { scope: GRAPH_SCOPE.into(), ..local(&format!("{base}/token")) };
    let tasks = crate::http::pct(TASKS_PERMISSION);
    // The "browser": refused while To Do is asked for (or always), signed in otherwise.
    fn browser(opened: &mut Vec<String>, always: bool) -> impl FnMut(&str) -> std::result::Result<(), String> + '_ {
        move |url: &str| {
            opened.push(url.to_string());
            let params = query_params(url);
            let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let (redirect, state) = (get("redirect_uri"), get("state"));
            let refused = always || url.contains(&crate::http::pct(TASKS_PERMISSION));
            let answer = if refused { "error=access_denied" } else { "code=the-code" };
            std::thread::spawn(move || {
                let _ = crate::http::get(&format!("{redirect}?{answer}&state={state}"), 10_000);
            });
            Ok(())
        }
    }
    let mut opened = Vec::new();
    let t = authorize(&graph, "", &mut browser(&mut opened, false), Duration::from_secs(10)).unwrap();
    assert_eq!(t.access, "mail-only");
    assert_eq!(opened.iter().map(|u| u.contains(&tasks)).collect::<Vec<_>>(), [true, false], "{opened:?}");
    assert!(opened[1].contains(&crate::http::pct("https://graph.microsoft.com/Mail.ReadWrite")), "{}", opened[1]);
    let mut opened = Vec::new();
    assert!(
        matches!(authorize(&graph, "", &mut browser(&mut opened, true), Duration::from_secs(10)), Err(NetError::Auth(m)) if m.contains("access_denied"))
    );
    assert_eq!(opened.len(), 2);
    let mut opened = Vec::new();
    assert!(authorize(&local(&format!("{base}/token")), "", &mut browser(&mut opened, true), Duration::from_secs(10)).is_err());
    assert_eq!(opened.len(), 1);
    assert_eq!(seen.join().unwrap().len(), 1);
}

/// A provider whose endpoints are local test servers.
pub(crate) fn local(token_url: &str) -> Provider {
    Provider {
        id: "test".into(),
        name: "Test".into(),
        auth_url: "http://127.0.0.1:9/auth".into(),
        token_url: token_url.into(),
        scope: "mail".into(),
        client_id: "mailcraft-test".into(),
        client_secret: None,
        redirect: None,
    }
}

#[test]
fn pkce_and_helpers() {
    let (v, c) = pkce().unwrap();
    assert!(v.len() >= 43 && !v.contains(['+', '/', '=']));
    assert_eq!(c, b64url(ring::digest::digest(&ring::digest::SHA256, v.as_bytes()).as_ref()));
    // RFC 7636 appendix B.
    assert_eq!(
        b64url(ring::digest::digest(&ring::digest::SHA256, b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").as_ref()),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    assert_eq!(xoauth2("a@b.c", "tok"), mailcraft_model::base64::encode(b"user=a@b.c\x01auth=Bearer tok\x01\x01"));
    assert_eq!(query_params("/?code=4%2F0A&state=s+1"), vec![("code".to_string(), "4/0A".to_string()), ("state".into(), "s 1".into())]);
    assert_eq!(provider_for_host("IMAP.gmail.com"), Some("google"));
    assert_eq!(provider_for_host("outlook.office365.com"), Some("microsoft"));
    assert_eq!(provider_for_host("mail.example.org"), None);
    assert!(provider("nope").is_none());
    // A Google sign-in asks for the mail, the calendars and the contacts.
    let asked: Vec<&str> = GOOGLE_SCOPE.split(' ').collect();
    assert_eq!(asked, ["https://mail.google.com/", "https://www.googleapis.com/auth/calendar", "https://www.googleapis.com/auth/carddav"]);
    // Who signed in, from an ID token's claims.
    let token = |claims: &str| format!("e30.{}.sig", b64url(claims.as_bytes()));
    assert_eq!(
        id_token_user(&token(r#"{"preferred_username":"Zoe@Live.example","email":"zoe@outlook.example"}"#)).as_deref(),
        Some("zoe@outlook.example")
    );
    assert_eq!(id_token_user(&token(r#"{"preferred_username":"zoe@live.example"}"#)).as_deref(), Some("zoe@live.example"));
    assert_eq!(id_token_user(&token(r#"{"name":"Zoe"}"#)), None);
    for junk in ["", "a", "a.b.c", "a.!!!.c", "a.e30"] {
        assert_eq!(id_token_user(junk), None, "{junk}");
    }
}

#[test]
fn browser_sign_in_then_refresh() {
    let json = |status: &str, body: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    };
    let (base, seen) = crate::http::tests::serve(vec![
        json("200 OK", r#"{"access_token":"good-token","refresh_token":"r1","expires_in":3600}"#),
        json("200 OK", r#"{"access_token":"fresh","expires_in":3600}"#),
        json("400 Bad Request", r#"{"error":"invalid_grant"}"#),
    ]);
    let p = local(&format!("{base}/token"));
    // The "browser": follow the redirect with a code, after a stray request.
    let mut opened = String::new();
    let mut browser = |url: &str| -> std::result::Result<(), String> {
        opened = url.to_string();
        let params = query_params(url);
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let redirect = get("redirect_uri");
        let state = get("state");
        std::thread::spawn(move || {
            let _ = crate::http::get(&format!("{redirect}favicon.ico"), 100);
            let _ = crate::http::get(&format!("{redirect}?code=the-code&state={state}"), 10_000);
        });
        Ok(())
    };
    let t = authorize(&p, "zoe@x.example", &mut browser, Duration::from_secs(10)).unwrap();
    assert_eq!((t.access.as_str(), t.refresh.as_deref()), ("good-token", Some("r1")));
    assert!(opened.contains("code_challenge_method=S256") && opened.contains("login_hint=zoe%40x.example"), "{opened}");
    let t = refresh(&p, "r1").unwrap();
    // Expiry is wall-clock time (it goes on while the computer sleeps), a minute early.
    assert!((now_unix() + 3500..=now_unix() + 3540).contains(&t.expires_at), "{}", t.expires_at);
    assert!(!t.expired() && Tokens { expires_at: now_unix() - 1, ..t.clone() }.expired());
    assert_eq!((t.access.as_str(), t.refresh), ("fresh", None));
    assert!(matches!(refresh(&p, "revoked"), Err(NetError::Auth(m)) if m.contains("invalid_grant")));
    let seen = seen.join().unwrap();
    assert!(
        seen[0].contains("grant_type=authorization_code") && seen[0].contains("code=the-code") && seen[0].contains("code_verifier="),
        "{}",
        seen[0]
    );
    assert!(seen[1].contains("grant_type=refresh_token&refresh_token=r1"));
    // Both ask for the permissions again (a Microsoft token for IMAP alone can't send).
    assert!(seen[0].contains("scope=mail") && seen[1].contains("scope=mail"), "{}", seen[1]);
    // A denied sign-in is an error, not a hang.
    let mut deny = |url: &str| -> std::result::Result<(), String> {
        let params = query_params(url);
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (redirect, state) = (get("redirect_uri"), get("state"));
        std::thread::spawn(move || {
            let _ = crate::http::get(&format!("{redirect}?error=access_denied&state={state}"), 10_000);
        });
        Ok(())
    };
    assert!(matches!(authorize(&p, "", &mut deny, Duration::from_secs(10)), Err(NetError::Auth(m)) if m.contains("access_denied")));
}

/// A connection that sends nothing (a browser's speculative one) or half a line and goes
/// away is passed over: the redirect waiting behind it still signs in, and only its code counts.
#[test]
fn stray_connections_dont_fail_the_sign_in() {
    let json = r#"{"access_token":"good-token","refresh_token":"r1","expires_in":3600}"#;
    let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}", json.len());
    let (base, seen) = crate::http::tests::serve(vec![reply.into_bytes()]);
    let p = local(&format!("{base}/token"));
    let mut held = Vec::new();
    let mut browser = |url: &str| -> std::result::Result<(), String> {
        let params = query_params(url);
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (redirect, state) = (get("redirect_uri"), get("state"));
        let addr = redirect.trim_start_matches("http://").trim_end_matches('/').to_string();
        // Silent, and kept open until the sign-in is over.
        held.push(std::net::TcpStream::connect(&addr).map_err(|e| e.to_string())?);
        // Half a request line (with a code of its own), then gone.
        let mut half = std::net::TcpStream::connect(&addr).map_err(|e| e.to_string())?;
        half.write_all(b"GET /?code=stray-code&sta").map_err(|e| e.to_string())?;
        drop(half);
        std::thread::spawn(move || {
            let _ = crate::http::get(&format!("{redirect}?code=the-code&state={state}"), 10_000);
        });
        Ok(())
    };
    let started = Instant::now();
    let Signed::In(t) = authorize_with(&p, "", &mut browser, Duration::from_secs(10), Duration::from_millis(300), false).unwrap() else {
        panic!("refused")
    };
    assert_eq!(t.access, "good-token");
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    let seen = seen.join().unwrap();
    assert!(seen[0].contains("code=the-code") && !seen[0].contains("stray-code"), "{}", seen[0]);
    drop(held);
}

/// A browser's request is read to the end of its headers before it is answered (they come
/// in more than one read): answered and closed with part of it unread, the connection can
/// be reset and the page lost. Headers that never end don't hold the answer back for good.
#[test]
fn a_request_is_read_to_the_end_of_its_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let serve = |wait: Duration| {
        let listener = listener.try_clone().unwrap();
        std::thread::spawn(move || {
            let (sock, _) = listener.accept().unwrap();
            let line = request_line(&sock, wait);
            (&sock).write_all(b"answered").unwrap();
            line
        })
    };
    let server = serve(Duration::from_secs(30));
    let mut browser = TcpStream::connect(addr).unwrap();
    browser.write_all(b"GET /?code=c&state=s HTTP/1.1\r\nHost: 127.0.0.1\r\n").unwrap();
    // Nothing is answered while headers are still to come.
    browser.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
    let mut early = [0u8; 8];
    let e = browser.read(&mut early).unwrap_err();
    assert!(matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{e}");
    // The rest, several reads long, its empty line split in two.
    browser.write_all(format!("Cookie: {}\r\n\r", "c".repeat(5000)).as_bytes()).unwrap();
    browser.write_all(b"\n").unwrap();
    browser.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut answer = String::new();
    browser.read_to_string(&mut answer).unwrap();
    assert_eq!(answer, "answered");
    assert_eq!(server.join().unwrap().as_deref(), Some("GET /?code=c&state=s HTTP/1.1\r"));
    // Headers with no end: the line still counts, at the cap or when the time is up.
    for (wait, headers) in [(Duration::from_secs(30), "h".repeat(REQUEST_MAX)), (Duration::from_millis(200), "Host: x\r\n".to_string())] {
        let server = serve(wait);
        let mut browser = TcpStream::connect(addr).unwrap();
        browser.write_all(format!("GET / HTTP/1.1\n{headers}").as_bytes()).unwrap();
        assert_eq!(server.join().unwrap().as_deref(), Some("GET / HTTP/1.1"));
    }
    // And a line that is too long, or never whole, is still no request.
    for sent in ["G".repeat(REQUEST_LINE_MAX + 2) + "\n\n", "GET /?code=c".to_string()] {
        let server = serve(Duration::from_millis(200));
        let mut browser = TcpStream::connect(addr).unwrap();
        let _ = browser.write_all(sent.as_bytes());
        assert_eq!(server.join().unwrap(), None);
    }
}

/// Test hang, and what it brought to light: the sign-in service failing (HTTP 5xx or 429, or
/// RFC 6749's `server_error` and `temporarily_unavailable`) was taken for a refusal, which
/// asks to sign in again. It refused nothing: the connection is dropped and tried again
/// later. Its refusals (`invalid_grant`, `invalid_client`) still ask to sign in.
#[test]
fn a_failing_sign_in_service_refuses_nothing() {
    let answers = [
        ("503 Service Unavailable", r#"{"error":"temporarily_unavailable"}"#, false),
        ("500 Internal Server Error", r#"{"error":"server_error","error_description":"oops"}"#, false),
        ("502 Bad Gateway", "<html>down</html>", false),
        ("429 Too Many Requests", r#"{"error":"throttled"}"#, false),
        ("400 Bad Request", r#"{"error":"temporarily_unavailable"}"#, false),
        ("200 OK", r#"{"error":"server_error"}"#, false),
        ("400 Bad Request", r#"{"error":"invalid_grant","error_description":"revoked"}"#, true),
        ("401 Unauthorized", r#"{"error":"invalid_client"}"#, true),
    ];
    let reply = |status: &str, body: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
    };
    let (base, seen) = crate::http::tests::serve(answers.iter().map(|(status, body, _)| reply(status, body)).collect());
    let p = local(&format!("{base}/token"));
    for (status, body, refused) in answers {
        let e = refresh(&p, "r1").unwrap_err();
        assert_eq!(matches!(e, NetError::Auth(_)), refused, "{status} {body}: {e}");
        assert!(refused || e.is_fatal(), "dropped and tried again: {status} {body}: {e}");
    }
    assert_eq!(seen.join().unwrap().len(), answers.len());
}
