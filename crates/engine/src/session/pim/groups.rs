//! Calendar groups (issue #140), as Outlook's: a name, and people whose calendars are shown and
//! hidden together under it. Each member's calendar is one opened from the account (Open shared
//! calendar), read as any is, or by its free/busy times when that's all they share.

use mailcraft_model::pim::{CalendarGroup, CalendarInfo, FoundGroup, shared_calendar_id};

use super::*;

/// The longest group name taken, and the most people in a group.
const NAME_MAX: usize = 100;
const MEMBERS_MAX: usize = 50;

/// Why someone else's calendar can't be opened from an account.
const NO_OTHERS: &str = "other people's calendars open from an Exchange account, or one whose calendar server schedules meetings";

impl Session {
    /// Whether other people's calendars open from `account`: an Exchange one's (theirs read, or
    /// their free/busy time), or one whose CalDAV server schedules (their free/busy time asked
    /// of it, issue #242).
    pub fn opens_others(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.graph.is_some() || a.config.ews.is_some()) || self.caldav_schedules(account)
    }

    /// Whether `account`'s calendars are on a CalDAV server that schedules meetings (RFC 6638),
    /// found already.
    pub(super) fn caldav_schedules(&self, account: &str) -> bool {
        self.pim.get(account).is_some_and(|p| p.auto_schedule && p.caldav_home.as_deref().is_some_and(|h| !h.is_empty()))
    }

    /// The account a calendar group or shared calendar is opened from: the one named, else the
    /// first Exchange one, else the first whose calendar server schedules; for an AI agent, of
    /// those it sees (found in review: it reached one kept from it).
    pub(super) fn people_account(&self, account: Option<&str>) -> Result<String, CmdError> {
        let account = match account {
            Some(a) => self.account_or_shown(Some(a))?,
            None => {
                let ids = || self.accounts.iter().map(|a| a.config.id.clone()).filter(|id| self.reaches(id));
                ids()
                    .find(|id| self.account(id).is_some_and(|a| a.config.graph.is_some() || a.config.ews.is_some()))
                    .or_else(|| ids().find(|id| self.caldav_schedules(id)))
                    .ok_or_else(|| CmdError::Disabled(NO_OTHERS.into()))?
            }
        };
        if !self.opens_others(&account) {
            return Err(CmdError::Params(NO_OTHERS.into()));
        }
        Ok(account)
    }

    /// Ask for the calendars of `people` just opened (issue #208): read on their own, in
    /// seconds, not with the next whole calendar pass, which took minutes on a big mailbox and
    /// waited for one under way. With no one new, the whole sync as before.
    pub(super) fn read_people(&mut self, account: &str, people: Vec<String>) {
        // From a CalDAV account (issue #242): everyone open is a calendar of their free/busy time,
        // asked of the server while it's shown; nothing of theirs to read.
        let exchange = self.account(account).is_some_and(|a| a.config.graph.is_some() || a.config.ews.is_some());
        if !exchange {
            let p = self.pim_mut(account);
            for email in p.shared.clone() {
                let id = shared_calendar_id(&email);
                if !p.calendars.iter().any(|c| c.id == id) {
                    let color = u8::try_from(p.calendars.len() % 8).unwrap_or(0);
                    p.calendars.push(CalendarInfo { id, name: email, color, read_only: true, foreign: true, free_busy: true, ..Default::default() });
                }
            }
            self.after_pim_change(account, false);
            return;
        }
        let server = self.account(account).is_some_and(|a| a.config.has_server());
        if people.is_empty() || !server {
            self.after_pim_change(account, true);
            return;
        }
        self.save_pim(account);
        self.jobs.push(Job::ReadShared { account: account.to_string(), people });
    }

    /// Open the calendars of everyone in `emails` (addresses as a recipient box takes them, the
    /// address book's way, issue #140): one refused says why, and the rest open all the same.
    pub fn open_shared_calendars(&mut self, account: Option<&str>, emails: &str) -> CmdResult {
        let list = mailcraft_model::addr::parse_list(emails).map_err(|e| CmdError::Params(format!("not a list of addresses: {e}")))?;
        if list.len() <= 1 {
            let one = list.first().map_or(emails.trim(), |a| a.email.as_str()).to_string();
            return self.open_shared_calendar(account, &one);
        }
        let (mut opened, mut refused) = (Vec::new(), Vec::new());
        for a in list.iter().take(MEMBERS_MAX) {
            match self.open_shared_calendar(account, &a.email) {
                Ok(v) => opened.push(v),
                Err(e) => refused.push(format!("{}: {e}", a.email)),
            }
        }
        if opened.is_empty() {
            return Err(CmdError::Params(refused.join("; ")));
        }
        Ok(serde_json::json!({"opened": opened, "refused": refused}))
    }

    /// Make a calendar group named `name` of the people in `members` (addresses, as typed in a
    /// recipient box), each one's calendar opened; to a group of that name already, they're added.
    pub fn calendar_group_create(&mut self, account: Option<&str>, name: &str, members: &str) -> CmdResult {
        let account = self.people_account(account)?;
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
        if name.is_empty() {
            return Err(CmdError::Params("a calendar group needs a name".into()));
        }
        let list = mailcraft_model::addr::parse_list(members).map_err(|e| CmdError::Params(format!("not a list of addresses: {e}")))?;
        let own = self.account(&account).map(|a| a.config.email.to_ascii_lowercase()).unwrap_or_default();
        let mut people: Vec<String> = Vec::new();
        for a in list {
            let email = a.email.trim().to_ascii_lowercase();
            if email.contains('@') && email != own && !people.contains(&email) {
                people.push(email);
            }
        }
        if people.is_empty() {
            return Err(CmdError::Params("a calendar group needs someone in it (not this account itself)".into()));
        }
        let p = self.pim_mut(&account);
        let at = p.groups.iter().position(|g| g.name.eq_ignore_ascii_case(&name));
        let had = at.and_then(|i| p.groups.get(i)).map_or(0, |g| g.members.len());
        if had + people.iter().filter(|e| at.and_then(|i| p.groups.get(i)).is_none_or(|g| !g.members.contains(e))).count() > MEMBERS_MAX {
            return Err(CmdError::Params(format!("a calendar group holds at most {MEMBERS_MAX} people")));
        }
        let new_ones: Vec<String> = people.iter().filter(|e| !p.shared.contains(e)).cloned().collect();
        if p.shared.len() + new_ones.len() > MEMBERS_MAX {
            return Err(CmdError::Params(format!("at most {MEMBERS_MAX} other calendars can be open")));
        }
        for e in &people {
            if !p.shared.contains(e) {
                p.shared.push(e.clone());
            }
        }
        match at.and_then(|i| p.groups.get_mut(i)) {
            Some(g) => {
                for e in people {
                    if !g.members.contains(&e) {
                        g.members.push(e);
                    }
                }
            }
            None => p.groups.push(CalendarGroup { name: name.clone(), members: people }),
        }
        self.read_people(&account, new_ones);
        Ok(serde_json::json!({"account": account, "group": name}))
    }

    /// Addresses opened as someone's calendar that the server says are a distribution group's
    /// (issue #320: "No mailbox with such guid", a group having no calendar of its own): its
    /// people's calendars are opened instead, as Outlook opens them, in a calendar group named
    /// after it (or in the calendar group it was put in), each read as any colleague's is. As
    /// many as can be open (at most [`MEMBERS_MAX`]); those left out, and a group with no one in
    /// it, are said.
    pub(super) fn open_found_groups(&mut self, account: &str, found: &[FoundGroup]) {
        let own = self.account(account).map(|a| a.config.email.to_ascii_lowercase()).unwrap_or_default();
        for g in found {
            let address = g.address.trim().to_ascii_lowercase();
            let id = shared_calendar_id(&address);
            let p = self.pim_mut(account);
            // Closed again meanwhile: nothing to open in its place.
            if !p.shared.contains(&address) {
                continue;
            }
            p.shared.retain(|e| *e != address);
            p.calendars.retain(|c| c.id != id);
            p.events.retain(|e| e.calendar != id);
            let put_in = p.groups.iter().find(|cg| cg.members.contains(&address)).map(|cg| cg.name.clone());
            for cg in &mut p.groups {
                cg.members.retain(|e| *e != address);
            }
            p.groups.retain(|cg| !cg.members.is_empty());
            let name: String = g.name.trim().chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
            let name = if name.is_empty() { address.clone() } else { name };
            let mut people: Vec<String> = Vec::new();
            for m in g.members.iter().filter(|m| m.person) {
                let e = m.email.trim().to_ascii_lowercase();
                if mailcraft_model::addr::is_valid_email(&e) && e != own && e != address && !people.contains(&e) {
                    people.push(e);
                }
            }
            let target = put_in.unwrap_or_else(|| name.clone());
            // Those that fit: a calendar group holds at most MEMBERS_MAX people, and as many
            // other calendars can be open.
            let in_group: Vec<String> =
                p.groups.iter().find(|cg| cg.name.eq_ignore_ascii_case(&target)).map(|cg| cg.members.clone()).unwrap_or_default();
            let (mut group_n, mut open_n) = (in_group.len(), p.shared.len());
            let mut fit: Vec<String> = Vec::new();
            for e in &people {
                let to_group = !in_group.contains(e);
                let to_open = !p.shared.contains(e);
                if (to_group && group_n >= MEMBERS_MAX) || (to_open && open_n >= MEMBERS_MAX) {
                    continue;
                }
                group_n += usize::from(to_group);
                open_n += usize::from(to_open);
                fit.push(e.clone());
            }
            self.save_pim(account);
            if fit.is_empty() {
                let why = if people.is_empty() {
                    "a group with no one in it whose calendar can be opened".to_string()
                } else {
                    format!("a group: at most {MEMBERS_MAX} other calendars can be open")
                };
                self.notice(format!("{name}'s calendar: {why}"), true);
                continue;
            }
            if fit.len() < people.len() {
                self.notice(
                    format!(
                        "{name}'s calendar: a group of {} people; {} of their calendars opened (at most {MEMBERS_MAX} other calendars can be open)",
                        people.len(),
                        fit.len()
                    ),
                    true,
                );
            }
            if let Err(e) = self.calendar_group_create(Some(account), &target, &fit.join(", ")) {
                self.notice(format!("{name}'s calendar: {e}"), true);
            }
        }
        // A group the found ones were in, made again under its name, keeps its fold.
        self.forget_gone_group_folds(account);
    }

    /// Delete a calendar group: its people's calendars close too, but those in another group.
    pub fn calendar_group_delete(&mut self, account: Option<&str>, name: &str) -> CmdResult {
        let account = self.people_account(account)?;
        let p = self.pim_mut(&account);
        let Some(i) = p.groups.iter().position(|g| g.name.eq_ignore_ascii_case(name.trim())) else {
            return Err(CmdError::Params(format!("no calendar group `{}`", name.trim())));
        };
        let gone = p.groups.remove(i);
        let closing: Vec<String> = gone.members.into_iter().filter(|e| !p.groups.iter().any(|g| g.members.contains(e))).collect();
        for e in &closing {
            let id = shared_calendar_id(e);
            p.shared.retain(|x| x != e);
            p.calendars.retain(|c| c.id != id);
            p.events.retain(|ev| ev.calendar != id);
        }
        self.forget_gone_group_folds(&account);
        self.after_pim_change(&account, false);
        Ok(serde_json::json!({"deleted": gone.name, "closed": closing}))
    }

    /// Show or hide every calendar of a group.
    pub fn calendar_group_show(&mut self, account: Option<&str>, name: &str, shown: bool) -> CmdResult {
        let account = self.people_account(account)?;
        let members = self
            .pim
            .get(&account)
            .and_then(|p| p.groups.iter().find(|g| g.name.eq_ignore_ascii_case(name.trim())))
            .map(|g| g.members.clone())
            .ok_or_else(|| CmdError::Params(format!("no calendar group `{}`", name.trim())))?;
        for e in &members {
            let key = Session::calendar_key(&account, &shared_calendar_id(e));
            if shown {
                self.prefs.hidden_calendars.remove(&key);
            } else {
                self.prefs.hidden_calendars.insert(key);
            }
        }
        self.pim_revision = self.pim_revision.wrapping_add(1);
        Ok(serde_json::json!({"group": name.trim(), "shown": shown}))
    }

    /// What `view.collapse` folds a calendar group in Calendar's side pane by, as the folder
    /// pane's folders are, kept from one start to the next (issue #435): its name in any case,
    /// as groups are told apart (`eq_ignore_ascii_case`: "Équipe" and "équipe" are two groups).
    pub fn calendar_group_fold_key(account: &str, name: &str) -> String {
        format!("calgroup:{account}/{}", name.trim().to_ascii_lowercase())
    }

    /// Forget the folds of `account`'s calendar groups that are gone, however they went (deleted,
    /// or left with no one as their calendars closed): one made again by that name starts
    /// unfolded.
    pub(crate) fn forget_gone_group_folds(&mut self, account: &str) {
        let prefix = format!("calgroup:{account}/");
        let kept: Vec<String> =
            self.pim.get(account).map(|p| p.groups.iter().map(|g| Session::calendar_group_fold_key(account, &g.name)).collect()).unwrap_or_default();
        self.prefs.collapsed.retain(|k| !k.starts_with(&prefix) || kept.contains(k));
    }

    /// Whether a calendar group is folded to its heading in Calendar's side pane.
    pub fn calendar_group_folded(&self, account: &str, name: &str) -> bool {
        self.prefs.collapsed.contains(&Session::calendar_group_fold_key(account, name))
    }

    /// The calendar groups of an account, and whether each is shown (every calendar of it ticked).
    pub fn calendar_groups(&self, account: &str) -> Vec<(&CalendarGroup, bool)> {
        let Some(p) = self.pim.get(account) else { return Vec::new() };
        p.groups.iter().map(|g| (g, g.members.iter().all(|e| self.calendar_shown(account, &shared_calendar_id(e))))).collect()
    }
}
