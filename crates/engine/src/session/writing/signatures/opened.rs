//! The signature of a message opened again, told from its text: a draft says where it stands
//! ([`mime::STATE_HEADER`]), so that what the writer typed is never taken for it, nor what the
//! original under a reply ends in. Another signature, or another address in From, takes its place.

use super::*;

/// What `text` says, its spaces aside: a server may take one off the end of a line.
fn said(text: &str) -> u64 {
    mailcraft_model::hash::fnv1a(text.split_whitespace().collect::<String>().as_bytes())
}

impl Compose {
    /// What a draft says of itself that its text doesn't ([`mime::STATE_HEADER`]): whether it's
    /// set to plain text, and its signature ([`Compose::signature_mark`]).
    pub(in crate::session) fn draft_state(&self, formatted: bool) -> String {
        let set_to = if self.plain { "plain" } else { "unset" };
        format!("{set_to} {}", self.signature_mark(formatted)).trim_end().to_string()
    }

    /// Where the signature stands as it was put in, for a draft to say: the line it starts at, how
    /// many it has, what tells them from others (as the draft's own text has them; `formatted`:
    /// with its HTML) and whether it has HTML code. Empty with none, or one on a line with other
    /// text.
    fn signature_mark(&self, formatted: bool) -> String {
        let Some(at) = self.signature_at() else { return String::new() };
        let range = at..at + self.signature.len();
        let before = self.body.get(..at).unwrap_or_default();
        if !whole_lines(&self.body, &range) {
            return String::new();
        }
        let mut block = self.signature.clone();
        if !formatted {
            let start = before.chars().count();
            let (text, styles) = mime::rich::slice(&self.body, &self.styles, start..start + block.chars().count());
            block = mime::rich::to_text(&text, &styles);
        }
        let kind = if self.signature_code.trim().is_empty() { "text" } else { "code" };
        format!("{} {} {:016x} {kind}", before.matches('\n').count(), block.split('\n').count(), said(&block))
    }

    /// The lines that `mark` ([`Compose::signature_mark`]) says are the signature, in bytes.
    /// `None` when they're not what it was.
    fn marked_signature(&self, mark: &[&str]) -> Option<std::ops::Range<usize>> {
        let mut parts = mark.iter();
        let (first, count): (usize, usize) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
        let mut ends = self.body.match_indices('\n').map(|(i, _)| i).chain([self.body.len()]);
        let start = if first == 0 { 0 } else { ends.nth(first - 1)? + 1 };
        let range = start..ends.nth(count.checked_sub(1)?)?;
        (said(self.body.get(range.clone())?) == hash).then_some(range)
    }

    /// The signature is what stands at `range`, in bytes (never a table's text).
    fn sign_at(&mut self, range: &std::ops::Range<usize>) {
        let start = self.body.get(..range.start).unwrap_or_default().chars().count();
        if self.styles.style(start).table.is_none() {
            self.signature = self.body.get(range.clone()).unwrap_or_default().to_string();
            self.styles.mark_signature(&self.body, start..start + self.signature.chars().count());
        }
    }
}

impl Session {
    /// The signature in message `c`, opened again: where its draft says it is (`mark`; empty: it
    /// has none). One that doesn't say (`None`: an earlier MailCraft's, or from the Outbox) has one of its account's under its
    /// `-- ` line, above any original. `formatted`: it was kept with its HTML.
    pub(in crate::session::writing) fn know_signature(&self, c: &mut Compose, mark: Option<&[&str]>, formatted: bool) {
        let Some(config) = self.account(&c.account).map(|a| &a.config) else { return };
        let usual = self.signature_for(&c.account, &c.from, c.mode.is_some());
        let known: Vec<&Signature> = usual.iter().chain(&config.signatures).collect();
        if c.signature.is_empty() {
            let found = mark.and_then(|m| c.marked_signature(m)).or_else(|| under_its_line(c, &known).filter(|_| mark.is_none_or(|m| !m.is_empty())));
            let Some(range) = found else { return };
            c.sign_at(&range);
            let Some(signed) = c.signature_range() else { return };
            let (text, styles) = mime::rich::slice(&c.body, &c.styles, signed);
            let tag = mime::rich::pictures(&text, &styles).iter().find_map(|cid| mime::signature_cid_tag(cid).map(str::to_string));
            c.signature_tag = tag.unwrap_or_default();
        }
        // Which one it is, for the menu.
        let here = said(&c.signature);
        let same = |sig: &&&Signature| {
            let (text, styles, _) = signature_parts(sig);
            let text = if formatted { text } else { mime::rich::to_text(&text, &styles) };
            [true, false].iter().any(|line| said(&signature_block(&text, *line)) == here)
        };
        // (With its code or without, where another has the same words.)
        let coded = !c.signature_code.trim().is_empty() || mark.is_some_and(|m| m.last() == Some(&"code"));
        let same = |sig: &&&Signature| same(sig) && (mark.is_none() || coded != sig.code.trim().is_empty());
        let Some(sig) = known.iter().find(same) else { return };
        c.signature_name = sig.name.clone();
        // In a message set to plain text its code goes again once it isn't.
        if c.plain && coded {
            c.signature_code = sig.code.clone();
        }
    }
}

/// The last of the signatures `known` that stands in `c` under its `-- ` line, in bytes; the
/// longest there. `None` with an original above it, whose writer may have one like it.
fn under_its_line(c: &Compose, known: &[&Signature]) -> Option<std::ops::Range<usize>> {
    let blocks = known.iter().map(|sig| Session::signature_text(Some(sig), true)).filter(|b| !b.is_empty());
    let found = blocks.filter_map(|b| c.body.rfind(&b).map(|at| at..at + b.len())).filter(|r| whole_lines(&c.body, r));
    let range = found.max_by_key(|r| (r.end, r.len()))?;
    let before = c.body.get(..range.start)?;
    let original = |l: &str| l.starts_with("-----") || l.starts_with('>') || super::super::reopen::says_who(l);
    let tabled = c.styles.style(before.chars().count()).table.is_some();
    (!tabled && !before.lines().any(original)).then_some(range)
}
