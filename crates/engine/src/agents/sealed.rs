//! What an AI agent was told out of an encrypted message isn't put in clear on a server unasked
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-ninth review: with the safe commands always
//! allowed, it read one, wrote its text in a message of its own and saved that as a draft), and
//! what it changes that turns a message's encryption off is said.

use serde_json::Value;

use crate::{Begins, Compose, Lock, Reach, Session};

/// Whether `r` was encrypted, its text there to read.
fn opened(r: &crate::Reading) -> bool {
    r.security.as_ref().is_some_and(|s| matches!(s.lock, Some(Lock::Open { .. })))
}

/// Whether `params` give a message begun anything but the account it's from.
fn gives_text(params: &Value) -> bool {
    let given = |v: &Value| !v.is_null() && v.as_str().is_none_or(|t| !t.trim().is_empty());
    params.as_object().is_none_or(|o| o.iter().any(|(k, v)| k != "account" && given(v)))
}

impl Session {
    /// Whether a message shown (in the reading pane or a window of its own) was encrypted, its
    /// text there to read.
    fn shows_decrypted(&self) -> bool {
        self.reading.iter().chain(&self.windows).any(opened)
    }

    /// An agent was given what the window shows: a command of its was run there, or it had a
    /// picture of it. With an encrypted message's text in it, its own messages aren't free
    /// from then on, until MailCraft closes ([`Self::agents_text_in_clear`]).
    pub fn agents_see_window(&mut self) {
        self.agents_had_decrypted |= self.shows_decrypted();
    }

    /// Whether an agent's `command` with `params` leaves a message that isn't to be encrypted,
    /// when an agent was given text out of one that was: asked about, however agents are
    /// allowed. Any command on the message being written: what it adds, and saving it; and any
    /// that begins one, with what it's given, or with an encrypted message's text under it
    /// (found in the thirtieth review: a message begun from a mailto: link, its text in it, was
    /// saved in Drafts on its own minutes later).
    pub fn agents_text_in_clear(&self, command: &str, params: &Value) -> bool {
        let registry = self.registry();
        let Some(spec) = registry.get(command) else { return false };
        match spec.begins {
            Some(Begins::Given) => self.agents_had_decrypted && gives_text(params) && !self.begun_encrypted(),
            Some(Begins::Answer) => self.answers_decrypted(params) && !self.begun_encrypted(),
            None => {
                let on_message = spec.acts_on_message() && !spec.agents_always_free();
                on_message && self.agents_had_decrypted && self.compose.as_ref().is_some_and(|c| !self.encrypted_after(c, command, params))
            }
        }
    }

    /// Whether the message `params` name, or the one open, was encrypted: an answer has its text.
    fn answers_decrypted(&self, params: &Value) -> bool {
        let key = params.get("key").and_then(Value::as_str).and_then(mailcraft_model::MessageKey::from_id);
        self.reading.as_ref().is_some_and(opened) || self.windows.iter().any(|r| Some(&r.key) == key.as_ref() && opened(r))
    }

    /// Whether a message begun now is to be encrypted whomever it's to, from whichever account.
    fn begun_encrypted(&self) -> bool {
        let mut from = self.accounts.iter().map(|a| a.config.id.as_str()).filter(|id| self.send_block(id).is_none()).peekable();
        from.peek().is_some() && from.all(|id| self.can_protect(id) && self.smime_settings(id).encrypt)
    }

    /// Whether `c` is to be encrypted once `command` with `params` ran.
    fn encrypted_after(&self, c: &Compose, command: &str, params: &Value) -> bool {
        if c.encrypt_auto { matches!(self.reach_after(c, command, params), Reach::Everyone(_)) } else { c.encrypt }
    }

    /// Why the message being written, which is to be encrypted now, no longer is once `command`
    /// with `params` ran: whom it goes to or from decides it, and those it changes. `None`: it
    /// stays as it is. For an agent's question to say: it's saved in Drafts in clear then.
    pub fn encryption_lost(&self, command: &str, params: &Value) -> Option<Reach> {
        let c = self.compose.as_ref().filter(|c| c.encrypt_auto)?;
        if !matches!(self.work_out_reach(c), Reach::Everyone(_)) {
            return None;
        }
        Some(self.reach_after(c, command, params)).filter(|r| !matches!(r, Reach::Everyone(_)))
    }

    /// Whether `c` can be encrypted once `command` with `params` changed whom it goes to and from.
    fn reach_after(&self, c: &Compose, command: &str, params: &Value) -> Reach {
        let given = |k: &str| params.get(k).and_then(Value::as_str).filter(|_| command == "compose.update").map(str::to_string);
        let [to, cc, bcc] = self.recipients_after(command, params).unwrap_or_else(|| [c.to.clone(), c.cc.clone(), c.bcc.clone()]);
        let account = given("account").unwrap_or_else(|| c.account.clone());
        let own = |a: &str| self.account(a).map(|a| a.config.new_mail_from().to_string()).unwrap_or_default();
        let from = given("from").unwrap_or_else(|| if account == c.account { c.from.clone() } else { own(&account) });
        // Only what decides it: its files can be large.
        self.work_out_reach(&Compose { id: c.id, account, from, to, cc, bcc, scheme: c.scheme, ..Compose::default() })
    }
}
