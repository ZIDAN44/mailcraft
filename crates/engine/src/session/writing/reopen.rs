//! A message saved before, opened to carry on writing it, as Outlook opens a draft from Drafts:
//! as it was saved. Its recipients, subject, importance and read receipt; its text with its
//! formatting, the line over a quote and its signature as it went in (a signature written as
//! HTML code is that code again, to be sent as written); its pictures in place and its files;
//! the original under a reply as it came, with what was changed in it; and the message it
//! answers, which gets its Replied flag once it's sent. Saving it again replaces the saved copy.

use mailcraft_model::messages::quoted::{self, Field};
use mailcraft_model::thread::norm_id;

use super::signatures::{signature_block, style_signature};
use super::*;
use crate::session::security::is_sealed;

impl Session {
    /// Carry on writing draft `key`. One being written already is brought forward instead.
    pub fn edit_draft(&mut self, key: &MessageKey) -> CmdResult {
        // By the copy it was opened from, or the one it was saved as since (a save on a server
        // is another copy, with the same Message-ID): opened a second time from that, sending
        // one left the other to be sent again, or kept as a draft of mail already sent.
        let id = self.summary(key).map(|m| norm_id(&m.message_id)).filter(|i| !i.is_empty());
        let saved_as = |c: &Compose| c.account == key.account && id.as_ref().is_some_and(|i| norm_id(&c.draft_id) == *i);
        let open = self.all_composes().find(|c| c.draft.as_ref() == Some(key) || saved_as(c)).map(|c| c.id);
        if let Some(id) = open {
            self.activate_compose(id);
            return Ok(serde_json::json!({ "compose": id }));
        }
        let raw = self.readable_raw(key).ok_or_else(|| CmdError::Disabled("the draft is still downloading".into()))?;
        // One kept encrypted (a message to be sent encrypted is, on the server) opens once
        // it's been decrypted, never as what encrypts it.
        if is_sealed(&raw) {
            return Err(CmdError::Disabled("the draft is encrypted: it opens once it has been decrypted".into()));
        }
        // From an account that can send (not the data file it's in, whose copy stays as it is).
        let account = self.sending_account(key.account.clone());
        let mut c = self.compose_from_saved(&account, key, &raw)?;
        // The follow-up it was kept with (issue #297).
        c.follow_up = self.draft_follow_up(&c.draft_id);
        if account == key.account {
            c.draft = Some(key.clone());
        }
        // Kept encrypted, it was to be sent encrypted: it still is, whatever the account does
        // by itself (opened again and sent, it went in the clear, with the text it quoted). But
        // one that was to nobody yet, its encryption following its recipients, follows them still
        // (while the account's does): said inside what was encrypted alone, as a server could
        // add it outside.
        if self.body_raw(key).is_some_and(|stored| is_sealed(&stored)) {
            let follows = self.opened.get(key).is_some_and(|(inside, _)| mime::follows_recipients(inside));
            c.encrypt = !(follows && self.smime_settings(&account).auto_encrypt && self.can_protect(&account));
        }
        c.window = self.prefs.new_mail_window;
        let id = c.id;
        self.open_compose(c);
        self.made_now(id);
        Ok(serde_json::json!({ "compose": id }))
    }

    /// Message `raw`, kept at `key` (its pictures are shown from there), as one being written
    /// from `account`.
    pub(crate) fn compose_from_saved(&mut self, account: &str, key: &MessageKey, raw: &[u8]) -> Result<Compose, CmdError> {
        let p = mime::parse(raw).ok_or_else(|| CmdError::Failed("the message can't be read".into()))?;
        // (Written in plain text: its spaces and empty lines too.)
        let plain = mime::draft_text(raw);
        let html = mime::html_body(raw).filter(|_| p.had_html && plain.is_none());
        // Pictures its text shows stay in it; the rest are its files.
        let mut attachments = Vec::new();
        let mut inline = Vec::new();
        // All its files from one parse of it.
        let wanted: Vec<usize> = p.attachments.iter().map(|a| a.index).collect();
        let mut outs: HashMap<usize, OutAttachment> = mime::attachments_out(raw, &wanted).into_iter().collect();
        for a in &p.attachments {
            let Some(out) = outs.remove(&a.index) else { continue };
            let shown =
                a.content_id.clone().filter(|c| a.inline && !c.is_empty() && html.as_deref().is_some_and(|h| h.contains(&format!("cid:{c}"))));
            match shown {
                Some(cid) => inline.push(mime::InlinePicture { cid, name: a.name.clone(), mime: out.mime, data: out.data }),
                None => attachments.push(OutAttachment { name: a.name.clone(), ..out }),
            }
        }
        let (importance, read_receipt, source) = mime::sending_options(raw);
        // From the address it was written from, when that's one of the account's others.
        let from = self.account(account).and_then(|a| a.config.identity(&p.from.email)).map(|i| i.email.clone()).unwrap_or_default();
        let mut c = Compose {
            id: self.fresh_id(),
            account: account.to_string(),
            from,
            to: addr::format_field(&p.to),
            cc: addr::format_field(&p.cc),
            bcc: addr::format_field(&p.bcc),
            show_bcc: !p.bcc.is_empty(),
            reply_to: addr::format_field(&p.reply_to),
            show_reply_to: !p.reply_to.is_empty(),
            subject: p.subject.clone(),
            in_reply_to: p.in_reply_to.clone(),
            references: p.references.clone(),
            attachments,
            inline,
            importance,
            read_receipt,
            draft_id: p.message_id.clone(),
            reopened: true,
            ..Default::default()
        };
        match html.as_deref() {
            Some(h) => {
                // The original under a reply, as it came (with what was changed in it).
                let h = &mime::tags_in_line(mime::out_of_page(h), |tag| tag.contains("mailcraft-"));
                let own = match mime::split_marked(h, mime::QUOTE_CLASS) {
                    Some((own, q, _)) => {
                        c.quote = Some(Arc::new(Quote::reopened(key.clone(), &p, q)));
                        own
                    }
                    None => h.to_string(),
                };
                // (Until 0.47 a no-break space was written as it is, one that stands for a space never.)
                let own = match mime::written_by(raw) {
                    Some(v) if v < (0, 47) => mime::rich::no_breaks_kept(&own),
                    _ => own,
                };
                own_text(&mut c, &own);
                // The typeface and size it's in, for what's written on, and its empty lines; one
                // with no text but its signature's is written on as a new message is.
                match mime::rich::written_in_face(&mime::tags_in_line(&own, |_| true)) {
                    Some((font, size)) => (c.font, c.size) = (font, size),
                    None if !c.signature_code.is_empty() => (c.font, c.size) = (self.prefs.compose_font.clone(), self.prefs.compose_size),
                    None => {}
                }
            }
            None => c.set_text(plain.unwrap_or_else(|| p.text.clone())),
        }
        // What its text doesn't say: that it's set to plain text, and where its signature stands.
        let state = mime::draft_state(raw);
        let mut state = state.split(' ');
        let set_to = state.next().unwrap_or_default();
        match html.as_deref() {
            Some(h) => rule_over_quote(&mut c, h),
            // (One that isn't has no line drawn in it, or it had gone formatted.)
            None if set_to != "unset" => rule_in_plain(&mut c),
            None => {}
        }
        c.plain |= set_to == "plain";
        // The message it answers or forwards, for its flag once it's sent: as its copy names it,
        // else (a draft saved elsewhere) the one its In-Reply-To names.
        let named = source.split_once(' ').and_then(|(mode, k)| {
            let mode = match mode {
                "forward" => ReplyMode::Forward,
                "reply" => ReplyMode::Reply,
                _ => return None,
            };
            MessageKey::from_id(k.trim()).filter(|k| self.account(&k.account).is_some()).map(|k| (k, mode))
        });
        let found = || (!p.in_reply_to.is_empty()).then(|| self.find_message(&key.account, &p.in_reply_to)).flatten().map(|k| (k, ReplyMode::Reply));
        if let Some((src, mode)) = named.or_else(found) {
            c.source = Some(src);
            c.mode = Some(mode);
        }
        let mark: Vec<&str> = state.collect();
        self.know_signature(&mut c, (!set_to.is_empty()).then_some(mark.as_slice()), html.is_some());
        Ok(c)
    }

    /// The message with Message-ID `id` in one of `account`'s folders (Drafts first): looked for
    /// in the lists read already, then in the lists as this computer keeps them, read from disk
    /// (a sync may have listed it there first). Every list was read from disk, each time.
    pub(crate) fn find_message(&self, account: &str, id: &str) -> Option<MessageKey> {
        let a = self.account(account)?;
        let id = norm_id(id);
        if id.is_empty() {
            return None;
        }
        let drafts = a.folder(FolderRole::Drafts).map(|f| f.path.as_str());
        let order: Vec<&str> = drafts.into_iter().chain(a.folders.iter().map(|f| f.path.as_str()).filter(|p| Some(*p) != drafts)).collect();
        let read = |folder: &str| self.cache.get(&(account.to_string(), folder.to_string()));
        order.iter().find_map(|f| read(f).and_then(|st| with_id(st, &id))).or_else(|| order.iter().find_map(|f| self.kept_with_id(account, f, &id)))
    }

    /// The copy of `c` saved in Drafts, when there is one: the one it was opened from or last
    /// saved as, or (saved to a server, which gives the copy its place) the one with the Message-ID
    /// it was last saved with, as this computer keeps Drafts (a sync may have listed it there
    /// before the list read is told).
    /// Saved, and Drafts not listed since ([`Compose::unlisted`]): none, as the copy listed may
    /// be one that save replaced.
    pub(super) fn saved_copy(&self, c: &Compose) -> Option<MessageKey> {
        if c.draft.is_none() && c.unlisted {
            return None;
        }
        self.listed_copy(c)
    }

    /// [`Session::saved_copy`] as Drafts is listed now, however lately it was saved: what goes
    /// from Drafts as it's sent (one that's gone already is nothing to take away).
    pub(super) fn listed_copy(&self, c: &Compose) -> Option<MessageKey> {
        c.draft.clone().or_else(|| {
            let folder = &self.account(&c.account)?.folder(FolderRole::Drafts)?.path;
            let id = norm_id(&c.draft_id);
            if id.is_empty() {
                return None;
            }
            self.kept_with_id(&c.account, folder, &id)
        })
    }

    /// Which of the messages with these Message-IDs (as [`norm_id`] gives them) `folder` has, as
    /// this computer keeps its list: read from disk only when it isn't read already.
    pub(in crate::session) fn held_messages(&self, account: &str, folder: &str, ids: &HashSet<String>) -> Vec<String> {
        let held = |st: &FolderState| {
            let ids_there =
                st.messages.iter().filter_map(|m| ids.get(m.message_id.as_str()).cloned().or_else(|| ids.get(&norm_id(&m.message_id)).cloned()));
            ids_there.collect()
        };
        match self.cache.get(&(account.to_string(), folder.to_string())) {
            Some(st) => held(st),
            None => self.store.as_ref().and_then(|s| s.load_folder(account, folder).ok()).map(|st| held(&st)).unwrap_or_default(),
        }
    }

    /// The message with Message-ID `id` (as [`norm_id`] gives it) in `folder` as this computer
    /// keeps its list.
    fn kept_with_id(&self, account: &str, folder: &str, id: &str) -> Option<MessageKey> {
        with_id(&self.store.as_ref()?.load_folder(account, folder).ok()?, id)
    }
}

/// The message in `st` with Message-ID `id` (as [`norm_id`] gives it), compared the same way.
fn with_id(st: &FolderState, id: &str) -> Option<MessageKey> {
    st.messages.iter().find(|m| same_id(&m.message_id, id)).map(|m| m.key.clone())
}

/// `norm_id(found) == id`, without making a string of each of a folder's ids: one with nothing
/// for [`norm_id`] to take out (as a list keeps them) is compared as it is.
fn same_id(found: &str, id: &str) -> bool {
    let kept_whole = found.len() <= 998 && !found.chars().any(|c| matches!(c, '<' | '>') || c.is_control() || c.is_whitespace());
    if kept_whole { found == id } else { norm_id(found) == id }
}

/// The text of a saved message (`own`: its HTML without the original under it) into `c`, its
/// formatting kept, and its signature as it went in when it was written as HTML code.
pub(super) fn own_text(c: &mut Compose, own: &str) {
    let mut tables = Vec::new();
    let Some((before, code, under_line, after)) = mime::split_signature(own) else {
        let (text, styles) = super::tables::text_with_tables(own, &mut tables);
        c.body = text;
        c.styles = styles;
        c.tables = tables;
        return;
    };
    let (mut text, mut styles) = super::tables::text_with_tables(&before, &mut tables);
    // (One that doesn't say has the line breaks beside it written as lines of their own.)
    let extra_lines = under_line.is_none();
    // The `-- ` line above the code is the signature's own: none, it went in without one (#354).
    // (A table's last row can read as one.)
    let tabled = text.chars().count().checked_sub(1).is_some_and(|last| styles.style(last).table.is_some());
    let cut = text
        .rfind('\n')
        .filter(|i| text.get(i + 1..).is_some_and(|l| l.trim() == "--"))
        .or_else(|| (text.trim() == "--").then_some(0))
        .filter(|_| !tabled && under_line != Some(false));
    let line = cut.is_some();
    // On a line of its own: under the text, or under empty lines alone.
    let mut under = !before.trim().is_empty() && !(extra_lines && text.ends_with('\n'));
    if let Some(cut) = cut {
        under = text.get(cut..).is_some_and(|l| l.starts_with('\n'));
        text.truncate(cut);
        styles.fit(&text);
    }
    // The code's pictures, written back into it (as a signature's code keeps them).
    let tag = c
        .inline
        .iter()
        .filter(|p| code.contains(&format!("cid:{}", p.cid)))
        .find_map(|p| mime::signature_cid_tag(&p.cid))
        .unwrap_or_default()
        .to_string();
    let theirs: Vec<mime::InlinePicture> = c.inline.iter().filter(|p| code.contains(&format!("cid:{}", p.cid))).cloned().collect();
    c.inline.retain(|p| !code.contains(&format!("cid:{}", p.cid)));
    let code = mime::embed_pictures(&code, &theirs);
    let (sig_text, sig_styles, pictures) = mime::signature_html(&code);
    let block = signature_block(&sig_text, line);
    if under {
        mime::rich::append(&mut text, &mut styles, "\n", &mime::rich::Styles::plain("\n"));
    }
    let start = text.chars().count();
    mime::rich::append(&mut text, &mut styles, &block, &mime::rich::Styles::plain(&block));
    styles.mark_signature(&text, start..start + block.chars().count());
    let (rest, rest_styles) = super::tables::text_with_tables(&after, &mut tables);
    // (Empty lines alone are as they were written.)
    if !after.trim().is_empty() && !(extra_lines && rest.is_empty()) {
        if !(extra_lines && rest.starts_with('\n')) {
            mime::rich::append(&mut text, &mut styles, "\n", &mime::rich::Styles::plain("\n"));
        }
        mime::rich::append(&mut text, &mut styles, &rest, &rest_styles);
    }
    c.body = text;
    c.styles = styles;
    c.tables = tables;
    c.signature = block;
    c.signature_code = code;
    c.signature_tag = tag.clone();
    style_signature(c, &(sig_text, sig_styles), &pictures, &tag);
}

/// The line over the original of a reply (an empty paragraph drawn as a rule, which a saved
/// message's HTML has as `<hr>`): above who sent it to whom and when, in whichever language the
/// reply was written (`From:`, `Von:`…), or the one line saying so ("On …, Zoe wrote:") where the
/// saved `html` has its `<hr>`: anyone may write such a line in their own text.
fn rule_over_quote(c: &mut Compose, html: &str) {
    // (However its spaces are written.)
    let spaced = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
    let lines: Vec<&str> = c.body.split('\n').collect();
    let after_empty = |i: &usize| lines.get(i - 1).is_some_and(|l| l.trim().is_empty());
    let labelled = |i: usize, field| lines.get(i).is_some_and(|l| is_labelled(l, field));
    let header = (1..lines.len()).filter(after_empty).find(|&i| labelled(i, Field::From) && labelled(i + 1, Field::Sent));
    let one_line = || {
        let said = under_rules(html);
        let is_said = |l: &&str| quoted::says_wrote(l) && said.iter().any(|s| spaced(s) == spaced(l));
        (1..lines.len()).filter(after_empty).find(|&i| lines.get(i).is_some_and(is_said))
    };
    let Some(at) = header.or_else(one_line) else { return };
    c.styles.fit(&c.body);
    if let Some(p) = c.styles.paras.get_mut(at - 1) {
        p.rule = true;
    }
}

/// [`rule_over_quote`] of a message in plain text, whose rule is a line of underscores: the line
/// drawn again, in a message set to plain text (any other with one goes formatted).
fn rule_in_plain(c: &mut Compose) {
    let mut lines = c.body.split('\n').enumerate().peekable();
    let (mut at, mut found) = (0, None);
    while let Some((n, line)) = lines.next() {
        if line == mime::markup::RULE && lines.peek().is_some_and(|(_, l)| says_who(l)) {
            found = Some((n, at));
            break;
        }
        at += line.chars().count() + 1;
    }
    let Some((n, at)) = found else { return };
    c.styles.fit(&c.body);
    mime::rich::splice(&mut c.body, &mut c.styles, at..at + mime::markup::RULE.chars().count(), "", &mime::rich::Styles::plain(""));
    if let Some(p) = c.styles.paras.get_mut(n) {
        p.rule = true;
    }
    c.plain = true;
}

/// The first line of text after each `<hr>` in `html`.
fn under_rules(html: &str) -> Vec<String> {
    // (A line saying who wrote is short, its colours and fonts aside.)
    const FAR: usize = 4000;
    let after = html.split("<hr").skip(1).take(50).filter_map(|part| part.split_once('>'));
    after
        .filter_map(|(_, part)| {
            let end = (0..=FAR.min(part.len())).rev().find(|i| part.is_char_boundary(*i)).unwrap_or(0);
            let (text, _) = mime::rich::from_written(&mime::written_rich(part.get(..end)?));
            text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
        })
        .collect()
}

/// Whether a line starts with `field`'s label (`From:`, `Von:`…) and the space after it, as a
/// reply writes them.
fn is_labelled(line: &str, field: Field) -> bool {
    quoted::label(line).is_some_and(|(f, end)| f == field && line.get(end..).is_some_and(|rest| rest.starts_with(' ')))
}

/// Whether a line says who wrote the original under it: a reply's `From:`, or "…, Zoe wrote:".
pub(super) fn says_who(line: &str) -> bool {
    is_labelled(line, Field::From) || quoted::says_wrote(line)
}
