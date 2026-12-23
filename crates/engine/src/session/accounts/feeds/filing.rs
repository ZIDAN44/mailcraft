//! A feed's items filed as messages: the new ones added, those that changed put in place of what
//! was kept, those deleted not brought back, and the oldest gone past [`MAX_ITEMS`].

use mailcraft_model::feed::{Feed, FeedItem, MAX_ITEMS, MAX_SEEN, SeenItem};

use super::*;

/// The largest list of items seen read back.
const SEEN_DOC_MAX: u64 = 4 << 20;

/// The document of the items a feed listed, by its id.
pub(super) fn seen_doc(id: &str) -> String {
    format!("feed-{id}.json")
}

/// An item to file: as the feed gives it, its date, and the message it goes in place of.
struct ToFile<'f> {
    item: &'f FeedItem,
    date: i64,
    old: Option<SharedSummary>,
}

impl Session {
    /// What `feed` lists filed in the folder of feed `id`. Whether something was left for the
    /// next read: an item that changed while it's open to be read.
    pub(super) fn file_feed(&mut self, account: &str, id: &str, feed: &Feed) -> Result<bool, String> {
        let now = self.clock.now;
        let Some(store) = self.store.clone() else { return Err("there is nowhere to keep it".into()) };
        let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) else { return Ok(false) };
        f.site.clone_from(&feed.site);
        f.every = feed.every;
        let (folder, title, site, url) = (f.folder.clone(), groups::leaf(&f.folder), f.site.clone(), f.url.clone());
        if self.folder(account, &folder).is_none() {
            // Gone from the disk behind MailCraft: made again rather than failing for good.
            self.make_feed_folders(vec![(folder.clone(), true)]).map_err(|e| e.to_string())?;
        }
        store.flush_marks_of(account, Some(&folder));
        let kept = store.load_folder(account, &folder).map_err(|e| e.to_string())?;
        // One of each: another there is what a filing broken off left ([`Self::file_items`] writes
        // the new before it takes out the old). The newest stays, or the one the user flagged, put
        // in a category or has open; both, when both are.
        let mut there: HashMap<&str, &SharedSummary> = HashMap::new();
        let mut twice: Vec<MessageKey> = Vec::new();
        let mut newest: Vec<&SharedSummary> = kept.messages.iter().collect();
        newest.sort_by_key(|m| std::cmp::Reverse(m.key.uid));
        for m in newest {
            match there.get(m.message_id.as_str()) {
                Some(_) if self.feed_item_may_go(m) => twice.push(m.key.clone()),
                Some(other) if self.feed_item_may_go(other) => {
                    twice.push(other.key.clone());
                    there.insert(&m.message_id, m);
                }
                Some(_) => {}
                None => {
                    there.insert(&m.message_id, m);
                }
            }
        }
        // One that can't be read is as none: what's in the folder still isn't filed twice.
        let was: Vec<SeenItem> = store.load_account_doc_at_most(account, &seen_doc(id), SEEN_DOC_MAX).unwrap_or_default();
        let known: HashMap<&str, u64> = was.iter().map(|s| (s.key.as_str(), s.content)).collect();
        let open: HashSet<&MessageKey> = self.reading.iter().chain(&self.windows).map(|r| &r.key).collect();
        let (mut seen, mut listed, mut to_file, mut left) = (Vec::new(), HashSet::new(), Vec::new(), false);
        for (i, item) in feed.items.iter().enumerate() {
            if !listed.insert(item.key.as_str()) {
                continue;
            }
            let content = item.content();
            let mut mark = SeenItem { key: item.key.clone(), content };
            let before = known.get(item.key.as_str());
            if before != Some(&content) {
                let old = there.get(mailcraft_model::feed::item_id(&item.key, id).as_str()).map(|m| SharedSummary::clone(m));
                match &old {
                    Some(m) if open.contains(&m.key) => {
                        // Not swapped under the reader's eyes.
                        mark.content = before.copied().unwrap_or(0);
                        left = true;
                    }
                    // In the feed's order when it gives no dates; never later than now, or it
                    // would stay above everything that comes.
                    Some(m) => to_file.push(ToFile { item, date: m.date, old: old.clone() }),
                    None if before.is_none() => {
                        let date = if item.date > 0 { item.date.min(now) } else { now.saturating_sub(i64::try_from(i).unwrap_or(0)) };
                        to_file.push(ToFile { item, date, old: None });
                    }
                    // Changed since it was deleted, or moved away: it stays so.
                    None => {}
                }
            }
            seen.push(mark);
        }
        drop(open);
        // Those the feed lists no more, up to a number: it may list them again.
        let gone = was.iter().filter(|s| !listed.contains(s.key.as_str())).cloned();
        seen.extend(gone.take(MAX_SEEN.saturating_sub(listed.len())));
        // No more than are kept: the newest.
        to_file.sort_by_key(|t| std::cmp::Reverse(t.date));
        to_file.truncate(MAX_ITEMS);
        let changed = !to_file.is_empty() || !twice.is_empty();
        if !twice.is_empty() {
            store.apply_op(account, &Op::Expunge { keys: twice }).map_err(|e| e.to_string())?;
        }
        let mut new = Vec::new();
        if !to_file.is_empty() {
            // (Said to be from the feed's own server where neither the item nor the feed names a page.)
            let from = if site.is_empty() { &url } else { &site };
            new = self.file_items(&store, account, &folder, &to_file, |t| mime::feed::feed_message(t.item, id, &title, from, t.date))?;
        }
        // After the items: broken off between the two, those filed are found in the folder.
        let saved = if seen == was { Ok(()) } else { store.save_account_doc(account, &seen_doc(id), &seen).map_err(|e| e.to_string()) };
        if changed {
            self.feed_folder_changed(account, &folder);
        }
        // The rules made for the feeds, on the new ones there was room for.
        if !new.is_empty() && self.rules.iter().any(|r| r.account.as_deref() == Some(account)) {
            let there: HashSet<MessageKey> = self.folder_state(account, &folder).messages.iter().map(|m| m.key.clone()).collect();
            new.retain(|m: &Summary| there.contains(&m.key));
            self.run_rules(&new);
        }
        saved.map(|()| left)
    }

    /// `items` filed as `message` writes them, those they go in place of taken out, and the
    /// oldest past [`MAX_ITEMS`]. The new ones.
    fn file_items(
        &self,
        store: &Store,
        account: &str,
        folder: &str,
        items: &[ToFile],
        message: impl Fn(&ToFile) -> Vec<u8>,
    ) -> Result<Vec<Summary>, String> {
        let said = |e: mailcraft_store::StoreError| e.to_string();
        let mut filing = Filing::new(store, account, folder).map_err(said)?;
        let mut new = Vec::new();
        for t in items {
            let flags = t.old.as_ref().map(|m| m.flags.clone()).unwrap_or_default();
            let (raw, key) = (message(t), filing.key().map_err(said)?);
            let size = u32::try_from(raw.len()).unwrap_or(u32::MAX);
            let mut m = mime::summary_from_header(&raw, key, flags, size, t.date);
            m.preview.clone_from(&t.item.preview);
            if t.old.is_none() {
                new.push(m.clone());
            }
            filing.add(m, Some(raw)).map_err(said)?;
        }
        filing.finish().map_err(said)?;
        let mut out: Vec<MessageKey> = items.iter().filter_map(|t| t.old.as_ref().map(|m| m.key.clone())).collect();
        let list = store.load_folder(account, folder).map_err(said)?.messages;
        let over = list.len().saturating_sub(out.len()).saturating_sub(MAX_ITEMS);
        if over > 0 {
            let replaced: HashSet<MessageKey> = out.iter().cloned().collect();
            let mut oldest: Vec<&SharedSummary> = list.iter().filter(|m| !replaced.contains(&m.key) && self.feed_item_may_go(m)).collect();
            oldest.sort_by_key(|m| m.when());
            out.extend(oldest.into_iter().take(over).map(|m| m.key.clone()));
        }
        if !out.is_empty() {
            store.apply_op(account, &Op::Expunge { keys: out }).map_err(said)?;
        }
        Ok(new)
    }

    /// The items of feed `id` put off gone with it.
    pub(super) fn drop_snoozed_items(&mut self, account: &str, id: &str) {
        let of_feed = mailcraft_model::feed::item_id("", id);
        if self.folder(account, SNOOZED_ITEMS).is_none() {
            return;
        }
        let waiting = &self.folder_state(account, SNOOZED_ITEMS).messages;
        let keys: Vec<MessageKey> = waiting.iter().filter(|m| m.message_id.ends_with(&of_feed)).map(|m| m.key.clone()).collect();
        if !keys.is_empty() {
            self.apply_op(account, Op::Expunge { keys });
        }
        let had = self.snoozes.len();
        self.snoozes.retain(|s| s.account != account || !s.message_id.ends_with(&of_feed));
        if self.snoozes.len() != had {
            self.save_snoozes();
        }
    }

    /// Whether an old item goes to make room: not one the user flagged, pinned, put in a
    /// category or has open.
    fn feed_item_may_go(&self, m: &Summary) -> bool {
        !m.flags.flagged && m.flags.keywords.is_empty() && !self.reading.iter().chain(&self.windows).any(|r| r.key == m.key)
    }

    /// A feed's folder read again after items were filed: its counts, the list when it's shown,
    /// and the search index.
    fn feed_folder_changed(&mut self, account: &str, folder: &str) {
        self.reload_folder(account, folder);
        self.recount_local(account, Some(&[folder.to_string()]));
        self.want_index(account, Some(folder));
        if self.search.is_some() || self.view_folders().iter().any(|(a, f)| a == account && f == folder) {
            self.refresh_list();
        }
        if self.reading.as_ref().is_some_and(|r| r.key.account == account && r.key.folder == folder) {
            self.rethread_reading();
        }
    }
}
