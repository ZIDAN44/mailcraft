//! The conversations ignored, kept in the settings.

use super::*;

/// The Message-IDs of ignored conversations, each with when it was last added: past
/// [`IgnoredIds::MAX`] the oldest go (never the ones just added), and they're kept oldest first.
#[derive(Clone, Debug, Default)]
pub struct IgnoredIds {
    ids: HashMap<String, u64>,
    added: u64,
}

/// The same ids in the same order (the counts they were added at may differ: read back from a
/// file, they start again from one).
impl PartialEq for IgnoredIds {
    fn eq(&self, other: &Self) -> bool {
        self.ids.len() == other.ids.len() && self.in_order() == other.in_order()
    }
}

impl Eq for IgnoredIds {}

impl IgnoredIds {
    /// The most ids kept.
    pub const MAX: usize = 5_000;

    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.ids.remove(id).is_some()
    }

    /// The ids, oldest first.
    pub fn in_order(&self) -> Vec<&str> {
        let mut all: Vec<(&String, &u64)> = self.ids.iter().collect();
        all.sort_unstable_by_key(|(_, at)| **at);
        all.into_iter().map(|(id, _)| id.as_str()).collect()
    }

    /// Past [`IgnoredIds::MAX`], the oldest go.
    fn trim(&mut self) {
        let excess = self.ids.len().saturating_sub(Self::MAX);
        if excess == 0 {
            return;
        }
        let mut ats: Vec<u64> = self.ids.values().copied().collect();
        ats.sort_unstable();
        // Each id was added at its own count: those up to the excess-th oldest go.
        if let Some(&last_gone) = ats.get(excess - 1) {
            self.ids.retain(|_, at| *at > last_gone);
        }
    }
}

/// Added, or added again, as the newest; the oldest go past [`IgnoredIds::MAX`].
impl Extend<String> for IgnoredIds {
    fn extend<I: IntoIterator<Item = String>>(&mut self, ids: I) {
        for id in ids {
            self.added = self.added.saturating_add(1);
            self.ids.insert(id, self.added);
        }
        self.trim();
    }
}

/// Saved as a list, oldest first (as a set was saved before, in its own order).
impl Serialize for IgnoredIds {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.in_order())
    }
}

impl<'de> Deserialize<'de> for IgnoredIds {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut ids = IgnoredIds::default();
        ids.extend(Vec::<String>::deserialize(d)?);
        Ok(ids)
    }
}
