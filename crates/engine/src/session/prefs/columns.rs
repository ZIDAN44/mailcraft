//! The single-line message list's columns (issue #345): which are shown, how wide each was
//! dragged and the order they were moved into (#358), kept from one start to the next as Outlook
//! keeps them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::Arrange;

/// A column of the single-line list, as Outlook's compact list has them. They stand in the order
/// of [`ListColumn::ALL`] until they're moved ([`ListColumns::ordered`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListColumn {
    /// A checkbox, ticked while the message is selected, ticking it in or out of the selection
    /// (issue #358, as new Outlook's list has them); its header's selects every message, or none.
    /// The one column not shown at first ([`ListColumns::checkboxes`]).
    Select,
    /// The importance the sender set: a ! for high, an arrow down for low.
    Importance,
    /// A clip where the message has attachments.
    Attachment,
    /// Who it's from (who it went to, in Sent, Drafts and the Outbox).
    From,
    Subject,
    /// When it arrived (was sent, in Sent).
    Received,
    Size,
    /// A dot of each category's colour.
    Categories,
    /// Flagged, or its follow-up done.
    Flag,
}

impl ListColumn {
    pub const ALL: [ListColumn; 9] = [
        ListColumn::Select,
        ListColumn::Importance,
        ListColumn::Attachment,
        ListColumn::From,
        ListColumn::Subject,
        ListColumn::Received,
        ListColumn::Size,
        ListColumn::Categories,
        ListColumn::Flag,
    ];

    /// As `view.listColumns` takes it.
    pub fn code(self) -> &'static str {
        match self {
            ListColumn::Select => "select",
            ListColumn::Importance => "importance",
            ListColumn::Attachment => "attachment",
            ListColumn::From => "from",
            ListColumn::Subject => "subject",
            ListColumn::Received => "received",
            ListColumn::Size => "size",
            ListColumn::Categories => "categories",
            ListColumn::Flag => "flag",
        }
    }

    pub fn from_code(code: &str) -> Option<ListColumn> {
        ListColumn::ALL.into_iter().find(|c| c.code() == code)
    }

    /// Its name, over it and in the menu that chooses the columns.
    pub fn label(self) -> &'static str {
        match self {
            ListColumn::Select => "Checkboxes",
            ListColumn::Importance => "Importance",
            ListColumn::Attachment => "Attachments",
            ListColumn::From => "From",
            ListColumn::Subject => "Subject",
            ListColumn::Received => "Received",
            ListColumn::Size => "Size",
            ListColumn::Categories => "Categories",
            ListColumn::Flag => "Flag status",
        }
    }

    /// What a click on its name arranges the list by (the list's own arrangements, View ›
    /// Arrange by); none for those the list isn't arranged by.
    pub fn arrange(self) -> Option<Arrange> {
        match self {
            ListColumn::Select | ListColumn::Importance => None,
            ListColumn::Categories => Some(Arrange::Categories),
            ListColumn::Attachment => Some(Arrange::Attachments),
            ListColumn::From => Some(Arrange::From),
            ListColumn::Subject => Some(Arrange::Subject),
            ListColumn::Received => Some(Arrange::Date),
            ListColumn::Size => Some(Arrange::Size),
            ListColumn::Flag => Some(Arrange::Flag),
        }
    }
}

/// The widths a column may be kept at, in points: a hand-edited or damaged file's are brought
/// into it (a width of a million points pushed every other column out of the window).
pub const COLUMN_WIDTH: std::ops::RangeInclusive<u16> = 16..=1200;

/// The single-line list's columns as chosen: those hidden (each shown at first), the widths
/// those dragged were left at (the others have their own), and the order they were moved into
/// (none: [`ListColumn::ALL`]'s).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListColumns {
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden: BTreeSet<ListColumn>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub widths: BTreeMap<ListColumn, u16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<ListColumn>,
    /// The checkboxes' column shown ([`ListColumn::Select`]): the others are shown until hidden,
    /// it until it's chosen, so no one's list changes unasked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub checkboxes: bool,
}

impl ListColumns {
    pub fn shown(&self, c: ListColumn) -> bool {
        match c {
            ListColumn::Select => self.checkboxes,
            c => !self.hidden.contains(&c),
        }
    }

    /// Column `c` shown or not.
    pub fn show(&mut self, c: ListColumn, shown: bool) {
        match c {
            ListColumn::Select => self.checkboxes = shown,
            c if shown => {
                self.hidden.remove(&c);
            }
            c => {
                self.hidden.insert(c);
            }
        }
    }

    /// Every column, in the order they stand: as moved, and any the order doesn't name (one a
    /// later version added) after them, in their own order; the checkboxes, which came after
    /// columns could be moved, first, as they stand at first.
    pub fn ordered(&self) -> Vec<ListColumn> {
        let mut out = self.order.clone();
        out.extend(ListColumn::ALL.into_iter().filter(|c| !self.order.contains(c)));
        if !self.order.contains(&ListColumn::Select) {
            out.retain(|c| *c != ListColumn::Select);
            out.insert(0, ListColumn::Select);
        }
        out
    }

    /// `first`, in that order, then the others as they stand: the order that puts them there.
    pub fn reorder(&mut self, first: &[ListColumn]) {
        let mut order: Vec<ListColumn> = Vec::with_capacity(ListColumn::ALL.len());
        for c in first.iter().copied().chain(self.ordered()) {
            if !order.contains(&c) {
                order.push(c);
            }
        }
        self.order = order;
    }

    /// As kept: the sender and the subject never both hidden (a row would say nothing of the
    /// message; the subject comes back), widths within [`COLUMN_WIDTH`], each column once in the
    /// order, and no order kept that's [`ListColumn::ALL`]'s own.
    pub fn tidy(mut self) -> ListColumns {
        if self.hidden.contains(&ListColumn::From) && self.hidden.contains(&ListColumn::Subject) {
            self.hidden.remove(&ListColumn::Subject);
        }
        // Shown or not by `checkboxes` alone.
        self.hidden.remove(&ListColumn::Select);
        for w in self.widths.values_mut() {
            *w = (*w).clamp(*COLUMN_WIDTH.start(), *COLUMN_WIDTH.end());
        }
        let mut order: Vec<ListColumn> = Vec::with_capacity(self.order.len());
        for c in self.order.drain(..) {
            if !order.contains(&c) {
                order.push(c);
            }
        }
        self.order = order;
        if self.ordered() == ListColumn::ALL {
            self.order.clear();
        }
        self
    }

    /// A width as given (points), within [`COLUMN_WIDTH`]; `None` for what isn't a width.
    pub fn width_of(v: &serde_json::Value) -> Option<u16> {
        let w = v.as_f64().filter(|w| w.is_finite())?;
        let (least, most) = (f64::from(*COLUMN_WIDTH.start()), f64::from(*COLUMN_WIDTH.end()));
        // In range first, so the cast can't wrap.
        Some(w.round().clamp(least, most) as u16)
    }
}

/// Read leniently, as a hand-edited file may have them: a column this version doesn't know is
/// left out (one from a later version), a width that isn't a number too, the rest tidied.
impl<'de> Deserialize<'de> for ListColumns {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Raw {
            hidden: Vec<serde_json::Value>,
            widths: BTreeMap<String, serde_json::Value>,
            order: Vec<serde_json::Value>,
            checkboxes: serde_json::Value,
        }
        let raw = Raw::deserialize(d)?;
        let column = |v: &str| ListColumn::from_code(v);
        let hidden = raw.hidden.iter().filter_map(|v| v.as_str().and_then(column)).collect();
        let widths = raw.widths.iter().filter_map(|(k, v)| Some((column(k)?, ListColumns::width_of(v)?))).collect();
        let order = raw.order.iter().filter_map(|v| v.as_str().and_then(column)).collect();
        let checkboxes = raw.checkboxes.as_bool().unwrap_or(false);
        Ok(ListColumns { hidden, widths, order, checkboxes }.tidy())
    }
}
