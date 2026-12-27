//! Bringing a folder's cache up to date from the Exchange server: what EWS says, for the sync the
//! Exchange transports share (`exchange::window`).

use super::*;
use crate::exchange::categories;
use crate::exchange::window::{self, Ahead, Window};
use crate::sync::Midway;

/// Bring one folder's cache up to date.
pub fn sync_folder(c: &Client, st: &mut State, store: &Store, account: &str, folder: &str, opts: &SyncOptions) -> Result<SyncReport> {
    sync_folder_as(c, st, store, account, folder, opts, store.removals(account), &mut || {})
}

/// [`sync_folder`] for a worker that started when its account had been removed `seen` times: a
/// removal since, while the sync talks to the server, has it write nothing of the account again.
pub fn sync_folder_as(
    c: &Client,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
    midway: &mut dyn Midway,
) -> Result<SyncReport> {
    let id = st.mailbox(folder)?.to_string();
    c.in_folder(&id, || {
        categories::give(c, st, store, (account, seen), folder)?;
        window::sync_folder_as(c, st, store, account, folder, opts, seen, midway)
    })
}

impl Window for Client {
    type Item = El;

    fn newest_in(&self, id: &str, window: usize) -> Result<(Vec<(String, Flags)>, (u32, u32), Vec<El>)> {
        let newest = self.newest(id, window)?;
        Ok((newest, self.counts(id)?, Vec::new()))
    }

    fn still_in_folder(&self, id: &str, ids: &[String]) -> Result<Vec<(String, Flags)>> {
        self.still_in(id, ids)
    }

    /// EWS says whether it's read, flagged (and done) or a draft, its categories, and a flag's
    /// day and reminder; answered stays as it is.
    fn merged(&self, kept: &Flags, server: &Flags) -> Flags {
        let mut next = Flags {
            seen: server.seen,
            flagged: server.flagged,
            draft: server.draft,
            follow_up_due: server.follow_up_due,
            reminder: server.reminder,
            ..kept.clone()
        };
        categories::merged(&mut next, server);
        next.set_keyword(mailcraft_model::FOLLOW_UP_COMPLETE, server.follow_up_complete());
        next
    }

    fn categories(&self) -> &categories::Categories {
        &self.categories
    }

    fn categorize(&self, ids: &[String], keyword: &str, on: bool) -> Result<()> {
        self.categorize_items(ids, keyword, on)
    }

    fn headers_of(&self, missing: &[String], _listed: Vec<El>) -> Result<Vec<El>> {
        self.headers(missing)
    }

    fn id_of(item: &El) -> Option<&str> {
        item.child("ItemId").and_then(|i| i.attr("Id"))
    }

    fn summary(item: &El, key: MessageKey) -> Summary {
        item_summary(item, key)
    }

    fn ahead(&self, m: &Summary, opts: &SyncOptions) -> bool {
        u64::from(m.size) <= u64::from(opts.prefetch_max_bytes)
    }

    fn source(&self, id: &str, _opts: &SyncOptions) -> Result<Ahead> {
        self.download(id).map(Ahead::Came)
    }
}
