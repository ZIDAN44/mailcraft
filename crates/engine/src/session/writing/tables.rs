//! Tables in a message being written (issue #268): pasted from another program (cells copied in
//! Excel, a table on a web page), each kept as a table of MailCraft's writing ([`mime::PastedTable`])
//! while its text, a row a line and its cells apart by tabs, stands where it goes in the message's
//! text, on lines of its own. Sent in its place as HTML ([`Compose::bodies`]); the plain text has
//! its text. A table whose text was changed is that text. One is changed where it stands too, its
//! cells written in ([`Compose::set_table`], issue #603), or made from nothing
//! ([`Compose::insert_table`]).

use std::ops::Range;

use mime::rich::{self, Styles};

use super::*;

/// Tables pasted into one message, at most: more are pasted as their text.
pub const TABLES_MAX: usize = 50;

/// A part of a message with tables in it, as it was cut or copied: what's on the clipboard is its
/// text alone, and pasted back a table came as a line with tabs in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CopiedText {
    text: String,
    styles: Styles,
    tables: Vec<mime::PastedTable>,
}

impl CopiedText {
    /// Whether it shows pictures, which are the message's it was copied from.
    pub fn has_pictures(&self) -> bool {
        self.text.contains(rich::PICTURE) || self.tables.iter().any(|t| t.code.contains("src=\"cid:"))
    }

    /// `text` after it, with no formatting.
    pub fn then(mut self, text: &str) -> CopiedText {
        rich::append(&mut self.text, &mut self.styles, text, &Styles::plain(text));
        self
    }
}

impl Compose {
    /// Where each table stands in the text: its index in [`Compose::tables`] and its characters,
    /// in order. They're marked as its own ([`Styles::table_runs`]), and as they were: a table whose
    /// text was changed is that text. None in a message sent as plain text.
    pub fn table_places(&self) -> Vec<(usize, Range<usize>)> {
        let mut runs = if self.plain || self.tables.is_empty() { Vec::new() } else { self.styles.table_runs() };
        if runs.is_empty() {
            return Vec::new();
        }
        // One in parts isn't as it was.
        let of: Vec<u16> = runs.iter().map(|(n, _)| *n).collect();
        runs.retain(|(n, _)| of.iter().filter(|m| *m == n).count() == 1);
        let mut chars = self.body.char_indices().map(|(at, _)| at).chain(std::iter::once(self.body.len()));
        let mut last = (0usize, None);
        let mut byte = |i: usize| {
            let (next, at) = last;
            // (The one asked for last, where one table meets the next.)
            let at = if next == i + 1 { at } else { i.checked_sub(next).and_then(|skip| chars.nth(skip)) };
            last = (i + 1, at);
            at
        };
        let mut out = Vec::new();
        for (n, r) in runs {
            let (Some(start), Some(end)) = (byte(r.start), byte(r.end)) else { continue };
            let i = usize::from(n);
            if self.tables.get(i).is_some_and(|t| self.body.get(start..end) == Some(t.text.as_str())) {
                out.push((i, r));
            }
        }
        out
    }

    /// Mark where the tables stand by their text, whole lines of it, each after the one before:
    /// for a text that comes without its marks (set whole, or kept by a MailCraft before 0.47).
    pub(crate) fn find_tables(&mut self) {
        self.styles.fit(&self.body);
        self.styles.renumber_tables(|_| None);
        let bytes = self.body.as_bytes();
        let (mut from, mut found) = (0usize, Vec::new());
        for (i, t) in self.tables.iter().enumerate().filter(|(_, t)| !t.text.is_empty()) {
            let mut search = from;
            while let Some(at) = self.body.get(search..).and_then(|r| r.find(t.text.as_str())).map(|rel| search + rel) {
                let end = at + t.text.len();
                if (at == 0 || bytes.get(at - 1) == Some(&b'\n')) && (end == bytes.len() || bytes.get(end) == Some(&b'\n')) {
                    let start = self.body.get(..at).map_or(0, |b| b.chars().count());
                    found.push((i, start..start + t.text.chars().count()));
                    from = end;
                    break;
                }
                search = at + t.text.chars().next().map_or(1, char::len_utf8);
            }
        }
        for (i, r) in found {
            self.styles.mark_table(&self.body, r, u16::try_from(i).ok());
        }
    }

    /// The tables that stand in the text, in their order there; one that doesn't any more goes.
    pub fn settle_tables(&mut self) {
        if self.tables.is_empty() || self.plain {
            return;
        }
        let places = self.table_places();
        // Its lines are no list's or quote's, whatever the one it was put in on was.
        self.styles.fit(&self.body);
        let mut starts = self.body.chars().enumerate().filter(|(_, c)| *c == '\n').map(|(i, _)| i).peekable();
        let mut line = 0;
        for (_, r) in &places {
            while starts.next_if(|i| *i < r.start).is_some() {
                line += 1;
            }
            let from = line;
            while starts.next_if(|i| *i < r.end).is_some() {
                line += 1;
            }
            self.styles.paras.iter_mut().take(line + 1).skip(from).for_each(|p| *p = Default::default());
        }
        let places: Vec<usize> = places.into_iter().map(|(i, _)| i).collect();
        if places.iter().copied().eq(0..self.tables.len()) {
            return;
        }
        self.styles.renumber_tables(|n| places.iter().position(|i| *i == usize::from(n)).and_then(|at| u16::try_from(at).ok()));
        self.tables = places.iter().filter_map(|i| self.tables.get(*i).cloned()).collect();
    }

    /// After a change of the text: what's written on a table's own lines, before it or after it,
    /// is on a line of its own (typed where a table ends the message, or the line under it joined
    /// to it), and a table that stands there no more goes. The same beside the drawn signature
    /// ([`Compose::signature_place`]). Where the cursor, `at`, is then.
    pub fn part_tables(&mut self, mut at: usize) -> usize {
        let line = |c: &mut Compose, i: usize| rich::splice(&mut c.body, &mut c.styles, i..i, "\n", &Styles::plain("\n"));
        let mut places: Vec<Range<usize>> =
            self.table_places().into_iter().map(|(_, r)| r).chain(self.signature_place().and(self.signature_untouched())).collect();
        places.sort_by_key(|r| r.start);
        for r in places.into_iter().rev() {
            let char_at = |i: usize| self.body.chars().nth(i);
            let (before, after) = (r.start.checked_sub(1).and_then(char_at), char_at(r.end));
            if after.is_some_and(|c| c != '\n') {
                line(self, r.end);
                at += usize::from(at >= r.end);
            }
            if before.is_some_and(|c| c != '\n') {
                line(self, r.start);
                at += usize::from(at > r.start);
            }
        }
        self.settle_tables();
        at
    }

    /// Character `at`, or the end of the table (or drawn signature) it's in: what's put in there
    /// would leave its text in two.
    pub(crate) fn clear_of_tables(&self, at: usize) -> usize {
        let mut places = self.table_places().into_iter().map(|(_, r)| r).chain(self.signature_place());
        places.find(|r| at > r.start && at < r.end).map_or(at, |r| r.end)
    }

    /// The start of the line after the table that ends at character `at`, one made when the
    /// table ends the message; `at` itself when none ends there, or another table follows it (the
    /// cursor stops between the two).
    pub fn line_after_table(&mut self, at: usize) -> usize {
        let places = self.table_places();
        if !places.iter().any(|(_, r)| r.end == at) || places.iter().any(|(_, r)| r.start == at + 1) {
            return at;
        }
        if self.body.chars().nth(at).is_none() {
            rich::splice(&mut self.body, &mut self.styles, at..at, "\n", &Styles::plain("\n"));
        }
        at + 1
    }

    /// Put what was pasted in place of the characters `sel`: its text with its formatting, and
    /// each table on lines of its own, kept as the table it is (a table pasted over goes). Tables
    /// past [`TABLES_MAX`] are their text. Where the cursor goes: after it.
    pub fn paste_parts(&mut self, sel: Range<usize>, parts: Vec<mime::Pasted>) -> usize {
        self.settle_signature();
        self.styles.fit(&self.body);
        let n = self.body.chars().count();
        let sel = sel.start.min(n)..sel.end.clamp(sel.start.min(n), n);
        let places = self.table_places();
        let mut room = TABLES_MAX.saturating_sub(places.iter().filter(|(_, r)| r.end <= sel.start || r.start >= sel.end).count());
        let char_at = |i: usize| self.body.chars().nth(i);
        // In the middle of a line before it, a table starts a line of its own.
        let mut open = sel.start > 0 && char_at(sel.start - 1).is_some_and(|c| c != '\n');
        let (mut text, mut styles) = (String::new(), Styles::plain(""));
        let mut added = Vec::new();
        for part in parts {
            match part {
                mime::Pasted::Text(t, st) => {
                    if t.is_empty() {
                        continue;
                    }
                    rich::append(&mut text, &mut styles, &t, &st);
                    open = !t.ends_with('\n');
                }
                mime::Pasted::Table(table) => {
                    if open {
                        rich::append(&mut text, &mut styles, "\n", &Styles::plain("\n"));
                    }
                    let n = (room > 0).then(|| self.tables.len() + added.len());
                    append_table(&mut text, &mut styles, &table.text, n);
                    open = false;
                    if room > 0 {
                        room -= 1;
                        added.push(table);
                    }
                }
            }
        }
        // A table pasted last needs no line of its own after it where one follows anyway.
        if !added.is_empty() && text.ends_with('\n') && char_at(sel.end).is_none_or(|c| c == '\n') && !open {
            text.pop();
            styles.fit(&text);
        }
        rich::splice(&mut self.body, &mut self.styles, sel.clone(), &text, &styles);
        // The tables in their order in the text: those before it, the ones pasted, those after.
        self.tables.extend(added);
        self.part_tables(sel.start + text.chars().count())
    }

    /// The characters `sel` with a table or the signature among them, as they're copied: `None`
    /// without either.
    pub fn copied(&self, sel: Range<usize>) -> Option<CopiedText> {
        let of: Vec<usize> = self.table_places().into_iter().filter(|(_, r)| r.start >= sel.start && r.end <= sel.end).map(|(i, _)| i).collect();
        let signed = self.signature_range().filter(|r| r.start >= sel.start && r.end <= sel.end);
        if of.is_empty() && signed.is_none() {
            return None;
        }
        let from = sel.start;
        let (text, mut styles) = rich::slice(&self.body, &self.styles, sel);
        if let Some(r) = signed {
            styles.mark_signature(&text, r.start - from..r.end - from);
        }
        styles.renumber_tables(|n| of.iter().position(|i| *i == usize::from(n)).and_then(|at| u16::try_from(at).ok()));
        Some(CopiedText { text, styles, tables: of.into_iter().filter_map(|i| self.tables.get(i).cloned()).collect() })
    }

    /// Put what was copied in place of the characters `sel`, its tables tables still (past
    /// [`TABLES_MAX`] they're their text), and this message's signature its signature, unless it's
    /// in it still. Where the cursor goes: after it.
    pub fn paste_copied(&mut self, sel: Range<usize>, copied: &CopiedText) -> usize {
        self.styles.fit(&self.body);
        let left = self.table_places().iter().filter(|(_, r)| r.end <= sel.start || r.start >= sel.end).count();
        let (had, room) = (self.tables.len(), TABLES_MAX.saturating_sub(left));
        let mut styles = copied.styles.clone();
        styles.renumber_tables(|n| (usize::from(n) < room).then(|| u16::try_from(had + usize::from(n)).ok()).flatten());
        let stands = self.signature_range().is_some_and(|r| r.end <= sel.start || r.start >= sel.end);
        let signed = styles.signature_run().map(|(r, _)| rich::slice(&copied.text, &styles, r).0);
        if stands || signed.is_none_or(|s| s != self.signature) {
            styles.forget_signature();
        } else {
            self.styles.forget_signature();
        }
        rich::splice(&mut self.body, &mut self.styles, sel.clone(), &copied.text, &styles);
        self.tables.extend(copied.tables.iter().take(room).cloned());
        self.part_tables(sel.start + copied.text.chars().count())
    }

    /// Table `i` is now `table` (its cells written in, its rows or columns changed), its text in
    /// the message's with it; `None` takes it out. Whether it stood in the message.
    pub fn set_table(&mut self, i: usize, table: Option<mime::PastedTable>) -> bool {
        let Some((_, at)) = self.table_places().into_iter().find(|(n, _)| *n == i) else { return false };
        self.styles.fit(&self.body);
        let text = table.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        let mut styles = Styles::plain(&text);
        styles.mark_table(&text, 0..text.chars().count(), u16::try_from(i).ok());
        rich::splice(&mut self.body, &mut self.styles, at, &text, &styles);
        match (table, self.tables.get_mut(i)) {
            (Some(table), Some(t)) => *t = table,
            _ => self.settle_tables(),
        }
        true
    }

    /// Do `f` with block of text `n` of table `i` standing in for the text (as the editor and
    /// commands change the text), then keep what it changed in it. `None` when there's no such
    /// block.
    pub fn in_table_cell<R>(&mut self, i: usize, n: usize, f: impl FnOnce(&mut Compose) -> R) -> Option<R> {
        let mut cells = mime::TableCells::of(self.tables.get(i)?)?;
        let (text, styles) = cells.texts().get(n)?.clone();
        let body = std::mem::replace(&mut self.body, text);
        let own = std::mem::replace(&mut self.styles, styles);
        let tables = std::mem::take(&mut self.tables);
        let r = f(self);
        self.tables = tables;
        cells.set_text(n, std::mem::replace(&mut self.body, body), std::mem::replace(&mut self.styles, own));
        if let Some(table) = cells.table() {
            self.set_table(i, Some(table));
        }
        Some(r)
    }

    /// [`Compose::in_table_cell`] for each block of text of table `i`: what `f` counted in them.
    pub(crate) fn in_each_table_cell(&mut self, i: usize, f: impl Fn(&mut Compose) -> usize) -> Option<usize> {
        let mut cells = mime::TableCells::of(self.tables.get(i)?)?;
        let mut one = Compose::default();
        let mut found = 0;
        for (n, (text, styles)) in cells.texts().to_vec().into_iter().enumerate() {
            (one.body, one.styles) = (text, styles);
            let changed = f(&mut one);
            if changed > 0 {
                cells.set_text(n, std::mem::take(&mut one.body), std::mem::take(&mut one.styles));
                found += changed;
            }
        }
        if found > 0 {
            self.set_table(i, Some(cells.table()?));
        }
        Some(found)
    }

    /// An empty table of `rows` and `columns` in place of the characters `sel`: which of
    /// [`Compose::tables`] it is. `None` in a message sent as plain text, or with as many as it
    /// holds.
    pub fn insert_table(&mut self, sel: Range<usize>, rows: usize, columns: usize) -> Option<usize> {
        if self.plain {
            return None;
        }
        let table = mime::TableCells::blank(rows, columns).table()?;
        let stood = self.table_places().into_iter().filter(|(_, r)| r.end <= sel.start).count();
        let held = self.tables.clone();
        let (body, styles) = (self.body.clone(), self.styles.clone());
        self.paste_parts(sel, vec![mime::Pasted::Table(table.clone())]);
        if self.tables.get(stood) != Some(&table) {
            (self.tables, self.body, self.styles) = (held, body, styles);
            return None;
        }
        Some(stood)
    }
}

/// Add the text of table `n` of a message's, on lines of its own (`None`: its text alone).
fn append_table(text: &mut String, styles: &mut Styles, table: &str, n: Option<usize>) {
    let lines = format!("{table}\n");
    let mut marked = Styles::plain(&lines);
    marked.mark_table(&lines, 0..table.chars().count(), n.and_then(|n| u16::try_from(n).ok()));
    rich::append(text, styles, &lines, &marked);
}

/// A piece of a saved message's HTML as text and styles, and whether that's all of it: as MailCraft
/// wrote it, its lists, indents, empty lines and spaces too ([`rich::read_back`]), else (written by
/// another program, or changed by a server) as received mail is read, the empty lines at either
/// end lost.
pub(super) fn piece(html: &str) -> (String, Styles, bool) {
    match rich::read_back(html) {
        Some((text, styles)) => (text, styles, true),
        None => {
            let (text, styles) = rich::cited::written(html);
            (text, styles, false)
        }
    }
}

/// A saved message's HTML (a draft opened again) as text and styles, each table it went out
/// with ([`mime::TABLE_CLASS`]) its text again on lines of its own, and kept in `tables`, laid out
/// and written again as MailCraft writes a table: what the server keeps isn't sent as it is.
pub(super) fn text_with_tables(html: &str, tables: &mut Vec<mime::PastedTable>) -> (String, Styles) {
    let (mut text, mut styles) = (String::new(), Styles::plain(""));
    let mut rest = mime::tags_in_line(html, |_| true).into_owned();
    while tables.len() < TABLES_MAX {
        let Some((before, code, after)) = mime::split_marked(&rest, mime::TABLE_CLASS) else { break };
        let (t, st, whole) = piece(&before);
        rich::append(&mut text, &mut styles, &t, &st);
        let table = mime::kept_table(&code);
        // (Read as it was written, but for the break before the table, which isn't written.)
        if whole || (!text.is_empty() && !text.ends_with('\n')) {
            rich::append(&mut text, &mut styles, "\n", &Styles::plain("\n"));
        }
        match table {
            Some(table) => {
                append_table(&mut text, &mut styles, &table.text, Some(tables.len()));
                tables.push(table);
            }
            // No table any more: its text.
            None => {
                let (t, st, _) = piece(&code);
                let lines = format!("{t}\n");
                let mut line_styles = st;
                line_styles.fit(&lines);
                rich::append(&mut text, &mut styles, &lines, &line_styles);
            }
        }
        rest = after;
    }
    let (t, st, whole) = piece(&rest);
    if !whole && t.trim().is_empty() {
        // Nothing after the last table: no empty line after it.
        if text.ends_with('\n') {
            text.pop();
            styles.fit(&text);
        }
    } else {
        rich::append(&mut text, &mut styles, &t, &st);
    }
    (text, styles)
}

#[cfg(test)]
mod tests;
