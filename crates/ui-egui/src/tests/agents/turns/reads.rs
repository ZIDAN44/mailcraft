//! Mail read for an agent on a thread of its own: the window goes on meanwhile, and answers once
//! it's back.

use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::*;

/// Services that keep the work handed to the agents' lane, for the test to run when it says.
struct Held(Arc<Mutex<Vec<crate::Work>>>);

impl crate::Services for Held {
    stub_services!();
    fn background(&mut self, lane: crate::Lane, work: crate::Work) -> Result<(), crate::Work> {
        if lane != crate::Lane::Agents {
            return Err(work);
        }
        self.0.lock().unwrap().push(work);
        Ok(())
    }
    fn has_background(&self) -> bool {
        true
    }
}

/// The window with agents let in, and what its lane was handed.
fn held(name: &str) -> (MailApp, Arc<Mutex<Vec<crate::Work>>>) {
    let (mut a, _) = app(name);
    let work = Arc::new(Mutex::new(Vec::new()));
    a.services = Box::new(Held(work.clone()));
    a.session.prefs.agents = true;
    (a, work)
}

fn ask(a: &mut MailApp, tool: &str, args: Value) -> AgentAnswer {
    a.agent_request("agents.read", &json!({"tool": tool, "args": args, "agent": "reader"}))
}

fn asked(a: &mut MailApp, tool: &str, args: Value) -> u64 {
    match ask(a, tool, args) {
        AgentAnswer::Asking(ticket) => ticket,
        now => panic!("{now:?}"),
    }
}

/// Runs what the lane was handed.
fn run(work: &Mutex<Vec<crate::Work>>) {
    let work = std::mem::take(&mut *work.lock().unwrap());
    work.into_iter().for_each(|w| (w.run)());
}

/// A search held the window for as long as it took: it's read on the lane now, and the user is
/// asked nothing. Which agent read what is noted as before, and it's not read twice.
#[test]
fn mail_is_read_on_the_agents_lane() {
    let (mut a, work) = held("agents-reads");
    let ctx = egui::Context::default();
    let ticket = asked(&mut a, "search_mail", json!({"query": "from:ana"}));
    a.agents_reads_begin(&ctx);
    a.agents_reads_begin(&ctx);
    assert_eq!(work.lock().unwrap().len(), 1, "handed over once");
    assert!(!a.agents_waiting() && a.agent_decisions().is_empty(), "nothing for the user to answer");
    assert_eq!(a.agents_log().count(), 0);
    // Another agent asks meanwhile: this one's reading stays noted as its own.
    let _ = a.agent_request("ui.inspect", &json!({"agent": "other"}));
    run(&work);
    let answers = a.agent_decisions();
    let [(t, Ok(found))] = answers.as_slice() else { panic!("{answers:?}") };
    assert!(*t == ticket && found["found"].as_u64() > Some(0), "{found}");
    let mut noted: Vec<(String, String)> = a.agents_log().map(|l| (l.agent.clone(), l.what.clone())).collect();
    noted.sort();
    assert_eq!(noted, [("other".into(), "inspect".into()), ("reader".to_string(), "search_mail".to_string())]);
    assert!(a.agent_decisions().is_empty());
    // Its next page, and what's in memory: at once.
    assert!(matches!(ask(&mut a, "search_mail", json!({"query": "from:ana", "offset": 1})), AgentAnswer::Now(Ok(_))));
    assert!(matches!(ask(&mut a, "list_accounts", json!({})), AgentAnswer::Now(Ok(_))));
}

/// One the agent cancelled is told to end and answered to no one; turned off, none is answered
/// with what was read; and only so many go on at once.
#[test]
fn a_reading_not_waited_for_ends() {
    let (mut a, work) = held("agents-reads-cancelled");
    let ctx = egui::Context::default();
    let ticket = asked(&mut a, "read_messages", json!({"keys": ["x"]}));
    a.agents_reads_begin(&ctx);
    assert!(a.agent_withdraw(ticket) && !a.agent_withdraw(ticket));
    assert!(work.lock().unwrap()[0].cancelled.load(std::sync::atomic::Ordering::Acquire));
    run(&work);
    assert!(a.agent_decisions().is_empty() && a.agents_log().count() == 0);

    let ticket = asked(&mut a, "search_mail", json!({"query": "the"}));
    a.agents_reads_begin(&ctx);
    run(&work);
    a.session.prefs.agents = false;
    assert_eq!(a.agent_decisions(), [(ticket, Err(crate::AGENTS_OFF.to_string()))]);
    a.session.prefs.agents = true;
    let ticket = asked(&mut a, "search_mail", json!({"query": "the"}));
    a.agents_reads_begin(&ctx);
    a.agents_refuse_all("closed");
    run(&work);
    assert_eq!(a.agent_decisions(), [(ticket, Err("closed".to_string()))]);

    for n in 0..8 {
        asked(&mut a, "search_mail", json!({"query": format!("word{n}")}));
    }
    let AgentAnswer::Now(Err(e)) = ask(&mut a, "search_mail", json!({"query": "word9"})) else { panic!("one too many") };
    assert!(e.contains("under way"), "{e}");
}

/// One cancelled while it waited for its turn isn't read: asked for and cancelled over and over,
/// they'd have kept every other reading waiting.
#[test]
fn a_reading_cancelled_before_its_turn_is_never_read() {
    let (mut a, work) = held("agents-reads-never");
    let ctx = egui::Context::default();
    let AgentAnswer::Now(Ok(accounts)) = ask(&mut a, "list_accounts", json!({})) else { panic!("read") };
    assert!(accounts[0]["folders"].is_array());
    let read = |a: &MailApp| a.session.store.as_ref().map(|s| s.reads());
    let before = read(&a);
    for _ in 0..20 {
        let ticket = asked(&mut a, "search_mail", json!({"query": "zzqq"}));
        a.agents_reads_begin(&ctx);
        assert!(a.agent_withdraw(ticket));
    }
    run(&work);
    assert_eq!(read(&a), before, "nothing read for no one");
    let ticket = asked(&mut a, "search_mail", json!({"query": "zzqq"}));
    a.agents_reads_begin(&ctx);
    run(&work);
    assert!(read(&a) > before && matches!(a.agent_decisions().as_slice(), [(t, Ok(_))] if *t == ticket));
}

/// Time runs from when its turn comes: past 20 seconds it's told to end with what it has, and one
/// that doesn't end is answered without it.
#[test]
fn a_long_reading_ends_with_what_it_has() {
    let (mut a, work) = held("agents-reads-long");
    let ctx = egui::Context::default();
    let ticket = asked(&mut a, "search_mail", json!({"query": "zzqq"}));
    a.agents_reads_begin(&ctx);
    let told = work.lock().unwrap()[0].cancelled.clone();
    let told = || told.load(std::sync::atomic::Ordering::Acquire);
    a.session.clock.now += 600;
    assert!(a.agent_decisions().is_empty() && !told(), "waiting its turn");
    // On its lane, it reads until it's told.
    let run = work.lock().unwrap().remove(0).run;
    let lane = std::thread::spawn(run);
    lane.join().unwrap();
    let answers = a.agent_decisions();
    assert!(matches!(answers.as_slice(), [(t, Ok(_))] if *t == ticket), "{answers:?}");

    // One the parser never comes back from.
    let ticket = asked(&mut a, "search_mail", json!({"query": "zzqqq"}));
    a.agents_reads_begin(&ctx);
    let told = work.lock().unwrap()[0].cancelled.clone();
    a.agents_reads_started_for_test();
    assert!(a.agent_decisions().is_empty());
    a.session.clock.now += 20;
    assert!(a.agent_decisions().is_empty() && told.load(std::sync::atomic::Ordering::Acquire), "told to end");
    a.session.clock.now += 30;
    let answers = a.agent_decisions();
    assert!(matches!(answers.as_slice(), [(t, Err(e))] if *t == ticket && e.contains("too long")), "{answers:?}");
}

/// A command run already, a server's answer to it awaited, when agents are turned off: its agent
/// waited on, never answered; it isn't told as one that wasn't run.
#[test]
fn a_command_run_and_not_settled_is_answered_as_agents_are_turned_off() {
    let (mut a, _) = app("agents-settling-off");
    a.session.prefs.agents = true;
    a.session.prefs.agents_run = true;
    let exchange = json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"});
    let id = a.session.run("account.add", &exchange).unwrap()["account"].clone();
    let rules = json!({"command": "rules.server", "params": {"account": id}});
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &rules) else { panic!("asked about, or awaited") };
    a.agent_decide(ticket, true, false);
    assert!(a.agent_decisions().is_empty(), "the server's answer awaited");
    a.agents_refuse_all("agents were turned off");
    let answers = a.agent_decisions();
    let [(t, Err(e))] = answers.as_slice() else { panic!("{answers:?}") };
    assert!(*t == ticket && e.starts_with("it was run") && e.ends_with("agents were turned off"), "{e}");
}
