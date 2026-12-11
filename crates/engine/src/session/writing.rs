//! The session: messages being written, drafts and sending.

use mailcraft_model::lookalike;

use super::*;

mod autosave;
mod bodies;
mod check_names;
mod drafts;
mod groups;
mod keeping;
mod outbox;
mod quote;
mod reactions;
mod reopen;
mod sending;
mod signatures;
mod tables;
mod templates;
mod undo_send;
pub use autosave::{AutoSave, SAVE_DRAFTS_MAX};
pub use drafts::Drafted;
pub(crate) use drafts::DraftedMemo;
pub use groups::RecipientGroups;
pub use quote::Quote;
pub use reactions::Reactions;
pub use sending::SendBlock;
pub use signatures::signature_parts;
#[cfg(test)]
pub(crate) use templates::{TEMPLATE_TEXT_MAX, TEMPLATES_MAX};
pub use templates::{TEMPLATE_TITLE_MAX, Template};
pub(crate) use templates::{TEMPLATES_DOC, sound_templates};
pub use undo_send::{UNDO_SEND_MAX, UndoHold};

/// From this many people (counted as [`SendCheck::Exposed`] says), sending to all of them in To
/// and Cc asks first.
const EXPOSED_FROM: usize = 8;

/// Something to look at before a message goes (`compose.send` holds it and says what).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SendCheck {
    /// A recipient's domain looks like `like`, one the user deals with, but isn't it: a typo,
    /// or a reply going to someone passing for a colleague.
    Lookalike { address: String, like: String },
    /// Everyone in To and Cc sees everyone else's address: `count` people who may not know each
    /// other (each organisation outside the sender's own counted once, each address at a big mail
    /// service on its own).
    Exposed { count: usize },
    /// Its text says something is attached (`word`, as
    /// `mailcraft_model::messages::attachment_words` finds it), but nothing is (issue #406).
    NoAttachment { word: String },
}

/// What a reply or forward goes with ([`Session::reply_head`]).
pub(super) struct ReplyHead {
    pub(super) account: String,
    pub(super) from: String,
    pub(super) signature: Option<mailcraft_model::Signature>,
    pub(super) encrypted: bool,
    pub(super) scheme: Option<Scheme>,
}

/// A message being written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Compose {
    pub id: u64,
    pub account: String,
    /// Which of the account's addresses it's from (issue #81); empty: the account's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// The signature in the text as it was put there (`-- ` and the signature): replaced when
    /// another goes in, while it's still there unchanged.
    #[serde(default)]
    pub signature: String,
    /// That signature's name, its HTML code (sent in its place while it's there as it was) and
    /// the tag of its pictures' `cid:`s.
    #[serde(default)]
    pub signature_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signature_code: String,
    #[serde(default)]
    pub signature_tag: String,
    /// Tables pasted into it (issue #268), in the order they stand in its text
    /// ([`Compose::table_places`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<mime::PastedTable>,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<OutAttachment>,
    pub in_reply_to: String,
    pub references: Vec<String>,
    pub mode: Option<ReplyMode>,
    /// The message replied to or forwarded (it gets `\Answered` / `$Forwarded` once sent).
    pub source: Option<MessageKey>,
    pub sending: bool,
    pub error: Option<String>,
    /// The copy saved in Drafts, replaced on the next save.
    pub draft: Option<MessageKey>,
    /// The Message-ID it was last saved with: how the copy a server filed is found, to be
    /// replaced on the next save (the server gives it its place).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub draft_id: String,
    /// The Bcc row is shown (`show_cc` as it was named, read still).
    #[serde(alias = "show_cc")]
    pub show_bcc: bool,
    /// Send as plain text only (lists written out, the rest of the formatting dropped).
    #[serde(default)]
    pub plain: bool,
    /// The typeface its text is in where none is set on it (issue #166): the font chosen for new
    /// messages when it was begun. Sent as HTML for it, even with nothing else formatted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Its text's size in points where none is set on it (issue #267), as the font is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u8>,
    /// Sent as HTML with nothing in it formatted too (issue #305): messages were set to be
    /// composed in HTML when it was begun.
    #[serde(default)]
    pub html: bool,
    /// The pictures placed in the text (each where a [`mime::rich::PICTURE`] stands).
    #[serde(default)]
    pub inline: Vec<mime::InlinePicture>,
    /// How the text looks: a style for each character and paragraph.
    #[serde(default)]
    pub styles: mime::rich::Styles,
    /// Written in a window of its own rather than the reading pane.
    #[serde(default)]
    pub window: bool,
    /// High (1) or low (-1) importance.
    #[serde(default)]
    pub importance: i8,
    /// Ask the recipients for a read receipt.
    #[serde(default)]
    pub read_receipt: bool,
    /// Where replies go, when not to the sender (Outlook's "Have replies sent to").
    #[serde(default)]
    pub reply_to: String,
    /// Hold it in the Outbox until then (Unix seconds): Outlook's Delay Delivery.
    #[serde(default)]
    pub send_after: Option<i64>,
    /// The Replies to row is shown.
    #[serde(default)]
    pub show_reply_to: bool,
    /// Flagged to follow up once sent (issue #297): its copy in Sent is flagged so, until a reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<SentFollowUp>,
    /// Signed, and encrypted to its recipients, as it's sent: with S/MIME or OpenPGP (`scheme`;
    /// `None`: whichever every recipient can receive), encryption following the recipients while
    /// `encrypt_auto` (the account's option, until the user chooses).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sign: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub encrypt: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheme: Option<Scheme>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub encrypt_auto: bool,
    /// The original of a reply or forward written in HTML, kept as it came ([`Quote`]): after the
    /// text, outside it, until it's made text to edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Arc<Quote>>,
    /// The draft last sent to a server to save, while it may still be on the way: its source,
    /// folder and the copy it replaces. Kept as it was if MailCraft closes meanwhile, so the two
    /// are the same draft (one Message-ID) and not kept twice (#53).
    #[serde(skip)]
    pub on_its_way: Option<(Vec<u8>, String, Option<MessageKey>)>,
    /// How many saves of it are on the way to a server: `on_its_way` is the last, and stays until
    /// each is said done ([`Session::draft_saved`]).
    #[serde(skip)]
    pub saves: u32,
    /// A reply, forward or draft opened again as MailCraft made it ([`Compose::mark_made`]):
    /// unchanged since, nothing was written in it ([`Session::written`]), so closing it asks
    /// nothing and keeps no draft, as Outlook's.
    #[serde(skip)]
    pub made: Option<(u64, Option<Arc<Quote>>)>,
    /// The message as it was saved to a server, that save still on its way: what it was made as
    /// once the server has it ([`Session::draft_saved`]).
    #[serde(skip)]
    pub saved_as: Option<(u64, Option<Arc<Quote>>)>,
    /// Saved to a server, and Drafts not listed since: the copy the list shows may be one its
    /// save replaced, so the copy it has is found by its Message-ID instead (#327: saved again
    /// at once, the copy the list still showed was replaced, and the newer one stayed too).
    #[serde(skip)]
    pub unlisted: bool,
    /// When it was last saved as a draft, by the session's clock: said beside Save draft
    /// (issue #327).
    #[serde(skip)]
    pub saved_at: Option<i64>,
    /// Its saving on its own every few minutes (issue #327).
    #[serde(skip)]
    pub autosave: AutoSave,
}

impl Compose {
    /// What the message is now, as far as writing in it goes: everything the user can change in
    /// it (who it's from and to, its subject, text and how it looks, its pictures and files byte
    /// for byte, its options), the original under it compared apart, by the copy kept. Its rows
    /// shown and where it's written aren't the message. Encryption that follows the recipients
    /// on its own counts only once chosen.
    fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&self.account, &self.from, &self.to, &self.cc, &self.bcc, &self.reply_to, &self.subject, &self.body).hash(&mut h);
        (&self.signature, &self.signature_name, &self.signature_code, &self.tables).hash(&mut h);
        (self.importance, self.read_receipt, self.plain, self.send_after, self.sign, self.follow_up).hash(&mut h);
        (!self.encrypt_auto).then_some(self.encrypt).hash(&mut h);
        // As the editor keeps them each frame (fitted to the text), and the scheme, by their form.
        let mut styles = self.styles.clone();
        styles.fit(&self.body);
        serde_json::to_vec(&(&styles, &self.scheme)).unwrap_or_default().hash(&mut h);
        for p in &self.inline {
            (&p.cid, &p.name, &p.mime, &p.data).hash(&mut h);
        }
        for a in &self.attachments {
            (&a.name, &a.mime, &a.data, &a.content_id).hash(&mut h);
        }
        h.finish()
    }

    /// Note the message as it was made: a reply or forward as MailCraft wrote it, a draft as it
    /// was opened or last saved ([`Compose::made`]).
    pub(crate) fn mark_made(&mut self) {
        self.made = Some(self.as_now());
    }

    /// What [`Compose::made`] notes of it.
    fn as_now(&self) -> (u64, Option<Arc<Quote>>) {
        (self.fingerprint(), self.quote.clone())
    }

    /// Whether nothing was changed since [`Compose::mark_made`].
    pub(crate) fn unchanged(&self) -> bool {
        let Some((at, quote)) = &self.made else { return false };
        let same_quote = match (quote, &self.quote) {
            (Some(was), Some(now)) => Arc::ptr_eq(was, now),
            (was, now) => was.is_none() && now.is_none(),
        };
        same_quote && *at == self.fingerprint()
    }
}

impl Session {
    pub(super) fn me(&self, account: &str) -> Vec<String> {
        let mut v: Vec<String> = self.accounts.iter().flat_map(|a| a.config.addresses()).map(str::to_string).collect();
        if let Some(a) = self.account(account) {
            v.push(a.config.username.clone());
        }
        v
    }

    /// The addresses an answer from `from` counts as one's own (`me`): all the accounts' and
    /// the account's username, with `from` when it's a shared mailbox's of the account (it
    /// isn't one of the accounts' addresses) — mail addressed to it isn't answered with it
    /// among the people copied.
    pub(super) fn me_replying(&self, account: &str, from: &str) -> Vec<String> {
        let mut v = self.me(account);
        if let Some(config) = self.account(account).map(|a| &a.config)
            && config.has_shared(from)
        {
            v.push(config.shared(from).unwrap_or_default().to_string());
        }
        v
    }

    /// A new message from a `mailto:` link (MailCraft as the system's mail app): its addresses,
    /// subject and first words, above the signature. Nothing is attached and nothing is sent.
    pub fn mailto_compose(&mut self, m: &mailcraft_model::mailto::Mailto) -> CmdResult {
        let c = self.new_compose(None)?;
        let account = c.account.clone();
        let cap = |x: &str| x.chars().take(1 << 20).collect::<String>();
        c.to = cap(&m.to);
        c.cc = cap(&m.cc);
        c.bcc = cap(&m.bcc);
        c.show_bcc |= !c.bcc.is_empty();
        c.subject = cap(&m.subject);
        if !m.body.is_empty() {
            let text = format!("{}{}", cap(&m.body), c.body);
            c.set_text(text);
        }
        let id = c.id;
        let sig = self.default_signature(&account, false);
        self.style_signature(sig.as_ref());
        Ok(serde_json::json!({"compose": id}))
    }

    /// Start writing `c`: the message being written, if any, is set aside in a window of its
    /// own ([`Session::composes`]), never lost; one that's empty (nothing typed) goes.
    pub fn open_compose(&mut self, mut c: Compose) {
        self.smime_defaults(&mut c);
        if let Some(mut old) = self.compose.take()
            && (self.written(&old) || old.sending)
        {
            old.window = true;
            self.composes.push(old);
        }
        self.compose = Some(c);
    }

    /// Act on message `id` (one set aside comes back; the current one is set aside in turn).
    /// False when there's no such message.
    pub fn activate_compose(&mut self, id: u64) -> bool {
        if self.compose.as_ref().is_some_and(|c| c.id == id) {
            return true;
        }
        let Some(at) = self.composes.iter().position(|c| c.id == id) else { return false };
        let c = self.composes.remove(at);
        if let Some(old) = self.compose.replace(c) {
            self.composes.insert(at, old);
        }
        true
    }

    /// Every message being written: the current one, then those set aside.
    pub fn all_composes(&self) -> impl Iterator<Item = &Compose> {
        self.compose.iter().chain(self.composes.iter())
    }

    /// Run `change` on every message being written, each made the current one while it runs
    /// (what changes a message works on that one: the signature, From): those set aside first,
    /// then the current one. Each trades places with the current one and back, so none is ever
    /// out of both, and each stays where it was.
    pub(crate) fn each_compose(&mut self, mut change: impl FnMut(&mut Self)) {
        let mut i = 0;
        while i < self.composes.len() {
            let traded = match (self.compose.as_mut(), self.composes.get_mut(i)) {
                (Some(current), Some(aside)) => {
                    std::mem::swap(current, aside);
                    true
                }
                _ => false,
            };
            if traded {
                change(self);
                if let (Some(current), Some(aside)) = (self.compose.as_mut(), self.composes.get_mut(i)) {
                    std::mem::swap(current, aside);
                }
            } else {
                self.compose = Some(self.composes.remove(i));
                change(self);
                if let Some(c) = self.compose.take() {
                    self.composes.insert(i.min(self.composes.len()), c);
                }
            }
            i += 1;
        }
        if self.compose.is_some() {
            change(self);
        }
    }

    /// Message `id`, the one on screen or one set aside: news of a send may come for either.
    pub(super) fn compose_by_id(&self, id: u64) -> Option<Compose> {
        self.all_composes().chain(self.sent_away.iter()).find(|c| c.id == id).cloned()
    }

    /// The message being written leaves the screen. One being sent is kept aside until word
    /// of it comes ([`Session::sent_away`]).
    pub(crate) fn let_go_compose(&mut self) -> Option<Compose> {
        let c = self.compose.take()?;
        if c.sending && self.sent_away.len() < 64 {
            self.sent_away.push(c.clone());
        }
        Some(c)
    }

    pub fn new_compose(&mut self, account: Option<&str>) -> Result<&mut Compose, CmdError> {
        let account = match account {
            Some(a) => self.account(a).map(|a| a.config.id.clone()),
            None => self.current_account().map(|a| self.sending_account(a.config.id.clone())),
        }
        .ok_or_else(|| CmdError::Disabled("add an account first".into()))?;
        // From the address the account writes its new mail from (issue #88), with its signature.
        let from = self.account(&account).map(|a| a.config.new_mail_from().to_string()).unwrap_or_default();
        let sig = self.signature_for(&account, &from, false);
        let id = self.fresh_id();
        let window = self.prefs.new_mail_window;
        let (font, size, html) = (self.prefs.compose_font.clone(), self.prefs.compose_size, self.prefs.compose_html);
        let read_receipt = self.read_receipt_from(&account);
        self.open_compose(Compose { id, account, from, window, font, size, html, read_receipt, ..Default::default() });
        self.put_signature(sig.as_ref(), None)?;
        self.compose.as_mut().ok_or_else(|| CmdError::Failed("compose".into()))
    }

    /// Whether mail from `account` starts asking for a read receipt (issue #418).
    pub(crate) fn read_receipt_from(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.read_receipt)
    }

    /// What an answer to message `key` (`parsed`, protected as `security` says) goes with:
    /// the account and address it's from, their signature, and whether it's encrypted, how.
    pub(super) fn reply_head(&self, key: &MessageKey, security: Option<&Security>, parsed: &Parsed) -> ReplyHead {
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
        let quote = Quote::of(r.key.clone(), original, &parsed, &given, &html).map(Arc::new);
        let me = self.me_replying(&account, &from);
        let (d, styles) = if quote.is_some() {
            mime::reply_head_doc(&parsed, mode, &me, &self.clock, &self.mail_words.quote, sig)
        } else {
            mime::reply_doc(&parsed, mode, &me, &self.clock, &self.mail_words.quote, sig)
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

    /// Note message `id` as it was just made ([`Compose::mark_made`]).
    pub(crate) fn made_now(&mut self, id: u64) {
        if let Some(c) = self.compose.iter_mut().chain(self.composes.iter_mut()).find(|c| c.id == id) {
            c.mark_made();
        }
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

    /// `c` as it's written out: to be sent, or (`kept`) kept as a draft. Sent, every address must
    /// read (else it's refused, saying which), its subject is trimmed and replies go where its
    /// address has them go unless it says; kept, it may be unfinished: only the addresses that
    /// read go, its subject as written, with its Bcc and the message it answers or forwards.
    pub(super) fn draft_of(&self, c: &Compose, kept: bool) -> Result<mime::Draft, CmdError> {
        let parse = |field: &str, s: &str| {
            if kept {
                Ok(addr::parse_valid(s))
            } else {
                addr::parse_list(s).map_err(|bad| CmdError::Params(format!("{field}: not an email address: {bad}")))
            }
        };
        let (body, html, inline) = c.bodies_with(&c.signature_code);
        // Where replies to the address it's from go, unless the message says where.
        let replies = self.account(&c.account).and_then(|a| a.config.identity(&c.from)).map(|i| i.reply_to.as_str()).filter(|_| !kept);
        let source = match (&c.source, c.mode) {
            (Some(k), Some(ReplyMode::Forward)) if kept => format!("forward {}", k.to_id()),
            (Some(k), Some(_)) if kept => format!("reply {}", k.to_id()),
            _ => String::new(),
        };
        Ok(mime::Draft {
            reply_to: parse("Replies to", if c.reply_to.trim().is_empty() { replies.unwrap_or_default() } else { &c.reply_to })?,
            to: parse("To", &c.to)?,
            cc: parse("Cc", &c.cc)?,
            bcc: parse("Bcc", &c.bcc)?,
            subject: if kept { c.subject.clone() } else { c.subject.trim().to_string() },
            body,
            in_reply_to: c.in_reply_to.clone(),
            references: c.references.clone(),
            attachments: c.attachments.clone(),
            html,
            inline,
            calendar: None,
            importance: c.importance,
            read_receipt: c.read_receipt,
            seven_bit: false,
            keep_bcc: kept,
            source,
        })
    }

    pub(super) fn compose_bytes(&mut self, c: &Compose, d: &mime::Draft) -> Result<(Vec<u8>, String), CmdError> {
        let (raw, email, _) = self.compose_bytes_with_id(c, d)?;
        Ok((raw, email))
    }

    /// [`Session::compose_bytes`], with the Message-ID it was given.
    fn compose_bytes_with_id(&mut self, c: &Compose, d: &mime::Draft) -> Result<(Vec<u8>, String, String), CmdError> {
        let email = self.account(&c.account).map(|a| a.config.sender(&c.from).email).unwrap_or_default();
        let mid = mime::new_message_id(&email, self.clock.now, self.random());
        self.compose_bytes_as(c, d, mid)
    }

    /// [`Session::compose_bytes_with_id`], written with Message-ID `mid`.
    fn compose_bytes_as(&mut self, c: &Compose, d: &mime::Draft, mid: String) -> Result<(Vec<u8>, String, String), CmdError> {
        let acc = self.account(&c.account).ok_or_else(|| CmdError::Failed("the sending account is gone".into()))?;
        // From the address picked, one of the account's (issue #81), which the server is told
        // sends it too.
        let from = acc.config.sender(&c.from);
        let email = from.email.clone();
        let raw = mime::build(d, &from, self.clock.now, &mid).map_err(CmdError::Failed)?;
        Ok((raw, email, mid))
    }

    /// What to look at before `c` goes ([`SendCheck`]).
    pub fn send_checks(&mut self, c: &Compose, d: &mime::Draft) -> Vec<SendCheck> {
        let mut found = Vec::new();
        let known = self.known_domains();
        for a in d.to.iter().chain(&d.cc).chain(&d.bcc) {
            if let Some(like) = lookalike::imitates(&lookalike::domain_of(&a.email), &known)
                && found.len() < 20
            {
                found.push(SendCheck::Lookalike { address: a.email.trim().to_string(), like: like.to_string() });
            }
        }
        let mine = self.account(&c.account).map(|a| lookalike::domain_of(&a.config.sender(&c.from).email)).unwrap_or_default();
        let mut people = BTreeSet::new();
        for a in d.to.iter().chain(&d.cc) {
            let domain = lookalike::domain_of(&a.email);
            if domain.is_empty() || domain == mine {
                continue;
            }
            people.insert(if lookalike::is_mail_service(&domain) { a.email.trim().to_lowercase() } else { domain });
        }
        if people.len() >= EXPOSED_FROM {
            found.push(SendCheck::Exposed { count: people.len() });
        }
        // Said in the writer's own text, above the signature and a reply's quote.
        if self.prefs.attachment_reminder
            && d.attachments.is_empty()
            && !c.own_pictures()
            && let Some(word) = mailcraft_model::messages::attachment_words::says_attached(c.body.get(..c.own_text_end()).unwrap_or(&c.body))
        {
            found.push(SendCheck::NoAttachment { word: word.to_string() });
        }
        found
    }

    /// Everyone in To and Cc moved to Bcc, with the sender in To: each gets the message without
    /// seeing who else did.
    pub fn hide_recipients(&mut self) -> CmdResult {
        let c = self.composing()?;
        // The address it's written from: the account's main one, put there for one of its
        // others, showed everyone the address the message wasn't to come from.
        let me = self.account(&c.account).map(|a| a.config.sender(&c.from).to_string()).unwrap_or_default();
        let c = self.composing_mut()?;
        let moved: Vec<&str> = [c.to.as_str(), c.cc.as_str(), c.bcc.as_str()]
            .into_iter()
            .map(|f| f.trim().trim_end_matches(';').trim())
            .filter(|f| !f.is_empty())
            .collect();
        c.bcc = moved.join("; ");
        c.to = if me.is_empty() { String::new() } else { format!("{me}; ") };
        c.cc.clear();
        c.show_bcc = true;
        Ok(serde_json::json!({ "bcc": c.bcc }))
    }

    /// Send the message being written. Unless `checked`, it's held when [`Session::send_checks`]
    /// finds anything, and the answer says what (`{"check": [...]}`).
    pub fn send_compose(&mut self, allow_empty_subject: bool, checked: bool) -> CmdResult {
        let c = self.compose.clone().ok_or_else(|| CmdError::Disabled("nothing to send".into()))?;
        if c.sending {
            return Err(CmdError::Disabled("already sending".into()));
        }
        self.can_send(&c.account)?;
        let mut d = self.draft_of(&c, false)?;
        // The organisation's disclaimer, as it's sent (issue #245).
        if let Some(email) = self.account(&c.account).map(|a| a.config.email.clone()) {
            self.add_disclaimer(&email, &mut d);
        }
        if sending::no_recipient(&d) {
            return Err(CmdError::Params("add at least one recipient".into()));
        }
        if d.subject.is_empty() && !allow_empty_subject {
            return Err(CmdError::Params("the subject is empty (send with {\"allowEmptySubject\": true} to send anyway)".into()));
        }
        self.send_written(&c, d, checked)
    }

    /// `c`, written out as `d` (its disclaimer added), sent: held, unless `checked`, when
    /// [`Session::send_checks`] finds anything.
    pub(super) fn send_written(&mut self, c: &Compose, mut d: mime::Draft, checked: bool) -> CmdResult {
        if sending::no_recipient(&d) {
            return Err(CmdError::Params("add at least one recipient".into()));
        }
        // Where the photos were taken stays with the sender (the draft keeps them as attached).
        if !self.prefs.keep_photo_location {
            for a in &mut d.attachments {
                if let Some(clean) = mime::without_location(&a.data) {
                    a.data = clean;
                }
            }
        }
        if !checked {
            let found = self.send_checks(c, &d);
            if !found.is_empty() {
                return Ok(serde_json::json!({ "check": found }));
            }
        }
        // Signed or encrypted (S/MIME): its parts must reach the reader byte for byte.
        if c.sign || c.encrypt {
            d.seven_bit = true;
        }
        let (raw, from) = self.compose_bytes(c, &d)?;
        // The account's OpenPGP key goes along, for answers to be encrypted (Autocrypt).
        let raw = self.with_autocrypt(&c.account, raw);
        let recipients = d.recipients();
        if let Some(job) = self.protect_job(c, &raw, &recipients, &from)? {
            self.jobs.push(job);
            self.mark_sending(c.id);
            return Ok(serde_json::json!({ "protecting": c.id }));
        }
        self.deliver(c, raw, from, recipients)
    }

    fn mark_sending(&mut self, id: u64) {
        for cm in self.compose.iter_mut().chain(self.composes.iter_mut()).filter(|x| x.id == id) {
            cm.sending = true;
            cm.error = None;
        }
    }

    /// `c` as `raw` (signed or encrypted already, if it's to be), on its way: into the Outbox for
    /// later, filed in Sent in the sample mailbox, or handed to the network layer. From an
    /// account that can't send ([`SendBlock`]), refused: nothing goes, nothing says it went.
    pub(super) fn deliver(&mut self, c: &Compose, raw: Vec<u8>, from: String, recipients: Vec<String>) -> CmdResult {
        self.can_send(&c.account)?;
        let local = self.account(&c.account).is_some_and(AccountState::is_local);
        let sent_folder = self.account(&c.account).and_then(|a| a.folder(FolderRole::Sent)).map(|f| f.path.clone());
        // Delay Delivery, or Undo Send's wait: into the Outbox, sent once it's time (the app has
        // to be running then).
        let undo = self.undo_hold_until(c, local);
        if !local {
            self.note_sending(&c.account, &raw);
        }
        let goes = c.send_after.filter(|at| *at > self.clock.now && !local).unwrap_or(self.clock.now);
        self.watch_for_reply(c, &raw, goes);
        if let Some(at) = c.send_after.filter(|at| *at > self.clock.now && !local).or(undo) {
            let item = OutboxItem {
                id: c.id,
                from,
                recipients,
                sent_folder,
                queued: self.clock.now,
                attempts: 0,
                error: None,
                not_before: at,
                refused: false,
            };
            let store = self.store.as_ref().ok_or_else(|| CmdError::Failed("there is nowhere to keep it".into()))?;
            store.outbox_add(&c.account, &item, &raw).map_err(|e| CmdError::Failed(format!("the Outbox couldn't keep it: {e}")))?;
            self.after_outbox_change();
            if undo.is_some() {
                // Said by the window's Undo bar while it waits, not as a notice.
                self.hold_for_undo(c, at);
                self.finish_sent(c, false, String::new());
                return Ok(serde_json::json!({ "queued": c.id, "sendAfter": at, "undo": true }));
            }
            self.finish_sent(c, false, format!("It will be sent {}", mailcraft_model::dates::full_time(at, &self.clock)));
            return Ok(serde_json::json!({ "queued": c.id, "sendAfter": at }));
        }
        if local {
            // Not kept in Sent: the message stays open, its draft too.
            if let Some(folder) = &sent_folder {
                self.file_locally(&c.account, folder, &raw, true)?;
                self.follow_up_folder_changed(&c.account, folder);
            }
            self.finish_sent(c, true, "Message sent".into());
            return Ok(serde_json::json!({ "sent": c.id, "local": true }));
        }
        self.jobs.push(Job::Send { account: c.account.clone(), id: c.id, raw, from, recipients, sent_folder });
        self.mark_sending(c.id);
        Ok(serde_json::json!({ "sending": c.id }))
    }

    pub(super) fn save_pending_marks(&self) {
        if self.docs_unread.contains(PENDING_MARKS) {
            return;
        }
        let list: Vec<(u64, &MessageKey, &Flag)> = self.pending_marks.iter().map(|(id, (k, f))| (*id, k, f)).collect();
        if let Some(store) = &self.store
            && let Err(e) = store.save_doc(PENDING_MARKS, &list)
        {
            log::warn!("{PENDING_MARKS}: {e}");
        }
    }

    /// The compose is finished, and `said` (where it went: sent, or waiting in the Outbox).
    /// `delivered`: the server accepted it, so the original gets its Replied or Forwarded flag
    /// now; otherwise it sits in the Outbox and the flag is owed until delivery.
    pub(super) fn finish_sent(&mut self, c: &Compose, delivered: bool, said: String) {
        if let (Some(src), Some(mode)) = (&c.source, c.mode) {
            let flag = if mode == ReplyMode::Forward { Flag::Forwarded } else { Flag::Answered };
            if delivered {
                self.apply_op(&src.account.clone(), Op::SetFlag { keys: vec![src.clone()], flag, on: true });
            } else if self.pending_marks.len() < 1000 {
                self.pending_marks.insert(c.id, (src.clone(), flag));
                self.save_pending_marks();
            }
        }
        if let Some(draft) = self.listed_copy(c) {
            self.apply_op(&draft.account.clone(), Op::Expunge { keys: vec![draft] });
        }
        // Its draft's follow-up went with it.
        self.forget_draft_follow_up(&c.draft_id);
        if self.compose.as_ref().is_some_and(|x| x.id == c.id) {
            self.compose = None;
        }
        self.composes.retain(|x| x.id != c.id);
        self.sent_away.retain(|x| x.id != c.id);
        if !said.is_empty() {
            self.notice(said, false);
        }
    }
}
