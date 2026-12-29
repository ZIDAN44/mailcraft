//! The session: whether a message can be sent from an account. Only an account with a server
//! to send through can: with none set up, or from an Outlook data file or a mailbox kept only on
//! this computer, nothing would go, so nothing says it went (a message written with only a data
//! file open was "sent" into the file's Sent Items). The sample mailbox, a demonstration, files
//! what it sends in its Sent folder.

use super::*;

/// Why mail can't be sent from an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendBlock {
    /// There is no such account (none is set up, or it was removed).
    NoAccount,
    /// An Outlook data file opened here: it holds mail, it has no server to send through.
    DataFile,
    /// A mailbox kept on this computer only, with no server.
    NoServer,
    /// An account that sends over SMTP, without an outgoing server.
    NoOutgoingServer,
}

impl SendBlock {
    /// What the error says (the window says it in the user's language).
    pub fn reason(self) -> &'static str {
        match self {
            SendBlock::NoAccount => "add an account to send mail",
            SendBlock::DataFile => "mail can't be sent from an Outlook data file: add an account to send mail",
            SendBlock::NoServer => "mail can't be sent from a mailbox kept only on this computer: add an account to send mail",
            SendBlock::NoOutgoingServer => "the account has no outgoing (SMTP) server: add one in its settings to send mail",
        }
    }
}

impl Session {
    /// Why mail can't be sent from `account`, or `None` when it can.
    pub fn send_block(&self, account: &str) -> Option<SendBlock> {
        let Some(a) = self.account(account) else { return Some(SendBlock::NoAccount) };
        if a.is_data_file() {
            Some(SendBlock::DataFile)
        } else if a.is_local() {
            (a.config.id != crate::sample::SAMPLE_ACCOUNT).then_some(SendBlock::NoServer)
        } else if !a.config.is_api() && a.config.smtp.host.trim().is_empty() {
            Some(SendBlock::NoOutgoingServer)
        } else {
            None
        }
    }

    /// Why the message being written can't be sent from its account (none written: none).
    pub fn compose_send_block(&self) -> Option<SendBlock> {
        self.compose.as_ref().and_then(|c| self.send_block(&c.account))
    }

    /// Whether the message being written is to no one: its addresses read, none in To, Cc or
    /// Bcc. Send refuses it for that (a `Params` error, its words for scripts); the window
    /// asks this to say so in its own.
    pub fn compose_has_no_recipient(&self) -> bool {
        self.compose.as_ref().and_then(|c| self.draft_of(c, false).ok()).is_some_and(|d| no_recipient(&d))
    }

    /// `account` when mail can be sent from it; else the first account that can send, as Outlook
    /// writes from the default account in a data file's folders; else `account` still (its
    /// Send says why it can't).
    pub(crate) fn sending_account(&self, account: String) -> String {
        if self.send_block(&account).is_none() {
            return account;
        }
        self.accounts.iter().map(|a| &a.config.id).find(|id| self.send_block(id).is_none()).cloned().unwrap_or(account)
    }

    /// An account that can send was added: each message being written from one that can't (a
    /// data file's, or one gone) goes From it, its signature following as a From change does,
    /// so the message the bar asked to add an account for can go.
    pub(crate) fn move_to_sending_account(&mut self) {
        self.each_compose(Self::move_compose_to_sending_account);
    }

    fn move_compose_to_sending_account(&mut self) {
        let Some(account) = self.compose.as_ref().filter(|c| !c.sending).map(|c| c.account.clone()) else { return };
        let to = self.sending_account(account.clone());
        if to == account {
            return;
        }
        let mut was_from = String::new();
        if let Some(c) = self.compose.as_mut() {
            c.account = to;
            was_from = std::mem::take(&mut c.from);
        }
        self.follow_from(&account, &was_from);
    }

    /// An error unless mail can be sent from `account`.
    pub(crate) fn can_send(&self, account: &str) -> Result<(), CmdError> {
        match self.send_block(account) {
            Some(b) => Err(CmdError::Disabled(b.reason().into())),
            None => Ok(()),
        }
    }
}

/// A message to no one, which Send refuses ([`Session::compose_has_no_recipient`]).
pub(super) fn no_recipient(d: &mime::Draft) -> bool {
    d.recipients().is_empty()
}

impl Session {
    /// The address `c` goes from in `d`'s Bcc, when the user has a copy of all they send sent to
    /// them (issue #497), unless it goes there already.
    pub(super) fn bcc_myself(&self, c: &Compose, d: &mut mime::Draft) {
        if !self.prefs.bcc_myself || no_recipient(d) {
            return;
        }
        let Some(me) = self.account(&c.account).map(|a| a.config.sender(&c.from)).filter(|a| !a.email.trim().is_empty()) else { return };
        if !d.recipients().iter().any(|r| r.trim().eq_ignore_ascii_case(me.email.trim())) {
            d.bcc.push(me);
        }
    }
}
