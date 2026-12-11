//! Headings of the message list folded away (issue #189), as Outlook's groups collapse: a
//! heading clicked hides its mail, which it counts, and shows it again clicked once more. What's
//! folded is kept for each folder and arrangement, between runs too; a search's list folds
//! nothing, nor does one shown without headings. Each folder may open all shown or all folded
//! instead ([`OpenGroups`]): what's folded in it then lasts while it's open. From the keyboard,
//! Left folds the heading the focus is under and Right shows it; Up and Down stop on a folded one.

use std::collections::BTreeSet;

use super::rows::Row;
use super::*;

/// A folder opened with its headings all shown, or all folded (`base`), and those clicked since
/// (`but`), which are the other way.
pub(crate) struct FolderFolds {
    place: String,
    base: bool,
    but: BTreeSet<String>,
}

/// What's folded in the list shown.
pub(crate) enum Folds<'a> {
    /// These, as they were left.
    Left(&'a BTreeSet<String>),
    /// Every one, or none, but these.
    But(bool, Option<&'a BTreeSet<String>>),
}

impl Folds<'_> {
    /// Whether the heading kept as `key` is folded.
    pub(super) fn folded(&self, key: &str) -> bool {
        match self {
            Folds::Left(set) => set.contains(key),
            Folds::But(base, but) => *base != but.is_some_and(|b| b.contains(key)),
        }
    }
}

/// The most headings kept folded in one folder, and the most folders kept: a list arranged by
/// sender has a heading for each.
const FOLDED_MAX: usize = 500;
const PLACES_MAX: usize = 1000;

impl Session {
    /// Where the list's folded headings are kept: the folder (or the view of every account's)
    /// shown; none for a search's list, or one shown without headings.
    fn fold_place(&self) -> Option<String> {
        if self.search.is_some() || !self.prefs.groups {
            return None;
        }
        Some(match &self.view {
            View::Folder { account, folder } => format!("{account}\u{1}{folder}"),
            View::Unified { role } => format!("\u{1}{role:?}"),
            View::Outbox => "\u{1}outbox".into(),
            View::Empty => return None,
        })
    }

    /// What's folded in the list shown; none for nothing.
    pub(crate) fn folds_here(&self) -> Option<Folds<'_>> {
        let place = self.fold_place()?;
        let base = match self.prefs.open_groups {
            OpenGroups::AsLeft => return self.prefs.folded_groups.get(&place).map(Folds::Left),
            OpenGroups::Expanded => false,
            OpenGroups::Collapsed => true,
        };
        let here = self.folder_folds.as_ref().filter(|o| o.place == place);
        Some(Folds::But(here.map_or(base, |o| o.base), here.map(|o| &o.but)))
    }

    /// The list is laid out: another folder's than before starts as [`OpenGroups`] says. A search
    /// leaves what's folded in the folder it's put away to.
    pub(super) fn folder_opened(&mut self) {
        let Some(place) = self.fold_place() else { return };
        let base = match self.prefs.open_groups {
            OpenGroups::AsLeft => {
                self.folder_folds = None;
                return;
            }
            OpenGroups::Expanded => false,
            OpenGroups::Collapsed => true,
        };
        if self.folder_folds.as_ref().is_none_or(|o| o.place != place) {
            self.folder_folds = Some(FolderFolds { place, base, but: BTreeSet::new() });
        }
    }

    /// How a folder's headings are each time it opens, the one open now too.
    pub fn set_open_groups(&mut self, to: OpenGroups) {
        self.prefs.open_groups = to;
        self.folder_folds = None;
        self.rebuild_rows();
        self.revision = self.revision.wrapping_add(1);
    }

    /// What a heading is kept as when folded: the arrangement and its text (a name's apart from a
    /// fixed heading's, so a sender called "Today" is another).
    pub(super) fn heading_key(&self, row: &Row) -> Option<String> {
        let arrange = self.prefs.arrange.code();
        match row {
            Row::Header(label) => Some(format!("{arrange}\u{1}{label}")),
            Row::Group(name) => Some(format!("{arrange}\u{2}{name}")),
            _ => None,
        }
    }

    /// Whether the heading on row `r` of [`Session::rows`] is folded.
    pub fn heading_folded(&self, r: usize) -> bool {
        matches!(self.nav.rows.get(r.saturating_add(1)), Some(Row::Folded { .. }))
    }

    /// Fold the heading shown as `heading` (a date's, a sender's…), or show its mail again;
    /// `folded` says which (the other way when not given).
    pub fn fold_group(&mut self, heading: &str, folded: Option<bool>) -> CmdResult {
        let place = self.fold_place().ok_or_else(|| CmdError::Disabled("headings fold in a folder's list shown in groups".into()))?;
        let row = self
            .nav
            .rows
            .iter()
            .find(|r| matches!(r, Row::Header(h) if *h == heading) || matches!(r, Row::Group(g) if g == heading))
            .cloned()
            .ok_or_else(|| CmdError::Params(format!("no heading `{heading}` in the list")))?;
        let key = self.heading_key(&row).ok_or_else(|| CmdError::Params(format!("no heading `{heading}` in the list")))?;
        self.folder_opened();
        let fold = folded.unwrap_or_else(|| !self.folds_here().is_some_and(|f| f.folded(&key)));
        if let Some(o) = self.folder_folds.as_mut() {
            if fold == o.base {
                o.but.remove(&key);
            } else {
                o.but.insert(key);
            }
            self.rebuild_rows();
            self.revision = self.revision.wrapping_add(1);
            return Ok(serde_json::json!({ "heading": heading, "folded": fold }));
        }
        let set = self.prefs.folded_groups.get(&place);
        if fold && set.is_some_and(|s| s.len() >= FOLDED_MAX && !s.contains(&key)) {
            return Err(CmdError::Disabled("too many headings are folded here: show some again first".into()));
        }
        self.keep_folded(place, std::iter::once(key), fold);
        Ok(serde_json::json!({ "heading": heading, "folded": fold }))
    }

    /// Fold every heading of the list shown (Outlook's Collapse All Groups), or show all their
    /// mail again.
    pub fn fold_all(&mut self, folded: bool) -> CmdResult {
        let place = self.fold_place().ok_or_else(|| CmdError::Disabled("headings fold in a folder's list shown in groups".into()))?;
        self.folder_opened();
        if self.folder_folds.is_some() {
            let n = self.nav.rows.iter().filter(|r| matches!(r, Row::Header(_) | Row::Group(_))).count();
            self.folder_folds = Some(FolderFolds { place, base: folded, but: BTreeSet::new() });
            self.rebuild_rows();
            self.revision = self.revision.wrapping_add(1);
            return Ok(serde_json::json!({ "headings": n, "folded": folded }));
        }
        let keys: Vec<String> = self.nav.rows.iter().filter_map(|r| self.heading_key(r)).take(FOLDED_MAX).collect();
        let n = keys.len();
        self.keep_folded(place, keys.into_iter(), folded);
        Ok(serde_json::json!({ "headings": n, "folded": folded }))
    }

    /// Keep headings folded at a place, or not, and lay the list out again.
    fn keep_folded(&mut self, place: String, keys: impl Iterator<Item = String>, fold: bool) {
        let folds = &mut self.prefs.folded_groups;
        if fold && !folds.contains_key(&place) && folds.len() >= PLACES_MAX {
            folds.pop_first();
        }
        let set = folds.entry(place.clone()).or_default();
        for key in keys {
            if fold {
                set.insert(key);
            } else {
                set.remove(&key);
            }
        }
        while set.len() > FOLDED_MAX {
            set.pop_last();
        }
        if set.is_empty() {
            folds.remove(&place);
        }
        self.rebuild_rows();
        self.revision = self.revision.wrapping_add(1);
    }

    /// A folder renamed or moved (`to`), or deleted (none): what was folded in it follows it.
    pub(in crate::session) fn folds_follow_folder(&mut self, account: &str, from: &str, to: Option<&str>, d: Option<char>) {
        let prefix = format!("{account}\u{1}");
        let moved: Vec<String> = self
            .prefs
            .folded_groups
            .keys()
            .filter(|k| k.strip_prefix(&prefix).is_some_and(|f| mailcraft_model::is_within(f, from, d)))
            .cloned()
            .collect();
        for k in moved {
            let Some(set) = self.prefs.folded_groups.remove(&k) else { continue };
            let new = to.zip(k.strip_prefix(&prefix)).and_then(|(to, f)| mailcraft_model::rebase_path(f, from, to, d));
            if let Some(new) = new {
                self.prefs.folded_groups.insert(format!("{prefix}{new}"), set);
            }
        }
    }

    /// The heading the arrows stopped on, by its row of [`Session::rows`]: none while a message
    /// has the focus, and in a list whose headings don't fold.
    pub fn on_heading(&self) -> Option<usize> {
        let (h, nth) = self.heading.as_ref().filter(|_| self.focus.is_none() && self.prefs.groups && self.search.is_none())?;
        self.heading_row(h, *nth)
    }

    /// The row of the `nth` heading that says `h`, the last one when there are fewer now. Senders
    /// and subjects are sorted whatever their case, and headed as written: "Ann", "ann" and "Ann"
    /// again are three headings, the first and the last the same.
    fn heading_row(&self, h: &Row, nth: usize) -> Option<usize> {
        self.nav.rows.iter().enumerate().filter(|(_, r)| *r == h).take(nth.saturating_add(1)).last().map(|(i, _)| i)
    }

    /// The heading on row `r`, and which of those that say the same it is.
    fn heading_at(&self, r: usize) -> Option<(Row, usize)> {
        let row = self.nav.rows.get(r).filter(|r| matches!(r, Row::Header(_) | Row::Group(_)))?;
        Some((row.clone(), self.nav.rows.iter().take(r).filter(|x| *x == row).count()))
    }

    /// The heading on row `r` takes the focus, and no message has it: none is selected, so nothing
    /// acts on one that isn't seen to be.
    pub(crate) fn go_to_heading(&mut self, r: usize) -> CmdResult {
        let Some(at) = self.heading_at(r) else { return Ok(serde_json::json!({"key": null})) };
        let heading = match &at.0 {
            Row::Group(name) => name.clone(),
            Row::Header(label) => label.to_string(),
            _ => String::new(),
        };
        self.select_no_message();
        (self.focus, self.anchor, self.heading) = (None, None, Some(at));
        Ok(serde_json::json!({"key": null, "heading": heading}))
    }

    /// Left and Right in the list, as Outlook's: the heading the focus is on or under folded, the
    /// focus then on it, or its mail shown again. Nothing where there's no heading to fold.
    pub fn fold_focused(&mut self, fold: bool) -> CmdResult {
        let at = self.on_heading().or_else(|| self.heading_over(self.focus.as_ref()?));
        let here = at.filter(|_| self.fold_place().is_some()).and_then(|r| Some((r, self.heading_at(r)?)));
        let Some((at, (row, nth))) = here else { return Ok(serde_json::json!({"heading": null})) };
        let name = match &row {
            Row::Group(name) => name.clone(),
            Row::Header(label) => label.to_string(),
            _ => String::new(),
        };
        if self.heading_folded(at) != fold {
            self.fold_group(&name, Some(fold))?;
            if let Some(r) = self.heading_row(&row, nth).filter(|_| fold) {
                self.go_to_heading(r)?;
            }
        }
        Ok(serde_json::json!({"heading": name, "folded": fold}))
    }

    /// Where the heading the focus is on, or under folded away, is among the message rows: the
    /// first one after it (`None` for neither).
    pub(crate) fn heading_spot(&self) -> Option<usize> {
        let r = self.on_heading().or_else(|| self.heading_over(self.focus.as_ref()?).filter(|r| self.heading_folded(*r)))?;
        let r = u32::try_from(r).ok()?;
        Some(self.nav.msg_rows.partition_point(|&mr| mr < r))
    }

    /// The row of the heading message `key` is under.
    pub(crate) fn heading_over(&self, key: &MessageKey) -> Option<usize> {
        // Shown: the heading above its row. Folded away: worked out, as the rows are.
        if let Some(r) = self.row_index_of(key) {
            return self.nav.rows.get(..r)?.iter().rposition(|r| matches!(r, Row::Header(_) | Row::Group(_)));
        }
        let i = self.index_of(key)?;
        let m = self.list.get(i)?;
        // Its conversation's, when the list shows them: pinned with any of it, dated by its newest.
        let thread = self.thread_at(i).filter(|_| self.prefs.conversations && !self.threads.is_empty());
        let pinned = match thread {
            Some(t) => t.messages.iter().any(|&j| self.list.get(j).is_some_and(|m| m.flags.pinned())),
            None => m.flags.pinned(),
        };
        let heading = if self.search.is_none() && pinned {
            Row::Header(super::rows::PINNED_HEADING)
        } else {
            let date = thread.map_or(m.when(), |t| t.latest);
            let label = DateGroup::of_day(self.clock.local_day(date), self.clock.local_day(self.clock.now), self.clock.first_day).label();
            super::rows::heading_of(self.prefs.arrange, Some(m), &self.prefs.categories, || label)
        };
        self.nav.rows.iter().position(|row| *row == heading)
    }
}
