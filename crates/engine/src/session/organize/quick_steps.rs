//! Quick Steps, as Outlook's: several things done to the selected mail in one click (or with
//! Ctrl+Shift+1…9): forward it, mark it read, flag, pin or categorize it, then move, archive or
//! delete it.

use mailcraft_model::organize::RuleAction;

use super::*;

mod forward;
#[cfg(test)]
pub(crate) use forward::FORWARD_MAX;
pub use forward::QuickForward;

/// The most Quick Steps kept, and actions in one.
pub const QUICK_STEPS_MAX: usize = 50;
const ACTIONS_MAX: usize = 10;
const NAME_MAX: usize = 100;

/// A named set of actions done to the selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickStep {
    pub name: String,
    /// In the order given, except that a move (to a folder, Archive, Deleted Items) comes last.
    pub actions: Vec<RuleAction>,
    /// Each message forwarded first (issue #405).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward: Option<QuickForward>,
}

impl Session {
    fn quick_step_at(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.prefs.quick_steps.iter().position(|q| q.name.eq_ignore_ascii_case(name))
    }

    /// A Quick Step checked: a name not taken by another (`replacing`), actions that can be done
    /// (its categories and folders exist now), at most one move.
    fn checked_quick_step(
        &self,
        name: &str,
        actions: Vec<RuleAction>,
        forward: Option<QuickForward>,
        replacing: Option<usize>,
    ) -> Result<QuickStep, CmdError> {
        let name = super::categories::checked_name(name, NAME_MAX, "a Quick Step")?;
        if self.quick_step_at(name).is_some_and(|i| Some(i) != replacing) {
            return Err(CmdError::Params(format!("there's already a Quick Step named `{name}`")));
        }
        let forward = forward.map(QuickForward::checked).transpose()?;
        let things = actions.len().saturating_add(usize::from(forward.is_some()));
        if things == 0 || things > ACTIONS_MAX {
            return Err(CmdError::Params(format!("a Quick Step does 1 to {ACTIONS_MAX} things")));
        }
        let moves = actions.iter().filter(|a| matches!(a, RuleAction::MoveTo(_) | RuleAction::MoveToRole(_) | RuleAction::Delete)).count();
        if moves > 1 {
            return Err(CmdError::Params("a Quick Step moves mail to one place at most".into()));
        }
        for a in &actions {
            match a {
                RuleAction::Categorize(c) if self.category(c).is_none() => return Err(CmdError::Params(format!("no category `{c}`"))),
                RuleAction::MoveTo(f) if !self.accounts.iter().any(|a| a.folders.iter().any(|x| x.path == *f)) => {
                    return Err(CmdError::Params(format!("no folder `{f}`")));
                }
                RuleAction::CopyTo { .. } => return Err(CmdError::Params("a Quick Step moves mail, it doesn't copy it".into())),
                RuleAction::MoveToRole(r) if !self.accounts.iter().any(|a| a.folder(*r).is_some()) => {
                    return Err(CmdError::Params("no account has that folder".into()));
                }
                _ => {}
            }
        }
        // The same action twice is done once.
        let mut once: Vec<RuleAction> = Vec::with_capacity(actions.len());
        for a in actions {
            if !once.contains(&a) {
                once.push(a);
            }
        }
        Ok(QuickStep { name: name.to_string(), actions: once, forward })
    }

    pub fn create_quick_step(&mut self, name: &str, actions: Vec<RuleAction>, forward: Option<QuickForward>) -> CmdResult {
        if self.prefs.quick_steps.len() >= QUICK_STEPS_MAX {
            return Err(CmdError::Failed(format!("there can be up to {QUICK_STEPS_MAX} Quick Steps")));
        }
        let q = self.checked_quick_step(name, actions, forward, None)?;
        self.prefs.quick_steps.push(q.clone());
        Ok(serde_json::json!({ "name": q.name, "index": self.prefs.quick_steps.len() - 1 }))
    }

    /// The Quick Step `name` as it is, and as an edit would make it, with its place; `forward`:
    /// `None` leaves it as it was, `Some(None)` takes it away.
    pub(crate) fn quick_step_changed(
        &self,
        name: &str,
        new_name: Option<&str>,
        actions: Option<Vec<RuleAction>>,
        forward: Option<Option<QuickForward>>,
    ) -> Result<(usize, QuickStep, QuickStep), CmdError> {
        let at = self.quick_step_at(name).ok_or_else(|| CmdError::Params(format!("no Quick Step `{}`", name.trim())))?;
        let old = self.prefs.quick_steps.get(at).cloned().ok_or_else(|| CmdError::Params("no such Quick Step".into()))?;
        let (actions, forward) = (actions.unwrap_or_else(|| old.actions.clone()), forward.unwrap_or_else(|| old.forward.clone()));
        let new = self.checked_quick_step(new_name.unwrap_or(&old.name), actions, forward, Some(at))?;
        Ok((at, old, new))
    }

    /// As [`Session::quick_step_changed`] says.
    pub fn edit_quick_step(
        &mut self,
        name: &str,
        new_name: Option<&str>,
        actions: Option<Vec<RuleAction>>,
        forward: Option<Option<QuickForward>>,
    ) -> CmdResult {
        let (at, _, q) = self.quick_step_changed(name, new_name, actions, forward)?;
        if let Some(slot) = self.prefs.quick_steps.get_mut(at) {
            *slot = q.clone();
        }
        Ok(serde_json::json!({ "name": q.name }))
    }

    pub fn delete_quick_step(&mut self, name: &str) -> CmdResult {
        let at = self.quick_step_at(name).ok_or_else(|| CmdError::Params(format!("no Quick Step `{}`", name.trim())))?;
        let gone = self.prefs.quick_steps.remove(at);
        Ok(serde_json::json!({ "deleted": gone.name }))
    }

    /// What the Quick Step named, or at `index`, does: an agent's question says each.
    pub fn quick_step_actions(&self, name: Option<&str>, index: Option<usize>) -> Vec<RuleAction> {
        self.quick_step_named(name, index).map(|q| q.actions.clone()).unwrap_or_default()
    }

    /// Whom the Quick Step named, or at `index`, forwards each message to, as its To has them;
    /// `None` when it forwards nothing (an agent's question says who).
    pub fn quick_step_forward_to(&self, name: Option<&str>, index: Option<usize>) -> Option<String> {
        self.quick_step_named(name, index).and_then(|q| q.forward.as_ref()).map(|f| f.to.clone())
    }

    /// What the Quick Step named, or at `index`, adds to each forward's subject; `None` when it
    /// forwards nothing or adds nothing (an agent's question says it).
    pub fn quick_step_subject_added(&self, name: Option<&str>, index: Option<usize>) -> Option<String> {
        self.quick_step_named(name, index).and_then(|q| q.forward.as_ref()).map(|f| f.add_to_subject.clone()).filter(|a| !a.trim().is_empty())
    }

    /// The Quick Step named, or at `index`.
    fn quick_step_named(&self, name: Option<&str>, index: Option<usize>) -> Option<&QuickStep> {
        let at = match (name, index) {
            (Some(n), _) => self.quick_step_at(n),
            (None, i) => i,
        };
        at.and_then(|i| self.prefs.quick_steps.get(i))
    }

    /// What the Quick Step named, or at `index`, does, by its SHA-256: an agent's question
    /// about doing it is allowed for the Quick Step it was, not one changed, deleted or put in
    /// its place meanwhile (found in review). `None` when there's none.
    pub fn quick_step_digest(&self, name: Option<&str>, index: Option<usize>) -> Option<String> {
        use sha2::Digest as _;
        let q = self.quick_step_named(name, index)?;
        let digest = sha2::Sha256::digest(serde_json::to_vec(q).unwrap_or_default());
        Some(digest.iter().map(|b| format!("{b:02x}")).collect())
    }

    /// What a Quick Step's move needs, there for the selection before anything of it is done:
    /// each destination, and the accounts not held by an import.
    pub fn quick_move_ready(&self, q: &QuickStep) -> Result<(), CmdError> {
        let accounts: std::collections::BTreeSet<&str> = self.selection.iter().map(|k| k.account.as_str()).collect();
        for a in &q.actions {
            let role = match a {
                RuleAction::MoveToRole(r) => Some(*r),
                RuleAction::Delete => Some(FolderRole::Trash),
                _ => None,
            };
            match a {
                RuleAction::MoveTo(f) => {
                    if let Some(a) = accounts.iter().find(|a| self.folder(a, f).is_none()) {
                        return Err(CmdError::Params(format!("no folder `{f}` in {a}")));
                    }
                }
                RuleAction::MoveToAccount { account, folder } if self.folder(account, folder).is_none() => {
                    return Err(CmdError::Params(format!("no folder `{folder}`")));
                }
                _ => {}
            }
            if let Some(r) = role
                && accounts.iter().any(|a| self.account(a).and_then(|acc| acc.folder(r)).is_none())
            {
                return Err(CmdError::Failed(format!("this account has no {} folder", r.label().unwrap_or("such"))));
            }
            if matches!(a, RuleAction::MoveTo(_) | RuleAction::MoveToRole(_) | RuleAction::Delete | RuleAction::MoveToAccount { .. }) {
                for a in &accounts {
                    self.import_holds(a)?;
                }
            }
        }
        Ok(())
    }

    /// Do a Quick Step (by name, or its place in the list) to the selection: its forward first
    /// (every message, and the move after, checked before any is sent), its marks, then its
    /// move, which Undo brings back. A forward refused after some went: the rest of the step is
    /// done to those, and the answer says how many went, so that running it again forwards only
    /// the others.
    pub fn run_quick_step(&mut self, name: Option<&str>, index: Option<usize>) -> CmdResult {
        let at = match (name, index) {
            (Some(n), _) => self.quick_step_at(n).ok_or_else(|| CmdError::Params(format!("no Quick Step `{}`", n.trim())))?,
            (None, Some(i)) if i < self.prefs.quick_steps.len() => i,
            (None, Some(i)) => return Err(CmdError::Disabled(format!("there's no Quick Step {}", i.saturating_add(1)))),
            (None, None) => return Err(CmdError::Params("`name` or `index` is required".into())),
        };
        let q = self.prefs.quick_steps.get(at).cloned().ok_or_else(|| CmdError::Params("no such Quick Step".into()))?;
        // An AI agent's moves no mail to an account kept from agents (found in the ninth review:
        // the mail it sees went there).
        if q.actions.iter().any(|a| matches!(a, RuleAction::MoveToAccount { account, .. } if !self.reaches(account))) {
            return Err(CmdError::Disabled(format!("the Quick Step “{}” moves mail to an account kept from AI agents", q.name)));
        }
        if self.selection.is_empty() {
            return Err(CmdError::Disabled("no message selected".into()));
        }
        // A message named twice (`keys`) is forwarded once, as it's marked and moved once.
        let mut seen = std::collections::HashSet::new();
        self.selection.retain(|k| seen.insert(k.clone()));
        // Before anything of it is done: its marks were made, and then its move was refused.
        self.quick_move_ready(&q)?;
        let (mut forwarded, mut refused, asked) = (0, None, self.selection.len());
        if let Some(f) = q.forward.clone() {
            let f = f.checked()?;
            let keys = self.selection.clone();
            self.forwards_ready(&keys)?;
            for key in &keys {
                if let Err(e) = self.quick_forward(key, &f) {
                    refused = Some(e);
                    break;
                }
                forwarded += 1;
            }
            match refused {
                Some(e) if forwarded == 0 => return Err(e),
                Some(_) => self.selection = keys.get(..forwarded).map(<[MessageKey]>::to_vec).unwrap_or_default(),
                None => {}
            }
        }
        let mut target: Option<MoveTarget> = None;
        let mut across: Option<(String, String)> = None;
        for a in &q.actions {
            match a {
                RuleAction::MarkRead => {
                    self.flag_selection(Flag::Seen, Some(true))?;
                }
                RuleAction::Flag => {
                    self.flag_selection(Flag::Flagged, Some(true))?;
                }
                RuleAction::Pin => {
                    self.pin_selection(Some(true))?;
                }
                // A category deleted since is passed over.
                RuleAction::Categorize(c) => {
                    if self.category(c).is_some() {
                        self.categorize_selection(Some(c), None, Some(true))?;
                    }
                }
                RuleAction::MoveTo(f) => target = Some(MoveTarget::Folder(f.clone())),
                RuleAction::MoveToRole(r) => target = Some(MoveTarget::Role(*r)),
                RuleAction::Delete => target = Some(MoveTarget::Role(FolderRole::Trash)),
                RuleAction::MoveToAccount { account, folder } => across = Some((account.clone(), folder.clone())),
                // None is made with one ([`Session::checked_quick_step`]).
                RuleAction::CopyTo { .. } => {}
            }
        }
        let n = self.selection.len();
        if let Some((account, folder)) = across {
            self.transfer_selection(&account, &folder, true)?;
        } else if let Some(t) = target {
            self.move_selection(t)?;
        }
        if let Some(e) = refused {
            return Err(CmdError::Failed(format!("{forwarded} of {asked} forwarded, and the rest of the step done to them; then: {e}")));
        }
        Ok(serde_json::json!({ "name": q.name, "messages": n, "forwarded": forwarded }))
    }
}
