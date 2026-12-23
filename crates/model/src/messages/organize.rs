//! Organising mail: categories (colour-coded keywords), inbox rules, snoozing, and the
//! Focused/Other split of the Inbox. Pure data and matching: the engine applies them.

use serde::{Deserialize, Serialize};

use crate::dates::Clock;
use crate::{FolderRole, Summary, keyword_for};

pub mod keywords;
pub mod server_rules;

pub use server_rules::{NO_SERVER_RULES, ServerRule, ServerRuleOp, ServerRules};

/// The Message-ID of the item `key` of the news feed whose id is `feed` (issue #543).
pub fn item_id(key: &str, feed: &str) -> String {
    let id: String = format!("{key}.{feed}").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    format!("{id}@feed.invalid")
}

/// A category: a name and colour shown on messages, stored on the server as a keyword so other
/// clients (and other computers) see it too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
    pub keyword: String,
    /// An index into the UI's category palette.
    #[serde(default)]
    pub color: u8,
}

impl Category {
    pub fn new(name: &str, color: u8) -> Category {
        Category { name: name.trim().to_string(), keyword: keyword_for(name), color }
    }
}

/// The categories a new profile starts with. Their keywords are the ones Thunderbird uses for its
/// five default tags, so tags made there show here and back.
pub fn default_categories() -> Vec<Category> {
    [("Important", "$label1", 0), ("Work", "$label2", 1), ("Personal", "$label3", 2), ("To do", "$label4", 3), ("Later", "$label5", 4)]
        .into_iter()
        .map(|(n, k, c)| Category { name: n.into(), keyword: k.into(), color: c })
        .collect()
}

/// What a rule looks at. Text tests are case-insensitive "contains".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "if", content = "value", rename_all = "camelCase")]
pub enum Condition {
    /// The sender's name or address.
    From(String),
    /// Any To or Cc recipient.
    To(String),
    Subject(String),
    /// Subject, sender or recipients.
    AnyText(String),
    HasAttachment,
    /// Newsletters, lists, automatic mail.
    Bulk,
    /// The mailing list it came through (`List-Id`: its id, or its name, issue #288).
    ListId(String),
    /// The news feed it's an item of, by the feed's id (issue #543).
    Feed(String),
    /// Any message (Outlook's rule without a condition, issue #494).
    Every,
}

impl Condition {
    pub fn matches(&self, m: &Summary) -> bool {
        let has = |hay: &str, needle: &str| !needle.trim().is_empty() && hay.to_lowercase().contains(&needle.trim().to_lowercase());
        let addr = |a: &crate::EmailAddress| format!("{} {}", a.name, a.email);
        match self {
            Condition::From(t) => has(&addr(&m.from), t),
            Condition::To(t) => m.to.iter().chain(&m.cc).any(|a| has(&addr(a), t)),
            Condition::Subject(t) => has(&m.subject, t),
            Condition::AnyText(t) => has(&m.subject, t) || has(&addr(&m.from), t) || m.to.iter().chain(&m.cc).any(|a| has(&addr(a), t)),
            Condition::HasAttachment => m.has_attachments,
            Condition::Bulk => m.bulk,
            Condition::ListId(t) => has(&m.list_id, t),
            Condition::Feed(id) => !id.is_empty() && m.message_id.ends_with(&item_id("", id)),
            Condition::Every => true,
        }
    }
}

/// What a rule does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", content = "value", rename_all = "camelCase")]
pub enum RuleAction {
    /// Move to a folder (its path) of the same account.
    MoveTo(String),
    /// Move to a folder (its path) of another account, as Outlook's rules can: a copy filed
    /// there, then deleted where it came.
    MoveToAccount {
        account: String,
        folder: String,
    },
    /// Copy to a folder (its path) of `account`, or of the mail's own account (`None`): the
    /// message stays where it is, unless the rule moves it too (issue #494).
    CopyTo {
        #[serde(default)]
        account: Option<String>,
        folder: String,
    },
    /// Move to the folder with this role (Archive, Junk…).
    MoveToRole(FolderRole),
    MarkRead,
    Flag,
    Pin,
    /// Add a category (its name).
    Categorize(String),
    /// Move to Deleted Items.
    Delete,
}

/// A rule, run on mail as it arrives in an Inbox, or (`sent`) on mail the user sends as its copy
/// reaches Sent (the client applies it, like Outlook's client-side rules, issue #202).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Only this account's mail (`None`: every account).
    #[serde(default)]
    pub account: Option<String>,
    pub conditions: Vec<Condition>,
    /// All conditions must match (`false`: any one).
    #[serde(default = "yes")]
    pub match_all: bool,
    pub actions: Vec<RuleAction>,
    /// Don't run later rules on a message this one matched.
    #[serde(default)]
    pub stop: bool,
    /// On mail the user sends (its copy in Sent), not mail arriving, as Outlook's rules can be.
    #[serde(default)]
    pub sent: bool,
}

fn yes() -> bool {
    true
}

impl Rule {
    pub fn matches(&self, m: &Summary) -> bool {
        if !self.enabled || self.conditions.is_empty() || self.actions.is_empty() {
            return false;
        }
        if self.account.as_ref().is_some_and(|a| *a != m.key.account) {
            return false;
        }
        if self.match_all { self.conditions.iter().all(|c| c.matches(m)) } else { self.conditions.iter().any(|c| c.matches(m)) }
    }
}

/// The actions of every enabled rule that matches `m`, in rule order.
pub fn actions_for(rules: &[Rule], m: &Summary) -> Vec<RuleAction> {
    let mut out = Vec::new();
    for r in rules.iter().filter(|r| r.matches(m)) {
        out.extend(r.actions.iter().cloned());
        if r.stop {
            break;
        }
    }
    out
}

/// A snoozed message: it waits in the Snoozed folder and comes back to `back_to` at `until`.
/// Found again by Message-ID, since moving gives it a new UID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snooze {
    pub account: String,
    pub message_id: String,
    /// The Snoozed folder's path.
    pub folder: String,
    pub back_to: String,
    pub until: i64,
    #[serde(default)]
    pub subject: String,
}

/// Snooze choices, as the menu offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeUntil {
    /// In three hours.
    LaterToday,
    /// 8:00 tomorrow.
    Tomorrow,
    /// 8:00 next Saturday.
    Weekend,
    /// 8:00 next Monday.
    NextWeek,
}

impl SnoozeUntil {
    pub const ALL: [SnoozeUntil; 4] = [SnoozeUntil::LaterToday, SnoozeUntil::Tomorrow, SnoozeUntil::Weekend, SnoozeUntil::NextWeek];

    pub fn code(self) -> &'static str {
        match self {
            SnoozeUntil::LaterToday => "later",
            SnoozeUntil::Tomorrow => "tomorrow",
            SnoozeUntil::Weekend => "weekend",
            SnoozeUntil::NextWeek => "nextWeek",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SnoozeUntil::LaterToday => "Later today",
            SnoozeUntil::Tomorrow => "Tomorrow",
            SnoozeUntil::Weekend => "This weekend",
            SnoozeUntil::NextWeek => "Next week",
        }
    }

    pub fn from_code(s: &str) -> Option<SnoozeUntil> {
        SnoozeUntil::ALL.into_iter().find(|p| p.code().eq_ignore_ascii_case(s))
    }

    /// When, in Unix seconds, for a user at `clock` (local time).
    pub fn at(self, clock: &Clock) -> i64 {
        let day = clock.local(clock.now).div_euclid(86_400);
        // A clock at the ends of time (a damaged one) stays there rather than overflowing.
        let morning = |days_on: i64| clock.utc(day.saturating_add(days_on).saturating_mul(86_400).saturating_add(8 * 3600));
        // 0 = Monday … 6 = Sunday.
        let weekday = i64::from(crate::dates::weekday_index(day));
        match self {
            SnoozeUntil::LaterToday => {
                let t = clock.now.saturating_add(3 * 3600);
                // The next whole hour.
                t.saturating_add((3600 - t.rem_euclid(3600)).rem_euclid(3600))
            }
            SnoozeUntil::Tomorrow => morning(1),
            SnoozeUntil::Weekend => morning(if weekday < 5 { 5 - weekday } else { 7 - weekday + 5 }),
            SnoozeUntil::NextWeek => morning(7 - weekday),
        }
    }
}

/// The account document an import of an Outlook data file leaves the days its flagged messages
/// are due in (local days, by [`Summary::follow_up_id`]), for the engine to take into the
/// preferences' own as the import ends: IMAP has nowhere for them, so they're kept there.
pub const FOLLOW_UP_DOC: &str = "follow-up.json";
/// Beside it, the days its messages marked complete were completed on (`PidTagFlagCompleteTime`),
/// taken into the preferences' own (`Prefs::follow_up_done`) the same way.
pub const FOLLOW_UP_DONE_DOC: &str = "follow-up-done.json";
/// Beside them, when its flagged messages remind (Unix seconds: `PidLidReminderSignalTime`, as
/// Outlook set them), taken into the preferences' own (`Prefs::mail_reminders`) the same way.
pub const FOLLOW_UP_REMINDER_DOC: &str = "follow-up-reminders.json";
/// The most due days kept, in the preferences and in an import's [`FOLLOW_UP_DOC`]; and the most
/// days completed, in each of theirs.
pub const MAX_FOLLOW_UP: usize = 10_000;
/// The longest a due day's key is kept (a Message-ID's header line is at most 998 bytes).
pub const MAX_FOLLOW_UP_ID: usize = 998;
/// The days a follow-up can be due on: 1900-01-01 to 4500-12-31 (Outlook's 4501-01-01 is its
/// "no date").
pub const FOLLOW_UP_DAYS: std::ops::RangeInclusive<i64> = -25_567..=924_428;

/// `from`'s flag reminders put in `into` where it has none for that message (one set here stays),
/// up to [`MAX_FOLLOW_UP`] in all; keys too long, or times not on a day a follow-up may have
/// ([`FOLLOW_UP_DAYS`]), are left out. How many were added.
pub fn merge_reminders(into: &mut std::collections::BTreeMap<String, i64>, from: std::collections::BTreeMap<String, i64>) -> usize {
    let days: std::collections::BTreeMap<String, i64> = from.iter().map(|(id, at)| (id.clone(), at.div_euclid(86_400))).collect();
    let mut kept = std::collections::BTreeMap::new();
    merge_follow_up(&mut kept, days);
    let mut added = 0;
    for (id, at) in from.into_iter().filter(|(id, _)| kept.contains_key(id)) {
        if into.len() >= MAX_FOLLOW_UP {
            break;
        }
        if let std::collections::btree_map::Entry::Vacant(e) = into.entry(id) {
            e.insert(at);
            added += 1;
        }
    }
    added
}

/// `from`'s due days put in `into` where it has none for that message (a day set here stays),
/// up to [`MAX_FOLLOW_UP`] in all; keys too long or days out of [`FOLLOW_UP_DAYS`] are left
/// out. How many were added.
pub fn merge_follow_up(into: &mut std::collections::BTreeMap<String, i64>, from: std::collections::BTreeMap<String, i64>) -> usize {
    let mut added = 0;
    for (id, day) in from {
        if into.len() >= MAX_FOLLOW_UP {
            break;
        }
        if id.trim().is_empty() || id.len() > MAX_FOLLOW_UP_ID || !FOLLOW_UP_DAYS.contains(&day) || into.contains_key(&id) {
            continue;
        }
        into.insert(id, day);
        added += 1;
    }
    added
}

/// The days of an account's follow-ups, as an export writes them (local days, by
/// [`Summary::follow_up_id`]): when flagged messages are due, and when the ones marked complete
/// were completed; and when flagged ones remind (Unix seconds).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowUpDays {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub due: std::collections::BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub done: std::collections::BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub reminder: std::collections::BTreeMap<String, i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::civil_from_days;
    use crate::{EmailAddress, MessageKey};

    fn m(from: &str, subject: &str, bulk: bool) -> Summary {
        Summary {
            key: MessageKey { account: "a1".into(), ..Default::default() },
            from: EmailAddress::new("", from),
            to: vec![EmailAddress::new("Me", "me@x.example")],
            subject: subject.into(),
            bulk,
            ..Default::default()
        }
    }

    #[test]
    fn rules_match_and_stop() {
        let news = Rule {
            name: "News".into(),
            enabled: true,
            account: None,
            conditions: vec![Condition::Bulk, Condition::From("letters".into())],
            match_all: true,
            actions: vec![RuleAction::MoveTo("News".into()), RuleAction::MarkRead],
            stop: true,
            sent: false,
        };
        let flag = Rule {
            name: "Boss".into(),
            conditions: vec![Condition::From("boss@".into())],
            actions: vec![RuleAction::Flag],
            stop: false,
            ..news.clone()
        };
        let rules = vec![news.clone(), flag.clone()];
        assert_eq!(actions_for(&rules, &m("letters@shop.example", "Sale", true)), vec![RuleAction::MoveTo("News".into()), RuleAction::MarkRead]);
        assert!(actions_for(&rules, &m("letters@shop.example", "Hi", false)).is_empty(), "all conditions must hold");
        assert_eq!(actions_for(&rules, &m("BOSS@x.example", "Now", false)), vec![RuleAction::Flag]);
        let any = Rule { match_all: false, ..news.clone() };
        assert!(any.matches(&m("x@y.example", "Hi", true)));
        assert!(!Rule { enabled: false, ..news.clone() }.matches(&m("letters@x", "", true)));
        assert!(!Rule { account: Some("a2".into()), ..news }.matches(&m("letters@x", "", true)));
        assert!(Condition::To("me@".into()).matches(&m("a@b", "", false)));
        // A list by its id or its name (issue #288); mail from no list isn't.
        let listed = Summary { list_id: "Debian developers <debian-devel.lists.debian.org>".into(), ..m("x@y", "", true) };
        assert!(Condition::ListId("debian-devel.lists".into()).matches(&listed));
        assert!(Condition::ListId("DEBIAN DEVELOPERS".into()).matches(&listed));
        assert!(!Condition::ListId("debian-user".into()).matches(&listed));
        assert!(!Condition::ListId("debian".into()).matches(&m("x@y", "", true)));
        assert!(!Condition::ListId(" ".into()).matches(&listed), "nothing to look for");
        assert!(!Condition::Subject("  ".into()).matches(&m("a@b", "anything", false)), "an empty test matches nothing");
        // Rules round-trip through JSON (rules.json, the CLI).
        let json = serde_json::to_string(&rules).unwrap();
        assert!(json.contains("\"if\":\"bulk\""), "{json}");
        assert_eq!(serde_json::from_str::<Vec<Rule>>(&json).unwrap(), rules);
    }

    #[test]
    fn snooze_times_are_local() {
        // Wednesday 2026-10-14 15:20 UTC, in UTC+2 (17:20 local).
        let clock = Clock::new(1_791_991_200 + 20 * 60, 7200);
        let local_day = |t: i64| civil_from_days((t + 7200).div_euclid(86_400));
        let local_hour = |t: i64| (t + 7200).rem_euclid(86_400) / 3600;
        let later = SnoozeUntil::LaterToday.at(&clock);
        assert!(later > clock.now + 3 * 3600 - 1 && later % 3600 == 0);
        let t = SnoozeUntil::Tomorrow.at(&clock);
        assert_eq!((local_day(t), local_hour(t)), ((2026, 10, 15), 8));
        let w = SnoozeUntil::Weekend.at(&clock);
        assert_eq!((local_day(w), local_hour(w)), ((2026, 10, 17), 8), "Saturday");
        let n = SnoozeUntil::NextWeek.at(&clock);
        assert_eq!((local_day(n), local_hour(n)), ((2026, 10, 19), 8), "Monday");
        // On a Sunday, "this weekend" is next Saturday and "next week" is tomorrow.
        let sunday = Clock::new(1_792_324_800, 0); // 2026-10-18 12:00 UTC
        assert_eq!(civil_from_days(sunday.now.div_euclid(86_400)), (2026, 10, 18));
        assert_eq!(civil_from_days(SnoozeUntil::NextWeek.at(&sunday).div_euclid(86_400)), (2026, 10, 19));
        assert_eq!(civil_from_days(SnoozeUntil::Weekend.at(&sunday).div_euclid(86_400)), (2026, 10, 24));
        assert_eq!(SnoozeUntil::from_code("NEXTWEEK"), Some(SnoozeUntil::NextWeek));
    }

    /// A clock at either end of time (a damaged one) gives a time, not an overflow.
    #[test]
    fn snoozing_at_the_ends_of_time() {
        for now in [i64::MAX - 5, i64::MIN + 5] {
            let clock = Clock::new(now, 0);
            for s in [SnoozeUntil::LaterToday, SnoozeUntil::Tomorrow, SnoozeUntil::Weekend, SnoozeUntil::NextWeek] {
                let _ = s.at(&clock);
            }
        }
        assert_eq!(SnoozeUntil::LaterToday.at(&Clock::new(i64::MAX - 5, 0)), i64::MAX);
    }

    #[test]
    fn default_categories_use_shared_keywords() {
        let c = default_categories();
        assert_eq!(c[0].keyword, "$label1");
        assert_eq!(Category::new(" Clients ", 6), Category { name: "Clients".into(), keyword: "clients".into(), color: 6 });
    }

    /// An import's due days go in beside the user's: a day set here stays, junk is left out, and
    /// no more than the most kept go in.
    #[test]
    fn imported_due_days_merge_under_the_users() {
        use crate::dates::days_from_civil;
        use std::collections::BTreeMap;
        assert_eq!(FOLLOW_UP_DAYS, days_from_civil(1900, 1, 1)..=days_from_civil(4501, 1, 1) - 1);
        let mut mine = BTreeMap::from([("a@x".to_string(), 20_000)]);
        let theirs = BTreeMap::from([
            ("a@x".to_string(), 20_001),
            ("b@x".to_string(), 20_002),
            ("c@x".to_string(), days_from_civil(4501, 1, 1)),
            ("d@x".to_string(), i64::MIN),
            (" ".to_string(), 20_003),
            ("e".repeat(MAX_FOLLOW_UP_ID + 1), 20_004),
        ]);
        assert_eq!(merge_follow_up(&mut mine, theirs), 1);
        assert_eq!(mine, BTreeMap::from([("a@x".to_string(), 20_000), ("b@x".to_string(), 20_002)]));
        let many: BTreeMap<String, i64> = (0..MAX_FOLLOW_UP + 5).map(|i| (format!("{i}@x"), 20_000)).collect();
        merge_follow_up(&mut mine, many);
        assert_eq!(mine.len(), MAX_FOLLOW_UP);
    }
}
