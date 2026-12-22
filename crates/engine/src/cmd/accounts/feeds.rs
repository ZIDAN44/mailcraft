//! News feeds (RSS and Atom, issue #543): followed, listed, renamed, read again and removed,
//! and the page an item is of.

use super::*;

/// Working offline, nothing is read from the web.
fn can_read(s: &Session) -> Option<&'static str> {
    if s.prefs.work_offline { Some("working offline") } else { None }
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("feed.add", "Add feed", "Folder pane › RSS feeds", |s, v| {
            let added = s.add_feed(p::req_str(v, "url")?, p::str(v, "name"))?;
            let text = |k: &str| added.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            if p::bool(v, "open") == Some(true) {
                s.open_view(View::Folder { account: text("account"), folder: text("folder") });
            }
            Ok(added)
        })
        .params(r#"{"url": string (an RSS or Atom feed's address), "name"?: string (its folder's; else the feed's own title), "open"?: bool (show its folder)}"#)
            .when(can_read)
            // An address of the caller's is read from this computer, now and every hour.
            .asks(),
        CommandSpec::new("feed.list", "News feeds", "Folder pane › RSS feeds", |s, _| {
            let Some(account) = s.feeds_account().filter(|a| s.reaches(a)).map(str::to_string) else { return Ok(json!([])) };
            let all = s.feeds().iter().map(|f| {
                let folder = s.folder(&account, &f.folder);
                json!({
                    "feed": f.id,
                    "url": f.url,
                    "site": f.site,
                    "account": account,
                    "folder": f.folder,
                    "name": folder.map(|x| x.display_name()).unwrap_or_default(),
                    "unread": folder.map_or(0, |x| x.unread),
                    "items": folder.map_or(0, |x| x.total),
                    "read": f.fetched,
                    "reading": s.feed_reading(&f.id),
                    "error": f.error,
                })
            });
            Ok(Value::Array(all.collect()))
        })
        .agents_free(READS),
        CommandSpec::new("feed.rename", "Rename feed", "Folder pane › a feed's menu", |s, v| {
            s.rename_feed(p::req_str(v, "feed")?, p::req_str(v, "name")?)
        })
        .params(r#"{"feed": string (its id, address or folder), "name": string}"#),
        CommandSpec::new("feed.refresh", "Refresh feeds", "Folder pane › a feed's menu", |s, v| {
            let n = s.refresh_feeds(p::str(v, "feed"))?;
            Ok(json!({"refreshing": n}))
        })
        .params(r#"{"feed"?: string (its id, address or folder; else all)}"#)
        .when(can_read),
        CommandSpec::new("feed.remove", "Remove feed", "Folder pane › a feed's menu", |s, v| {
            if p::bool(v, "all") != Some(true) {
                return s.remove_feed(p::req_str(v, "feed")?);
            }
            let account = s.feeds_account().filter(|a| s.reaches(a)).ok_or_else(|| CmdError::Failed("you follow no feed".into()))?.to_string();
            s.remove_account(&account)
        })
        .params(r#"{"feed": string (its id, address or folder)} or {"all": true} (its items go with it)"#)
            // With no Undo, and its address may be known nowhere else.
            .asks(),
        CommandSpec::new("feed.openPage", "Open web page", "Reading pane", |s, _| {
            let page = s.reading.as_ref().and_then(|r| s.feed_page(&r.key)).ok_or_else(|| CmdError::Failed("this item gives no web page".into()))?;
            if s.open_pages.len() < 8 {
                s.open_pages.push(page.clone());
            }
            Ok(json!({"opened": page}))
        })
        .on_open_message()
        .params(r#"{"key"?: string (the item open)}"#)
        .when(has_reading)
        // A page of the feed's choosing opens in the browser.
        .asks(),
    ]
}
