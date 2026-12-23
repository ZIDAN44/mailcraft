//! News feeds (RSS, Atom and JSON Feed, issue #543): followed, listed, chosen from a site's,
//! signed in to, renamed, read again and removed; their list as a file; and an item's page and
//! files. (Their groups are folders: `folder.create`, `folder.move` and the rest.)

use super::*;

/// Working offline, nothing is read from the web.
fn can_read(s: &Session) -> Option<&'static str> {
    if s.prefs.work_offline { Some("working offline") } else { None }
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("feed.add", "Add feed", "Folder pane › RSS feeds", |s, v| {
            let added = s.add_feed(p::req_str(v, "url")?, p::str(v, "name"), p::str(v, "group"))?;
            let text = |k: &str| added.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            if p::bool(v, "open") == Some(true) {
                s.open_view(View::Folder { account: text("account"), folder: text("folder") });
            }
            Ok(added)
        })
        .params(r#"{"url": string (a feed's address, or a web page's: the feed it links to is followed, or feed.list gives those "found" there, for feed.choose), "group"?: string (the path of the group it goes in, made with folder.create in the feeds' account), "name"?: string (its folder's; else the feed's own title), "open"?: bool (show its folder)}"#)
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
                    "waits": f.waits,
                    "found": f.found,
                    "signedIn": !f.user.is_empty(),
                })
            });
            Ok(Value::Array(all.collect()))
        })
        .agents_free(READS),
        CommandSpec::new("feed.choose", "Choose a feed", "Folder pane › a feed's menu", |s, v| {
            s.choose_feed(p::req_str(v, "feed")?, p::req_str(v, "url")?)
        })
        .params(r#"{"feed": string (one that waits for a choice), "url": string (one of those found on its page)}"#)
        .when(can_read)
        .asks(),
        CommandSpec::new("feed.signIn", "Sign in to a feed", "Folder pane › a feed's menu", |s, v| {
            s.sign_in_feed(p::req_str(v, "feed")?, p::req_str(v, "user")?, p::req_str(v, "password")?, p::bool(v, "remember"))
        })
        .params(r#"{"feed": string (its id, address or folder), "user": string, "password": string (sent to the feed's own server alone), "remember"?: bool (a portable copy's, as account.setPassword's)}"#)
        .when(can_read)
        .asks(),
        CommandSpec::new("feed.import", "Import feeds", "File › Open", |s, v| {
            let bytes = super::read_capped(p::req_str(v, "path")?, mailcraft_mime::feed::MAX_OPML as u64)?;
            s.import_feeds(&bytes)
        })
        .params(r#"{"path": string (an OPML file, as other feed readers export)}"#)
        .when(can_read)
        .asks(),
        CommandSpec::new("feed.export", "Export feeds", "File › Open", |s, v| {
            let path = p::req_str(v, "path")?;
            let (list, n) = s.feeds_file()?;
            std::fs::write(path, list).map_err(|e| CmdError::Failed(format!("{path}: {e}")))?;
            Ok(json!({"feeds": n, "path": path}))
        })
        .params(r#"{"path": string (written as OPML, with the groups)}"#)
        .asks(),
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
        CommandSpec::new("feed.saveFile", "Download file", "Reading pane", |s, v| {
            let path = p::req_str(v, "path")?.to_string();
            let open = p::bool(v, "open").unwrap_or(false);
            if open {
                crate::cmd::compose::refuse_runnable(&path)?;
            }
            let index = p::u64(v, "index").and_then(|i| usize::try_from(i).ok()).ok_or_else(|| CmdError::Params("`index` is required".into()))?;
            let key = s.reading.as_ref().map(|r| r.key.clone()).ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
            s.save_feed_file(&key, index, &path, open)
        })
        .on_open_message()
        .params(r#"{"index": number (of the files the item open comes with), "path": string, "open"?: bool (once it's downloaded)}"#)
        .when(|s| can_read(s).or_else(|| has_reading(s)))
        .asks(),
        CommandSpec::new("feed.stopFile", "Stop download", "Reading pane", |s, v| {
            s.stop_feed_file(p::u64(v, "download").ok_or_else(|| CmdError::Params("`download` is required".into()))?)
        })
        .params(r#"{"download": number}"#),
    ]
}
