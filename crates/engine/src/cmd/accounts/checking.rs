//! `account.check`: an account's settings checked before it's added or saved, as Connect and
//! Save in its windows do, so a mistake is said there rather than after.

use super::*;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("account.check", "Check account settings", "File › Accounts", check_account).params(
            r#"{…account.add's params, "trustedCertificates"?: [string] (fingerprints the user trusted as they were checked)} or {"account": string, …account.update's params, "password"?: string (a new one; else the one kept)}: each server signed in to once, nothing sent or kept; returns {"check": number}, and the session's account check says how it went"#,
        )
        .asks(),
    ]
}

impl Session {
    /// The settings `account.check` with `v` would sign in with, as an agent's question says
    /// where they go; `None` when they can't be read (the check is refused too).
    pub fn account_to_check(&self, v: &Value) -> Option<AccountConfig> {
        if p::str(v, "account").is_some() {
            updated_account(self, v).ok().map(|(c, _)| c)
        } else {
            new_account(self, &self.with_org_servers(v)).ok().map(|n| n.config)
        }
    }
}

fn check_account(s: &mut Session, v: &Value) -> CmdResult {
    let (config, password, smtp_password) = if p::str(v, "account").is_some() {
        let (config, smtp_password) = updated_account(s, v)?;
        let password = p::str(v, "password").filter(|p| !p.is_empty()).map(str::to_string);
        (config, password, smtp_password)
    } else {
        let with_org = s.with_org_servers(v);
        if p::str(&with_org, "dav").is_some() {
            return Err(CmdError::Params("a calendars and contacts account is checked as it's added".into()));
        }
        let NewAccount { config, password, smtp_password, .. } = new_account(s, &with_org)?;
        (config, password, smtp_password)
    };
    let check = s.check_settings(config, password, smtp_password);
    Ok(json!({"check": check}))
}
