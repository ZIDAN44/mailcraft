//! The session: signatures in messages being written (issue #11). The account's signature for
//! new messages or the one for replies and forwards goes in; another is chosen from the
//! ribbon's Signature menu; and when From changes, the new account's takes the old one's place,
//! as long as it's still there as it was put in.

use mailcraft_model::Signature;

use super::*;

mod opened;

/// The line a signature starts with (RFC 3676's delimiter, [`signature_block`]).
pub(super) const SIGNATURE_LINE: &str = "-- \n";

/// A signature as it goes into a message: after the usual `-- ` line, or without it (`line`
/// off, #354).
pub fn signature_block(sig: &str, line: bool) -> String {
    format!("{}{}", if line { SIGNATURE_LINE } else { "" }, sig.trim_end())
}

/// Whether a line of `text` starts at byte `at`.
fn starts_line(text: &str, at: usize) -> bool {
    text.get(..at).is_some_and(|b| b.is_empty() || b.ends_with('\n'))
}

/// Whether a line of `text` ends at byte `at`.
fn ends_line(text: &str, at: usize) -> bool {
    text.get(at..).is_some_and(|a| a.is_empty() || a.starts_with('\n'))
}

/// Whether `range` of `text` is lines of its own.
fn whole_lines(text: &str, range: &std::ops::Range<usize>) -> bool {
    starts_line(text, range.start) && ends_line(text, range.end)
}

/// A signature's text, look and pictures: as its HTML has them, else its plain text.
pub fn signature_parts(sig: &Signature) -> (String, mime::rich::Styles, Vec<mime::InlinePicture>) {
    if !sig.html.trim().is_empty() {
        let (text, styles, pictures) = mime::signature_html(&sig.html);
        if !text.trim().is_empty() {
            return (text, styles, pictures);
        }
    }
    (sig.text.clone(), mime::rich::Styles::plain(&sig.text), Vec::new())
}

/// Give the signature in a message (`c.signature`, where it still stands as put there) the look
/// it has: `sig` is its text and styles. Its `pictures` go into the message too, each under a
/// `cid:` of this message's own (`tag`, from [`Session::signature_tag`]): one `cid:` in every
/// message isn't unique, as RFC 2392 asks (#16). Pictures of a signature put in before and no
/// longer in the text go.
pub fn style_signature(c: &mut Compose, sig: &(String, mime::rich::Styles), pictures: &[mime::InlinePicture], tag: &str) {
    let (text, styles) = sig;
    if c.signature.is_empty() || styles.is_plain() {
        return;
    }
    // With its `-- ` line or without, as it went in.
    let line = c.signature.strip_prefix(SIGNATURE_LINE).is_some_and(|rest| rest == text.trim_end());
    let mut block = if line { SIGNATURE_LINE.to_string() } else { String::new() };
    let mut block_styles = mime::rich::Styles::plain(&block);
    mime::rich::append(&mut block, &mut block_styles, text.trim_end(), styles);
    if block != c.signature {
        return;
    }
    let Some(std::ops::Range { start, end }) = c.signature_range() else { return };
    for (i, ch) in block.chars().enumerate() {
        let Some(p) = block_styles.style(i).picture.and_then(|cid| pictures.iter().find(|p| p.cid == cid)).filter(|_| ch == mime::rich::PICTURE)
        else {
            continue;
        };
        let cid = mime::message_signature_cid(&p.cid, tag);
        block_styles.restyle(&block, i..i + 1, |s| mime::rich::Style { picture: Some(cid.clone()), ..s.clone() });
        // Another signature's picture under that `cid:` (one switched from) gives way.
        match c.inline.iter_mut().find(|q| q.cid == cid) {
            Some(q) => *q = mime::InlinePicture { cid, ..p.clone() },
            None => c.inline.push(mime::InlinePicture { cid, ..p.clone() }),
        }
    }
    c.styles.fit(&c.body);
    mime::rich::splice(&mut c.body, &mut c.styles, start..end, &block, &block_styles);
    c.styles.mark_signature(&c.body, start..end);
    let shown = mime::rich::pictures(&c.body, &c.styles);
    let quoted: Vec<String> = c.quote.as_ref().map(|q| q.picture_cids()).unwrap_or_default();
    let quoted = |cid: &String| quoted.contains(cid);
    c.inline.retain(|p| mime::signature_cid_tag(&p.cid).is_none() || shown.contains(&p.cid) || quoted(&p.cid));
}

/// The line drawn over the original of a reply or forward: the character its line starts at. Not
/// one in the signature, drawn there by whoever made it; in a message that isn't known to be a
/// reply (a draft opened again), only one over who wrote the original.
fn quote_line(c: &Compose) -> Option<usize> {
    let mut signed: Option<Vec<std::ops::Range<usize>>> = None;
    let mut first = None;
    let starts = std::iter::once(0).chain(c.body.match_indices('\n').map(|(i, _)| i + 1));
    for (at, _) in starts.zip(&c.styles.paras).filter(|(_, p)| p.rule) {
        let signed = signed.get_or_insert_with(|| {
            let found = Some(c.signature.as_str()).filter(|s| !s.is_empty()).map(|s| c.body.match_indices(s));
            found.into_iter().flatten().map(|(i, s)| i..i + s.len()).collect()
        });
        if signed.iter().any(|s| s.contains(&at)) {
            continue;
        }
        // (On the line itself, or the one under it.)
        if c.body.get(at..)?.split('\n').take(2).any(super::reopen::says_who) {
            first = Some(at);
            break;
        }
        first = first.or((c.mode.is_some() || c.quote.is_some()).then_some(at));
    }
    Some(c.body.get(..first?)?.chars().count())
}

impl Compose {
    /// Where the writer's own text ends (a byte offset): at the signature put in (changed since,
    /// at its first line as it was put in), else at the line drawn over a reply's quote, else at
    /// the end.
    pub fn own_text_end(&self) -> usize {
        let quote = quote_line(self).and_then(|i| self.body.char_indices().nth(i).map(|(b, _)| b)).unwrap_or(self.body.len());
        self.signature_at().or_else(|| self.signature_first_line_at(quote)).unwrap_or(quote).min(quote)
    }

    /// Where a signature changed since it was put in starts: its first line as it was, the last
    /// that is a line of its own above `end`, not the start of a longer one ("Riley Moreno will
    /// send it"); a disclaimer under it, once a word of it was changed, was read as the writer's
    /// (issue #406). A line too short to tell from the text isn't looked for.
    fn signature_first_line_at(&self, end: usize) -> Option<usize> {
        let first = self.signature.lines().map(str::trim).find(|l| !l.is_empty() && *l != "--")?;
        if first.chars().count() < 4 {
            return None;
        }
        let text = self.body.get(..end)?;
        let starts_line = |at: usize| text.get(..at).is_some_and(|before| before.is_empty() || before.ends_with('\n'));
        let ends_line = |at: usize| {
            text.get(at + first.len()..).is_some_and(|after| {
                let after = after.trim_start_matches([' ', '\t', '\r']);
                after.is_empty() || after.starts_with('\n')
            })
        };
        text.rmatch_indices(first).map(|(at, _)| at).find(|&at| starts_line(at) && ends_line(at))
    }

    /// Whether the writer's own text ([`Compose::own_text_end`]) shows a picture of its own,
    /// which goes with it as a file does: not the signature's, nor the quote's.
    pub fn own_pictures(&self) -> bool {
        let mut styles = self.styles.clone();
        styles.fit(&self.body);
        let own = self.body.get(..self.own_text_end()).unwrap_or(&self.body);
        let kept = |cid: &str| self.inline.iter().any(|p| p.cid == cid);
        if mime::rich::pictures(own, &styles).iter().any(|cid| mime::signature_cid_tag(cid).is_none() && kept(cid)) {
            return true;
        }
        // Those in the cells of its tables too.
        let end = own.chars().count();
        let tables: Vec<usize> = self.table_places().into_iter().filter(|(_, r)| r.end <= end).map(|(i, _)| i).collect();
        let shown = |cid: &str| tables.iter().filter_map(|i| self.tables.get(*i)).any(|t| t.code.contains(&format!("cid:{cid}")));
        self.inline.iter().any(|p| mime::signature_cid_tag(&p.cid).is_none() && shown(&p.cid))
    }

    /// Where the signature put in stands, as it was put in: its characters, which are marked as
    /// its own ([`mime::rich::Styles::signature_run`]) and go with the text, so the writer's own
    /// words are never taken for it, nor the same signature in the original under a reply. Plain
    /// text is on lines of its own: written on, it's the writer's. One with letters taken out and
    /// typed again is itself again.
    pub(super) fn signature_range(&self) -> Option<std::ops::Range<usize>> {
        self.signature_untouched().filter(|r| self.signature_drawn() || self.on_whole_lines(r)).or_else(|| self.signature_typed_again())
    }

    /// Whether the signature is drawn from its code here.
    fn signature_drawn(&self) -> bool {
        !self.plain && !self.signature_code.trim().is_empty()
    }

    /// The signature's characters, all of them there and nothing among them.
    pub(super) fn signature_untouched(&self) -> Option<std::ops::Range<usize>> {
        let (run, whole) = self.styles.signature_run().filter(|_| !self.signature.is_empty())?;
        let start = self.body.char_indices().nth(run.start)?.0;
        let there = self.body.get(start..)?.starts_with(self.signature.as_str());
        (whole && there && run.len() == self.signature.chars().count()).then_some(run)
    }

    /// Before something is put in beside it: a signature typed again in part has its marks again, so
    /// that [`Compose::part_tables`] keeps it on lines of its own.
    pub fn settle_signature(&mut self) {
        if let Some(r) = self.signature_range() {
            self.styles.mark_signature(&self.body, r);
        }
    }

    /// Whether characters `range` are lines of their own.
    fn on_whole_lines(&self, range: &std::ops::Range<usize>) -> bool {
        let mut chars = self.body.chars();
        let before = range.start.checked_sub(1).is_none_or(|i| chars.nth(i) == Some('\n'));
        before && chars.nth(range.len()).is_none_or(|c| c == '\n')
    }

    /// The lines that read as the signature around what's left of its characters, some of them
    /// taken out and typed again.
    fn signature_typed_again(&self) -> Option<std::ops::Range<usize>> {
        let (left, _) = self.styles.signature_run().filter(|_| !self.signature.is_empty())?;
        let n = self.signature.chars().count();
        let (first, last) = (left.end.saturating_sub(n), left.start);
        let mut before = first.checked_sub(1).and_then(|i| self.body.chars().nth(i));
        for (i, (at, c)) in self.body.char_indices().enumerate().skip(first).take((last + 1).saturating_sub(first)) {
            let starts = before.is_none_or(|b| b == '\n');
            before = Some(c);
            if starts && whole_lines(&self.body, &(at..at + self.signature.len())) && self.body.get(at..)?.starts_with(self.signature.as_str()) {
                return Some(i..i + n);
            }
        }
        None
    }

    /// Where the signature put in stands ([`Compose::signature_range`]), a byte offset.
    pub fn signature_at(&self) -> Option<usize> {
        self.signature_range().and_then(|r| self.body.char_indices().nth(r.start)).map(|(at, _)| at)
    }

    /// Mark where the signature stands by its text, for a text that comes without its marks (set
    /// whole, or kept by a MailCraft before 0.47): the last above the original of a reply, on
    /// lines of its own, or one of several lines drawn from its code.
    pub fn find_signature(&mut self) {
        self.styles.fit(&self.body);
        self.styles.forget_signature();
        if self.signature.is_empty() {
            return;
        }
        let quote = quote_line(self).and_then(|i| self.body.char_indices().nth(i).map(|(b, _)| b));
        // (Its line gone with the text's formatting, the original starts at who wrote it.)
        let said = || {
            let mut starts = std::iter::once(0).chain(self.body.match_indices('\n').map(|(i, _)| i + 1));
            starts.find(|at| self.body.get(*at..).and_then(|l| l.split('\n').next()).is_some_and(super::reopen::says_who))
        };
        let end = quote.or_else(|| self.mode.and_then(|_| said())).unwrap_or(self.body.len());
        let own = self.body.get(..end).unwrap_or(&self.body);
        let places = || own.rmatch_indices(self.signature.as_str()).map(|(at, s)| at..at + s.len());
        let lines = !self.plain && !self.signature_code.trim().is_empty() && self.signature.contains('\n');
        let Some(r) = places().find(|r| whole_lines(&self.body, r)).or_else(|| places().next().filter(|_| lines)) else { return };
        let start = own.get(..r.start).map_or(0, |b| b.chars().count());
        self.styles.mark_signature(&self.body, start..start + self.signature.chars().count());
    }

    /// The characters of the text that the signature's HTML code takes the place of when the
    /// message is sent ([`Compose::bodies_with`]): the signature's own text, after its `-- `
    /// line, while it stands as it was put in. `None` for a signature with no code, one
    /// changed since, or a message sent as plain text. The window draws the code there, laid
    /// out, so what's written looks as it goes (issue #90).
    pub fn signature_card(&self) -> Option<std::ops::Range<usize>> {
        let whole = self.signature_place()?;
        Some(whole.start + self.signature_line()..whole.end)
    }

    /// The characters of the `-- ` line the signature put in starts with: none when it went in
    /// without one (#354).
    pub(super) fn signature_line(&self) -> usize {
        if self.signature.starts_with(SIGNATURE_LINE) { SIGNATURE_LINE.chars().count() } else { 0 }
    }

    /// The characters of the whole signature where [`Compose::signature_card`] has its code
    /// drawn: its `-- ` line and its text. One thing in the message: taken out whole, never
    /// written in.
    pub fn signature_place(&self) -> Option<std::ops::Range<usize>> {
        if self.plain || self.signature_code.trim().is_empty() {
            return None;
        }
        self.signature_range().filter(|r| self.signature_line() < r.len())
    }

    /// The signature's code as it goes into this message, with its pictures: what
    /// [`Compose::signature_card`]'s characters stand for.
    pub fn signature_card_parts(&self) -> (String, Vec<mime::InlinePicture>) {
        mime::signature_code_parts(&self.signature_code, &self.signature_code_tag())
    }

    /// What tells this message's copies of the signature's pictures from another message's.
    pub(crate) fn signature_code_tag(&self) -> String {
        Some(self.signature_tag.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("{:012x}", self.id))
    }
}

/// Where a signature goes in a message that has none: above the original of a reply or forward
/// (the line drawn over it), else at the end, after a blank line. The character it goes at and
/// what goes there.
fn new_signature_spot(c: &Compose, block: &str) -> (usize, String) {
    // Before the line break that ends the line above the quote's: put at the start of the
    // quote's own line, the signature's first line took that line's rule.
    match quote_line(c) {
        Some(0) => return (0, format!("{block}\n\n")),
        Some(at) => return (at - 1, format!("\n{block}\n")),
        None => {}
    }
    let gap = if c.body.is_empty() || !c.body.ends_with('\n') {
        "\n\n"
    } else if c.body.ends_with("\n\n") {
        ""
    } else {
        "\n"
    };
    (c.body.chars().count(), format!("{gap}{block}"))
}

impl Session {
    /// An account's signature by name.
    pub fn signature_of(&self, account: &str, name: &str) -> Option<Signature> {
        self.account(account).and_then(|a| a.config.signature_named(name)).cloned()
    }

    /// The signature an account puts into new messages, or (`reply`) into replies and forwards.
    pub fn default_signature(&self, account: &str, reply: bool) -> Option<Signature> {
        self.account(account).and_then(|a| a.config.default_signature(reply)).cloned()
    }

    /// [`Session::default_signature`] for a message from `from`, one of the account's addresses
    /// (issue #81): that address's own signature when it has one, new or a reply.
    pub fn signature_for(&self, account: &str, from: &str, reply: bool) -> Option<Signature> {
        let config = &self.account(account)?.config;
        let own = config.identity(from).and_then(|i| i.signature.as_deref()).and_then(|n| config.signature_named(n));
        own.or_else(|| config.default_signature(reply)).cloned()
    }

    /// The addresses `account`'s server says its mail is sent from (issue #81): those it
    /// doesn't have yet become its other addresses, with the name and the place for replies
    /// the server keeps for each. Its own address, one it has already (kept as it's set here)
    /// and another account's are left out.
    pub(in crate::session) fn identities_found(&mut self, account: &str, found: Vec<mailcraft_model::Identity>, error: Option<String>) {
        if let Some(e) = error {
            return self.notice(format!("The server's addresses couldn't be read: {e}"), true);
        }
        let Some(mut config) = self.account(account).map(|a| a.config.clone()) else { return };
        let mut added = 0usize;
        for i in found {
            let taken = self.accounts.iter().any(|a| a.config.has_address(&i.email));
            // A name the same as the account's is the account's: left for it to follow.
            let name = if i.name.trim() == config.name.trim() { String::new() } else { i.name };
            if !taken && config.set_identity(mailcraft_model::Identity { name, ..i }).is_ok() {
                added += 1;
            }
        }
        if added == 0 {
            return self.notice("The server has no other addresses for this account.", false);
        }
        match self.update_account(config, None) {
            Ok(_) => self.notice(format!("{added} {} found on the server and added.", if added == 1 { "address" } else { "addresses" }), false),
            Err(e) => self.notice(e.to_string(), true),
        }
    }

    /// One of `account`'s other addresses is gone: each message being written from it goes
    /// from the account's own, its signature following as a From change does.
    pub(crate) fn address_removed(&mut self, account: &str, address: &str) {
        self.each_compose(|s| {
            let from_it = s.compose.as_ref().is_some_and(|c| !c.sending && c.account == account && c.from.eq_ignore_ascii_case(address));
            if from_it {
                let was = s.compose.as_mut().map(|c| std::mem::take(&mut c.from)).unwrap_or_default();
                s.follow_from(account, &was);
            }
        });
    }

    /// A signature's text as it first goes in: plain, its look given after ([`style_signature`]),
    /// after its `-- ` line or without it (`line`).
    pub fn signature_text(sig: Option<&Signature>, line: bool) -> String {
        sig.map(|s| signature_parts(s).0).filter(|t| !t.trim().is_empty()).map(|t| signature_block(&t, line)).unwrap_or_default()
    }

    /// A tag for the `cid:`s of a signature's pictures in the message being written
    /// ([`style_signature`]): the one it has already, so a signature put in again keeps them.
    /// Its own, never one of the pictures quoted from a message sent from MailCraft, whose
    /// `cid:`s look the same.
    pub(crate) fn signature_tag(&mut self) -> String {
        let had = self.compose.as_ref().map(|c| c.signature_tag.clone()).filter(|t| !t.is_empty());
        had.unwrap_or_else(|| format!("{:012x}", self.random() & 0xFFFF_FFFF_FFFF))
    }

    /// The signature in the message being made, `sig` (whose text went in plain), remembered
    /// with it and given its look and pictures.
    pub(super) fn style_signature(&mut self, sig: Option<&Signature>) {
        let tag = self.signature_tag();
        let Some(c) = self.compose.as_mut() else { return };
        c.signature_name = sig.filter(|_| !c.signature.is_empty()).map(|s| s.name.clone()).unwrap_or_default();
        c.signature_code = sig.filter(|_| !c.signature.is_empty()).map(|s| s.code.clone()).unwrap_or_default();
        c.signature_tag = tag.clone();
        if c.signature_range().is_none() {
            c.find_signature();
        }
        let Some(sig) = sig else { return };
        let (text, styles, pictures) = signature_parts(sig);
        style_signature(c, &(text, styles), &pictures, &tag);
    }

    /// Put signature `sig` into the message being written (`None`: take out the one there).
    /// The one put in before, still there as it was, is replaced (as choosing a signature in
    /// Outlook replaces the one there); otherwise it goes in at character `at`, on a line of its
    /// own, or (no `at`) where a signature goes. The range it now takes.
    pub fn put_signature(&mut self, sig: Option<&Signature>, at: Option<usize>) -> Result<std::ops::Range<usize>, CmdError> {
        let block = Self::signature_text(sig, self.prefs.signature_line);
        let c = self.composing_mut()?;
        if c.sending {
            return Err(CmdError::Disabled("the message is being sent".into()));
        }
        c.styles.fit(&c.body);
        let n = c.body.chars().count();
        let there = c.signature_at().map(|b| (b, b + c.signature.len()));
        let (start, stop, text) = match there {
            Some((b, e)) => {
                // Taken out, with the blank line it had above it.
                let gap = if block.is_empty() && c.body.get(..b).is_some_and(|s| s.ends_with("\n\n")) { 2 } else { 0 };
                let chars = |i: usize| c.body.get(..i).unwrap_or("").chars().count();
                (chars(b).saturating_sub(gap), chars(e), block.clone())
            }
            None if block.is_empty() => (n, n, String::new()),
            None => match at {
                Some(at) => {
                    let at = c.clear_of_tables(at.min(n));
                    let before = if at > 0 && c.body.chars().nth(at - 1) != Some('\n') { "\n" } else { "" };
                    (at, at, format!("{before}{block}\n"))
                }
                None => {
                    let (at, text) = new_signature_spot(c, &block);
                    (at, at, text)
                }
            },
        };
        // Put right above a quote that starts the text, its rule stays on the quote's line.
        let above_quote = start == stop && start == 0 && !text.is_empty() && quote_line(c) == Some(0);
        mime::rich::splice(&mut c.body, &mut c.styles, start..stop, &text, &mime::rich::Styles::plain(&text));
        if above_quote {
            let line = text.matches('\n').count();
            c.styles.paras.iter_mut().take(line).for_each(|p| p.rule = false);
            if let Some(p) = c.styles.paras.get_mut(line) {
                p.rule = true;
            }
        }
        let above = text.find(&block).and_then(|b| text.get(..b)).map_or(0, |gap| gap.chars().count());
        c.styles.mark_signature(&c.body, start + above..start + above + block.chars().count());
        c.signature = block;
        let tag = c.signature_tag.clone();
        // Another picture where the one taken out had one (each signature's first is
        // `signature1`): the one put in takes a tag of its own, as the window draws a picture by
        // its `cid:`, decoded once (#440: switched to a signature with another logo, the first's
        // stayed). The same one put in again keeps its tag.
        let other = |p: &mime::InlinePicture| {
            let cid = mime::message_signature_cid(&p.cid, &tag);
            c.inline.iter().any(|q| q.cid == cid && q.data != p.data)
        };
        let fresh = !tag.is_empty() && sig.is_some_and(|g| signature_parts(g).2.iter().any(other));
        // The pictures of the one taken out go (those of the one put in come back with it).
        let shown = mime::rich::pictures(&c.body, &c.styles);
        let quoted: Vec<String> = c.quote.as_ref().map(|q| q.picture_cids()).unwrap_or_default();
        c.inline.retain(|p| mime::signature_cid_tag(&p.cid) != Some(tag.as_str()) || shown.contains(&p.cid) || quoted.contains(&p.cid));
        if fresh {
            let new = format!("{:012x}", self.random() & 0xFFFF_FFFF_FFFF);
            if let Some(c) = self.compose.as_mut() {
                c.signature_tag = new;
            }
        }
        self.style_signature(sig);
        Ok(start..start + text.chars().count())
    }

    /// From changed to another account, or another of its addresses (`was` the account it was
    /// from, `was_from` the address): the new one's signature takes the place of the one put
    /// in, while that's still there as it was, or goes in where none was because the old one
    /// had none; where the new one has none, the old one goes. A signature changed in the
    /// message stays as it is (Outlook's way too).
    pub fn follow_from(&mut self, was: &str, was_from: &str) {
        let Some(c) = self.compose.as_ref() else { return };
        if c.account == was && c.from.eq_ignore_ascii_case(was_from) {
            return;
        }
        let reply = c.mode.is_some();
        let untouched = if c.signature.is_empty() { self.signature_for(was, was_from, reply).is_none() } else { c.signature_at().is_some() };
        if !untouched {
            return;
        }
        let new = self.signature_for(&c.account, &c.from, reply);
        if let Err(e) = self.put_signature(new.as_ref(), None) {
            log::warn!("signature: {e}");
        }
    }
}
