//! An account's settings checked before it's added, or before its servers change (Connect and
//! Save in its windows): each server signed in to once by the network layer, nothing written, and
//! how it went kept for the window to say by the field it's about. Only the latest check is
//! kept: one asked for again, or the window closed, leaves an earlier answer unheard. A server's
//! certificate made out to other names has the mail service's own servers looked for, as an
//! account's has (issue #402), so the window offers them before trusting it.

use super::*;
use mailcraft_model::job::Secret;
use mailcraft_model::{Checked, UntrustedCertificate};

/// A check asked for, and how it went: `None` for a server still being tried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountCheck {
    pub check: u64,
    pub incoming: Option<Checked>,
    pub outgoing: Option<Checked>,
    /// The address checked: its mail service's servers are looked for under it.
    pub email: String,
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
        self.account_check = Some(AccountCheck { check, email: config.email.trim().to_string(), ..AccountCheck::default() });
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

    /// The network layer's answer to check `check`: kept when it's the latest. A server elsewhere
    /// whose certificate is made out to other names has the mail service's own servers looked for.
    pub(crate) fn account_checked(&mut self, check: u64, incoming: Checked, outgoing: Checked) {
        let Some(c) = self.account_check.as_mut().filter(|c| c.check == check) else { return };
        let other_names: Vec<UntrustedCertificate> = [&incoming, &outgoing]
            .into_iter()
            .filter_map(|c| match c {
                Checked::Failed { certificate: Some(shown), .. } if shown.other_names && shown.remote => Some((**shown).clone()),
                _ => None,
            })
            .collect();
        let email = c.email.clone();
        c.incoming = Some(incoming);
        c.outgoing = Some(outgoing);
        for shown in other_names {
            self.look_for_provider_servers(checked_key(&email), email.clone(), &shown);
        }
    }

    /// The servers the checked address's mail service gives for its server `host`, whose
    /// certificate is made out to other names: `None` while they're looked for, or when they
    /// aren't; empty when none was found.
    pub fn checked_provider_servers(&self, host: &str) -> Option<&ProviderServers> {
        self.account_check.as_ref().and_then(|c| self.provider_servers(&checked_key(&c.email), host))
    }

    /// Whether the servers the checked address's mail service gives for `host` are being looked
    /// for.
    pub fn looking_for_checked_provider_servers(&self, host: &str) -> bool {
        self.account_check.as_ref().is_some_and(|c| self.looking_for_provider_servers(&checked_key(&c.email), host))
    }
}

/// What the mail service's servers found for a checked address are kept under, beside those of
/// accounts (whose ids are `a1`, `a2`…).
fn checked_key(email: &str) -> String {
    format!("check:{}", email.trim().to_ascii_lowercase())
}
