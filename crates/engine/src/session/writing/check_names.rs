//! Check Names (issue #211), as Outlook's: the names typed in the message's To, Cc and Bcc that
//! aren't addresses, looked up among the people the user writes with and has saved, and in the
//! organisation's directory (Exchange's). One person is put in; several are offered to pick from
//! ([`Session::pick_name`]); none is said; a directory still being asked is said too, and the
//! window asks again once it answers.

use std::collections::HashMap;

use mailcraft_model::addr::check_names::{self, MAX_PEOPLE};
use serde_json::{Value, json};

use super::*;

/// The recipient boxes, as Check Names says them.
const FIELDS: [&str; 3] = ["to", "cc", "bcc"];

impl Session {
    /// Check the names typed in the message being written: how many were put in, those with
    /// several people to pick from, those found nowhere, and those a directory is still asked
    /// about.
    pub fn check_names(&mut self) -> CmdResult {
        let c = self.composing_mut()?;
        if c.sending {
            return Err(CmdError::Disabled("the message is being sent".into()));
        }
        let texts = [c.to.clone(), c.cc.clone(), c.bcc.clone()];
        let found = self.look_up_names(&texts);
        let (mut resolved, mut several, mut none, mut pending) = (0usize, Vec::new(), Vec::new(), Vec::new());
        let mut after: Vec<Option<String>> = Vec::new();
        for (field, text) in FIELDS.iter().zip(texts.iter()) {
            let checked = check_names::check_names_waiting(text, |t| found.get(t).cloned().unwrap_or_default(), |t| self.directory_pending(t));
            resolved = resolved.saturating_add(checked.resolved);
            for u in checked.unresolved {
                if self.directory_pending(&u.typed) {
                    pending.push(json!({"field": field, "typed": u.typed}));
                } else if !u.people.is_empty() {
                    let people: Vec<Value> = u.people.iter().map(|p| json!({"name": p.name, "email": p.email})).collect();
                    several.push(json!({"field": field, "typed": u.typed, "people": people}));
                } else {
                    none.push(json!({"field": field, "typed": u.typed}));
                }
            }
            after.push((checked.resolved > 0).then_some(checked.field));
        }
        let c = self.composing_mut()?;
        // Only a box with someone put in changes: the others stay as typed.
        for (field, text) in [&mut c.to, &mut c.cc, &mut c.bcc].into_iter().zip(after) {
            if let Some(text) = text {
                *field = text;
            }
        }
        Ok(json!({"resolved": resolved, "several": several, "none": none, "pending": pending}))
    }

    /// Check the names typed in a box of people elsewhere than a message (a meeting's guests,
    /// issue #253), as [`Session::check_names`] checks a message's: the box's text with each one
    /// found put in, and the names with several people, none, or a directory still asked.
    pub fn check_names_in(&mut self, text: &str) -> CmdResult {
        let found = self.look_up_names(&[text.to_string()]);
        let checked = check_names::check_names_waiting(text, |t| found.get(t).cloned().unwrap_or_default(), |t| self.directory_pending(t));
        let (mut several, mut none, mut pending) = (Vec::new(), Vec::new(), Vec::new());
        for u in checked.unresolved {
            if self.directory_pending(&u.typed) {
                pending.push(json!({"typed": u.typed}));
            } else if !u.people.is_empty() {
                let people: Vec<Value> = u.people.iter().map(|p| json!({"name": p.name, "email": p.email})).collect();
                several.push(json!({"typed": u.typed, "people": people}));
            } else {
                none.push(json!({"typed": u.typed}));
            }
        }
        let text = if checked.resolved > 0 { checked.field } else { text.to_string() };
        Ok(json!({"text": text, "resolved": checked.resolved, "several": several, "none": none, "pending": pending}))
    }

    /// The people Check Names offers for `typed`, as it last looked them up (no directory is asked
    /// again).
    fn offered_for(&mut self, typed: &str) -> Vec<EmailAddress> {
        self.ensure_contacts();
        self.people_for(typed.trim())
    }

    /// The people the address book, as it's counted now, and the directories' answers have for
    /// `typed`.
    fn people_for(&self, typed: &str) -> Vec<EmailAddress> {
        let known = self.contacts.as_ref().map(|b| b.suggest(typed, MAX_PEOPLE, self.clock.now)).unwrap_or_default();
        known.into_iter().map(|c| c.address).chain(self.directory_people(typed)).collect()
    }

    /// Count the address book if it isn't, for [`Session::recipients_after`] to find who Check
    /// Names would.
    pub fn ready_names(&mut self) {
        self.ensure_contacts();
    }

    /// To, Cc and Bcc of the message being written as `command` (`compose.update`,
    /// `compose.pickName`, `compose.checkNames`, `compose.expandGroup`,
    /// `compose.hideRecipients`) with `params` would leave them, for an AI
    /// agent's question to say. `None` when it would be refused.
    pub fn recipients_after(&self, command: &str, params: &Value) -> Option<[String; 3]> {
        let c = self.compose.as_ref()?;
        let now = [c.to.clone(), c.cc.clone(), c.bcc.clone()];
        let given = |k: &str| params.get(k).and_then(Value::as_str);
        match command {
            "compose.update" => {
                let mut after = now;
                for (text, new) in after.iter_mut().zip(FIELDS.map(given)) {
                    if let Some(new) = new {
                        *text = new.to_string();
                    }
                }
                Some(after)
            }
            "compose.pickName" => {
                let field = given("field")?;
                let person = EmailAddress { name: given("name").unwrap_or_default().to_string(), email: given("email")?.to_string() };
                let mut after = now;
                let text = after.get_mut(FIELDS.iter().position(|f| *f == field)?)?;
                *text = check_names::pick(text, given("typed")?, &person)?;
                Some(after)
            }
            "compose.hideRecipients" => self.recipients_hidden().ok(),
            "compose.expandGroup" => {
                let field = given("field")?;
                let (text, _) = self.group_expanded(field, given("address")?).ok()?;
                let mut after = now;
                *after.get_mut(FIELDS.iter().position(|f| *f == field)?)? = text;
                Some(after)
            }
            "compose.checkNames" => Some(now.map(|text| {
                let checked = check_names::check_names_waiting(&text, |t| self.people_for(t), |t| self.directory_waits(t));
                if checked.resolved > 0 { checked.field } else { text }
            })),
            _ => None,
        }
    }

    /// The people each name typed in `texts` that isn't an address yet could be: asked of the
    /// directories first (a short one too: it's asked for; one they answered lately isn't asked
    /// again), then looked up as the boxes' suggestions are.
    fn look_up_names(&mut self, texts: &[String]) -> HashMap<String, Vec<EmailAddress>> {
        let mut typed: Vec<String> = Vec::new();
        for t in texts {
            for u in check_names::check_names(t, |_| Vec::new()).unresolved {
                if !typed.contains(&u.typed) {
                    typed.push(u.typed);
                }
            }
        }
        self.ensure_contacts();
        let mut found: HashMap<String, Vec<EmailAddress>> = HashMap::new();
        for t in &typed {
            self.ask_directory(t, true, false);
            found.insert(t.clone(), self.people_for(t));
        }
        found
    }

    /// The person picked for a name Check Names offered several for: put in where `typed` was in
    /// the box `field` (`to`, `cc` or `bcc`).
    pub fn pick_name(&mut self, field: &str, typed: &str, person: &EmailAddress) -> CmdResult {
        if !person.is_valid() {
            return Err(CmdError::Params(format!("`{}` isn't an address", person.email)));
        }
        // An AI agent's is one Check Names offered for it (found in the twenty-fifth review: any
        // address went in a recipient's place).
        if self.for_agent.get() && !self.offered_for(typed).iter().any(|p| p.email.eq_ignore_ascii_case(person.email.trim())) {
            return Err(CmdError::Params(format!("`{}` isn't one of the people Check Names offered for “{typed}”", person.email)));
        }
        let c = self.composing_mut()?;
        let text = match field {
            "to" => &mut c.to,
            "cc" => &mut c.cc,
            "bcc" => &mut c.bcc,
            other => return Err(CmdError::Params(format!("`{other}` isn't to, cc or bcc"))),
        };
        let picked = check_names::pick(text, typed, person).ok_or_else(|| CmdError::Disabled(format!("“{typed}” isn't in the box any more")))?;
        *text = picked;
        Ok(json!({"field": field, "text": text.clone()}))
    }
}
