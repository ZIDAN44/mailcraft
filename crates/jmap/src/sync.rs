//! Bringing a folder's cache up to date from the JMAP server.

use super::*;

/// Bring one folder's cache up to date.
pub async fn sync_folder<H: Http>(
    c: &Client<H>,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
) -> Result<SyncReport> {
    sync_folder_as(c, st, store, account, folder, opts, store.removals(account), &mut || {}).await
}

/// A change to `account`'s cache, unless the account was removed since [`Store::removals`] said
/// `seen` ([`Store::while_kept`]): an error then, which ends the sync.
pub(crate) fn if_kept<T>(store: &Store, account: &str, seen: u64, write: impl FnOnce() -> mailcraft_store::Result<T>) -> Result<T> {
    Ok(store.while_kept(account, seen, write).ok_or_else(|| Error::Closed("the account was removed".into()))??)
}

/// [`sync_folder`] for a worker that started when its account had been removed `seen` times: a
/// removal since, while the sync talks to the server, has it write nothing of the account again.
/// `midway` puts the changes waiting here on what's saved before the sync ends, and is told when
/// it's worth showing: the folder's list changed, and every [`SyncOptions::shown_every`] sources
/// downloaded ahead.
#[allow(clippy::too_many_arguments)]
pub async fn sync_folder_as<H: Http>(
    c: &Client<H>,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
    midway: &mut dyn Midway,
) -> Result<SyncReport> {
    let mailbox = st.mailbox(folder)?.to_string();
    let (newest, counts) = c.newest(&mailbox, opts.window).await?;
    let mut fs = store.load_folder(account, folder)?;
    let mut report = SyncReport::default();
    if fs.validity != VALIDITY && (fs.validity != 0 || !fs.messages.is_empty()) {
        if_kept(store, account, seen, || store.clear_folder(account, folder))?;
        fs = FolderState::default();
        report.reset = true;
    }
    fs.validity = VALIDITY;
    let mut wanted: HashMap<u32, Flags> = newest.iter().map(|(id, f)| (st.number(id), f.clone())).collect();
    // Found by a search of the server past the window: kept while still in the mailbox.
    let extra = st.found_outside(folder, &fs.messages, &wanted);
    for (id, f) in c.still_in(&mailbox, &extra).await? {
        wanted.insert(st.number(&id), f);
    }
    st.keep_found(folder, |n| wanted.contains_key(&n));
    // Gone (or out of the window), and flag changes.
    let (kept, gone): (Vec<SharedSummary>, Vec<SharedSummary>) =
        std::mem::take(&mut fs.messages).into_iter().partition(|m| wanted.contains_key(&m.key.uid));
    if_kept(store, account, seen, || {
        gone.iter().for_each(|m| store.remove_body(&m.key));
        Ok(())
    })?;
    report.removed = gone.len();
    fs.messages = kept;
    for m in &mut fs.messages {
        if let Some(f) = wanted.get(&m.key.uid)
            && m.flags != *f
        {
            SharedSummary::make_mut(m).flags = f.clone();
            report.changed += 1;
        }
    }
    // New. (The numbers kept, in a set: looked up in the list, each of the window's messages
    // was a pass over the folder.)
    let mut kept: HashSet<u32> = fs.messages.iter().map(|m| m.key.uid).collect();
    let missing: Vec<String> = newest.iter().filter(|(id, _)| st.ids.get(id).is_some_and(|n| !kept.contains(n))).map(|(id, _)| id.clone()).collect();
    for e in c.headers(&missing).await? {
        let Some(id) = e.get("id").and_then(Value::as_str) else { continue };
        let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity: VALIDITY, uid: st.number(id) };
        if !kept.insert(key.uid) {
            continue;
        }
        fs.messages.push(email_summary(&e, key).into());
        report.new += 1;
    }
    sort_newest_first(&mut fs.messages);
    fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
    midway.waiting(&mut fs);
    if_kept(store, account, seen, || st.save_list(store, account, folder, &fs))?;
    midway.saved();
    if report.new + report.changed + report.removed > 0 || report.reset {
        midway.shown();
    }
    let (total, unread) = counts.unwrap_or((u32::try_from(fs.messages.len()).unwrap_or(u32::MAX), fs.unread()));
    let mut so_far =
        SyncProgress { total: crate::to_list(total, opts), ..crate::progress_of(store, &fs, opts, |m| m.size <= opts.prefetch_max_bytes) };
    midway.progress(so_far);
    (report.fetched, report.more_ahead) = prefetch(c, st, store, (account, seen), folder, &mut fs, opts, (midway, &mut so_far)).await?;
    report.total = total;
    report.unread = unread;
    Ok(report)
}

/// The newest messages' sources brought into the cache, unless `account` was removed since it
/// had been removed `seen` times ([`if_kept`]).
async fn prefetch<H: Http>(
    c: &Client<H>,
    st: &State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    fs: &mut FolderState,
    opts: &SyncOptions,
    (midway, so_far): (&mut dyn Midway, &mut SyncProgress),
) -> Result<(usize, bool)> {
    let wanted: Vec<(u32, String)> = fs
        .messages
        .iter()
        .take(opts.prefetch)
        .filter(|m| m.size <= opts.prefetch_max_bytes && !store.has_body(&m.key))
        .take(opts.ahead_per_sync)
        .filter_map(|m| Some((m.key.uid, st.id(m.key.uid)?.to_string())))
        .collect();
    let full = wanted.len() >= opts.ahead_per_sync;
    if wanted.is_empty() {
        return Ok((0, false));
    }
    let blobs = c.blobs(&wanted.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>()).await?;
    // Each message's place by its number (the first under it, as a search of the list found).
    let places = |fs: &FolderState| -> HashMap<u32, usize> { fs.messages.iter().enumerate().rev().map(|(i, m)| (m.key.uid, i)).collect() };
    let mut at = places(fs);
    let mut fetched = 0;
    // The bytes downloaded, and whether the batch stopped at the sync's cap with more to come.
    let (mut bytes, mut cut) = (0u64, false);
    for (n, id) in &wanted {
        if bytes >= opts.ahead_bytes_per_sync || !midway.going_on() {
            cut = true;
            break;
        }
        let Some(blob) = blobs.get(id) else { continue };
        let raw = c.download(blob).await?;
        bytes = bytes.saturating_add(u64::try_from(raw.len()).unwrap_or(u64::MAX));
        let Some(m) = at.get(n).and_then(|&i| fs.messages.get_mut(i)).map(SharedSummary::make_mut) else { continue };
        if_kept(store, account, seen, || store.write_body(&m.key, &raw))?;
        fill_from_source(m, &raw);
        fetched += 1;
        so_far.downloaded = so_far.downloaded.saturating_add(1);
        if fetched % opts.shown_every() == 0 {
            midway.waiting(fs);
            // Places again: a message moved here meanwhile is out of the list.
            at = places(fs);
            if_kept(store, account, seen, || st.save_same(store, account, folder, fs))?;
            midway.saved();
            midway.shown();
            crate::progress_again(store, fs, opts, |m| m.size <= opts.prefetch_max_bytes, so_far);
            midway.progress(*so_far);
        }
    }
    midway.waiting(fs);
    if_kept(store, account, seen, || st.save_same(store, account, folder, fs))?;
    midway.saved();
    Ok((fetched, (full || cut) && fetched > 0))
}
