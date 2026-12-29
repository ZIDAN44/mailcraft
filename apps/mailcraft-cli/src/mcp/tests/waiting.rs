//! Tests: a call waiting for the window's answer, and what the client says meanwhile (issue #255).

use craft_control::ControlRequest;
use craft_control::server::{Hub, Waits as Held};
use std::sync::mpsc::Receiver;

use super::*;

/// MailCraft's window, as far as the control channel goes: what's asked of it comes on the
/// receiver, and a command is held as briefly as the window holds one.
struct Window;

impl craft_control::server::Protocol for Window {
    fn summary(&self, method: &str, _: &Value) -> craft_control::server::Summary {
        craft_control::server::Summary { what: method.into(), effect: Effect::Changes, command: None, steps: None, long: false }
    }
    fn document(&self) -> &'static str {
        "mailbox"
    }
    fn change_event(&self) -> &'static str {
        "mailbox.changed"
    }
    fn revision_method(&self) -> &'static str {
        "mailbox.revision"
    }
    fn docs(&self) -> &'static str {
        "docs/mcp.md"
    }
    fn capabilities(&self) -> Value {
        json!({})
    }
}

const PATIENCE: Duration = Duration::from_secs(20);

/// A window listening: how to connect to it, what it's asked, and what stops it.
fn window() -> (impl Fn() -> Connection, Receiver<ControlRequest>, craft_control::server::Stop) {
    let token = "0123456789abcdef0123456789abcdef";
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tx, asked) = std::sync::mpsc::channel();
    let hub = std::sync::Arc::new(Hub::new(Window, || {}, 1 << 20).with_waits(Held { short: Duration::from_millis(50), ..Held::default() }));
    let stop = hub.listen_stoppable(listener, token.into(), tx, false).unwrap();
    (move || Connection::new(app(), &address, Some(token)), asked, stop)
}

/// A client whose call `id` the server is at, that sends `said` next and closes when that's all.
fn at(id: u64) -> Client {
    let client = Client::default();
    client.at(&json!({"id": id, "method": "tools/call", "params": {"name": "x"}}));
    client.calling("x", &json!({}));
    client
}

/// The client sends `said`, and closes its side.
fn sends(client: &Client, said: &'static str) {
    drop(Ahead::of(said.as_bytes(), client.clone()).unwrap());
    let end = Instant::now() + PATIENCE;
    while !client.closed() {
        assert!(Instant::now() < end, "not heard");
        std::thread::sleep(Duration::from_millis(2));
    }
}

const CANCELS_2: &str = "{\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":2}}\n";

fn flag(c: Connection, client: &Client) -> Result<Value, String> {
    MailTools::ask_window(c, "engine.execute", json!({"command": "mail.flag"}), client, PATIENCE)
}

fn answers(request: &ControlRequest, result: &str) {
    request.reply.send(json!({"ok": true, "result": result})).unwrap();
}

/// A command waits for the user as long as they take, its answer the call's; and once the client
/// takes its call back meanwhile, the window is told, the call ends and the next one is asked.
#[test]
fn a_command_taken_back_is_taken_back_from_the_window() {
    let (connect, asked, stop) = window();
    // The user takes a while: allowed, the answer comes.
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(PATIENCE).unwrap();
        assert!(request.params.get("unattended").is_none());
        std::thread::sleep(Duration::from_millis(400));
        answers(&request, "flagged");
        asked
    });
    assert_eq!(flag(connect(), &Client::default()), Ok(json!("flagged")));
    let asked = user.join().unwrap();

    // The client takes the call back while the user is asked: `Ahead` hears it.
    let client = at(2);
    let heard = client.clone();
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(PATIENCE).unwrap();
        assert!(!request.ticket.is_cancelled());
        sends(&heard, CANCELS_2);
        let end = Instant::now() + PATIENCE;
        while !request.ticket.is_cancelled() {
            assert!(Instant::now() < end, "the window isn't told");
            std::thread::sleep(Duration::from_millis(5));
        }
        asked
    });
    assert_eq!(flag(connect(), &client), Err(TAKEN_BACK.into()));
    let asked = user.join().unwrap();

    // The window gone: said so.
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(PATIENCE).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        stop.stop();
        drop(request);
    });
    assert_eq!(flag(connect(), &Client::default()), Err(STOPPED.into()));
    user.join().unwrap();
}

/// Found in the review of #255: a call given up on left its request behind, and the next one got
/// its answer (or was never sent), the ones after it one behind. It's taken back, and the next
/// call has its own.
#[test]
fn a_call_given_up_on_leaves_nothing_for_the_next() {
    let (connect, asked, _stop) = window();
    let user = std::thread::spawn(move || {
        let first = asked.recv_timeout(PATIENCE).unwrap();
        let second = asked.recv_timeout(PATIENCE).unwrap();
        assert!(first.ticket.is_cancelled(), "its question goes");
        let _ = first.reply.send(json!({"ok": true, "result": "the first's"}));
        answers(&second, "the second's");
        asked
    });
    for method in ["engine.execute", "agents.read"] {
        let gives_up = MailTools::ask_window(connect(), method, json!({}), &Client::default(), Duration::from_millis(100));
        assert_eq!(gives_up, Err(NO_ANSWER.into()), "{method}");
        if method == "engine.execute" {
            assert_eq!(flag(connect(), &Client::default()), Ok(json!("the second's")));
        }
    }
    drop(user.join().unwrap());
}

/// A client that closed its side (a script, its calls piped in) has a command that ran and waits
/// for a server's answer go on until it comes, not cut off after two seconds; and one not run
/// yet is said to be asked for no one, for the window to put up no question.
#[test]
fn a_command_that_ran_is_answered_after_the_client_closed() {
    let (connect, asked, _stop) = window();
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(PATIENCE).unwrap();
        assert!(request.ticket.take(), "it runs");
        assert_eq!(request.params["unattended"], true);
        std::thread::sleep(Duration::from_millis(2600));
        answers(&request, "the server's rules");
        // A window too busy to look for longer than a client is waited for: it runs all the same.
        let request = asked.recv_timeout(PATIENCE).unwrap();
        assert_eq!(request.params["unattended"], true);
        std::thread::sleep(Duration::from_millis(2600));
        assert!(request.ticket.take(), "it isn't taken back");
        answers(&request, "flagged");
    });
    let client = at(1);
    sends(&client, "\n");
    assert_eq!(flag(connect(), &client), Ok(json!("the server's rules")));
    assert_eq!(flag(connect(), &client), Ok(json!("flagged")));
    user.join().unwrap();
}

/// Asked for before its client closed, and not run yet once it's gone: its question is taken back,
/// and it's asked for once more as for no one, to run if the user always allows it.
#[test]
fn a_command_is_asked_for_again_for_no_one_once_its_client_is_gone() {
    let (connect, asked, _stop) = window();
    let client = at(1);
    let closes = client.clone();
    let user = std::thread::spawn(move || {
        let first = asked.recv_timeout(PATIENCE).unwrap();
        assert!(first.params.get("unattended").is_none());
        sends(&closes, "\n");
        let again = asked.recv_timeout(PATIENCE).unwrap();
        assert!(first.ticket.is_cancelled() && !first.ticket.take(), "its question goes, and it won't run");
        assert_eq!(again.params["unattended"], true);
        assert!(again.ticket.take(), "it runs");
        answers(&again, "flagged");
        asked
    });
    assert_eq!(flag(connect(), &client), Ok(json!("flagged")));
    assert!(user.join().unwrap().try_recv().is_err(), "asked for no third time");
}

/// A command that ran by the time its call is taken back isn't said not to have.
#[test]
fn a_command_that_ran_isnt_said_to_be_taken_back() {
    let (connect, asked, _stop) = window();
    let client = at(2);
    let heard = client.clone();
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(PATIENCE).unwrap();
        assert!(request.ticket.take(), "it runs");
        sends(&heard, CANCELS_2);
        (request, asked)
    });
    assert_eq!(flag(connect(), &client), Err(RAN_ALREADY.into()));
    drop(user.join().unwrap());
}

/// Reading is taken back too: one under way in the window ends there, and one not begun, on its
/// own or in a batch, isn't.
#[test]
fn a_read_taken_back_isnt_read() {
    let (connect, asked, _stop) = window();
    let client = at(2);
    let heard = client.clone();
    let user = std::thread::spawn(move || {
        let request = asked.recv_timeout(PATIENCE).unwrap();
        sends(&heard, CANCELS_2);
        (request, asked)
    });
    assert_eq!(MailTools::ask_window(connect(), "agents.read", json!({}), &client, PATIENCE), Err(TAKEN_BACK.into()));
    let (request, _asked) = user.join().unwrap();
    assert!(request.ticket.is_cancelled());

    let (root, files) = sample("taken-back");
    settings(&root, json!({"agents": true}));
    let tools = MailTools::new(root.clone(), files);
    let client = tools.client.clone();
    let mut server = Server::new(INFO, tools);
    let batch = format!("[{},{}]\n", call(1, "list_accounts", json!({})), call(2, "list_accounts", Value::Null));
    sends(&client, CANCELS_2);
    let mut said = Vec::new();
    server.serve(Hears::new(batch.as_bytes(), AgentName::default(), client), &mut said).unwrap();
    let said: Value = serde_json::from_slice(&said).unwrap();
    let (first, second) = (text(&said[0]), text(&said[1]));
    assert!(!first.1 && first.0.contains("sample"), "{said}");
    assert_eq!(second, (TAKEN_BACK.to_string(), true));
    let _ = std::fs::remove_dir_all(&root);
}
