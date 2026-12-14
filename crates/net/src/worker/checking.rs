//! An account's settings checked before it's added, or before its servers change: its
//! incoming server and its outgoing one each signed in to once, as the account would connect,
//! then left, nothing read or written. What failed is said with where the fix is
//! ([`CheckedAt`]), so the window can say it by the field it's about, while it's still open.

use mailcraft_model::{Checked, CheckedAt, IncomingServer};

use super::routing::threads::spawn;
use super::*;

impl Pool {
    /// Check `account`'s settings on a thread of its own (a server that doesn't answer takes its
    /// time), and answer with [`Event::AccountChecked`]. `password` as typed, or the one kept
    /// for the account; `smtp_password` the outgoing server's own likewise.
    pub(super) fn check_account(&self, check: u64, account: AccountConfig, password: Option<Secret>, smtp_password: Option<Secret>) {
        if self.offline {
            let why = "MailCraft is working offline: turn Work offline off to check the settings";
            let failed = || Checked::Failed { error: why.into(), at: CheckedAt::Other, certificate: None };
            return self.sink.emit(Event::AccountChecked { check, incoming: failed(), outgoing: failed() });
        }
        let password = password.map(|p| p.0).or_else(|| self.creds.get(&account)).unwrap_or_default();
        let smtp_password = smtp_password.map(|p| p.0).or_else(|| self.creds.get_smtp(&account));
        let sink = self.sink.clone();
        let spawned = spawn("account-check", move || {
            let (incoming, outgoing) = settings(&account, &password, smtp_password.as_deref());
            sink.emit(Event::AccountChecked { check, incoming, outgoing });
        });
        if let Err(e) = spawned {
            let failed = || Checked::Failed { error: format!("the check couldn't start: {e}"), at: CheckedAt::Other, certificate: None };
            self.sink.emit(Event::AccountChecked { check, incoming: failed(), outgoing: failed() });
        }
    }
}

/// How `account`'s incoming and outgoing servers check, signing in with `password` (the
/// outgoing server's own `smtp_password` where it has its own user name). One that signs in
/// in the browser, or has no server, isn't checked here: signing in is its check.
pub(crate) fn settings(account: &AccountConfig, password: &str, smtp_password: Option<&str>) -> (Checked, Checked) {
    if account.oauth.is_some() || account.graph.is_some() || account.is_local() {
        return (Checked::Skipped, Checked::Skipped);
    }
    let incoming = checked(incoming(account, password));
    // JMAP and Exchange send through their own connection: there's no SMTP server to check.
    let outgoing = if account.is_api() || account.smtp.host.trim().is_empty() {
        Checked::Skipped
    } else {
        let own = account.smtp_username.as_deref().map(str::trim).filter(|u| !u.is_empty());
        let (user, secret) = match own {
            Some(u) => (u, smtp_password.unwrap_or_default()),
            None => (account.login_name(), password),
        };
        let sign_in = crate::smtp::SignIn { user, password: secret, oauth: false, method: account.smtp_sign_in };
        checked(crate::smtp::sign_in_only(&account.smtp, sign_in, crate::stream::Trusted::of(account)))
    };
    (incoming, outgoing)
}

/// Sign in to the incoming server as the account connects ([`super::account`]'s `open`), and
/// leave.
fn incoming(acc: &AccountConfig, secret: &str) -> Result<()> {
    let user = acc.login_name();
    // The account's own choice of it, as it connects, and as an agent's question names it.
    match acc.incoming_server() {
        // Signing in in the browser is its check ([`settings`]).
        IncomingServer::Graph(_) => Ok(()),
        IncomingServer::Pop(_) => crate::pop::open(acc, secret)?.quit(),
        IncomingServer::Ews(url) => {
            let agent = acc.user_agent.as_deref();
            let url =
                if url == crate::ews::AUTODISCOVER { crate::ews::autodiscover_as(&acc.email, user, secret, None, agent)? } else { url.to_string() };
            crate::ews::Client::connect_as(&url, user, secret, &acc.email, agent)?;
            Ok(())
        }
        IncomingServer::Jmap(url) => {
            jmap::Client::connect(url, user, secret, false)?;
            Ok(())
        }
        IncomingServer::Imap(imap) => {
            let mut c = Client::connect_trusting(imap, crate::stream::Trusted::of(acc))?;
            c.login_as(user, secret, acc.sign_in)?;
            c.logout();
            Ok(())
        }
    }
}

/// A server's check from how signing in went: a failure with where its fix is.
pub(crate) fn checked(r: Result<()>) -> Checked {
    let Err(e) = r else { return Checked::Ok };
    let at = match &e {
        NetError::Untrusted(_) => CheckedAt::Certificate,
        NetError::Auth(_) => CheckedAt::Password,
        NetError::Tls(_) => CheckedAt::Security,
        // `stream::connect`'s own words for a name that doesn't resolve.
        NetError::Io(io) if io.to_string().starts_with("no server called") => CheckedAt::Server,
        NetError::Io(io)
            if matches!(
                io.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::TimedOut
                    | std::io::ErrorKind::WouldBlock
                    | std::io::ErrorKind::HostUnreachable
                    | std::io::ErrorKind::NetworkUnreachable
            ) =>
        {
            CheckedAt::Port
        }
        _ => CheckedAt::Other,
    };
    let certificate = match &e {
        NetError::Untrusted(shown) => Some(shown.clone()),
        _ => None,
    };
    Checked::Failed { error: e.to_string(), at, certificate }
}

#[cfg(test)]
#[path = "checking_tests.rs"]
mod tests;
