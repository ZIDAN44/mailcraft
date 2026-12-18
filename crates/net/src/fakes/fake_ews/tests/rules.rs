//! Issue #139 against the fake EWS server: the mailbox's Inbox rules on the server, read through
//! the account's worker as MailCraft's own rules where they can be, and changed without losing
//! what MailCraft can't say of the others.

use mailcraft_model::organize::{Condition, Rule, RuleAction, ServerRule, ServerRuleOp, ServerRules};

use super::*;

/// A rule as Outlook could make it: a subject's word, moved to `folder`, stopping there.
fn to_folder(name: &str, word: &str, folder: &str) -> String {
    format!(
        "<t:Rule xmlns:t=\"t\"><t:DisplayName>{name}</t:DisplayName><t:Priority>1</t:Priority><t:IsEnabled>true</t:IsEnabled>\
         <t:Conditions><t:ContainsSubjectStrings><t:String>{word}</t:String></t:ContainsSubjectStrings></t:Conditions>\
         <t:Actions><t:MoveToFolder><t:FolderId Id=\"{folder}\" ChangeKey=\"ck\"/></t:MoveToFolder><t:StopProcessingRules>true</t:StopProcessingRules></t:Actions></t:Rule>"
    )
}

/// One MailCraft can't say: forwarding, with an exception.
const FORWARD: &str = "<t:Rule xmlns:t=\"t\"><t:DisplayName>To my phone</t:DisplayName><t:Priority>2</t:Priority><t:IsEnabled>true</t:IsEnabled>\
     <t:Conditions><t:ContainsSenderStrings><t:String>boss</t:String></t:ContainsSenderStrings></t:Conditions>\
     <t:Exceptions><t:ContainsSubjectStrings><t:String>lunch</t:String></t:ContainsSubjectStrings></t:Exceptions>\
     <t:Actions><t:ForwardToRecipients><t:Address><t:EmailAddress>me@phone.example</t:EmailAddress></t:Address></t:ForwardToRecipients></t:Actions></t:Rule>";

struct Mailbox {
    pool: crate::worker::Pool,
    data: Arc<Mutex<Data>>,
    _server: Server,
}

/// A mailbox with an Inbox and a Projects folder, a rule moving to it and one forwarding, its
/// account online.
fn mailbox(name: &str, outlook_list: bool) -> Mailbox {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let projects = d.folder("Projects", None, None, "IPF.Note");
    d.add_rule(&to_folder("Invoices", "invoice", &projects));
    d.add_rule(FORWARD);
    d.outlook_rules = outlook_list;
    let server = serve(d);
    let data = server.data.clone();
    let store = Store::open(crate::data_files::scratch::scratch(&format!("ews-rules-{name}"))).unwrap();
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    Mailbox { pool, data, _server: server }
}

/// What the worker says of the rules after `job`: the rules, and why a change failed.
fn said(pool: &mut crate::worker::Pool, job: Job) -> (Option<ServerRules>, Option<String>) {
    pool.submit(job);
    let seen = until(pool, "the rules", |e| matches!(e, Event::ServerRules { .. }));
    match seen.into_iter().last() {
        Some(Event::ServerRules { rules, error, .. }) => (rules, error),
        other => panic!("{other:?}"),
    }
}

fn read(m: &mut Mailbox) -> ServerRules {
    let (rules, error) = said(&mut m.pool, Job::GetServerRules { account: "a1".into() });
    assert_eq!(error, None);
    rules.expect("the rules")
}

fn set(m: &mut Mailbox, ops: Vec<ServerRuleOp>, drop_outlook_list: bool) -> (Option<ServerRules>, Option<String>) {
    said(&mut m.pool, Job::SetServerRules { account: "a1".into(), ops, drop_outlook_list, keywords: Vec::new() })
}

/// The rules come in order, one MailCraft can say as its own (its folder by its path here), and
/// one it can't (forwarding, an exception), kept as it is.
#[test]
fn the_rules_on_the_server_are_read_as_mailcraft_can_say_them() {
    let mut m = mailbox("read", false);
    let rules = read(&mut m);
    assert!(!rules.outlook_list);
    let [invoices, forward] = rules.rules.as_slice() else { panic!("{rules:?}") };
    assert_eq!((invoices.name.as_str(), invoices.priority, invoices.enabled), ("Invoices", 1, true));
    let rule = invoices.rule.clone().expect("said as MailCraft's own");
    assert_eq!(rule.conditions, [Condition::Subject("invoice".into())]);
    assert_eq!(rule.actions, [RuleAction::MoveTo("Projects".into())]);
    assert!(rule.stop);
    assert_eq!(forward.name, "To my phone");
    assert_eq!(forward.rule, None, "forwarding and an exception: kept as it is");
}

/// A new rule made here goes to the server with its folder's id; one changed here is changed
/// there; one MailCraft can't say, turned off and renamed, keeps all it does byte for byte;
/// one deleted goes.
#[test]
fn rules_made_and_changed_here_go_to_the_server() {
    let mut m = mailbox("change", false);
    let rules = read(&mut m);
    let projects = m.data.lock().unwrap().by_name("Projects").map(|f| f.id.clone()).unwrap();
    let new = Rule {
        name: "Receipts".into(),
        enabled: true,
        account: None,
        conditions: vec![Condition::From("shop".into()), Condition::HasAttachment],
        match_all: true,
        actions: vec![RuleAction::MarkRead, RuleAction::MoveTo("Projects".into())],
        stop: false,
        sent: false,
    };
    let now = ServerRule { name: "Receipts".into(), priority: 3, enabled: true, rule: Some(new.clone()), ..Default::default() };
    let (after, error) = set(&mut m, vec![ServerRuleOp::Create { now }], false);
    assert_eq!(error, None);
    let after = after.unwrap();
    let made = after.rules.iter().find(|r| r.name == "Receipts").expect("made");
    assert_eq!(made.rule.as_ref().map(|r| (&r.conditions, &r.actions)), Some((&new.conditions, &new.actions)));
    assert!(m.data.lock().unwrap().rules.iter().any(|r| r.write("t").contains(&format!("Id=\"{projects}\""))), "moved by its folder's id");

    // Changed here: what it looks for.
    let was = after.rules.iter().find(|r| r.name == "Invoices").cloned().unwrap();
    let mut changed = was.clone();
    if let Some(r) = changed.rule.as_mut() {
        r.conditions = vec![Condition::Subject("bill".into())];
    }
    let (after, error) = set(&mut m, vec![ServerRuleOp::Set { was, now: changed }], false);
    assert_eq!(error, None);
    let after = after.unwrap();
    let invoices = after.rules.iter().find(|r| r.name == "Invoices").unwrap();
    assert_eq!(invoices.rule.as_ref().map(|r| r.conditions.clone()), Some(vec![Condition::Subject("bill".into())]));

    // One MailCraft can't say: off and renamed, all it does kept as it came.
    let was = rules.rules.iter().find(|r| r.name == "To my phone").cloned().unwrap();
    let actions_before =
        m.data.lock().unwrap().rules.iter().find(|r| r.text_of("DisplayName") == Some("To my phone")).unwrap().child("Actions").unwrap().write("t");
    let now = ServerRule { name: "To my old phone".into(), enabled: false, ..was.clone() };
    let (after, error) = set(&mut m, vec![ServerRuleOp::Set { was, now }], false);
    assert_eq!(error, None);
    let kept = after.unwrap().rules.into_iter().find(|r| r.name == "To my old phone").expect("renamed");
    assert!(!kept.enabled);
    let d = m.data.lock().unwrap();
    let on_server = d.rules.iter().find(|r| r.text_of("DisplayName") == Some("To my old phone")).unwrap();
    assert_eq!(on_server.child("Actions").unwrap().write("t"), actions_before, "forwarding kept as it was");
    assert!(on_server.child("Exceptions").is_some_and(|e| !e.kids.is_empty()), "the exception kept");
    drop(d);

    let (after, error) = set(&mut m, vec![ServerRuleOp::Delete { was: kept }], false);
    assert_eq!(error, None);
    assert!(after.unwrap().rules.iter().all(|r| r.name != "To my old phone"));
}

/// A rule moving mail to a special folder, named as Exchange names it.
const TO_DELETED: &str = "<t:Rule xmlns:t=\"t\"><t:DisplayName>Spam words</t:DisplayName><t:Priority>3</t:Priority><t:IsEnabled>true</t:IsEnabled>\
     <t:Conditions><t:ContainsSubjectStrings><t:String>prize</t:String></t:ContainsSubjectStrings></t:Conditions>\
     <t:Actions><t:MoveToFolder><t:DistinguishedFolderId Id=\"deleteditems\"/></t:MoveToFolder></t:Actions></t:Rule>";

/// The rules read before the account's folders were ever listed (an account just added, its
/// rules read before its first sync; here one that looks only when asked, so nothing syncs):
/// each rule moving mail to a folder is MailCraft's own, its folder by its path, and can be
/// edited. They were "made in another program", and stayed so for the session.
#[test]
fn rules_read_before_the_folders_are_listed_name_their_folders() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Deleted Items", None, Some("deleteditems"), "IPF.Note");
    let projects = d.folder("Projects", None, None, "IPF.Note");
    d.add_rule(&to_folder("Invoices", "invoice", &projects));
    d.add_rule(TO_DELETED);
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch("ews-rules-unlisted")).unwrap();
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    let account = AccountConfig { check_by_hand: true, ..account("a1", &server.url) };
    pool.submit(Job::Start { account, password: Some(Secret(PASSWORD.into())) });
    let (rules, error) = said(&mut pool, Job::GetServerRules { account: "a1".into() });
    assert_eq!(error, None);
    let rules = rules.expect("the rules");
    let moves = |name: &str| rules.rules.iter().find(|r| r.name == name).and_then(|r| r.rule.as_ref()).map(|r| r.actions.clone());
    assert_eq!(moves("Invoices"), Some(vec![RuleAction::MoveTo("Projects".into())]), "{rules:?}");
    assert_eq!(moves("Spam words"), Some(vec![RuleAction::MoveTo("Deleted Items".into())]), "{rules:?}");
}

/// A folder made in another program since the folders were listed, and a rule moving mail to it:
/// read here, the rule names it by its path (the folders listed again), as MailCraft's own.
#[test]
fn a_rule_to_a_folder_made_elsewhere_names_it() {
    let mut m = mailbox("made-elsewhere", false);
    {
        let mut d = m.data.lock().unwrap();
        let clients = d.folder("Clients", None, None, "IPF.Note");
        d.add_rule(&to_folder("Clients", "client", &clients));
    }
    let rules = read(&mut m);
    let clients = rules.rules.iter().find(|r| r.name == "Clients").expect("read");
    assert_eq!(clients.rule.as_ref().map(|r| r.actions.clone()), Some(vec![RuleAction::MoveTo("Clients".into())]), "{rules:?}");
}

/// Outlook's own copy of the rules beside the server's: a change isn't made until it's asked to
/// remove it, and the rules as they are come back with why; then it's made.
#[test]
fn outlooks_own_list_of_rules_is_removed_only_when_asked() {
    let mut m = mailbox("outlook", true);
    let rules = read(&mut m);
    assert!(rules.outlook_list);
    let was = rules.rules[0].clone();
    let now = ServerRule { enabled: false, ..was.clone() };
    let (back, error) = set(&mut m, vec![ServerRuleOp::Set { was: was.clone(), now: now.clone() }], false);
    assert!(error.is_some_and(|e| e.contains("Outlook")), "refused");
    assert!(back.is_some_and(|b| b.rules[0].enabled), "the rules as they are, unchanged");
    let (back, error) = set(&mut m, vec![ServerRuleOp::Set { was, now }], true);
    assert_eq!(error, None);
    let back = back.unwrap();
    assert!(!back.outlook_list && !back.rules[0].enabled);
}

/// Rules saved again by another program (Outlook gives each a new id) since they were read: a
/// change made with the old ones isn't made, and the rules come back as they are now.
#[test]
fn a_change_to_rules_changed_elsewhere_is_not_made() {
    let mut m = mailbox("elsewhere", false);
    let rules = read(&mut m);
    m.data.lock().unwrap().rules_saved_elsewhere();
    let was = rules.rules[0].clone();
    let (back, error) = set(&mut m, vec![ServerRuleOp::Delete { was }], false);
    assert!(error.is_some_and(|e| e.contains("another program")), "refused");
    let back = back.unwrap();
    assert_eq!(back.rules.len(), 2, "nothing deleted");
    assert!(back.rules.iter().all(|r| !rules.rules.iter().any(|old| old.id == r.id)), "read again, with the new ids");
    assert_eq!(m.data.lock().unwrap().rule_updates, 0);
}

/// A rule MailCraft can't say on a server can't be made from one that asks for it: refused
/// before anything is sent.
#[test]
fn a_rule_the_server_cant_hold_is_refused() {
    let mut m = mailbox("refused", false);
    let bulk = Rule {
        name: "Lists".into(),
        enabled: true,
        account: None,
        conditions: vec![Condition::Bulk],
        match_all: true,
        actions: vec![RuleAction::Flag],
        stop: false,
        sent: false,
    };
    let now = ServerRule { name: "Lists".into(), priority: 3, enabled: true, rule: Some(bulk), ..Default::default() };
    let (back, error) = set(&mut m, vec![ServerRuleOp::Create { now }], false);
    assert!(error.is_some_and(|e| e.contains("can't")), "refused");
    assert_eq!(back.map(|b| b.rules.len()), Some(2));
    assert_eq!(m.data.lock().unwrap().rule_updates, 0);
}

/// Issue #214: Outlook's "from people or public group" (`FromAddresses`, each address with its
/// name and kind), here two people, moved to a folder.
fn from_people(folder: &str) -> String {
    format!(
        "<t:Rule xmlns:t=\"t\"><t:DisplayName>From the team</t:DisplayName><t:Priority>3</t:Priority><t:IsEnabled>true</t:IsEnabled>\
         <t:Conditions><t:FromAddresses>\
         <t:Address><t:Name>Ana Silva</t:Name><t:EmailAddress>ana@team.example</t:EmailAddress><t:RoutingType>SMTP</t:RoutingType><t:MailboxType>OneOff</t:MailboxType></t:Address>\
         <t:Address><t:Name>Jun Park</t:Name><t:EmailAddress>/o=Team/ou=Exchange/cn=Recipients/cn=jun</t:EmailAddress><t:RoutingType>EX</t:RoutingType><t:MailboxType>Mailbox</t:MailboxType></t:Address>\
         </t:FromAddresses></t:Conditions>\
         <t:Actions><t:MoveToFolder><t:FolderId Id=\"{folder}\" ChangeKey=\"ck\"/></t:MoveToFolder><t:StopProcessingRules>true</t:StopProcessingRules></t:Actions></t:Rule>"
    )
}

/// Outlook's "sent to people or public group" and "with specific words in the subject", several
/// words: one of them, and one word, both to match.
const TO_ME_ABOUT: &str = "<t:Rule xmlns:t=\"t\"><t:DisplayName>Invoices to accounts</t:DisplayName><t:Priority>4</t:Priority><t:IsEnabled>true</t:IsEnabled>\
     <t:Conditions><t:ContainsSubjectStrings><t:String>invoice</t:String></t:ContainsSubjectStrings>\
     <t:SentToAddresses><t:Address><t:Name>Accounts</t:Name><t:EmailAddress>accounts@team.example</t:EmailAddress><t:RoutingType>SMTP</t:RoutingType></t:Address></t:SentToAddresses></t:Conditions>\
     <t:Actions><t:MarkAsRead>true</t:MarkAsRead></t:Actions></t:Rule>";

/// Several words in one condition: any of them.
const WORDS: &str = "<t:Rule xmlns:t=\"t\"><t:DisplayName>Orders</t:DisplayName><t:Priority>5</t:Priority><t:IsEnabled>true</t:IsEnabled>\
     <t:Conditions><t:ContainsSubjectStrings><t:String>order</t:String><t:String>shipped</t:String><t:String>delivery</t:String></t:ContainsSubjectStrings></t:Conditions>\
     <t:Actions><t:AssignCategories><t:String>Shopping</t:String></t:AssignCategories></t:Actions></t:Rule>";

/// The rule called `name` as the fake server keeps it.
fn kept(m: &Mailbox, name: &str) -> crate::ews::El {
    m.data.lock().unwrap().rules.iter().find(|r| r.text_of("DisplayName") == Some(name)).cloned().expect(name)
}

/// Issue #214: rules made in Outlook "from people", "sent to people" and with several words open
/// as MailCraft's own; an edit goes back changing only what was changed, each person it still
/// names as Outlook wrote them (their names and kinds, which MailCraft doesn't show).
#[test]
fn rules_made_in_outlook_from_people_open_and_keep_what_was_not_changed() {
    let mut m = mailbox("outlook-people", false);
    let projects = m.data.lock().unwrap().by_name("Projects").map(|f| f.id.clone()).unwrap();
    {
        let mut d = m.data.lock().unwrap();
        d.add_rule(&from_people(&projects));
        d.add_rule(TO_ME_ABOUT);
        d.add_rule(WORDS);
    }
    let rules = read(&mut m);
    let find = |rules: &ServerRules, name: &str| rules.rules.iter().find(|r| r.name == name).cloned().expect(name);
    let team = find(&rules, "From the team");
    let rule = team.rule.clone().expect("from people: said as MailCraft's own");
    assert_eq!(rule.conditions, [Condition::From("ana@team.example".into()), Condition::From("Jun Park".into())], "an Exchange address by its name");
    assert!(!rule.match_all, "from any of them");
    assert_eq!(rule.actions, [RuleAction::MoveTo("Projects".into())]);
    let to = find(&rules, "Invoices to accounts").rule.expect("sent to people: said as MailCraft's own");
    assert_eq!(to.conditions, [Condition::Subject("invoice".into()), Condition::To("accounts@team.example".into())]);
    assert!(to.match_all);
    let words = find(&rules, "Orders").rule.expect("several words: said as MailCraft's own");
    assert_eq!(words.conditions, ["order", "shipped", "delivery"].map(|w| Condition::Subject(w.into())));
    assert!(!words.match_all);

    // Marked read too: the people go back as Outlook wrote them.
    let conditions_before = kept(&m, "From the team").child("Conditions").unwrap().write("t");
    let now = ServerRule {
        rule: Some(Rule { actions: vec![RuleAction::MarkRead, RuleAction::MoveTo("Projects".into())], ..rule.clone() }),
        ..team.clone()
    };
    let (after, error) = set(&mut m, vec![ServerRuleOp::Set { was: team, now }], false);
    assert_eq!(error, None);
    let on_server = kept(&m, "From the team");
    assert_eq!(on_server.child("Conditions").unwrap().write("t"), conditions_before, "the people kept as they were");
    assert!(
        on_server.find("MarkAsRead").is_some() && on_server.find("FolderId").is_some_and(|f| f.attr("Id") == Some(projects.as_str())),
        "{}",
        on_server.write("t")
    );

    // The first person changed: the other kept as Outlook wrote them, the new one by address.
    let team = find(&after.unwrap(), "From the team");
    let jun = on_server.find("FromAddresses").unwrap().kids[1].write("t");
    let mut changed = team.rule.clone().unwrap();
    changed.conditions[0] = Condition::From("bo@team.example".into());
    let now = ServerRule { rule: Some(changed.clone()), ..team.clone() };
    let (after, error) = set(&mut m, vec![ServerRuleOp::Set { was: team, now }], false);
    assert_eq!(error, None);
    let on_server = kept(&m, "From the team");
    let people = on_server.find("FromAddresses").expect("still people").write("t");
    assert!(people.contains(&jun) && people.contains("bo@team.example") && !people.contains("ana@"), "{people}");
    let back = find(&after.unwrap(), "From the team").rule.unwrap();
    assert_eq!((back.conditions, back.match_all), (changed.conditions, false));

    // A word where a person was: words of the sender, as MailCraft's "From contains" says.
    let team = find(&read(&mut m), "From the team");
    let mut changed = team.rule.clone().unwrap();
    changed.conditions[0] = Condition::From("newsletter".into());
    let now = ServerRule { rule: Some(changed.clone()), ..team.clone() };
    let (after, error) = set(&mut m, vec![ServerRuleOp::Set { was: team, now }], false);
    assert_eq!(error, None);
    assert!(kept(&m, "From the team").find("ContainsSenderStrings").is_some() && kept(&m, "From the team").find("FromAddresses").is_none());
    assert_eq!(find(&after.unwrap(), "From the team").rule.unwrap().conditions, changed.conditions);

    // A word added to the subject's: any of them, the rest of the rule as it was.
    let orders = find(&read(&mut m), "Orders");
    let actions_before = kept(&m, "Orders").child("Actions").unwrap().write("t");
    let mut more = orders.rule.clone().unwrap();
    more.conditions.push(Condition::Subject("tracking".into()));
    let now = ServerRule { rule: Some(more.clone()), ..orders.clone() };
    let (after, error) = set(&mut m, vec![ServerRuleOp::Set { was: orders, now }], false);
    assert_eq!(error, None);
    assert_eq!(kept(&m, "Orders").child("Actions").unwrap().write("t"), actions_before);
    assert_eq!(find(&after.unwrap(), "Orders").rule.unwrap().conditions, more.conditions);
}

/// What can't be said as one of MailCraft's rules stays "made in another program": a person and
/// words of the sender both to match, and several people with another condition.
#[test]
fn rules_made_in_outlook_that_mailcraft_cant_say_stay_as_they_are() {
    let people = "<t:FromAddresses><t:Address><t:EmailAddress>a@x.example</t:EmailAddress></t:Address><t:Address><t:EmailAddress>b@x.example</t:EmailAddress></t:Address></t:FromAddresses>";
    for conditions in [
        "<t:ContainsSenderStrings><t:String>x</t:String></t:ContainsSenderStrings><t:FromAddresses><t:Address><t:EmailAddress>a@x.example</t:EmailAddress></t:Address></t:FromAddresses>".to_string(),
        format!("{people}<t:HasAttachments>true</t:HasAttachments>"),
        format!("<t:ContainsSubjectStrings><t:String>x</t:String></t:ContainsSubjectStrings>{people}"),
        "<t:FromAddresses><t:Address><t:EmailAddress> </t:EmailAddress></t:Address></t:FromAddresses>".to_string(),
    ] {
        let answer = format!(
            "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>\
             <Conditions>{conditions}</Conditions><Actions><MarkAsRead>true</MarkAsRead></Actions></Rule></InboxRules></GetInboxRulesResponse>"
        );
        let rules = crate::ews::read_rules_answer(&answer).unwrap();
        assert_eq!(rules.rules[0].rule, None, "{conditions}");
    }
}

/// The fuzz target's seed: its rules read (one said as MailCraft's own, one forwarding and with
/// an exception kept as it is), and the one MailCraft can say, written as it would be sent and
/// read back, is the same rule.
#[test]
fn a_rule_written_reads_back_the_same() {
    let seed = include_str!("../../../../../../fuzz/seeds/ews/rules.xml");
    let rules = crate::ews::read_rules_answer(seed).unwrap();
    assert!(rules.outlook_list);
    let [mine, theirs] = rules.rules.as_slice() else { panic!("{rules:?}") };
    assert!(theirs.rule.is_none() && theirs.in_error && !theirs.enabled);
    let rule = mine.rule.clone().expect("said as MailCraft's own");
    assert_eq!(rule.actions, [RuleAction::Categorize("Bills".into()), RuleAction::MarkRead, RuleAction::MoveTo("AAMk".into())]);
    let written = crate::ews::rule_written(&rule).unwrap();
    let again = format!(
        "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>{written}</Rule></InboxRules></GetInboxRulesResponse>"
    );
    let back = crate::ews::read_rules_answer(&again).unwrap();
    let back = back.rules[0].rule.clone().unwrap();
    assert_eq!((&back.conditions, &back.actions, back.stop), (&rule.conditions, &rule.actions, rule.stop));
    // Two folders or two categories aren't one rule on a server: refused, not one of them lost.
    let two = Rule { actions: vec![RuleAction::MoveTo("a".into()), RuleAction::MoveTo("b".into())], ..rule };
    assert!(crate::ews::rule_written(&two).is_err());
}

/// What the weekly fuzz run found: a folder id holding NULs, which XML doesn't allow, was read
/// with them and written back without them, so the rule sent wasn't the rule read. They're
/// left out as the answer is read, as a control given by a reference is.
#[test]
fn a_rule_with_what_xml_does_not_allow_reads_back_the_same() {
    let seed = include_str!("../../../../../../fuzz/seeds/ews/rules.xml");
    let found = seed.replace("Id=\"AAMk\"", "Id=\"\0\0\0 AAMk\"").replace(">invoice<", ">in&#1;voice\u{1}<");
    let rules = crate::ews::read_rules_answer(&found).unwrap();
    let rule = rules.rules[0].rule.clone().expect("said as MailCraft's own");
    assert_eq!(rule.conditions[0], Condition::Subject("invoice".into()), "{rule:?}");
    assert!(rule.actions.contains(&RuleAction::MoveTo(" AAMk".into())), "{rule:?}");
    let written = crate::ews::rule_written(&rule).unwrap();
    let again = format!(
        "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>{written}</Rule></InboxRules></GetInboxRulesResponse>"
    );
    let back = crate::ews::read_rules_answer(&again).unwrap();
    let back = back.rules[0].rule.clone().unwrap();
    assert_eq!((&back.conditions, &back.actions), (&rule.conditions, &rule.actions));
}

/// What the fuzz run found: damaged tags (quotes in them) give an element a name with a `>` in
/// it, or an attribute one with a quote. A rule's actions, kept to send back as they came, are
/// written with those names and read otherwise then (it stops no more; its folder is lost), so a
/// rule edited here would be sent as another. Such a rule isn't said as MailCraft's own; one
/// that is reads back edited, as the fuzz target checks.
#[test]
fn a_rule_that_reads_otherwise_written_back_is_kept_as_it_is() {
    let stops = "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>\
         <Conditions><ContainsSubjectStrings><String>invoice</String></ContainsSubjectStrings></Conditions><Actions><MarkAsRead>true</MarkAsRead>\
         <StopProcessingRules>true<x\"?><s>E</t:Actions>\"/></StopProcessingRules></Actions></Rule></InboxRules></GetInboxRulesResponse>";
    let rules = crate::ews::read_rules_answer(stops).unwrap();
    let [rule] = rules.rules.as_slice() else { panic!("{rules:?}") };
    assert_eq!(rule.rule, None, "{}", rule.raw);
    // Kept as it is: still turned on or off, moved or deleted as the server wrote it.
    assert!(rule.raw.contains("<t:Actions>"), "{}", rule.raw);
    for answer in [stops, include_str!("../../../../../../fuzz/seeds/ews/rules-damaged.xml")] {
        for r in crate::ews::read_rules_answer(answer).unwrap().rules {
            let Some(rule) = &r.rule else { continue };
            let mut changed = rule.clone();
            let Some(first) = changed.conditions.iter_mut().find(|c| !matches!(c, Condition::HasAttachment)) else { continue };
            *first = match first {
                Condition::From(_) => Condition::From("new@fuzz.example".into()),
                Condition::To(_) => Condition::To("new@fuzz.example".into()),
                _ => Condition::Subject("new".into()),
            };
            let written = crate::ews::rule_written_over(&r, &changed).unwrap();
            let again = format!(
                "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>{written}</Rule></InboxRules></GetInboxRulesResponse>"
            );
            let back = crate::ews::read_rules_answer(&again).unwrap().rules.remove(0).rule;
            assert_eq!(back.map(|b| b.conditions), Some(changed.conditions), "{written}");
        }
    }
}

/// A text of a rule's condition as one could be typed: no spaces at its ends.
fn typed() -> impl proptest::strategy::Strategy<Value = String> {
    "[a-z]([a-z0-9 .@_-]{0,8}[a-z0-9])?"
}

/// The one rule of a `GetInboxRules` answer holding `body` (its conditions and actions).
fn read_one(body: &str) -> Rule {
    let answer = format!(
        "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>{body}</Rule></InboxRules></GetInboxRulesResponse>"
    );
    crate::ews::read_rules_answer(&answer).unwrap().rules.remove(0).rule.expect("said as MailCraft's own")
}

/// Whether all of a rule's conditions must match: so with one alone, either way.
fn all_of(r: &Rule) -> bool {
    r.match_all || r.conditions.len() < 2
}

/// The fuzz target's seed of rules made in Outlook (issue #214): each is said as MailCraft's own,
/// and with its first text changed, written over the rule as it was read, reads as changed.
#[test]
fn the_seed_of_rules_made_in_outlook_reads_and_is_written_back() {
    let seed = include_str!("../../../../../../fuzz/seeds/ews/rules-people.xml");
    let rules = crate::ews::read_rules_answer(seed).unwrap();
    assert_eq!(rules.rules.len(), 3);
    for r in &rules.rules {
        let mut changed = r.rule.clone().unwrap_or_else(|| panic!("{} said as MailCraft's own", r.name));
        changed.conditions[0] = match &changed.conditions[0] {
            Condition::From(_) => Condition::From("new@x.example".into()),
            Condition::To(_) => Condition::To("new@x.example".into()),
            _ => Condition::Subject("new".into()),
        };
        let written = crate::ews::rule_written_over(r, &changed).unwrap();
        let back = read_one(&written);
        assert_eq!((&back.conditions, all_of(&back), &back.actions), (&changed.conditions, all_of(&changed), &changed.actions), "{written}");
    }
}
proptest::proptest! {
    /// Issue #214: a rule a server holds (each kind of condition once, all to match; or several
    /// texts of one kind, any of them) is written and reads back as it was.
    #[test]
    fn a_rule_written_reads_back_as_it_was(
        kinds in proptest::sample::subsequence(vec![0u8, 1, 2, 3], 1..=4),
        words in proptest::collection::vec(typed(), 1..5),
        any in proptest::prelude::any::<bool>(),
        stop in proptest::prelude::any::<bool>(),
    ) {
        let text = |k: u8, w: &String| match k % 4 {
            0 => Condition::To(w.clone()),
            1 => Condition::From(w.clone()),
            2 => Condition::Subject(w.clone()),
            _ => Condition::HasAttachment,
        };
        let conditions: Vec<Condition> = if any {
            words.iter().map(|w| text(kinds[0] % 3, w)).collect()
        } else {
            kinds.iter().zip(words.iter().cycle()).map(|(k, w)| text(*k, w)).collect()
        };
        let rule = Rule {
            name: "r".into(),
            enabled: true,
            account: None,
            conditions,
            match_all: !any,
            actions: vec![RuleAction::MarkRead],
            stop,
            sent: false,
        };
        let back = read_one(&crate::ews::rule_written(&rule).unwrap());
        proptest::prop_assert_eq!((&back.conditions, all_of(&back), &back.actions, back.stop), (&rule.conditions, all_of(&rule), &rule.actions, rule.stop));
    }

    /// Issue #214: a rule from (or sent to) people, made in Outlook, one of them changed here:
    /// it reads back as changed, and each person not changed is sent back as Outlook wrote them.
    #[test]
    fn a_rule_of_people_changed_keeps_the_others_as_they_came(
        people in proptest::collection::vec(("[a-z]{1,6}", "[A-C][a-z]?", proptest::prelude::any::<bool>()), 1..5),
        at in proptest::prelude::any::<proptest::sample::Index>(),
        new in proptest::prop_oneof!["[a-z]{1,6}@new\\.example", "[a-z]{1,8}"],
        sent_to in proptest::prelude::any::<bool>(),
    ) {
        let addresses: Vec<String> = people
            .iter()
            .map(|(user, name, ex)| match ex {
                true => format!("<t:Address><t:Name>{name}</t:Name><t:EmailAddress>/o=Org/cn={user}</t:EmailAddress><t:RoutingType>EX</t:RoutingType><t:MailboxType>Mailbox</t:MailboxType></t:Address>"),
                false => format!("<t:Address><t:Name>{name}</t:Name><t:EmailAddress>{user}@old.example</t:EmailAddress><t:RoutingType>SMTP</t:RoutingType><t:MailboxType>OneOff</t:MailboxType></t:Address>"),
            })
            .collect();
        let kind = if sent_to { "SentToAddresses" } else { "FromAddresses" };
        let body = format!(
            "<t:Conditions><t:{kind}>{}</t:{kind}></t:Conditions><t:Actions><t:MarkAsRead>true</t:MarkAsRead></t:Actions>",
            addresses.concat()
        );
        let answer = format!(
            "<GetInboxRulesResponse ResponseClass=\"Success\"><InboxRules><Rule><RuleId>x</RuleId><IsEnabled>true</IsEnabled>{body}</Rule></InboxRules></GetInboxRulesResponse>"
        );
        let was = crate::ews::read_rules_answer(&answer).unwrap().rules.remove(0);
        let mut changed = was.rule.clone().expect("said as MailCraft's own");
        let i = at.index(people.len());
        changed.conditions[i] = if sent_to { Condition::To(new.clone()) } else { Condition::From(new.clone()) };
        let written = crate::ews::rule_written_over(&was, &changed).unwrap();
        let back = read_one(&written);
        proptest::prop_assert_eq!((&back.conditions, all_of(&back)), (&changed.conditions, all_of(&changed)));
        if new.contains('@') {
            // Each person not changed, as they came, in their place in the order.
            let kept: Vec<&String> = addresses.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, a)| a).collect();
            let mut from = 0;
            for a in kept {
                let found = written[from..].find(a.as_str());
                proptest::prop_assert!(found.is_some(), "{} isn't in {}", a, written);
                from += found.unwrap_or(0) + a.len();
            }
        }
    }
}
