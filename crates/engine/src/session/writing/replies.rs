//! The session: answering and forwarding a message (Reply, Reply all, Forward, and Forward as
//! an attachment), from the reading pane or its own window.

use super::*;

/// What a reply or forward goes with ([`Session::reply_head`]).
pub(crate) struct ReplyHead {
    pub(crate) account: String,
    pub(crate) from: String,
    pub(crate) signature: Option<mailcraft_model::Signature>,
    pub(crate) encrypted: bool,
    pub(crate) scheme: Option<Scheme>,
}

impl Session {
    /// What an answer to message `key` (`parsed`, protected as `security` says) goes with:
    /// the account and address it's from, their signature, and whether it's encrypted, how.
    pub(crate) fn reply_head(&self, key: &MessageKey, security: Option<&Security>, parsed: &Parsed) -> ReplyHead {
        let encrypted = security.is_some_and(|s| matches!(s.lock, Some(Lock::Open { .. }))) && self.can_protect(&key.account);
        // Answered the way it came, when the account can.
        let came_as = security.map(|s| if s.pgp { Scheme::Pgp } else { Scheme::Smime });
        let scheme = came_as
            .filter(|s| encrypted && if *s == Scheme::Pgp { self.pgp_key(&key.account).is_some() } else { self.identity(&key.account).is_some() });
        // Answered from an account that can send (not the data file it's in).
        let account = self.sending_account(key.account.clone());
        // From the address it was sent to, when that's one of the account's others and not its
        // own as well (issue #81): the answer comes from where the mail went.
        let from = self.account(&account).filter(|_| account == key.account).map(|a| &a.config).and_then(|config| {
            let sent_to = |email: &str| parsed.to.iter().chain(&parsed.cc).any(|t| t.email.eq_ignore_ascii_case(email));
            // One's own mail, written from one of them, is followed up from it.
            let own = config.identity(&parsed.from.email).map(|i| i.email.clone());
            // Mail in a shared mailbox is answered from it, when the account still has it added.
            let shared = self.folder(&account, &key.folder).and_then(|f| f.mailbox.clone()).filter(|mailbox| config.has_shared(mailbox));
            // Sent to none of its addresses (a list's mail, a hidden copy): from the one its new
            // mail is written from (issue #88).
            own.or_else(|| {
                shared.or_else(|| {
                    if sent_to(&config.email) {
                        None
                    } else {
                        config
                            .identities
                            .iter()
                            .find(|i| sent_to(&i.email))
                            .map(|i| i.email.clone())
                            .or_else(|| Some(config.new_mail_from().to_string()))
                    }
                })
            })
        });
        let from = from.unwrap_or_default();
        let signature = self.signature_for(&account, &from, true);
        ReplyHead { account, from, signature, encrypted, scheme }
    }

    pub fn reply_compose(&mut self, mode: ReplyMode) -> CmdResult {
        let r = self.reading.clone().ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
        let window = self.prefs.reply_window;
        self.reply_to(r, mode, window)
    }

    /// Answer or forward the message open in a window of its own (`key`), as Outlook does there:
    /// written in a window of its own too, whatever the reading pane does, the main window left
    /// where it was (issue #461: the message was opened there, and the reply written in its
    /// place).
    pub fn reply_in_window(&mut self, key: &MessageKey, mode: ReplyMode) -> CmdResult {
        let r =
            self.windows.iter().find(|w| w.key == *key).cloned().ok_or_else(|| CmdError::Disabled("the message isn't open in a window".into()))?;
        // What's being written in the main window stays there, as it was (set aside, it went
        // into a window of its own, or was dropped unwritten).
        let main = self.compose.take_if(|c| !c.window);
        let out = self.reply_to(r, mode, true);
        if let Some(main) = main
            && let Some(new) = self.compose.replace(main)
        {
            self.composes.push(new);
        }
        out
    }

    /// Answer or forward the message read as `r`, written in a window of its own when `window`.
    fn reply_to(&mut self, r: Reading, mode: ReplyMode, window: bool) -> CmdResult {
        // The reply's own copy (the quote's pictures are put in it), the one shown left as it is.
        let mut parsed = Arc::unwrap_or_clone(r.parsed.ok_or_else(|| CmdError::Disabled("the message is still downloading".into()))?);
        // Forwarded, its files go with it: not before they've come.
        if r.text_first && mode == ReplyMode::Forward {
            return Err(CmdError::Failed(super::STILL_COMING.into()));
        }
        let ReplyHead { account, from, signature, encrypted, scheme } = self.reply_head(&r.key, r.security.as_ref(), &parsed);
        let block = Self::signature_text(signature.as_ref(), self.prefs.signature_line);
        let sig = block.as_str();
        let raw = self.readable_raw(&r.key);
        let original = parsed.clone();
        // The pictures in the quoted message go with it (they showed as "[picture]", issue #10).
        let (inline, quoted, given) = raw.as_deref().map(|raw| mime::quoted_pictures_given(&mut parsed, raw)).unwrap_or_default();
        // Written in HTML, the original goes as it came, its columns and all (the editor's text
        // has no tables), after who sent it to whom and when, which stay the text's.
        let html = raw.as_deref().filter(|_| parsed.had_html).and_then(mime::html_body).unwrap_or_default();
        let mut words = self.mail_words.quote.clone();
        // A forward stays as Outlook's, whoever it goes to reading who wrote what to whom.
        words.one_line = mode != ReplyMode::Forward && self.prefs.reply_one_line;
        words.quoted = mode != ReplyMode::Forward && self.prefs.reply_quoted;
        let quote = Quote::of(r.key.clone(), original, &parsed, &given, &html).map(|q| Arc::new(Quote { quoted: words.quoted, ..q }));
        let me = self.me_replying(&account, &from);
        let (d, styles) = if quote.is_some() {
            mime::reply_head_doc(&parsed, mode, &me, &self.clock, &words, sig)
        } else {
            mime::reply_doc(&parsed, mode, &me, &self.clock, &words, sig)
        };
        let id = self.fresh_id();
        let read_receipt = self.read_receipt_from(&account);
        let mut attachments = Vec::new();
        if mode == ReplyMode::Forward
            && let Some(raw) = &raw
        {
            // Pictures the quote shows go in it; any other, inline or not, as a file (a picture
            // sent inline beside plain text was lost).
            let wanted: Vec<usize> = parsed.attachments.iter().map(|a| a.index).filter(|i| !quoted.contains(i)).collect();
            let mut outs: HashMap<usize, OutAttachment> = mime::attachments_out(raw, &wanted).into_iter().collect();
            for a in parsed.attachments.iter().filter(|a| !quoted.contains(&a.index)) {
                if let Some(out) = outs.remove(&a.index) {
                    attachments.push(OutAttachment { name: a.name.clone(), ..out });
                }
            }
        }
        self.open_compose(Compose {
            id,
            account,
            from,
            signature: block.clone(),
            to: addr::format_field(&d.to),
            cc: addr::format_field(&d.cc),
            subject: d.subject,
            body: d.body,
            styles,
            in_reply_to: d.in_reply_to,
            references: d.references,
            attachments,
            inline,
            mode: Some(mode),
            source: Some(r.key),
            // An answer to encrypted mail quotes it: encrypted too, and signed, when it can be.
            sign: encrypted,
            encrypt: encrypted,
            scheme,
            window,
            quote,
            font: self.prefs.compose_font.clone(),
            size: self.prefs.compose_size,
            html: self.prefs.compose_html,
            read_receipt,
            ..Default::default()
        });
        self.style_signature(signature.as_ref());
        self.made_now(id);
        Ok(serde_json::json!({ "compose": id }))
    }

    /// Forward the open message as an attachment, as Outlook's More › Forward as Attachment: the
    /// original goes along whole (an `.eml`), the new message holds only the signature.
    pub fn forward_as_attachment(&mut self) -> CmdResult {
        let r = self.reading.clone().ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
        let raw =
            self.store.as_ref().and_then(|s| s.read_body(&r.key)).ok_or_else(|| CmdError::Disabled("the message is still downloading".into()))?;
        let parsed = r.parsed.ok_or_else(|| CmdError::Disabled("the message is still downloading".into()))?;
        // Its files go with it: not before they've come.
        if r.text_first {
            return Err(CmdError::Failed(super::STILL_COMING.into()));
        }
        // From the account it goes from (not the data file it's in), with its signature.
        let ReplyHead { account, from, signature, encrypted, scheme } = self.reply_head(&r.key, r.security.as_ref(), &parsed);
        // Who it's to and its subject as a forward's (its text left out: none goes).
        let (d, _) = mime::reply_head_doc(&parsed, ReplyMode::Forward, &self.me(&account), &self.clock, &self.mail_words.quote, "");
        let subject = parsed.subject.trim();
        let name = format!("{}.eml", if subject.is_empty() { "message" } else { subject });
        let id = self.fresh_id();
        let read_receipt = self.read_receipt_from(&account);
        let mut c = Compose {
            id,
            account,
            from,
            to: addr::format_field(&d.to),
            cc: addr::format_field(&d.cc),
            subject: d.subject,
            in_reply_to: d.in_reply_to,
            references: d.references,
            attachments: vec![OutAttachment { name, mime: "message/rfc822".into(), data: raw, ..Default::default() }],
            mode: Some(ReplyMode::Forward),
            source: Some(r.key),
            sign: encrypted,
            encrypt: encrypted,
            scheme,
            window: self.prefs.reply_window,
            font: self.prefs.compose_font.clone(),
            size: self.prefs.compose_size,
            html: self.prefs.compose_html,
            read_receipt,
            ..Default::default()
        };
        c.set_text(String::new());
        self.open_compose(c);
        self.put_signature(signature.as_ref(), None)?;
        self.made_now(id);
        Ok(serde_json::json!({ "compose": id }))
    }
}
