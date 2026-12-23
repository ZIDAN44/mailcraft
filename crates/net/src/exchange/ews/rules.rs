//! EWS: the mailbox's Inbox rules, kept and run by the server (issue #139; `GetInboxRules` and
//! `UpdateInboxRules`, MS-OXWSRULES): read as MailCraft's own rules where all of a rule can be
//! said as one, and changed without losing what MailCraft can't say of the others.

use mailcraft_model::organize::{Condition, Rule, RuleAction, ServerRule, ServerRuleOp, ServerRules};

use super::*;

/// Rules read at most.
const MAX_RULES: usize = 1000;
/// The most of a rule's conditions, exceptions and actions kept to send back as they came.
const MAX_RAW: usize = 64 * 1024;

/// How a rule's folder is told: by its id on the server, or by the name of a special folder.
pub enum RuleFolder<'a> {
    Id(&'a str),
    Distinguished(&'a str),
}

/// Why a rule set or deleted here isn't: another program changed the rules since they were read.
pub const CHANGED_ELSEWHERE: &str = "the rules were changed in another program meanwhile: they're read again";

impl Client {
    /// The mailbox's rules on the server; `folder_path` says the path here of a folder a rule
    /// names (`None`: one MailCraft doesn't list, and the rule is kept as it is).
    pub fn inbox_rules(&self, folder_path: &dyn Fn(RuleFolder<'_>) -> Option<String>) -> Result<ServerRules> {
        rules_in(&self.call("<m:GetInboxRules/>")?, folder_path)
    }

    /// Change the mailbox's rules on the server. A rule set or deleted is first checked against
    /// what the server has now: another program (Outlook saving its rules gives each a new id)
    /// may have changed it since it was read, and it's then left alone ([`CHANGED_ELSEWHERE`]).
    /// `folder_id` gives the server's id of a folder here (its path); `drop_outlook_list`
    /// removes Outlook's own copy of the rules, which the server won't change them beside.
    pub fn update_inbox_rules(
        &self,
        ops: &[ServerRuleOp],
        drop_outlook_list: bool,
        folder_path: &dyn Fn(RuleFolder<'_>) -> Option<String>,
        folder_id: &dyn Fn(&str) -> Option<String>,
    ) -> Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let now = self.inbox_rules(folder_path)?;
        let mut xml = String::new();
        for op in ops {
            if let ServerRuleOp::Set { was, .. } | ServerRuleOp::Delete { was } = op
                && !now.rules.iter().any(|r| r.id == was.id && r.raw == was.raw)
            {
                return Err(NetError::No(CHANGED_ELSEWHERE.into()));
            }
            xml.push_str(&match op {
                ServerRuleOp::Create { now } => format!("<t:CreateRuleOperation>{}</t:CreateRuleOperation>", rule_xml(None, now, None, folder_id)?),
                ServerRuleOp::Set { was, now } => {
                    format!("<t:SetRuleOperation>{}</t:SetRuleOperation>", rule_xml(Some(&was.id), now, Some(was), folder_id)?)
                }
                ServerRuleOp::Delete { was } => format!("<t:DeleteRuleOperation><t:RuleId>{}</t:RuleId></t:DeleteRuleOperation>", esc(&was.id)),
            });
        }
        let doc = self.call(&format!(
            "<m:UpdateInboxRules><m:RemoveOutlookRuleBlob>{drop_outlook_list}</m:RemoveOutlookRuleBlob><m:Operations>{xml}</m:Operations></m:UpdateInboxRules>"
        ))?;
        let answer = doc.find("UpdateInboxRulesResponse").ok_or_else(|| NetError::Protocol("no UpdateInboxRulesResponse".into()))?;
        if answer.attr("ResponseClass") == Some("Error") {
            let code = answer.text_of("ResponseCode").unwrap_or("");
            // What was wrong with the rule, as the server says it.
            let why = answer.find("RuleValidationError").and_then(|e| e.text_of("ErrorMessage")).or(answer.text_of("MessageText")).unwrap_or(code);
            return Err(NetError::No(match code {
                "ErrorOutlookRuleBlobExists" => "Outlook keeps its own copy of these rules: it has to be removed to change them here".into(),
                _ => why.to_string(),
            }));
        }
        Ok(())
    }
}

/// The rules in an answer to `GetInboxRules`.
fn rules_in(doc: &El, folder_path: &dyn Fn(RuleFolder<'_>) -> Option<String>) -> Result<ServerRules> {
    let answer = doc.find("GetInboxRulesResponse").ok_or_else(|| NetError::Protocol("no GetInboxRulesResponse".into()))?;
    check_message(answer)?;
    let outlook_list = answer.text_of("OutlookRuleBlobExists") == Some("true");
    let mut rules: Vec<ServerRule> = answer
        .child("InboxRules")
        .map(|l| l.children("Rule").take(MAX_RULES).filter_map(|r| read_rule(r, folder_path)).collect())
        .unwrap_or_default();
    rules.sort_by_key(|r| r.priority);
    Ok(ServerRules { outlook_list, rules, ..Default::default() })
}

/// The rules in an answer to `GetInboxRules` (its XML) as MailCraft reads them, each folder
/// named by its id (a special one by `@` and its name): what the fuzz target reads.
pub fn read_rules_answer(xml: &str) -> Result<ServerRules> {
    rules_in(&parse(xml), &|f| {
        Some(match f {
            RuleFolder::Id(id) => id.to_string(),
            RuleFolder::Distinguished(name) => format!("@{name}"),
        })
    })
}

/// A rule's conditions and actions as they're written to the server, each folder named by its
/// path: the fuzz target's round trip.
pub fn rule_written(rule: &Rule) -> Result<String> {
    what_it_does(rule, &|p| Some(p.to_string()))
}

/// A rule read from the server (`was`), changed here to `rule`, as its conditions and actions are
/// written back, each folder named by its path: the fuzz target's round trip of an edit.
pub fn rule_written_over(was: &ServerRule, rule: &Rule) -> Result<String> {
    written_over(rule, was, &|p| Some(p.to_string()))
}

/// A rule as the server gave it; `None` when it has no id, or holds more than is kept.
fn read_rule(el: &El, folder_path: &dyn Fn(RuleFolder<'_>) -> Option<String>) -> Option<ServerRule> {
    let id = el.text_of("RuleId").filter(|i| !i.is_empty())?.to_string();
    let flag = |name: &str| el.text_of(name) == Some("true");
    let raw: String = ["Conditions", "Exceptions", "Actions"].iter().filter_map(|n| el.child(n)).map(|p| p.write("t")).collect();
    if raw.len() > MAX_RAW {
        log::info!("an Inbox rule on the server holds more than MailCraft keeps: left out");
        return None;
    }
    let name: String = el.text_of("DisplayName").unwrap_or("").chars().take(256).collect();
    // What isn't changed in an edit is read again from `raw` and written back. Damaged XML (a
    // name with a quote or a `>` in it, written as it came) can read as another rule there, or
    // come back otherwise each time it's written: such a rule isn't said as MailCraft's own, or
    // an edit would send a rule that isn't the one shown.
    let again = parse(&raw);
    let steady = again.kids.iter().map(|p| p.write("t")).collect::<String>() == raw;
    let rule = as_rule(el, &name, folder_path).filter(|r| steady && same_doing(Some(r), as_rule(&again, &name, folder_path).as_ref()));
    Some(ServerRule {
        id,
        name,
        priority: el.text_of("Priority").and_then(|p| p.trim().parse().ok()).unwrap_or(u32::MAX),
        enabled: flag("IsEnabled"),
        in_error: flag("IsInError"),
        not_supported: flag("IsNotSupported"),
        rule,
        raw,
    })
}

/// The one string of a list of strings, when it holds exactly one.
fn one_string(el: &El) -> Option<String> {
    let mut strings = el.children("String");
    let s = strings.next()?.text.trim().to_string();
    (strings.next().is_none() && !s.is_empty()).then_some(s)
}

/// What a text condition looks at, as MailCraft's [`Condition`] says it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Looks {
    To,
    From,
    Subject,
}

impl Looks {
    fn condition(self, text: String) -> Condition {
        match self {
            Looks::To => Condition::To(text),
            Looks::From => Condition::From(text),
            Looks::Subject => Condition::Subject(text),
        }
    }
}

/// The server's conditions MailCraft reads as texts: what each looks at, and whether it holds
/// addresses (Outlook's "from people or public group" and "sent to people or public group",
/// issue #214) rather than words.
const TEXT_CONDITIONS: [(&str, Looks, bool); 5] = [
    ("ContainsRecipientStrings", Looks::To, false),
    ("ContainsSenderStrings", Looks::From, false),
    ("ContainsSubjectStrings", Looks::Subject, false),
    ("FromAddresses", Looks::From, true),
    ("SentToAddresses", Looks::To, true),
];

/// An address of `FromAddresses` or `SentToAddresses` as MailCraft says it: its email address,
/// or the name when the address isn't one people write (an Exchange directory path).
fn address_text(a: &El) -> Option<String> {
    let email = a.text_of("EmailAddress").unwrap_or("").trim();
    let name = a.text_of("Name").unwrap_or("").trim();
    let said = if email.contains('@') || name.is_empty() { email } else { name };
    (!said.is_empty()).then(|| said.to_string())
}

/// Whether `t` is an address a new entry of `FromAddresses` or `SentToAddresses` can be.
fn is_address(t: &str) -> bool {
    let t = t.trim();
    t.split_once('@').is_some_and(|(user, domain)| !user.is_empty() && !domain.is_empty()) && !t.chars().any(char::is_whitespace)
}

/// The texts of one of a rule's conditions, its words or its addresses, when it holds nothing
/// else and none of them is empty.
fn texts(el: &El, addresses: bool) -> Option<Vec<String>> {
    let texts: Vec<String> = if addresses {
        el.children("Address").map(address_text).collect::<Option<_>>()?
    } else {
        el.children("String").map(|s| Some(s.text.trim().to_string()).filter(|s| !s.is_empty())).collect::<Option<_>>()?
    };
    (!texts.is_empty() && texts.len() == el.kids.len()).then_some(texts)
}

/// A rule's conditions as MailCraft's, and whether all of them must match: each condition of
/// the server's one of MailCraft's, each of a kind of its own; several texts in one (any of them
/// matches, issue #214) only when it's the rule's one condition. `None` when it can't be said so.
fn conditions_of(el: &El) -> Option<(Vec<Condition>, bool)> {
    let mut read: Vec<(Option<Looks>, Vec<String>)> = Vec::new();
    for c in el.child("Conditions").map(|c| c.kids.as_slice()).unwrap_or_default() {
        let (looks, texts) = match c.name.as_str() {
            "HasAttachments" if c.text.trim() == "true" => (None, Vec::new()),
            name => {
                let (_, looks, addresses) = TEXT_CONDITIONS.iter().find(|(n, ..)| *n == name)?;
                (Some(*looks), texts(c, *addresses)?)
            }
        };
        // Two of a kind (words and addresses of the sender, say) both have to match: MailCraft
        // can't tell which of its conditions is which.
        if read.iter().any(|(l, _)| *l == looks) {
            return None;
        }
        read.push((looks, texts));
    }
    let any = match read.as_slice() {
        [(Some(_), texts)] => texts.len() > 1,
        _ if read.iter().any(|(_, t)| t.len() > 1) => return None,
        _ => false,
    };
    let conditions = read
        .into_iter()
        .flat_map(|(looks, texts)| match looks {
            Some(l) => texts.into_iter().map(|t| l.condition(t)).collect(),
            None => vec![Condition::HasAttachment],
        })
        .collect();
    Some((conditions, !any))
}

/// A rule as MailCraft's own, when all it does can be said so: its conditions as
/// [`conditions_of`] reads them, no exceptions, and each action one MailCraft has.
fn as_rule(el: &El, name: &str, folder_path: &dyn Fn(RuleFolder<'_>) -> Option<String>) -> Option<Rule> {
    if el.child("Exceptions").is_some_and(|e| !e.kids.is_empty()) {
        return None;
    }
    let (conditions, match_all) = conditions_of(el)?;
    let mut actions = Vec::new();
    let mut stop = false;
    for a in el.child("Actions").map(|a| a.kids.as_slice()).unwrap_or_default() {
        let on = a.text.trim() == "true";
        match a.name.as_str() {
            "StopProcessingRules" if on => stop = true,
            "Delete" if on => actions.push(RuleAction::Delete),
            "MarkAsRead" if on => actions.push(RuleAction::MarkRead),
            "AssignCategories" => actions.push(RuleAction::Categorize(one_string(a)?)),
            "MoveToFolder" => {
                let f = a.kids.first()?;
                let path = match (f.name.as_str(), f.attr("Id")) {
                    ("FolderId", Some(id)) => folder_path(RuleFolder::Id(id)),
                    ("DistinguishedFolderId", Some(id)) => folder_path(RuleFolder::Distinguished(id)),
                    _ => None,
                }?;
                actions.push(RuleAction::MoveTo(path));
            }
            _ => return None,
        }
    }
    if conditions.is_empty() || actions.is_empty() {
        return None;
    }
    Some(Rule {
        name: name.to_string(),
        enabled: el.text_of("IsEnabled") == Some("true"),
        account: None,
        conditions,
        match_all,
        actions,
        stop,
        sent: false,
    })
}

/// A rule's XML: its id (`None` for a new one), name, order and switch from `now`; what it does
/// from `now.rule` when it was changed here (or is new), else `was`'s as the server wrote it.
fn rule_xml(id: Option<&str>, now: &ServerRule, was: Option<&ServerRule>, folder_id: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    let body = match (was, &now.rule) {
        (Some(was), rule) if same_doing(rule.as_ref(), was.rule.as_ref()) => was.raw.clone(),
        (Some(was), Some(rule)) => written_over(rule, was, folder_id)?,
        (None, Some(rule)) => what_it_does(rule, folder_id)?,
        (_, None) => return Err(NetError::No("a new rule on the server needs a condition and an action".into())),
    };
    let id = id.map(|i| format!("<t:RuleId>{}</t:RuleId>", esc(i))).unwrap_or_default();
    Ok(format!(
        "<t:Rule>{id}<t:DisplayName>{}</t:DisplayName><t:Priority>{}</t:Priority><t:IsEnabled>{}</t:IsEnabled>{body}</t:Rule>",
        esc(now.name.trim()),
        now.priority.max(1),
        now.enabled
    ))
}

/// Whether two rules do the same (their name and switch aside, which the rule's own fields say).
fn same_doing(a: Option<&Rule>, b: Option<&Rule>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (&a.conditions, a.match_all, &a.actions, a.stop) == (&b.conditions, b.match_all, &b.actions, b.stop),
        (None, None) => true,
        _ => false,
    }
}

/// What a server rule can't do, said so.
fn cant(what: &str) -> NetError {
    NetError::No(format!("a rule on the server can't {what}"))
}

/// MailCraft's rule as a server rule's conditions and actions, in the order the schema has them.
/// What a server rule can't do (list mail, flagging, pinning…) is refused: the editor doesn't
/// offer it for one.
fn what_it_does(rule: &Rule, folder_id: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    Ok(format!("{}{}", conditions_xml(rule, None)?, actions_xml(rule, folder_id)?))
}

/// `rule`, changed here, written over `was` as the server had it (issue #214): of its
/// conditions, and of its actions, what wasn't changed goes back as the server wrote it, and the
/// addresses it named that are still named are kept as they came (their names and kinds, which
/// MailCraft doesn't show).
fn written_over(rule: &Rule, was: &ServerRule, folder_id: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    // Made in another program, all of it kept as it is: nothing here says what it does.
    let Some(old) = &was.rule else {
        return Err(NetError::No("this rule was made in another program: it can be turned on or off, moved or deleted here".into()));
    };
    let parts = parse(&was.raw);
    let conditions = match parts.child("Conditions") {
        Some(c) if (&old.conditions, old.match_all) == (&rule.conditions, rule.match_all) => c.write("t"),
        c => conditions_xml(rule, c)?,
    };
    // Read as MailCraft's own, a rule's exceptions are none: an empty list stays one.
    let exceptions = parts.child("Exceptions").map(|e| e.write("t")).unwrap_or_default();
    let actions = match parts.child("Actions") {
        Some(a) if (&old.actions, old.stop) == (&rule.actions, rule.stop) => a.write("t"),
        _ => actions_xml(rule, folder_id)?,
    };
    Ok(format!("{conditions}{exceptions}{actions}"))
}

/// `texts` as the addresses of `was` (a rule's `FromAddresses` or `SentToAddresses` as the
/// server wrote it) when each still is one: those it named as they came, a new one by its
/// address. `None` when `was` isn't there, or a text isn't an address: they're words then.
fn as_addresses(texts: &[&str], was: Option<&El>) -> Option<String> {
    let mut old: Vec<Option<(&El, String)>> = was?.children("Address").map(|a| address_text(a).map(|t| (a, t))).collect();
    let same = |slot: &Option<(&El, String)>, t: &str| slot.as_ref().is_some_and(|(_, said)| said == t.trim());
    // Each text by the person in its place first: two people can be said alike (one name).
    let mut kept: Vec<Option<&El>> =
        texts.iter().enumerate().map(|(i, t)| old.get_mut(i).filter(|s| same(s, t)).and_then(Option::take).map(|(a, _)| a)).collect();
    for (t, k) in texts.iter().zip(kept.iter_mut()).filter(|(_, k)| k.is_none()) {
        *k = old.iter_mut().find(|s| same(s, t)).and_then(Option::take).map(|(a, _)| a);
    }
    let mut out = String::new();
    for (t, kept) in texts.iter().zip(kept) {
        match kept {
            Some(a) => out.push_str(&a.write("t")),
            None if is_address(t) => {
                out.push_str(&format!("<t:Address><t:EmailAddress>{}</t:EmailAddress><t:RoutingType>SMTP</t:RoutingType></t:Address>", esc(t.trim())))
            }
            None => return None,
        }
    }
    Some(out)
}

/// A rule's conditions as the server's, in the schema's order: each kind once, all of them to
/// match; or several texts of one kind, the rule's only condition, any of them to match. A kind
/// `was` (the rule's conditions as the server had them) named by addresses is named so again.
fn conditions_xml(rule: &Rule, was: Option<&El>) -> Result<String> {
    let (mut to, mut from, mut subject, mut attachments) = (Vec::new(), Vec::new(), Vec::new(), false);
    for c in &rule.conditions {
        match c {
            Condition::To(t) => to.push(t.as_str()),
            Condition::From(t) => from.push(t.as_str()),
            Condition::Subject(t) => subject.push(t.as_str()),
            Condition::HasAttachment => attachments = true,
            Condition::AnyText(_) => return Err(cant("look at the sender, recipients and subject together")),
            Condition::Bulk => return Err(cant("tell list mail")),
            Condition::Every => return Err(cant("run on every message")),
            Condition::Feed(_) => return Err(cant("tell a news feed's items")),
            Condition::ListId(_) => return Err(cant("tell a mailing list by its List-Id")),
        }
    }
    let kinds = [&to, &from, &subject].iter().filter(|v| !v.is_empty()).count() + usize::from(attachments);
    if rule.match_all || rule.conditions.len() < 2 {
        if [&to, &from, &subject].iter().any(|v| v.len() > 1) {
            return Err(cant("have two conditions of one kind"));
        }
    } else if kinds > 1 {
        return Err(cant("match any one of conditions of different kinds"));
    }
    let strings =
        |name: &str, v: &[&str]| format!("<t:{name}>{}</t:{name}>", v.iter().map(|s| format!("<t:String>{}</t:String>", esc(s))).collect::<String>());
    let addressed = |name: &str, v: &[&str]| as_addresses(v, was.and_then(|w| w.child(name))).map(|a| format!("<t:{name}>{a}</t:{name}>"));
    let from_addresses = if from.is_empty() { None } else { addressed("FromAddresses", &from) };
    let to_addresses = if to.is_empty() { None } else { addressed("SentToAddresses", &to) };
    let mut conditions = String::new();
    if !to.is_empty() && to_addresses.is_none() {
        conditions.push_str(&strings("ContainsRecipientStrings", &to));
    }
    if !from.is_empty() && from_addresses.is_none() {
        conditions.push_str(&strings("ContainsSenderStrings", &from));
    }
    if !subject.is_empty() {
        conditions.push_str(&strings("ContainsSubjectStrings", &subject));
    }
    conditions.push_str(&from_addresses.unwrap_or_default());
    if attachments {
        conditions.push_str("<t:HasAttachments>true</t:HasAttachments>");
    }
    conditions.push_str(&to_addresses.unwrap_or_default());
    if conditions.is_empty() {
        return Err(cant("run without a condition"));
    }
    Ok(format!("<t:Conditions>{conditions}</t:Conditions>"))
}

/// A rule's actions as the server's, in the schema's order.
fn actions_xml(rule: &Rule, folder_id: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    let strings = |s: &str| format!("<t:String>{}</t:String>", esc(s));
    let (mut category, mut delete, mut read, mut move_to) = (None, false, false, None);
    for a in &rule.actions {
        match a {
            RuleAction::Categorize(c) => {
                if category.replace(strings(c)).is_some() {
                    return Err(cant("give two categories"));
                }
            }
            RuleAction::Delete => delete = true,
            RuleAction::MarkRead => read = true,
            RuleAction::MoveTo(path) => {
                let id = folder_id(path).ok_or_else(|| NetError::No(format!("there is no folder {path} on the server")))?;
                if move_to.replace(format!("<t:FolderId Id=\"{}\"/>", esc(&id))).is_some() {
                    return Err(cant("move mail to two folders"));
                }
            }
            RuleAction::MoveToRole(role) => {
                let known = SPECIAL.iter().find(|(_, r)| r == role).map(|(n, _)| *n).or(matches!(role, FolderRole::Archive).then_some("archive"));
                let known = known.ok_or_else(|| cant("move mail to that folder"))?;
                if move_to.replace(format!("<t:DistinguishedFolderId Id=\"{known}\"/>")).is_some() {
                    return Err(cant("move mail to two folders"));
                }
            }
            RuleAction::MoveToAccount { .. } => return Err(cant("move mail into another account")),
            RuleAction::CopyTo { .. } => return Err(cant("copy mail")),
            RuleAction::Flag => return Err(cant("flag mail")),
            RuleAction::Pin => return Err(cant("pin mail")),
        }
    }
    let mut actions = String::new();
    if let Some(c) = category {
        actions.push_str(&format!("<t:AssignCategories>{c}</t:AssignCategories>"));
    }
    if delete {
        actions.push_str("<t:Delete>true</t:Delete>");
    }
    if read {
        actions.push_str("<t:MarkAsRead>true</t:MarkAsRead>");
    }
    if let Some(m) = move_to {
        actions.push_str(&format!("<t:MoveToFolder>{m}</t:MoveToFolder>"));
    }
    if rule.stop {
        actions.push_str("<t:StopProcessingRules>true</t:StopProcessingRules>");
    }
    if actions.is_empty() || actions == "<t:StopProcessingRules>true</t:StopProcessingRules>" {
        return Err(cant("run without an action"));
    }
    Ok(format!("<t:Actions>{actions}</t:Actions>"))
}
