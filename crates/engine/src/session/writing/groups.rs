//! Distribution groups in a message's To, Cc and Bcc (issue #321), as Outlook's: a group's chip
//! shows it's one, and Expand puts its people in its place, so who gets the message can be seen
//! and some taken out. Whether an address is a group's is asked of the message's account's
//! server (Exchange) once, as it's put in a box; what it says is kept for the session.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use mailcraft_model::addr;
use mailcraft_model::pim::GroupMember;

use super::*;

/// Addresses asked about in one request at most.
const ASK_MAX: usize = 20;
/// How long an ask with no answer (a lost job) is waited for, and how long after a failure an
/// address is asked about again, in seconds.
const WAIT_MAX: i64 = 120;
const RETRY: i64 = 60;
/// Addresses whose answer is kept at most.
const KEPT_MAX: usize = 2_000;

/// What the server said of an address.
#[derive(Clone, Debug)]
enum Known {
    /// Asked at this time, not answered yet.
    Asking(i64),
    /// Failed at this time.
    Failed(i64),
    /// No group's.
    Not,
    /// A group's: its people, as the server lists them.
    Group(Vec<GroupMember>),
}

/// The groups found among the recipients of messages written, by account and address (lower case).
#[derive(Debug, Default)]
pub struct RecipientGroups {
    known: HashMap<(String, String), Known>,
    /// What the boxes held when last looked through (their hash), not looked through again until
    /// they change or an answer comes.
    looked: Option<u64>,
}

/// The addresses of a box's entries (those typed whole), in lower case.
fn addresses(text: &str) -> Vec<String> {
    let (ranges, _) = addr::split_entries(text);
    ranges
        .into_iter()
        .filter_map(|r| text.get(r))
        .filter_map(|e| addr::parse_list(e).ok()?.into_iter().next())
        .map(|a| a.email.trim().to_ascii_lowercase())
        .filter(|e| addr::is_valid_email(e))
        .collect()
}

impl Session {
    /// Whether `account`'s server says who's in its organisation's groups: Exchange's (EWS).
    pub fn expands_groups(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.ews.is_some() && !a.is_local())
    }

    /// Ask the message's account's server about the addresses in its boxes not asked about yet
    /// (each tick: cheap while the boxes don't change).
    pub(crate) fn recipient_groups_due(&mut self) {
        let Some(c) = self.compose.as_ref() else { return };
        let account = c.account.clone();
        if !self.expands_groups(&account) {
            return;
        }
        let now = self.clock.now;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&account, &c.to, &c.cc, &c.bcc, now.div_euclid(RETRY)).hash(&mut h);
        let hash = h.finish();
        if self.recipient_groups.looked == Some(hash) {
            return;
        }
        self.recipient_groups.looked = Some(hash);
        let mut ask: Vec<String> = Vec::new();
        for text in [&c.to, &c.cc, &c.bcc] {
            for email in addresses(text) {
                let due = match self.recipient_groups.known.get(&(account.clone(), email.clone())) {
                    None => true,
                    Some(Known::Asking(at)) => now >= at.saturating_add(WAIT_MAX),
                    Some(Known::Failed(at)) => now >= at.saturating_add(RETRY),
                    Some(Known::Not | Known::Group(_)) => false,
                };
                if due && !ask.contains(&email) && ask.len() < ASK_MAX {
                    ask.push(email);
                }
            }
        }
        if ask.is_empty() {
            return;
        }
        if self.recipient_groups.known.len() > KEPT_MAX {
            self.recipient_groups.known.clear();
        }
        for email in &ask {
            self.recipient_groups.known.insert((account.clone(), email.clone()), Known::Asking(now));
        }
        self.jobs.push(Job::ExpandGroups { account, addresses: ask });
    }

    /// What the server said of the addresses asked about: who's in each group, or that it's none.
    pub(crate) fn groups_expanded(&mut self, account: &str, groups: Vec<(String, Option<Vec<GroupMember>>)>, error: Option<&str>) {
        let now = self.clock.now;
        for (email, members) in groups {
            let known = match members {
                Some(m) => Known::Group(m),
                None => Known::Not,
            };
            self.recipient_groups.known.insert((account.to_string(), email.trim().to_ascii_lowercase()), known);
        }
        if let Some(e) = error {
            log::info!("{account}: who's in a group: {e}");
            for (k, v) in self.recipient_groups.known.iter_mut() {
                if k.0 == account && matches!(v, Known::Asking(_)) {
                    *v = Known::Failed(now);
                }
            }
        }
        self.recipient_groups.looked = None;
    }

    /// The people in the group `email` is, as the message's account's server said: `None` when
    /// it isn't one, or isn't known yet.
    pub fn recipient_group(&self, email: &str) -> Option<&[GroupMember]> {
        let account = &self.compose.as_ref()?.account;
        match self.recipient_groups.known.get(&(account.clone(), email.trim().to_ascii_lowercase()))? {
            Known::Group(m) => Some(m),
            _ => None,
        }
    }

    /// The groups the message's account's server found among the addresses asked about, and how
    /// many people are in each, by address (lower case): what its chips show.
    pub fn recipient_group_sizes(&self) -> HashMap<String, usize> {
        let Some(account) = self.compose.as_ref().map(|c| c.account.as_str()) else { return HashMap::new() };
        self.recipient_groups
            .known
            .iter()
            .filter_map(|((a, email), k)| match k {
                Known::Group(m) if a == account => Some((email.clone(), m.len())),
                _ => None,
            })
            .collect()
    }

    /// Put the people of the group `address` in its place in the message's box `field` (`to`,
    /// `cc` or `bcc`), those already in the box left out: one level, a group inside it staying a
    /// group of its own, to expand in turn, as Outlook's Expand does.
    pub fn expand_recipient_group(&mut self, field: &str, address: &str) -> CmdResult {
        let (text, n) = self.group_expanded(field, address)?;
        let c = self.composing_mut()?;
        match field {
            "to" => c.to = text,
            "cc" => c.cc = text,
            _ => c.bcc = text,
        }
        Ok(serde_json::json!({"expanded": address.trim().to_ascii_lowercase(), "people": n}))
    }

    /// The box `field` with the group `address` expanded in it, and how many people that puts
    /// in.
    pub(super) fn group_expanded(&self, field: &str, address: &str) -> Result<(String, usize), CmdError> {
        let address = address.trim().to_ascii_lowercase();
        let members: Vec<GroupMember> = match self.recipient_group(&address) {
            Some(m) => m.to_vec(),
            None => return Err(CmdError::Params(format!("{address} isn't a group whose people are known"))),
        };
        if members.is_empty() {
            return Err(CmdError::Failed(format!("{address} is a group with no one in it")));
        }
        let c = self.composing()?;
        if c.sending {
            return Err(CmdError::Disabled("the message is being sent".into()));
        }
        let text = match field {
            "to" => &c.to,
            "cc" => &c.cc,
            "bcc" => &c.bcc,
            other => return Err(CmdError::Params(format!("`{other}` isn't to, cc or bcc"))),
        };
        let (ranges, at) = addr::split_entries(text);
        let mut entries: Vec<String> = ranges.into_iter().filter_map(|r| text.get(r)).map(str::to_string).collect();
        let typing = text.get(at..).unwrap_or_default().to_string();
        let email_of = |e: &str| addr::parse_list(e).ok().and_then(|l| l.into_iter().next()).map(|a| a.email.trim().to_ascii_lowercase());
        let Some(i) = entries.iter().position(|e| email_of(e).as_deref() == Some(address.as_str())) else {
            return Err(CmdError::Params(format!("{address} isn't in {field}")));
        };
        let present: Vec<String> = entries.iter().filter_map(|e| email_of(e)).collect();
        let people: Vec<String> = members
            .iter()
            .filter(|m| !present.contains(&m.email.to_ascii_lowercase()))
            .map(|m| EmailAddress::new(m.name.clone(), m.email.clone()).to_string())
            .collect();
        let n = people.len();
        entries.splice(i..=i, people);
        Ok((addr::join_entries(&entries, &typing), n))
    }
}
