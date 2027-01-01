//! Commands: Send / Receive, moving around, folders, search, Quick Steps and Search Folders.

use super::compose::{export_pdf, save_message};
use super::*;
use crate::session::Toward;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        // Send / Receive
        CommandSpec::new("mail.sync", "Send / Receive all folders", "Send / Receive", |s, v| {
            let accounts = s.sync_all(p::str(v, "account"));
            // Its progress shown, as Outlook shows it, unless the user said not to.
            s.send_receive.show_asked = s.prefs.open_send_receive && s.send_receive.open().next().is_some();
            Ok(json!({"accounts": accounts}))
        })
        .key("F9")
            .params(r#"{"account"?: string (that account's only, also one that looks only when asked; else all but those)}"#)
            .when(can_connect),
        CommandSpec::new("folder.sync", "Update folder", "Send / Receive", sync_folder).key("Shift+F9").when(can_connect),
        CommandSpec::new("mail.cancelSync", "Cancel all", "Send / Receive", |s, v| s.cancel_transfers(p::str(v, "account")))
            .params(r#"{"account"?: string (that account's Send / Receive only, Cancel Task; else every account's)}"#),
        toggle!("mail.openSyncProgress", "Open progress on Send / Receive", "Send / Receive", open_send_receive),
        CommandSpec::new("edit.undo", "Undo", "Quick access", |s, _| s.undo_last())
            .key("Mod+Z")
            .when(|s| if s.undo.is_empty() { Some("nothing to undo") } else { None }),
        CommandSpec::new("mail.workOffline", "Work offline", "Send / Receive", |s, v| {
            let on = p::bool(v, "on").unwrap_or(!s.prefs.work_offline);
            s.set_work_offline(on);
            Ok(json!({"on": on}))
        })
        .params(r#"{"on"?: bool}"#),
        // Navigation
        CommandSpec::new("folder.open", "Open folder", "Folder pane", open_folder).agents_free(MOVES).leaves_body().params(r#"{"account": string, "folder": string}"#),
        CommandSpec::new("folder.unified", "All inboxes", "Folder pane › Favorites", unified).agents_free(MOVES).leaves_body().params(r#"{"role"?: "inbox"|"sent"|"drafts"|…}"#),
        CommandSpec::new("folder.outbox", "Outbox", "Folder pane", |s, _| {
            s.refresh_outbox();
            s.open_view(View::Outbox);
            Ok(json!({"messages": s.list.len()}))
        }).agents_free(MOVES),
        CommandSpec::new("outbox.send", "Send now", "Outbox", |s, v| match parse_key(v) {
            Some(k) => s.send_outbox_now(&k),
            None => s.send_outbox(),
        })
        .params(r#"{"key"?: string (one message, even one held back to be sent later; else all that are due)}"#)
        .when(|s| if s.outbox.is_empty() { Some("the Outbox is empty") } else { None })
        .asks(),
        // Undo Send (issue #135): a message sent, still waiting, back into the form.
        CommandSpec::new("outbox.undoSend", "Undo send", "Outbox", |s, v| s.undo_send(p::u64(v, "id")))
            .params(r#"{"id"?: number (a message held to be undone; else the newest)}"#)
            // One of an account kept from agents is refused before an agent's is asked about.
            .checks(|s, v| s.undo_send_reaches(p::u64(v, "id")))
            // A send the user began, stopped by an AI agent (found in the twenty-first review).
            .asks(),
        CommandSpec::new("options.undoSend", "Wait before sending, to undo Send", "File › Options › Mail", |s, v| {
            if let Some(n) = v.get("seconds") {
                let n = n.as_u64().filter(|n| *n <= u64::from(crate::session::UNDO_SEND_MAX));
                let n = n.ok_or_else(|| CmdError::Params(format!("`seconds`: 0 to {}", crate::session::UNDO_SEND_MAX)))?;
                s.prefs.undo_send_secs = u32::try_from(n).unwrap_or(0);
            }
            Ok(json!({"seconds": s.prefs.undo_send_secs}))
        }).setting("undo_send_secs")
        .params(r#"{"seconds"?: 0-60 (0: sent at once)}"#),
        // Issue #327: a message being written saved in Drafts every so often while it changes.
        CommandSpec::new("options.saveDrafts", "Save drafts as you write", "File › Options › Mail", |s, v| {
            if let Some(n) = v.get("minutes") {
                let n = n.as_u64().filter(|n| *n <= u64::from(crate::session::SAVE_DRAFTS_MAX));
                let n = n.ok_or_else(|| CmdError::Params(format!("`minutes`: 0 to {}", crate::session::SAVE_DRAFTS_MAX)))?;
                s.prefs.save_drafts_minutes = u32::try_from(n).unwrap_or(0);
            }
            Ok(json!({"minutes": s.prefs.save_drafts_minutes}))
        }).setting("save_drafts_minutes")
        .params(r#"{"minutes"?: 0-99 (a message being written is saved this often while it changes; 0: never)}"#)
        // Turned off by an AI agent, what the user writes is no longer kept (found in review).
        .asks(),
        CommandSpec::new("options.startIn", "Start in", "File › Options › Mail", start_in).setting("start_in").params(
            r#"{"open"?: "firstInbox"|"allInboxes"|"last"|"folder" (what opens at the start), "account"?: string, "folder"?: string (the folder, for "folder")}"#,
        ),
        CommandSpec::new("outbox.edit", "Edit queued message", "Outbox", |s, v| {
            let k = parse_key(v).or_else(|| s.reading.as_ref().map(|r| r.key.clone())).ok_or_else(|| CmdError::Params("`key` is required".into()))?;
            s.edit_outbox(&k)
        })
        .params(r#"{"key"?: string}"#)
        // Taken out of the Outbox, it isn't sent (found in the twenty-first review).
        .asks(),
        // Folder › Actions
        CommandSpec::new("folder.create", "New folder", "Folder › New", |s, v| {
            let account = shown_param(s, v)?;
            s.create_folder(&account, p::str(v, "parent").filter(|x| !x.is_empty()), p::req_str(v, "name")?)
        }).on_shown_account()
        .params(r#"{"name": string, "parent"?: string, "account"?: string}"#)
        .when(has_account),
        CommandSpec::new("folder.rename", "Rename folder", "Folder › Actions", |s, v| {
            let account = shown_param(s, v)?;
            s.rename_folder(&account, p::req_str(v, "folder")?, p::req_str(v, "name")?)
        }).on_shown_account()
        .params(r#"{"folder": string, "name": string, "account"?: string}"#)
        .when(has_account),
        CommandSpec::new("folder.move", "Move folder", "Folder › Actions", |s, v| {
            let account = shown_param(s, v)?;
            s.move_folder(&account, p::req_str(v, "folder")?, p::str(v, "parent").filter(|x| !x.is_empty()))
        }).on_shown_account()
        .params(r#"{"folder": string, "parent"?: string (empty or absent: top level), "account"?: string}"#)
        .when(has_account),
        CommandSpec::new("folder.copyTo", "Copy folder to another account", "Folder pane › folder menu", |s, v| {
            let some = |k| p::str(v, k).filter(|x| !x.is_empty());
            s.copy_folder(p::req_str(v, "account")?, some("folder"), p::req_str(v, "to")?, some("parent"))
        })
        .params(r#"{"account": string (one whose mail is on this computer alone), "folder"?: string (with the folders in it; absent: all of the account's, in a folder named after it), "to": string (the account it goes to), "parent"?: string (a folder there; absent: top level)} (a copy, a few messages at a time; what's there already isn't copied twice, so again goes on where it stopped)"#)
        .asks()
        .when(has_account),
        CommandSpec::new("folder.stopCopy", "Stop copying a folder", "Activity", |s, _| s.stop_copying_folder())
            .params("{}"),
        CommandSpec::new("folder.order", "Put folder in place", "Folder pane (dragged)", |s, v| {
            let account = shown_param(s, v)?;
            let folder = p::req_str(v, "folder")?.to_string();
            match (p::str(v, "before"), p::str(v, "after")) {
                (Some(t), _) => s.order_folder(&account, &folder, t, false),
                (None, Some(t)) => s.order_folder(&account, &folder, t, true),
                (None, None) => Err(CmdError::Params("`before` or `after` (a folder) is required".into())),
            }
        }).on_shown_account()
        .params(r#"{"folder": string, "before"?: string, "after"?: string (a folder: it goes beside it, moved into its folder first when it's in another), "account"?: string} (the folder pane's order, the user's own from then on)"#)
        .when(has_account),
        CommandSpec::new("folder.moveUp", "Move up", "Folder pane › folder menu", |s, v| {
            let account = shown_param(s, v)?;
            s.reorder_folder(&account, p::req_str(v, "folder")?, -1)
        }).on_shown_account()
        .params(r#"{"folder": string, "account"?: string}"#)
        .when(has_account),
        CommandSpec::new("folder.moveDown", "Move down", "Folder pane › folder menu", |s, v| {
            let account = shown_param(s, v)?;
            s.reorder_folder(&account, p::req_str(v, "folder")?, 1)
        }).on_shown_account()
        .params(r#"{"folder": string, "account"?: string}"#)
        .when(has_account),
        CommandSpec::new("folder.sortAZ", "Sort folders A to Z", "Folder pane › account menu", |s, v| {
            let account = shown_param(s, v)?;
            s.folders_a_to_z(&account)
        }).on_shown_account()
        .params(r#"{"account"?: string} (its folders back in A to Z order)"#)
        .when(has_account),
        CommandSpec::new("folder.delete", "Delete folder", "Folder › Actions", |s, v| {
            let account = shown_param(s, v)?;
            s.delete_folder(&account, p::req_str(v, "folder")?, p::bool(v, "permanent").unwrap_or(false))
        }).on_shown_account()
        .params(r#"{"folder": string, "permanent"?: bool, "account"?: string}"#)
        .when(has_account)
        .asks(),
        CommandSpec::new("folder.favorite", "Show in Favorites", "Folder › Favorites", |s, v| {
            let account = shown_param(s, v)?;
            s.set_favorite(&account, p::req_str(v, "folder")?, p::bool(v, "on"))
        }).on_shown_account()
        .params(r#"{"folder": string, "on"?: bool, "account"?: string}"#)
        .when(has_account),
        // A shared mailbox's mail left unread when looked at (issue #203). Not an organisation's
        // setting: it names the person's own folders, as Favorites do.
        CommandSpec::new("folder.markReadWhenShown", "Mark as read in the reading pane", "Folder menu", |s, v| {
            let account = shown_param(s, v)?;
            s.set_marks_read_when_shown(&account, p::req_str(v, "folder")?, p::bool(v, "on"))
        }).on_shown_account()
        .params(r#"{"folder": string, "on"?: bool (none: switch; off: its mail and its subfolders' stays unread when shown in the reading pane), "account"?: string}"#)
        .when(has_account),
        // Issue #527: as Outlook's folder properties have it.
        CommandSpec::new("folder.count", "What the folder pane counts", "Folder menu › Properties", |s, v| {
            let account = shown_param(s, v)?;
            let all = match p::req_str(v, "counts")? {
                "all" => true,
                "unread" => false,
                other => return Err(CmdError::Params(format!("`counts` is \"all\" or \"unread\", not `{other}`"))),
            };
            s.set_counts_all(&account, p::req_str(v, "folder")?, all)
        }).on_shown_account()
        .params(r#"{"folder": string, "counts": "all"|"unread" (all its messages, or those unread), "account"?: string}"#)
        .when(has_account),
        CommandSpec::new("list.open", "Open message", "Message list", open_message).leaves_body().params(r#"{"key": "account:validity:uid:folder"}"#),
        // A new-mail notification clicked (issue #273): the message where it is.
        CommandSpec::new("message.reveal", "Show the message in its folder", "A notification", |s, v| {
            let k = parse_key(v).ok_or_else(|| CmdError::Params("`key` is required (account:validity:uid:folder)".into()))?;
            s.reveal_message(&k)
        })
        .leaves_body()
        .params(r#"{"key": "account:validity:uid:folder"} (its folder opened, the Focused or Other tab that has it, a filter hiding it lifted)"#),
        CommandSpec::new("list.select", "Select", "Message list", select).leaves_body().params(r#"{"key": string, "add"?: bool}"#),
        CommandSpec::new("list.selectAll", "Select all", "Message list", select_all).leaves_body().key("Mod+A"),
        // Issue #358: the checkboxes' header, every message ticked, ticks them all out.
        CommandSpec::new("list.selectNone", "Select none", "Message list", |s, _| {
            s.select_no_message();
            Ok(json!({"selected": s.selection.len()}))
        }).agents_free(MOVES)
        .leaves_body(),
        // Issue #189: a heading folded away, or its mail shown again, as Outlook's groups.
        CommandSpec::new("list.foldGroup", "Collapse this group", "Message list (a heading)", |s, v| s.fold_group(p::req_str(v, "heading")?, p::bool(v, "folded"))).agents_free(MOVES)
            .params(r#"{"heading": string (as the list shows it: "Today", a sender's name…), "folded"?: bool (default: the other way)}"#),
        CommandSpec::new("list.collapseAll", "Collapse all groups", "Message list (a heading)", |s, _| s.fold_all(true)).agents_free(MOVES),
        CommandSpec::new("list.expandAll", "Expand all groups", "Message list (a heading)", |s, _| s.fold_all(false)).agents_free(MOVES),
        // The heading the focus is on or under, as Outlook's Left and Right (the other way round
        // in a right-to-left window, which swaps the keys).
        CommandSpec::new("list.foldFocused", "Collapse this group", "Message list", |s, _| s.fold_focused(true)).agents_free(MOVES).leaves_body().key("Left"),
        CommandSpec::new("list.showFocused", "Expand this group", "Message list", |s, _| s.fold_focused(false)).agents_free(MOVES).leaves_body().key("Right"),
        CommandSpec::new("list.selectRange", "Select to here", "Message list (Shift+click)", |s, v| {
            let k = key_param(s, v)?;
            s.select_range(&k, p::bool(v, "add").unwrap_or(false))
        }).leaves_body()
        .params(r#"{"key": string (from the anchor to it), "add"?: bool (keep the rest selected: Ctrl+Shift+click)}"#),
        // `by`: a key held down repeats faster than a frame; the window sends the presses queued
        // in one as a single step, so only the message landed on is read (and marked read).
        CommandSpec::new("list.next", "Next message", "Message list", |s, v| s.move_focus(Toward::Steps(by(v)))).leaves_body().key("Down / J").params(BY),
        CommandSpec::new("list.prev", "Previous message", "Message list", |s, v| s.move_focus(Toward::Steps(-by(v)))).leaves_body().key("Up / K").params(BY),
        // For keys of the user's own (issue #414).
        CommandSpec::new("list.nextUnread", "Next unread message", "Message list", |s, v| s.step_unread(false, p::bool(v, "folders").unwrap_or(false)))
            .leaves_body()
            .params(UNREAD),
        CommandSpec::new("list.prevUnread", "Previous unread message", "Message list", |s, v| s.step_unread(true, p::bool(v, "folders").unwrap_or(false)))
            .leaves_body()
            .params(UNREAD),
        CommandSpec::new("folderPane.next", "Next folder", "Folder pane", |s, _| s.step_folder(false)).agents_free(MOVES).leaves_body(),
        CommandSpec::new("folderPane.prev", "Previous folder", "Folder pane", |s, _| s.step_folder(true)).agents_free(MOVES).leaves_body(),
        CommandSpec::new("folderPane.toggle", "Collapse or expand the folder open", "Folder pane", |s, _| match s.fold_of_open_folder() {
            Some(key) => s.run("view.collapse", &json!({ "key": key })),
            None => Ok(json!({"key": null})),
        }).agents_free(MOVES),
        CommandSpec::new("reading.scrollDown", "Scroll the message down", "Reading pane", |s, v| s.scroll_reading(true, v)).agents_free(MOVES).leaves_body().params(SCROLL),
        CommandSpec::new("reading.scrollUp", "Scroll the message up", "Reading pane", |s, v| s.scroll_reading(false, v)).agents_free(MOVES).leaves_body().params(SCROLL),
        // The window shows them in a list, with the user's own.
        CommandSpec::new("help.keys", "Keyboard shortcuts", "File › Options › General", |_, _| {
            let reg = registry();
            let keys = reg.all().iter().filter(|c| !c.shortcut.is_empty());
            Ok(json!({"keys": keys.map(|c| json!({"keys": c.shortcut, "command": c.id, "label": c.label})).collect::<Vec<_>>()}))
        }).agents_free(READS)
        .leaves_body(),
        CommandSpec::new("list.first", "First message", "Message list", |s, _| s.move_focus(Toward::First)).leaves_body().key("Home"),
        CommandSpec::new("list.last", "Last message", "Message list", |s, _| s.move_focus(Toward::Last)).leaves_body().key("End"),
        CommandSpec::new("list.pageDown", "A page down", "Message list", |s, v| s.move_focus(Toward::By(page(v)))).leaves_body().key("PageDown").params(PAGE),
        CommandSpec::new("list.pageUp", "A page up", "Message list", |s, v| s.move_focus(Toward::By(-page(v)))).leaves_body().key("PageUp").params(PAGE),
        // Shift with them: selected from the anchor to where the focus goes (issue #26).
        CommandSpec::new("list.extendNext", "Select the next message too", "Message list", |s, v| s.extend_selection(Toward::Steps(by(v)))).leaves_body()
            .key("Shift+Down")
            .params(BY),
        CommandSpec::new("list.extendPrev", "Select the previous message too", "Message list", |s, v| s.extend_selection(Toward::Steps(-by(v)))).leaves_body()
            .key("Shift+Up")
            .params(BY),
        CommandSpec::new("list.extendFirst", "Select to the first message", "Message list", |s, _| s.extend_selection(Toward::First)).leaves_body().key("Shift+Home"),
        CommandSpec::new("list.extendLast", "Select to the last message", "Message list", |s, _| s.extend_selection(Toward::Last)).leaves_body().key("Shift+End"),
        CommandSpec::new("list.extendPageDown", "Select a page down", "Message list", |s, v| s.extend_selection(Toward::By(page(v)))).leaves_body()
            .key("Shift+PageDown")
            .params(PAGE),
        CommandSpec::new("list.extendPageUp", "Select a page up", "Message list", |s, v| s.extend_selection(Toward::By(-page(v)))).leaves_body()
            .key("Shift+PageUp")
            .params(PAGE),
        CommandSpec::new("list.filter", "Filter", "Message list", filter).agents_free(MOVES).leaves_body()
            .params(r#"{"value": "all"|"unread"|"flagged"|"attachments"|"categorized"|"important"|"toMe"}"#),
        CommandSpec::new("list.messages", "List messages", "Message list", list_messages).agents_free(READS).leaves_body().params(r#"{"limit"?: number}"#),
        CommandSpec::new("message.read", "Read message", "Reading pane", read_message).agents_free_when(|_, v| v.get("key").is_none(), "reads the message already open; naming another opens it, which marks it read and may load its web pictures").params(r#"{"key"?: string}"#),
        CommandSpec::new("message.popOut", "Open in new window", "Message list › Open", |s, v| {
            let k = match parse_key(v) {
                // One of the user's own replies the open conversation shows from Sent Items (#148).
                Some(k) if s.reading.as_ref().is_some_and(|r| r.aside.iter().any(|m| m.key == k)) => k,
                // One "Everything with them…" lists from another folder than the one shown (#547).
                Some(k) if s.kept_in_folder(&k)? => k,
                Some(_) => key_param(s, v)?,
                None => s
                    .message_in_focus()
                    .or_else(|| s.reading.as_ref().map(|r| r.key.clone()))
                    .ok_or_else(|| CmdError::Disabled("select a message first".into()))?,
            };
            s.pop_out(&k)
        })
        .on_message_in_focus()
        .params(r#"{"key"?: string (else the message with the focus)}"#),
        // Enter in the list opens what's selected, as a double-click does (issue #92): a draft to
        // go on writing, other mail in a window of its own.
        CommandSpec::new("list.openItem", "Open", "Message list › Open", |s, v| {
            let k = match v.get("key") {
                Some(_) => key_param(s, v)?,
                None => s.message_in_focus().ok_or_else(|| CmdError::Disabled("select a message first".into()))?,
            };
            let draft = s.view_role() == Some(FolderRole::Drafts) || s.summary(&k).is_some_and(|m| m.flags.draft);
            if draft { s.edit_draft(&k) } else { s.pop_out(&k) }
        })
        .on_message_in_focus()
        .params(r#"{"key"?: string (else the message with the focus)}"#)
        .key("Enter"),
        // Issue #461: answered from its window, the answer is written in a window of its own.
        CommandSpec::new("message.reply", "Reply", "Message window", |s, v| reply_in_window(s, v, ReplyMode::Reply)).agents_begin(Begins::Answer)
            .params(r#"{"key": string (the window's message)}"#),
        CommandSpec::new("message.replyAll", "Reply all", "Message window", |s, v| reply_in_window(s, v, ReplyMode::ReplyAll)).agents_begin(Begins::Answer)
            .params(r#"{"key": string (the window's message)}"#),
        CommandSpec::new("message.forward", "Forward", "Message window", |s, v| reply_in_window(s, v, ReplyMode::Forward)).agents_begin(Begins::Answer)
            .params(r#"{"key": string (the window's message)}"#),
        CommandSpec::new("message.closeWindow", "Close the message window", "Message window", |s, v| {
            let k = parse_key(v).ok_or_else(|| CmdError::Params("`key` is required".into()))?;
            s.close_window(&k);
            Ok(json!({"windows": s.windows.len()}))
        }).agents_free(MOVES)
        .params(r#"{"key": string}"#),
        // Issue #391: a message window goes on to the next message in the list, or back, as
        // Outlook's arrows do.
        CommandSpec::new("message.windowNext", "Next message", "Message window", |s, v| step_window(s, v, 1))
            .key("Ctrl+.")
            .params(r#"{"key": string (the window's message)}"#),
        CommandSpec::new("message.windowPrevious", "Previous message", "Message window", |s, v| step_window(s, v, -1))
            .key("Ctrl+,")
            .params(r#"{"key": string (the window's message)}"#),
        CommandSpec::new("message.source", "View message source", "View › Message (and a message's right-click menu)", message_source).agents_free("shows a message's source, read from this computer or its own server: not marked read, and none of its pictures load")
            .params(r#"{"key"?: string (default: the message read, else the one with the focus), "headers"?: bool (the text: its header only)}"#),
        CommandSpec::new("message.closeSource", "Close the message source", "Message source window", |s, v| {
            let k = parse_key(v).ok_or_else(|| CmdError::Params("`key` is required".into()))?;
            s.close_source(&k);
            Ok(json!({"sources": s.sources.len()}))
        }).agents_free(MOVES)
        .params(r#"{"key": string}"#),
        CommandSpec::new("message.saveAs", "Save as", "File › Save as", |s, v| {
            save_message(s, v)
        })
        .on_open_message()
        .params(r#"{"path": string, "key"?: string (the message open)}"#)
        .when(has_reading)
        .asks(),
        CommandSpec::new("message.exportPdf", "Save as PDF", "File › Save as", |s, v| {
            export_pdf(s, v)
        })
        .on_open_message()
        .params(r#"{"path": string, "key"?: string (the message open)}"#)
        .when(has_reading)
        .asks(),
        CommandSpec::new("message.showPictures", "Show pictures", "Reading pane", |s, v| {
            s.show_pictures(p::bool(v, "always").unwrap_or(false))
        })
        .on_open_message()
            .params(r#"{"always"?: bool, "key"?: string (the message open)}"#)
            .when(has_reading)
            .asks(),
        CommandSpec::new("message.blockPictures", "Don't show pictures from this sender", "Reading pane", |s, _| {
            s.block_pictures()
        })
        .on_open_message()
        .params(r#"{"key"?: string (the message open)}"#)
        .when(has_reading),
        toggle!("view.html", "Show HTML formatted", "View › Messages", show_html),
        // Search
        CommandSpec::new("search.run", "Search", "Search box", search).agents_free_when(|_, v| p::bool(v, "remember") != Some(true), "searches the mail on this computer; not kept among the recent searches, where it would push out one of the user's").leaves_body().key("Mod+E").params(
            r#"{"query": string, "scope"?: "current"|"subfolders"|"mailbox"|"all" (kept for the next searches; default: the last one), "remember"?: bool (among the recent searches), "background"?: bool (found as the window steps it, `pending` until done; default: as searches run, settled for the CLI and scripts)}"#,
        ),
        CommandSpec::new("search.remember", "Remember a search", "Search box (left with a search in it)", |s, v| {
            s.remember_search(p::req_str(v, "query")?);
            Ok(json!({"recent": s.recent_searches().len()}))
        }).leaves_body()
        .params(r#"{"query": string}"#),
        CommandSpec::new("search.forgetRecent", "Clear recent searches", "Search box › recent searches", |s, _| {
            s.forget_recent_searches();
            Ok(json!({}))
        }).leaves_body()
        .when(|s| s.recent_searches().is_empty().then_some("no recent searches")),
        // Home › Quick Steps
        CommandSpec::new("quickStep.list", "Quick Steps", "Home › Quick Steps", |s, _| Ok(json!(s.prefs.quick_steps))).agents_free(READS),
        CommandSpec::new("quickStep.create", "New Quick Step", "Home › Quick Steps", |s, v| {
            let forward = quick_forward(v)?.flatten();
            let actions = match quick_actions(v)? {
                Some(a) => a,
                None if forward.is_some() => Vec::new(),
                None => return Err(CmdError::Params("`actions` is required".into())),
            };
            s.create_quick_step(p::req_str(v, "name")?, actions, forward)
        })
        .params(QUICK_STEP_PARAMS)
        // Mail forwarded to whoever it names: agents are asked each time.
        .asks(),
        CommandSpec::new("quickStep.edit", "Edit Quick Step", "Home › Quick Steps", |s, v| {
            let actions = quick_actions(v)?;
            s.edit_quick_step(p::req_str(v, "name")?, p::str(v, "newName"), actions, quick_forward(v)?)
        })
        .params(r#"{"name": string, "newName"?: string, "actions"?: […], "forward"?: {…} | null (as quickStep.create; null: none)}"#)
        // Mail forwarded to whoever it names: agents are asked each time. So is any change of one
        // that forwards, its name too, or of what one does: the user runs it as they made it, with
        // no Undo (found in the twenty-sixth review: asked about only with a `forward`).
        .asks(),
        CommandSpec::new("quickStep.delete", "Delete Quick Step", "Home › Quick Steps", |s, v| s.delete_quick_step(p::req_str(v, "name")?))
            .params(r#"{"name": string}"#)
            // What the user set up, gone with no Undo (found in the twenty-third review: unasked).
            .asks(),
        CommandSpec::new("quickStep.run", "Do a Quick Step", "Home › Quick Steps", |s, v| {
            let index = p::u64(v, "index").and_then(|i| usize::try_from(i).ok());
            s.run_quick_step(p::str(v, "name"), index)
        })
        .params(r#"{"name"?: string, "index"?: number (from 0)}"#)
        .on_selection(has_selection)
        // One that forwards sends mail, or moves or deletes it: agents are asked each time.
        .asks(),
        quick_step!(1),
        quick_step!(2),
        quick_step!(3),
        quick_step!(4),
        quick_step!(5),
        quick_step!(6),
        quick_step!(7),
        quick_step!(8),
        quick_step!(9),
        // Search Folders
        CommandSpec::new("searchFolder.list", "Search Folders", "Folder pane › Search Folders", |s, _| Ok(json!(s.prefs.search_folders))).agents_free(READS),
        CommandSpec::new("searchFolder.create", "New Search Folder", "Folder pane › Search Folders", |s, v| {
            s.create_search_folder(p::req_str(v, "name")?, p::req_str(v, "query")?)
        })
        .params(r#"{"name": string, "query": string (as typed in the search box: "is:unread", "from:ana,jun", "larger:1MB")}"#),
        CommandSpec::new("searchFolder.edit", "Customize Search Folder", "Folder pane › Search Folders", |s, v| {
            s.edit_search_folder(p::req_str(v, "name")?, p::str(v, "newName"), p::str(v, "query"))
        })
        .params(r#"{"name": string, "newName"?: string, "query"?: string}"#),
        CommandSpec::new("searchFolder.delete", "Delete Search Folder", "Folder pane › Search Folders", |s, v| {
            s.delete_search_folder(p::req_str(v, "name")?)
        })
        .params(r#"{"name": string (its messages stay where they are)}"#)
        // What the user set up, gone with no Undo (found in the twenty-third review: unasked).
        .asks(),
        CommandSpec::new("searchFolder.open", "Open Search Folder", "Folder pane › Search Folders", |s, v| {
            s.open_search_folder(p::req_str(v, "name")?)
        }).agents_free(MOVES).leaves_body()
        .params(r#"{"name": string}"#),
        CommandSpec::new("search.clear", "Clear search", "Search box", |s, _| Ok(json!({"results": s.run_search("", SearchScope::All)}))).agents_free(MOVES).leaves_body()
            .key("Escape"),
        CommandSpec::new("search.server", "Search the server", "Search › end of the results", |s, _| s.search_server())
            .when(|s| s.search.is_none().then_some("search for something first")),
        // Everything exchanged with one person (issue #178).
        CommandSpec::new("person.activity", "Everything with this person", "Message › a name above it › its card", person_activity).agents_free(READS)
            .params(r#"{"email": string, "query"?: string (narrows each part: the mail as a search does, the rest by words), "limit"?: number (of each part; default 20)}"#),
        CommandSpec::new("folder.more", "Show more from the server", "Folder › end of the list", |s, v| {
            let (account, folder) = match (p::str(v, "account"), p::str(v, "folder")) {
                (Some(a), Some(f)) => (a.to_string(), f.to_string()),
                _ => match &s.view {
                    crate::View::Folder { account, folder } => (account.clone(), folder.clone()),
                    _ => return Err(CmdError::Disabled("open a folder first".into())),
                },
            };
            let step = if s.prefs.keep_messages == 0 { 1000 } else { s.prefs.keep_messages };
            let more = p::u64(v, "more").map_or(step, |n| u32::try_from(n.clamp(1, 100_000)).unwrap_or(step));
            s.show_more(&account, &folder, more)
        }).setting("keep_messages")
        .params(r#"{"account"?: string, "folder"?: string (default: the folder on view), "more"?: number (default: as many as Options keeps)}"#),
    ]
}

pub(super) fn sync_folder(s: &mut Session, _: &Value) -> CmdResult {
    // In Calendar, People, Tasks or Notes, what they show is read again, as Outlook's Update
    // Folder does there (issue #142): the mail folder still chosen behind them was.
    if s.module != crate::Module::Mail {
        // An AI agent's reaches those it sees alone (found in the tenth review), as below.
        let accounts: Vec<String> =
            s.accounts.iter().filter(|a| a.config.has_server() && s.reaches(&a.config.id)).map(|a| a.config.id.clone()).collect();
        for account in &accounts {
            let job = mailcraft_model::Job::SyncDav { account: account.clone() };
            if !s.jobs.contains(&job) {
                s.push_job(job);
            }
        }
        return Ok(json!({"accounts": accounts.len()}));
    }
    let mut n = 0;
    let mut folders: Vec<(String, String)> = match &s.view {
        View::Folder { account, folder } => vec![(account.clone(), folder.clone())],
        View::Unified { role } => s.accounts.iter().filter_map(|a| a.folder(*role).map(|f| (a.config.id.clone(), f.path.clone()))).collect(),
        View::Empty | View::Outbox => Vec::new(),
    };
    folders.retain(|(a, _)| s.reaches(a));
    for (account, folder) in folders {
        if let Some(feed) = s.feed_of(&account, &folder).map(|f| f.id.clone()) {
            n += s.refresh_feeds(Some(&feed))?;
        } else if s.account(&account).is_some_and(|a| !a.is_local()) {
            s.push_job(mailcraft_model::Job::SyncFolder { account, folder });
            n += 1;
        }
    }
    Ok(json!({"folders": n}))
}

pub(super) fn open_folder(s: &mut Session, v: &Value) -> CmdResult {
    let account = p::req_str(v, "account")?.to_string();
    let folder = p::req_str(v, "folder")?.to_string();
    if s.folder(&account, &folder).is_none() {
        return Err(CmdError::Params(format!("no folder `{folder}` in account `{account}`")));
    }
    s.open_view(View::Folder { account, folder });
    Ok(json!({"messages": s.list.len()}))
}

/// What opens at the start (issue #172): set when `open` is given, and said.
fn start_in(s: &mut Session, v: &Value) -> CmdResult {
    use crate::session::StartIn;
    if let Some(open) = p::str(v, "open") {
        s.prefs.start_in = match open {
            "firstInbox" => StartIn::FirstInbox,
            "allInboxes" => StartIn::AllInboxes,
            "last" => StartIn::Last,
            "folder" => {
                let account = p::req_str(v, "account")?.to_string();
                let folder = p::req_str(v, "folder")?.to_string();
                if s.folder(&account, &folder).is_none() {
                    return Err(CmdError::Params(format!("no folder `{folder}` in account `{account}`")));
                }
                StartIn::Folder { account, folder }
            }
            other => return Err(CmdError::Params(format!("`open`: firstInbox, allInboxes, last or folder, not `{other}`"))),
        };
    }
    serde_json::to_value(&s.prefs.start_in).map_err(|e| CmdError::Failed(e.to_string()))
}

pub(super) fn unified(s: &mut Session, v: &Value) -> CmdResult {
    let role = match p::str(v, "role") {
        Some(r) => FolderRole::from_code(r).ok_or_else(|| CmdError::Params(format!("unknown folder role `{r}`")))?,
        None => FolderRole::Inbox,
    };
    s.open_view(View::Unified { role });
    // An AI agent's counts those of accounts it sees (found in the tenth review).
    Ok(json!({"messages": s.list.iter().filter(|m| s.reaches(&m.key.account)).count()}))
}

pub(super) const QUICK_STEP_PARAMS: &str = r#"{"name": string, "actions": [{"do": "markRead"|"flag"|"pin"} | {"do": "categorize", "value": name} | {"do": "moveTo", "value": folder} | {"do": "moveToRole", "value": "archive"|"trash"|…} | {"do": "delete"}] (a move comes last; one at most), "forward"?: {"to": addresses, "addToSubject"?: string} (each message forwarded and sent first; actions may then be left out)}"#;

/// A Quick Step's `actions`, when given.
pub(super) fn quick_actions(v: &Value) -> Result<Option<Vec<mailcraft_model::organize::RuleAction>>, CmdError> {
    match v.get("actions") {
        None | Some(Value::Null) => Ok(None),
        Some(a) => serde_json::from_value(a.clone()).map(Some).map_err(|e| CmdError::Params(format!("actions: {e}"))),
    }
}

impl Session {
    /// The Quick Step `quickStep.edit` with `v` changes, as it is and as it would be; `None` when
    /// it would be refused.
    pub fn quick_step_edited(&self, v: &Value) -> Option<(crate::session::quick_steps::QuickStep, crate::session::quick_steps::QuickStep)> {
        let (actions, forward) = (quick_actions(v).ok()?, quick_forward(v).ok()?);
        self.quick_step_changed(p::str(v, "name")?, p::str(v, "newName"), actions, forward).ok().map(|(_, was, now)| (was, now))
    }
}

/// A Quick Step's `forward`: not given (`None`), taken away (`null`), or what it is.
pub(super) fn quick_forward(v: &Value) -> Result<Option<Option<crate::session::quick_steps::QuickForward>>, CmdError> {
    match v.get("forward") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(f) => serde_json::from_value(f.clone()).map(|f| Some(Some(f))).map_err(|e| CmdError::Params(format!("forward: {e}"))),
    }
}

/// Everything exchanged with one person, as JSON: each part's first `limit` and its count.
fn person_activity(s: &mut Session, v: &Value) -> CmdResult {
    let email = p::req_str(v, "email")?;
    if !email.contains('@') {
        return Err(CmdError::Params(format!("not an address: {email}")));
    }
    let limit = p::u64(v, "limit").map_or(20, |n| usize::try_from(n).unwrap_or(usize::MAX)).clamp(1, 1_000);
    let query = p::str(v, "query").unwrap_or("");
    let q = s.person_query(query);
    let a = s.person_activity(email).refined(query, &q);
    let threads: Vec<Value> = a
        .threads
        .iter()
        .take(limit)
        .map(|t| json!({"subject": t.subject, "latest": t.latest, "messages": t.messages.iter().map(|m| json!({"key": m.key.to_id(), "subject": m.subject, "from": m.from.email, "date": m.when()})).collect::<Vec<_>>()}))
        .collect();
    let files: Vec<Value> = a
        .files
        .iter()
        .take(limit)
        .map(|f| json!({"name": f.name, "size": f.size, "key": f.key.to_id(), "index": f.index, "date": f.date, "fromThem": f.from_them}))
        .collect();
    let links: Vec<Value> = a.links.iter().take(limit).map(|l| json!({"url": l.url, "key": l.key.to_id(), "date": l.date})).collect();
    let meetings: Vec<Value> = a
        .meetings
        .iter()
        .take(limit)
        .map(|m| json!({"account": m.account, "uid": m.uid, "summary": m.summary, "start": m.start, "end": m.end, "theirs": m.theirs}))
        .collect();
    let people: Vec<Value> = a.people.iter().take(limit).map(|x| json!({"name": x.name, "email": x.email, "count": x.count})).collect();
    let not_searched: Vec<Value> = a.unread.iter().chain(&a.late).map(|(account, folder)| json!({"account": account, "folder": folder})).collect();
    Ok(json!({
        "email": a.email, "name": a.name, "addresses": a.addresses, "contact": a.contact.as_ref().map(|(acc, uid)| json!({"account": acc, "uid": uid})),
        "messages": a.message_count(), "threads": threads, "threadCount": a.threads.len(),
        "files": files, "fileCount": a.files.len(), "links": links, "linkCount": a.links.len(),
        "meetings": meetings, "meetingCount": a.meetings.len(), "people": people, "peopleCount": a.people.len(),
        "found": {"phones": a.found.phones, "websites": a.found.websites}, "notDownloaded": a.not_downloaded, "cutShort": a.cut_short,
        "notSearched": not_searched,
    }))
}

pub(super) fn open_message(s: &mut Session, v: &Value) -> CmdResult {
    let k = key_param(s, v)?;
    s.open_message(&k);
    Ok(json!({"key": k.to_id()}))
}

pub(super) fn select(s: &mut Session, v: &Value) -> CmdResult {
    let k = key_param(s, v)?;
    if p::bool(v, "add").unwrap_or(false) {
        s.toggle_selected(&k);
    } else {
        s.selection = vec![k.clone()];
        s.focus = Some(k.clone());
        s.anchor = Some(k);
    }
    Ok(json!({"selected": s.selection.len()}))
}

pub(super) fn select_all(s: &mut Session, _: &Value) -> CmdResult {
    s.select_every_message();
    Ok(json!({"selected": s.selection.len()}))
}

/// A page of the list's rows (`rows`: as many as it shows; else 10).
const PAGE: &str = r#"{"rows"?: number (a page: as many rows as the list shows)}"#;

fn page(v: &Value) -> i64 {
    p::u64(v, "rows").map_or(10, |n| i64::try_from(n.clamp(1, 10_000)).unwrap_or(10))
}

const SCROLL: &str = r#"{"page"?: bool (a pane's height; else a few lines)}"#;

const UNREAD: &str = r#"{"folders"?: bool (once the list has none unread, on to the next folder that has)}"#;

/// So many messages on (the presses of an arrow key queued in one frame).
const BY: &str = r#"{"by"?: number (rows to go: default 1)}"#;

fn by(v: &Value) -> i64 {
    p::u64(v, "by").map_or(1, |n| i64::try_from(n.clamp(1, 10_000)).unwrap_or(1))
}

/// The window of the message `key` names goes on `by` messages in the list (issue #391).
fn step_window(s: &mut Session, v: &Value, by: i64) -> CmdResult {
    let k = parse_key(v).ok_or_else(|| CmdError::Params("`key` is required (the window's message)".into()))?;
    s.step_window(&k, by)
}

/// Answer or forward the message whose window `key` names (issue #461).
fn reply_in_window(s: &mut Session, v: &Value, mode: ReplyMode) -> CmdResult {
    let k = parse_key(v).ok_or_else(|| CmdError::Params("`key` is required (the window's message)".into()))?;
    s.reply_in_window(&k, mode)
}

/// A message's source in a window of its own (issue #27); its text, as shown there, comes back.
pub(super) fn message_source(s: &mut Session, v: &Value) -> CmdResult {
    let key = match parse_key(v) {
        Some(k) if s.knows_message(&k) => k,
        Some(k) => return Err(CmdError::Params(format!("`{}` is not in the list", k.to_id()))),
        None => s
            .reading
            .as_ref()
            .map(|r| r.key.clone())
            .or_else(|| s.focus.clone())
            .or_else(|| s.selection.first().cloned())
            .ok_or_else(|| CmdError::Disabled("select a message first".into()))?,
    };
    let header_only = p::bool(v, "headers").unwrap_or(false);
    let view = s.open_source(&key).ok_or_else(|| CmdError::Failed("the source couldn't be shown".into()))?;
    Ok(json!({
        "key": key.to_id(),
        "pending": view.pending,
        "error": view.error,
        "size": view.size,
        "truncated": view.truncated,
        "lines": if header_only { view.header_lines } else { view.lines.len() },
        "text": view.text(header_only),
    }))
}

pub(super) fn filter(s: &mut Session, v: &Value) -> CmdResult {
    let value = p::req_str(v, "value")?;
    s.filter = ListFilter::EVERY
        .into_iter()
        .find(|f| f.code().eq_ignore_ascii_case(value))
        .ok_or_else(|| CmdError::Params(format!("unknown filter `{value}`")))?;
    // A new filter starts afresh: the message being read isn't kept past it (`refresh_list`).
    s.list.clear();
    s.refresh_list();
    Ok(json!({"messages": s.list.len()}))
}

pub(super) fn summary_json(m: &mailcraft_model::Summary) -> Value {
    json!({
        "key": m.key.to_id(),
        "date": m.date,
        "received": m.when(),
        "from": m.from.to_string(),
        "subject": m.subject,
        "preview": m.preview,
        "unread": !m.flags.seen,
        "flagged": m.flags.flagged,
        "complete": m.flags.follow_up_complete(),
        "attachments": m.has_attachments,
    })
}

pub(super) fn list_messages(s: &mut Session, v: &Value) -> CmdResult {
    let limit = p::u64(v, "limit").map_or(50, |n| usize::try_from(n).unwrap_or(usize::MAX).min(10_000));
    Ok(json!({
        "view": s.view_title(),
        "total": s.list.len(),
        "messages": s.list.iter().take(limit).map(|m| {
            let mut j = summary_json(m);
            // What the list shows about the sender (issue #29).
            let marks = s.sender_marks(m);
            j["fromAddress"] = json!(marks.address);
            j["senderWarning"] = json!(marks.warning);
            j["external"] = json!(marks.external);
            // Its categories by name, those from other programs' keywords too (issue #28).
            j["categories"] = json!(s.categories_of(m).into_iter().map(|c| c.name).collect::<Vec<_>>());
            j
        }).collect::<Vec<_>>(),
    }))
}

pub(super) fn read_message(s: &mut Session, v: &Value) -> CmdResult {
    if parse_key(v).is_some() {
        let k = key_param(s, v)?;
        if s.reading.as_ref().is_none_or(|r| r.key != k) {
            s.open_message(&k);
            // Read now, not on the window's thread.
            s.finish_pending_body();
        }
    }
    let r = s.reading.as_ref().ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
    let external = r.parsed.as_ref().is_some_and(|m| s.is_external(&m.from.email));
    match &r.parsed {
        Some(m) => Ok(json!({
            "warning": r.warning,
            "external": external,
            "key": r.key.to_id(),
            "subject": m.subject,
            "from": m.from.to_string(),
            "to": mailcraft_model::addr::format_list(&m.to),
            "cc": mailcraft_model::addr::format_list(&m.cc),
            "date": m.date,
            "text": m.text,
            "attachments": m.attachments.iter().map(|a| json!({"index": a.index, "name": a.name, "mime": a.mime, "size": a.size})).collect::<Vec<_>>(),
        })),
        None => Ok(json!({"key": r.key.to_id(), "pending": true, "error": r.error})),
    }
}

pub(super) fn search(s: &mut Session, v: &Value) -> CmdResult {
    let q = p::req_str(v, "query")?.to_string();
    // A scope asked for is where the box looks from now on (as Outlook's menu); none: that one.
    let scope = match p::str(v, "scope") {
        Some(x) => {
            let scope = SearchScope::from_code(x).ok_or_else(|| CmdError::Params(format!("no search scope `{x}`")))?;
            // The user's setting, not an AI agent's, whose search looks there this once.
            if !s.for_agent.get() {
                s.prefs.search_scope = scope;
            }
            scope
        }
        None => s.prefs.search_scope,
    };
    if p::bool(v, "remember").unwrap_or(false) {
        s.remember_search(&q);
    }
    let background = p::bool(v, "background").unwrap_or(s.background_search());
    let n = s.run_search_with(&q, scope, background);
    let pending = s.search_progress().is_some_and(|p| !p.done);
    Ok(json!({"results": n, "scope": scope.code(), "pending": pending}))
}
