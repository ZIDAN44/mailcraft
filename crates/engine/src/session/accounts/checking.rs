//! An account's settings checked before it's added, or before its servers change (Connect and
//! Save in its windows): each server signed in to once by the network layer, nothing written, and
//! how it went kept for the window to say by the field it's about. Only the latest check is
//! kept: one asked for again, or the window closed, leaves an earlier answer unheard.

use super::*;
use mailcraft_model::Checked;
use mailcraft_model::job::Secret;

/// A check asked for, and how it went: `None` for a server still being tried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountCheck {
    pub check: u64,
    pub incoming: Option<Checked>,
    pub outgoing: Option<Checked>,
}

impl AccountCheck {
    /// Both servers answered.
    pub fn done(&self) -> bool {
        self.incoming.is_some() && self.outgoing.is_some()
    }

    /// Both servers signed in to (or needed no check).
    pub fn passed(&self) -> bool {
        self.incoming.as_ref().is_some_and(Checked::passed) && self.outgoing.as_ref().is_some_and(Checked::passed)
    }

    /// Done, and what failed may not be the settings (no network, a server down for now): the
    /// account can be added anyway.
    pub fn may_add_anyway(&self) -> bool {
        let fine = |c: &Option<Checked>| c.as_ref().is_some_and(|c| c.passed() || c.may_be_passing());
        self.done() && !self.passed() && fine(&self.incoming) && fine(&self.outgoing)
    }
}

impl Session {
    /// Check `config`'s servers with `password` (`None`: the one kept for `config.id`) and the
    /// outgoing server's own `smtp_password`: the number the answer comes with. An earlier check
    /// still under way is no longer heard.
    pub fn check_settings(&mut self, config: AccountConfig, password: Option<String>, smtp_password: Option<String>) -> u64 {
        self.checks = self.checks.wrapping_add(1);
        let check = self.checks;
        self.account_check = Some(AccountCheck { check, ..AccountCheck::default() });
        self.jobs.push(Job::CheckAccount { check, account: config, password: password.map(Secret), smtp_password: smtp_password.map(Secret) });
        check
    }

    /// The latest check, while its window is open.
    pub fn account_check(&self) -> Option<&AccountCheck> {
        self.account_check.as_ref()
    }

    /// The window closed, or its settings changed: what the check said no longer holds.
    pub fn forget_account_check(&mut self) {
        self.account_check = None;
    }

    /// The network layer's answer to check `check`: kept when it's the latest.
    pub(crate) fn account_checked(&mut self, check: u64, incoming: Checked, outgoing: Checked) {
        if let Some(c) = self.account_check.as_mut().filter(|c| c.check == check) {
            c.incoming = Some(incoming);
            c.outgoing = Some(outgoing);
        }
    }
}
