//! A Quick Step's forward (issue #405), as Outlook's "Forward to": each message the step is done
//! to forwarded to the people it names, with its words after the subject, and sent at once, before
//! the rest of the step moves it. Sent as a forward written here is sent (the account's S/MIME
//! defaults, the organisation's disclaimer, Undo send's wait, back in a window to be fixed if
//! it's refused), but written as plain text: the original quoted as its text, the signature's
//! text, the account's encryption only where it signs or encrypts everything.

use super::*;
use crate::session::writing::ReplyHead;

/// The most people a Quick Step forwards to, and characters it adds to a subject.
const TO_MAX: usize = 20;
const ADD_MAX: usize = 100;
/// The most messages one Quick Step forwards at once.
pub const FORWARD_MAX: usize = 50;

/// Where a Quick Step forwards each message it's done to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickForward {
    /// Who to: addresses as To takes them (`a@x.example; Ann <b@y.example>`).
    pub to: String,
    /// Put after the forward's subject (`FW: <its subject> <this>`): empty, nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub add_to_subject: String,
}

impl QuickForward {
    /// It checked: people to forward to, each an address, and words fit for a subject. Made
    /// here, and again before it's done (one from the settings file or the organisation's).
    pub(super) fn checked(self) -> Result<QuickForward, CmdError> {
        let people = addr::parse_list(&self.to).map_err(|bad| CmdError::Params(format!("forward to: not an email address: {bad}")))?;
        if people.is_empty() {
            return Err(CmdError::Params("forward to: add at least one address".into()));
        }
        if people.len() > TO_MAX {
            return Err(CmdError::Params(format!("forward to: {TO_MAX} people at most")));
        }
        let add = self.add_to_subject.trim();
        if add.chars().count() > ADD_MAX || add.chars().any(char::is_control) {
            return Err(CmdError::Params(format!("the words added to the subject: one line of {ADD_MAX} characters at most")));
        }
        // As To writes them, without the place it leaves for one more.
        let to = addr::format_field(&people).trim_end().trim_end_matches(';').to_string();
        Ok(QuickForward { to, add_to_subject: add.to_string() })
    }
}

impl Session {
    /// Message `key` as it can be forwarded: as it reads. Refused for one not on this computer
    /// yet (or only its text), and an encrypted one, which is forwarded from its window, where
    /// its writer chooses how.
    pub(super) fn forwardable(&self, key: &MessageKey) -> Result<Vec<u8>, CmdError> {
        let raw = self.body_raw(key).ok_or_else(|| CmdError::Disabled("a message isn't on this computer yet: open it, then try again".into()))?;
        if mime::is_text_first(&raw) {
            return Err(CmdError::Failed(super::super::STILL_COMING.into()));
        }
        let (raw, _, encrypted) = self.as_written(key, raw);
        let sealed = mime::smime::is_protected(&raw) || !matches!(mime::pgp::protection(&raw), mime::pgp::Protection::None);
        if encrypted || sealed {
            return Err(CmdError::Failed("an encrypted message isn't forwarded by a Quick Step: forward it from its window".into()));
        }
        Ok(raw)
    }

    /// Each of `keys` checked before any is forwarded: not too many, each there to forward
    /// ([`Session::forwardable`]), readable, and from an account that can send.
    pub(super) fn forwards_ready(&self, keys: &[MessageKey]) -> Result<(), CmdError> {
        if keys.len() > FORWARD_MAX {
            return Err(CmdError::Params(format!("a Quick Step forwards {FORWARD_MAX} messages at most: select fewer")));
        }
        for key in keys {
            let raw = self.forwardable(key)?;
            let parsed = mime::parse(&raw).ok_or_else(|| CmdError::Failed("a message can't be read".into()))?;
            self.can_send(&self.reply_head(key, None, &parsed).account)?;
        }
        Ok(())
    }

    /// Message `key` forwarded as `f` says, and sent; it's marked forwarded.
    pub(super) fn quick_forward(&mut self, key: &MessageKey, f: &QuickForward) -> CmdResult {
        let raw = self.forwardable(key)?;
        let raw = raw.as_slice();
        let parsed = mime::parse(raw).ok_or_else(|| CmdError::Failed("the message can't be read".into()))?;
        let ReplyHead { account, from, signature, .. } = self.reply_head(key, None, &parsed);
        self.can_send(&account)?;
        let block = Self::signature_text(signature.as_ref(), self.prefs.signature_line);
        let me = self.me_replying(&account, &from);
        let (d, styles) = mime::reply_doc(&parsed, ReplyMode::Forward, &me, &self.clock, &self.mail_words.quote, &block);
        // Its files go with it, the pictures in its text too.
        let wanted: Vec<usize> = parsed.attachments.iter().map(|a| a.index).collect();
        let mut outs: HashMap<usize, OutAttachment> = mime::attachments_out(raw, &wanted).into_iter().collect();
        let attachments =
            parsed.attachments.iter().filter_map(|a| outs.remove(&a.index).map(|out| OutAttachment { name: a.name.clone(), ..out })).collect();
        let subject = if f.add_to_subject.trim().is_empty() { d.subject } else { format!("{} {}", d.subject.trim_end(), f.add_to_subject.trim()) };
        let id = self.fresh_id();
        let mut c = Compose {
            id,
            account,
            from,
            signature: block,
            to: f.to.clone(),
            subject,
            body: d.body,
            styles,
            in_reply_to: d.in_reply_to,
            references: d.references,
            attachments,
            mode: Some(ReplyMode::Forward),
            font: self.prefs.compose_font.clone(),
            size: self.prefs.compose_size,
            html: self.prefs.compose_html,
            ..Default::default()
        };
        c.find_signature();
        // Signed or encrypted as the account sends everything.
        self.smime_defaults(&mut c);
        let mut d = self.draft_of(&c, false)?;
        if let Some(email) = self.account(&c.account).map(|a| a.config.email.clone()) {
            self.add_disclaimer(&email, &mut d);
        }
        let sent = self.send_written(&c, d, true)?;
        // On its way: refused, it comes back in a window of its own to be fixed and sent again,
        // as one written here does.
        if (sent.get("sending").is_some() || sent.get("protecting").is_some()) && self.sent_away.len() < 64 {
            c.sending = true;
            self.sent_away.push(c);
        }
        // Marked now, though it may yet be refused, or undone (Undo send opens the forward again):
        // the step moves it next, where a mark owed until it's delivered wouldn't find it. Undone,
        // it stays marked and moved.
        self.apply_op(&key.account.clone(), Op::SetFlag { keys: vec![key.clone()], flag: Flag::Forwarded, on: true });
        Ok(sent)
    }
}
