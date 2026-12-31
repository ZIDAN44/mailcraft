//! Commands: the View tab and the options.

use super::*;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        // View
        CommandSpec::new("view.readingPane", "Reading pane", "View › Layout", reading_pane).agents_free(LOOKS).setting("reading_pane").params(r#"{"value": "right"|"bottom"|"off"}"#),
        // On, the user's next Delete takes whole conversations: agents ask, unmarked.
        CommandSpec::new("view.conversations", "Show as conversations", "View › Messages", |s, v| {
            s.prefs.conversations = p::bool(v, "on").unwrap_or(!s.prefs.conversations);
            s.refresh_list();
            s.rethread_reading();
            Ok(json!({"on": s.prefs.conversations}))
        }).setting("conversations")
        .params(r#"{"on"?: bool}"#),
        toggle!("view.preview", "Message preview", "View › Messages", show_preview).agents_free(LOOKS),
        toggle!("view.compact", "Compact list", "View › Layout", compact).agents_free(LOOKS),
        CommandSpec::new("view.folderDensity", "Folder density", "View › Layout", |s, v| {
            let code = p::req_str(v, "value")?;
            s.prefs.folder_density = crate::FolderDensity::from_code(code)
                .ok_or_else(|| CmdError::Params(format!("`value` is \"spacious\", \"medium\" or \"compact\", not `{code}`")))?;
            Ok(json!({"value": code}))
        }).agents_free(LOOKS).setting("folder_density")
        .params(r#"{"value": "spacious"|"medium"|"compact"} (the folder pane's text size, row height and indent)"#),
        CommandSpec::new("view.groups", "Show in groups", "View › Arrangement", |s, v| {
            s.prefs.groups = p::bool(v, "on").unwrap_or(!s.prefs.groups);
            // Headings folded away (issue #189) fold only while they're shown.
            s.rebuild_rows();
            Ok(json!({"on": s.prefs.groups}))
        }).agents_free(LOOKS).setting("groups")
        .params(r#"{"on"?: bool}"#),
        CommandSpec::new("view.groupDefaults", "Expand/collapse defaults", "View › Arrangement", |s, v| {
            let code = p::req_str(v, "value")?;
            let to = crate::OpenGroups::from_code(code).ok_or_else(|| CmdError::Params(format!("unknown value `{code}`")))?;
            s.set_open_groups(to);
            Ok(json!({"value": code}))
        }).agents_free(LOOKS).setting("open_groups")
        .params(r#"{"value": "asLeft"|"expanded"|"collapsed"} (the list's headings each time a folder opens)"#),
        toggle!("view.singleLine", "Single-line list", "View › Layout", single_line).agents_free(LOOKS),
        toggle!("view.categoryNames", "Show category names in the list", "View › Layout", category_names).agents_free(LOOKS),
        toggle!("view.categoryTint", "Tint messages in their category's colour", "View › Layout", category_tint).agents_free(LOOKS),
        toggle!("view.stripedList", "Shade every other message", "View › Layout", striped_list).agents_free(LOOKS),
        toggle!("view.messageLines", "Show lines between messages", "View › Layout", message_lines).agents_free(LOOKS),
        CommandSpec::new("view.listColumns", "Columns", "View › Arrangement", list_columns).setting("list_columns").params(
            r#"{"column"?: "select" (the checkboxes, hidden at first)|"importance"|"attachment"|"from"|"subject"|"received"|"size"|"categories"|"flag", "shown"?: bool (with "column"; From and Subject can't both be hidden), "width"?: number (points, with "column") | null (its own width), "resetWidths"?: true (every column its own width), "order"?: [column, …] (these first, in this order, then the rest as they stand), "resetOrder"?: true (their own order)} (the single-line list's)"#,
        ),
        toggle!("view.classicRibbon", "Classic ribbon", "View › Layout", classic_ribbon).agents_free(LOOKS),
        CommandSpec::new("view.toolbar", "Customize toolbar", "Home › Toolbar", toolbar).params(
            r#"{"module": "mail"|"calendar"|"people"|"tasks"|"notes", "items"?: [id, …] (its buttons, in this order; the answer's `available` lists the ids it can have), "reset"?: true (its own buttons again)} (with neither: the toolbar as it stands)"#,
        ),
        toggle!("view.hideRibbon", "Hide the ribbon", "View › Layout", ribbon_hidden).agents_free(LOOKS).key("Mod+F1"),
        CommandSpec::new("view.accent", "Accent colour", "File › Options › Personalize", |s, v| {
            let given = p::req_str(v, "color")?;
            s.prefs.accent = crate::session::accent_code(given)
                .ok_or_else(|| CmdError::Params(format!("`{given}` isn't one of the accent colours or a colour as #rrggbb")))?;
            Ok(json!({"color": s.prefs.accent}))
        }).agents_free(LOOKS).setting("accent")
        .params(r##"{"color": "teal"|"blue"|"indigo"|"violet"|"rose"|"red"|"orange"|"green"|"#rrggbb" ("" or "teal": MailCraft's own)}"##),
        toggle!("view.plainTopBar", "Plain top bar", "File › Options › Personalize", plain_top_bar).agents_free(LOOKS),
        toggle!("view.lightMessages", "Messages on a light background", "File › Options › General", light_messages).agents_free(LOOKS),
        CommandSpec::new("view.dateFormat", "Dates and times", "File › Options › General", |s, v| {
            let mut style = s.prefs.date_style;
            if let Some(code) = p::str(v, "order") {
                style.order = mailcraft_model::dates::DateOrder::from_code(code)
                    .ok_or_else(|| CmdError::Params(format!("`{code}` isn't one of iso, dmy, mdy, dmy. and ymd. (with dots)")))?;
            }
            style.hours12 = p::bool(v, "hours12").unwrap_or(style.hours12);
            style.full_in_list = p::bool(v, "fullInList").unwrap_or(style.full_in_list);
            s.prefs.date_style = style;
            s.clock = s.clock.styled(style);
            Ok(json!({"order": style.order.code(), "hours12": style.hours12, "fullInList": style.full_in_list}))
        }).setting("date_style")
        .params(r#"{"order"?: "iso"|"dmy"|"mdy"|"dmy."|"ymd." (2026-10-28, 28/10/2026, 10/28/2026, 28.10.2026, 2026.10.28), "hours12"?: bool, "fullInList"?: bool}"#),
        CommandSpec::new("view.systemTitleBar", "Use the system title bar", "File › Options › General", |s, v| {
            s.prefs.system_title_bar = p::bool(v, "on").unwrap_or(!s.prefs.system_title_bar);
            Ok(json!({"on": s.prefs.system_title_bar, "atNextStart": true}))
        }).setting("system_title_bar")
        .params(r#"{"on"?: bool} (Windows; when MailCraft starts again)"#),
        CommandSpec::new("view.arrange", "Arrange by", "View › Arrangement", |s, v| {
            let by = p::req_str(v, "by")?;
            s.prefs.arrange =
                crate::session::Arrange::from_code(by).ok_or_else(|| CmdError::Params(format!("`{by}` isn't date, from, to, categories, subject, size, flag or attachments")))?;
            // A new arrangement starts in its natural order.
            s.prefs.reverse_sort = p::bool(v, "reverse").unwrap_or(false);
            s.refresh_list();
            Ok(json!({"by": s.prefs.arrange.code(), "reverse": s.prefs.reverse_sort}))
        }).agents_free(LOOKS).setting("arrange,reverse_sort").leaves_body()
        .params(r#"{"by": "date"|"from"|"to"|"categories"|"subject"|"size"|"flag"|"attachments", "reverse"?: bool}"#),
        CommandSpec::new("view.reverseSort", "Reverse sort", "View › Arrangement", |s, v| {
            s.prefs.reverse_sort = p::bool(v, "on").unwrap_or(!s.prefs.reverse_sort);
            s.refresh_list();
            Ok(json!({"on": s.prefs.reverse_sort}))
        }).agents_free(LOOKS).setting("reverse_sort").leaves_body()
        .params(r#"{"on"?: bool}"#),
        CommandSpec::new("view.folderPane", "Minimize the folder pane", "View › Layout", |s, v| {
            s.prefs.folder_pane_minimized = p::bool(v, "minimized").unwrap_or(!s.prefs.folder_pane_minimized);
            Ok(json!({"minimized": s.prefs.folder_pane_minimized}))
        }).agents_free(LOOKS).leaves_body()
        .params(r#"{"minimized"?: bool}"#),
        CommandSpec::new("view.collapse", "Collapse or expand in the folder pane", "Folder pane", |s, v| {
            let key = p::req_str(v, "key")?.trim();
            if key.is_empty() || key.len() > 600 {
                return Err(CmdError::Params(
                    "`key` names what to collapse: favorites, account:<id>, folder:<account>/<path> or calgroup:<account>/<group>".into(),
                ));
            }
            let collapse = p::bool(v, "collapsed").unwrap_or(!s.prefs.collapsed.contains(key));
            if collapse {
                // A bounded list: the oldest go first when there are very many.
                while s.prefs.collapsed.len() >= 2_000 {
                    let Some(first) = s.prefs.collapsed.iter().next().cloned() else { break };
                    s.prefs.collapsed.remove(&first);
                }
                s.prefs.collapsed.insert(key.to_string());
            } else {
                s.prefs.collapsed.remove(key);
            }
            Ok(json!({"key": key, "collapsed": collapse}))
        }).agents_free(LOOKS)
        .params(
            r#"{"key": string (favorites, account:<id>, folder:<account>/<path> or calgroup:<account>/<group, lower case>), "collapsed"?: bool (default: the other way)}"#,
        ),
        CommandSpec::new("view.focused", "Focused Inbox", "View › Messages", |s, v| {
            s.prefs.focused_inbox = p::bool(v, "on").unwrap_or(!s.prefs.focused_inbox);
            s.focus_other = false;
            s.refresh_list();
            Ok(json!({"on": s.prefs.focused_inbox}))
        }).setting("focused_inbox")
        .params(r#"{"on"?: bool}"#),
        CommandSpec::new("list.focusTab", "Focused / Other", "Message list", |s, v| {
            s.focus_other = match p::req_str(v, "value")? {
                x if x.eq_ignore_ascii_case("other") => true,
                x if x.eq_ignore_ascii_case("focused") => false,
                x => return Err(CmdError::Params(format!("unknown tab `{x}`"))),
            };
            s.selection.clear();
            s.reading = None;
            s.refresh_list();
            Ok(json!({"messages": s.list.len()}))
        }).agents_free(MOVES).leaves_body()
        .params(r#"{"value": "focused"|"other"}"#),
        toggle!("view.confirmDelete", "Ask before deleting for good", "File › Options › Mail", confirm_permanent_delete)
            // Off, what's deleted for good goes with nothing asked of the user (found in the
            // twenty-fourth review: unasked).
            .asks(),
        toggle!("view.notifications", "Desktop notifications", "File › Options › Mail", notify),
        toggle!("view.notifyOther", "Notify of mail in Other too", "File › Options › Mail", notify_other),
        toggle!("view.notifySound", "Play a sound with new mail notifications", "File › Options › Mail", notify_sound),
        toggle!("options.spelling", "Check spelling as you type", "File › Options › Mail", spelling),
        CommandSpec::new("options.composeFont", "Font for new messages", "File › Options › Mail", |s, v| {
            s.prefs.compose_font = match v.get("font") {
                Some(serde_json::Value::String(name)) => {
                    Some(mailcraft_mime::rich::font_name(name).ok_or_else(|| CmdError::Params(format!("`{name}` isn't a font's name")))?)
                }
                Some(serde_json::Value::Null) | None => None,
                Some(_) => return Err(CmdError::Params("`font` is a font's name or null".into())),
            };
            Ok(json!({ "font": s.prefs.compose_font }))
        }).setting("compose_font")
        .params(r#"{"font"?: string (an installed typeface: new messages, replies and forwards are written in it) | null (MailCraft's own)}"#),
        CommandSpec::new("options.composeSize", "Font size for new messages", "File › Options › Mail", |s, v| {
            s.prefs.compose_size = match v.get("size") {
                Some(serde_json::Value::Null) | None => None,
                Some(z) => {
                    let z = z.as_u64().and_then(|z| u8::try_from(z).ok());
                    let ok = mailcraft_mime::rich::font_size(z).ok_or_else(|| CmdError::Params(format!("`size` is one of {:?} or null", mailcraft_mime::rich::SIZES)))?;
                    (ok != mailcraft_mime::rich::DEFAULT_SIZE).then_some(ok)
                }
            };
            Ok(json!({ "size": s.prefs.compose_size }))
        }).setting("compose_size")
        .params(r#"{"size"?: number (points: 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28 or 36; new messages, replies and forwards are written in it) | null (MailCraft's own, 11)}"#),
        toggle!(
            "options.composeHtml",
            "Compose messages in HTML",
            "File › Options › Mail",
            compose_html,
            r#"{"on"?: bool (new messages, replies and forwards go as HTML with nothing formatted too)}"#
        ),
        toggle!(
            "options.signatureLine",
            "Put a line above signatures",
            "File › Options › Mail",
            signature_line,
            r#"{"on"?: bool (a signature put in starts with the `-- ` line; off, it goes in without one, as Outlook puts it)}"#
        ),
        toggle!(
            "options.replyOneLine",
            "One line above the original in replies",
            "File › Options › Mail",
            reply_one_line,
            r#"{"on"?: bool (a reply has "On …, Zoe wrote:" over the original, not From, Sent, To and Subject)}"#
        ),
        toggle!(
            "options.replyQuoted",
            "Mark the original in replies",
            "File › Options › Mail",
            reply_quoted,
            r#"{"on"?: bool (the original in a reply has a line at its left, `> ` in plain text)}"#
        ),
        toggle!(
            "options.attachmentReminder",
            "Remind me of attachments I mention",
            "File › Options › Mail",
            attachment_reminder,
            r#"{"on"?: bool (on, a message that says something is attached but has nothing attached is held by compose.send, {"check": [{"kind": "noAttachment", ...}]})}"#
        ),
        toggle!(
            "options.bccMyself",
            "Send a copy of every message to me",
            "File › Options › Mail",
            bcc_myself,
            r#"{"on"?: bool (every message sent, replies and forwards too, goes to the address it's from in Bcc, unless it's there already)}"#
        ),
        toggle!(
            "options.repliesInFolder",
            "Keep replies with the message they answer",
            "File › Options › Mail",
            replies_in_folder,
            r#"{"on"?: bool (a reply sent is moved from Sent to the folder of the message it answers, unless that's in the Inbox)}"#
        ),
        CommandSpec::new("spelling.addWord", "Add to dictionary", "Message editor › Spelling", |s, v| {
            let word = p::req_str(v, "word")?;
            let w = crate::session::dictionary_word(word).ok_or_else(|| CmdError::Params(format!("`{word}` isn't a word")))?;
            if p::bool(v, "remove") == Some(true) {
                return Ok(json!({ "removed": s.prefs.dictionary.remove(&w) }));
            }
            if s.prefs.dictionary.len() >= crate::session::DICTIONARY_MAX && !s.prefs.dictionary.contains(&w) {
                return Err(CmdError::Failed("the dictionary is full".into()));
            }
            Ok(json!({ "added": s.prefs.dictionary.insert(w) }))
        }).setting("dictionary")
        .params(r#"{"word": string (taken as spelled right in every language), "remove"?: true (taken out of the dictionary)}"#),
        CommandSpec::new("view.textSize", "Text size", "File › Options › General", |s, v| {
            s.prefs.text_size = match v.get("percent") {
                Some(serde_json::Value::Null) | None => crate::NORMAL_TEXT,
                Some(z) => z.as_u64().and_then(|z| u16::try_from(z).ok()).filter(|z| crate::TEXT_SIZE_RANGE.contains(z)).ok_or_else(|| {
                    CmdError::Params(format!("`percent` is from {} to {}, or null", crate::TEXT_SIZE_RANGE.start(), crate::TEXT_SIZE_RANGE.end()))
                })?,
            };
            Ok(json!({ "percent": s.prefs.text_size }))
        }).agents_free(LOOKS)
        .setting("text_size")
        .params(r#"{"percent"?: number (80 to 200: the whole window's text and controls, larger or smaller) | null (its own size, 100)}"#),
        CommandSpec::new("view.textBigger", "Larger text", "View", |s, _| {
            s.prefs.text_size = crate::session::text_size_step(s.prefs.text_size, true);
            Ok(json!({ "percent": s.prefs.text_size }))
        }).agents_free(LOOKS)
        .key("Mod+Plus / Mod+Shift+Plus / Mod+Equals")
        .setting("text_size"),
        CommandSpec::new("view.textSmaller", "Smaller text", "View", |s, _| {
            s.prefs.text_size = crate::session::text_size_step(s.prefs.text_size, false);
            Ok(json!({ "percent": s.prefs.text_size }))
        }).agents_free(LOOKS)
        .key("Mod+Minus")
        .setting("text_size"),
        CommandSpec::new("view.textNormal", "Text at its own size", "View", |s, _| {
            s.prefs.text_size = crate::NORMAL_TEXT;
            Ok(json!({ "percent": s.prefs.text_size }))
        }).agents_free(LOOKS)
        .key("Mod+0")
        .setting("text_size"),
        toggle!("view.closeToTray", "Keep MailCraft running when its window is closed", "File › Options › General", close_to_tray),
        toggle!("view.startInTray", "Start MailCraft with its window put away", "File › Options › General", start_in_tray),
        toggle!("view.trayUnread", "The unread count on the notification area's icon", "File › Options › General", tray_unread),
        toggle!("view.newMailWindow", "New messages in their own window", "File › Options › Mail", new_mail_window),
        toggle!("view.replyWindow", "Replies and forwards in their own window", "File › Options › Mail", reply_window),
        toggle!("view.replyClosesWindow", "Close a message's window when replying or forwarding from it", "File › Options › Mail", reply_closes_window),
        CommandSpec::new("options.ctrlEnter", "What Ctrl+Enter does in a message", "File › Options › Mail", |s, v| {
            if let Some(does) = p::str(v, "does") {
                s.prefs.ctrl_enter = match does {
                    "ask" => crate::CtrlEnter::Ask,
                    "send" => crate::CtrlEnter::Send,
                    "nothing" => crate::CtrlEnter::Nothing,
                    other => return Err(CmdError::Params(format!("`{other}`: Ctrl+Enter asks, sends or does nothing"))),
                };
            }
            Ok(json!({"does": s.prefs.ctrl_enter}))
        }).setting("ctrl_enter")
        .params(r#"{"does"?: "ask"|"send"|"nothing"}"#),
        // Issue #274: Archive (or Pin) among a row's buttons, as the user chooses.
        CommandSpec::new("options.rowActions", "Buttons on a message in the list", "File › Options › Mail", |s, v| {
            if let Some(given) = v.get("actions") {
                let codes = given.as_array().ok_or_else(|| CmdError::Params("`actions` is a list".into()))?;
                let mut chosen = Vec::new();
                for c in codes {
                    let code = c.as_str().unwrap_or_default();
                    chosen.push(crate::RowAction::from_code(code).ok_or_else(|| CmdError::Params(format!("`{c}` isn't delete, archive, flag, read or pin")))?);
                }
                chosen.sort();
                chosen.dedup();
                if chosen.len() > crate::ROW_ACTIONS_MAX {
                    return Err(CmdError::Params(format!("a row has room for {} buttons", crate::ROW_ACTIONS_MAX)));
                }
                s.prefs.row_actions = chosen;
            }
            Ok(json!({"actions": s.prefs.row_actions}))
        }).setting("row_actions")
        .params(r#"{"actions"?: ["delete"|"archive"|"flag"|"read"|"pin"] (up to 4; [] for none)}"#),
        toggle!("calendar.tentativeInvites", "Invitations into the calendar as tentative", "File › Options › Calendar", tentative_invites),
        toggle!("calendar.recordAnswers", "Record guests' answers as they arrive", "File › Options › Calendar", record_answers),
        // AI agents (issue #255): whether they may use MailCraft, whether they may ask to run
        // commands, the accounts kept from them, and the commands they may run without the
        // window asking first. None is an agent's own to run.
        toggle!("options.agents", "Let AI agents use MailCraft", "File › Options › AI agents", agents).agents_never("agents' own settings are the user's to change, in File › Options"),
        toggle!("options.agentsRun", "Let AI agents ask to run commands", "File › Options › AI agents", agents_run).agents_never("agents' own settings are the user's to change, in File › Options"),
        toggle!("options.agentsAlwaysAll", "Run safe commands without asking", "File › Options › AI agents", agents_always_all).agents_never("agents' own settings are the user's to change, in File › Options"),
        CommandSpec::new("options.agentsAccount", "Accounts AI agents read", "File › Options › AI agents", |s, v| {
            let id = p::str(v, "account").ok_or_else(|| CmdError::Params("say which account".into()))?;
            if s.account(id).is_none() {
                return Err(CmdError::Params(format!("no account `{id}`")));
            }
            let on = v.get("on").and_then(serde_json::Value::as_bool).unwrap_or(true);
            s.prefs.agents_hidden.retain(|x| x != id);
            if !on {
                s.prefs.agents_hidden.push(id.to_string());
            }
            Ok(json!({"hidden": s.prefs.agents_hidden}))
        }).agents_never("agents' own settings are the user's to change, in File › Options")
        .params(r#"{"account": string (its id), "on"?: bool (agents read it; default true)}"#),
        CommandSpec::new("options.agentsAlways", "Commands agents run without asking", "File › Options › AI agents", |s, v| {
            // Those asked about every time aren't run without asking, however allowed: one kept
            // from before that was so stays here and counts for nothing (GHSA-j6hp-9m89-5m2c).
            let every_time = |s: &Session, id: &str| s.registry().get(id).is_some_and(|c| c.agents_free_why().is_none());
            match (p::str(v, "allow"), p::str(v, "forget")) {
                (Some(id), _) => {
                    if s.agent_command(id).is_err() {
                        return Err(CmdError::Params(format!("`{id}` isn't a command agents may run")));
                    }
                    if every_time(s, id) {
                        return Err(CmdError::Params(format!("agents are asked before `{id}` runs every time: it can't run without asking")));
                    }
                    if !s.prefs.agents_always.iter().any(|x| x == id) && s.prefs.agents_always.len() < crate::session::AGENTS_ALWAYS_MAX {
                        s.prefs.agents_always.push(id.to_string());
                    }
                }
                (None, Some("")) => s.prefs.agents_always.clear(),
                (None, Some(id)) => s.prefs.agents_always.retain(|x| x != id),
                (None, None) => {}
            }
            Ok(json!({"always": s.prefs.agents_always}))
        }).agents_never("agents' own settings are the user's to change, in File › Options").setting("agents_always")
        .params(r#"{"allow"?: string (a command's id: agents run it without asking), "forget"?: string (one such command's id; "" for all)}"#),
        CommandSpec::new("options.answeredInvites", "After answering a meeting invitation", "File › Options › Mail", |s, v| {
            if let Some(after) = p::str(v, "after") {
                s.prefs.answered_invites = match after {
                    "keep" => crate::AnsweredInvites::Keep,
                    "delete" => crate::AnsweredInvites::Delete,
                    "move" => crate::AnsweredInvites::Move,
                    other => return Err(CmdError::Params(format!("`{other}`: after answering, keep, delete or move"))),
                };
            }
            if let Some(folder) = p::str(v, "folder") {
                let account = p::req_str(v, "account")?.to_string();
                let a = s.account(&account).ok_or_else(|| CmdError::Params(format!("no account `{account}`")))?;
                if folder.is_empty() {
                    s.prefs.answered_folders.remove(&account);
                } else {
                    let f = a.folders.iter().find(|f| f.path == folder).ok_or_else(|| CmdError::Params(format!("no folder `{folder}`")))?;
                    if !f.selectable || matches!(f.role, FolderRole::Inbox | FolderRole::Sent | FolderRole::Drafts) {
                        return Err(CmdError::Params(format!("`{folder}` can't take answered invitations")));
                    }
                    s.prefs.answered_folders.insert(account, folder.to_string());
                }
            }
            if let Some(on) = p::bool(v, "replies") {
                s.prefs.answered_replies = on;
            }
            Ok(json!({"after": s.prefs.answered_invites, "folders": s.prefs.answered_folders, "replies": s.prefs.answered_replies}))
        }).setting("answered_invites,answered_replies")
        .params(r#"{"after"?: "keep"|"delete"|"move", "account"?: string, "folder"?: string (with "move": where the account's go; "" for none), "replies"?: bool (guests' answers too)}"#),
        CommandSpec::new("view.todoBar", "To-Do Bar", "View › Layout", |s, v| {
            if p::bool(v, "off") == Some(true) {
                s.todo_bar_part(None, Some(false))?;
            } else if v.get("part").is_some() || v.get("on").is_some() || (v.get("width").is_none() && v.get("split").is_none()) {
                s.todo_bar_part(p::str(v, "part"), p::bool(v, "on"))?;
            }
            if let Some(w) = p::u64(v, "width") {
                let (least, most) = (*crate::TODO_BAR_WIDTH.start(), *crate::TODO_BAR_WIDTH.end());
                s.prefs.todo_bar.width = u16::try_from(w).unwrap_or(most).clamp(least, most);
            }
            // Where the line between the appointments and the tasks is (issue #196).
            if let Some(split) = p::u64(v, "split") {
                let (least, most) = (*crate::TODO_BAR_SPLIT.start(), *crate::TODO_BAR_SPLIT.end());
                s.prefs.todo_bar.split = u8::try_from(split).unwrap_or(most).clamp(least, most);
            }
            let bar = s.prefs.todo_bar;
            Ok(json!({"calendar": bar.calendar, "appointments": bar.appointments, "tasks": bar.tasks, "width": bar.width, "split": bar.split}))
        }).agents_free(LOOKS).setting("todo_bar")
        .params(
            r#"{"part"?: "calendar"|"appointments"|"tasks" (that part; none: all of them), "on"?: bool (shown or hidden; not given: the other way), "off"?: true (all hidden), "width"?: number, "split"?: 15…85 (the appointments' share of the height, in percent, when the tasks are under them)}"#,
        ),
        CommandSpec::new("todo.complete", "Mark complete", "To-Do Bar", |s, v| {
            let key = p::req_str(v, "key")?;
            let key = mailcraft_model::MessageKey::from_id(key).ok_or_else(|| CmdError::Params(format!("`{key}` isn't a message")))?;
            s.todo_complete(&key)
        })
        .params(r#"{"key": string (a flagged message of the To-Do Bar's task list)}"#),
        CommandSpec::new("todo.flag", "Follow up", "To-Do Bar", super::home::todo_flag).params(
            r#"{"key": string (a flagged message of the To-Do Bar's task list, in any folder), "due"?: "today"|"tomorrow"|"thisWeek"|"nextWeek"|"none"|"YYYY-MM-DD" (Follow Up by that day), "reminder"?: "YYYY-MM-DDTHH:MM"|"none" (remind then), "complete"?: true (Mark Complete), "on"?: bool (none of them given: Clear Flag)}"#,
        ),
        CommandSpec::new("todo.open", "Open", "To-Do Bar", |s, v| {
            let key = p::req_str(v, "key")?;
            let key = mailcraft_model::MessageKey::from_id(key).ok_or_else(|| CmdError::Params(format!("`{key}` isn't a message")))?;
            if s.todo_message(&key).is_none() {
                return Err(CmdError::Params(format!("`{}` isn't flagged", key.to_id())));
            }
            s.pop_out(&key)
        })
        .params(r#"{"key": string (a flagged message of the To-Do Bar's task list: opened in a window of its own)}"#),
        CommandSpec::new("view.favorites", "Show Favorites", "View › Layout", |s, v| {
            s.prefs.show_favorites = p::bool(v, "on").unwrap_or(!s.prefs.show_favorites);
            // Shown, it's open: collapsed, only its heading came back, and the button seemed to
            // do nothing (issue #408).
            if s.prefs.show_favorites {
                s.prefs.collapsed.remove("favorites");
            }
            Ok(json!({"on": s.prefs.show_favorites}))
        }).agents_free(LOOKS)
        .params(r#"{"on"?: bool}"#)
        .setting("show_favorites"),
        CommandSpec::new("view.allInboxes", "Show All Inboxes in Favorites", "Folder pane › Favorites", |s, v| {
            s.set_all_favorite(crate::session::Favorite::All(FolderRole::Inbox), p::bool(v, "on"))
        }).agents_free(LOOKS)
        .params(r#"{"on"?: bool}"#)
        .setting("all_inboxes"),
        CommandSpec::new("view.allSent", "Show All Sent in Favorites", "Folder pane › Favorites", |s, v| {
            s.set_all_favorite(crate::session::Favorite::All(FolderRole::Sent), p::bool(v, "on"))
        }).agents_free(LOOKS)
        .params(r#"{"on"?: bool}"#)
        .setting("all_sent"),
        CommandSpec::new("view.allDeleted", "Show All Deleted Items in Favorites", "Folder pane › Favorites", |s, v| {
            s.set_all_favorite(crate::session::Favorite::All(FolderRole::Trash), p::bool(v, "on"))
        }).agents_free(LOOKS)
        .params(r#"{"on"?: bool}"#)
        .setting("all_deleted"),
        CommandSpec::new("view.allJunk", "Show All Junk Email in Favorites", "Folder pane › Favorites", |s, v| {
            s.set_all_favorite(crate::session::Favorite::All(FolderRole::Junk), p::bool(v, "on"))
        }).agents_free(LOOKS)
        .params(r#"{"on"?: bool}"#)
        .setting("all_junk"),
        toggle!("view.markReadOnOpen", "Mark as read when opened", "File › Options › Mail", mark_read_on_open),
        CommandSpec::new("calendar.show", "Show or hide a calendar", "Calendar › Calendars", |s, v| {
            let account = p::req_str(v, "account")?.to_string();
            let named = p::req_str(v, "calendar")?;
            let found = match s.pim.get(&account) {
                Some(p) => crate::session::pim::calendar_named(p, named)?.map(|c| c.id.clone()),
                None => None,
            };
            let calendar = found.ok_or_else(|| CmdError::Params(format!("no calendar `{named}` in `{account}`")))?;
            let key = Session::calendar_key(&account, &calendar);
            let shown = p::bool(v, "shown").unwrap_or(!s.calendar_shown(&account, &calendar));
            if shown {
                s.prefs.hidden_calendars.remove(&key);
                // Shown, it's in the list to be hidden from again.
                s.prefs.unlisted_calendars.remove(&key);
            } else {
                s.prefs.hidden_calendars.insert(key);
            }
            s.pim_revision = s.pim_revision.wrapping_add(1);
            Ok(json!({"account": account, "calendar": calendar, "shown": shown}))
        })
        .params(r#"{"account": string, "calendar": string (id or name), "shown"?: bool (default: the other way)}"#),
        CommandSpec::new("calendar.list", "Choose calendars", "Calendar › Calendars › Choose calendars…", |s, v| {
            let account = p::req_str(v, "account")?.to_string();
            let named = p::req_str(v, "calendar")?;
            let listed = p::bool(v, "listed").unwrap_or(true);
            let pim = s.pim.get(&account).ok_or_else(|| CmdError::Params(format!("no account `{account}`")))?;
            let calendar = crate::session::pim::calendar_named(pim, named)?
                .map(|c| c.id.clone())
                .ok_or_else(|| CmdError::Params(format!("no calendar `{named}` in `{account}`")))?;
            // What's made here would be nowhere to be seen.
            if !listed && pim.default_calendar().is_some_and(|c| c.id == calendar) {
                return Err(CmdError::Params("new events go to this calendar: make another the default first".into()));
            }
            let key = Session::calendar_key(&account, &calendar);
            if listed {
                s.prefs.unlisted_calendars.remove(&key);
            } else {
                s.prefs.unlisted_calendars.insert(key);
            }
            s.pim_revision = s.pim_revision.wrapping_add(1);
            let listed = s.calendar_listed(&account, &calendar);
            Ok(json!({"account": account, "calendar": calendar, "listed": listed}))
        })
        .params(r#"{"account": string, "calendar": string (id or name), "listed"?: bool (default true; false leaves it out of the side pane and the views, the server's as it was)}"#),
        toggle!(
            "calendar.hideEmpty",
            "Hide empty calendars and contacts on this computer",
            "File › Options › Calendar",
            hide_empty_local,
            r#"{"on"?: bool (an account's calendar and address book on this computer aren't listed while empty, when another account keeps its own on a server)}"#
        ),
        CommandSpec::new("calendar.color", "Colour", "Calendar › Calendars", |s, v| {
            let color = match v.get("color") {
                None | Some(serde_json::Value::Null) => None,
                Some(c) => Some(c.as_u64().and_then(|c| u8::try_from(c).ok()).ok_or_else(|| CmdError::Params(format!("`color` isn't a colour: {c}")))?),
            };
            s.set_calendar_color(p::req_str(v, "account")?, p::req_str(v, "calendar")?, color)
        })
        .params(r#"{"account": string, "calendar": string (id or name), "color"?: 0 to 7 (red, orange, green, blue, purple, yellow, teal, pink; left out or null: its own, the server's)}"#),
        toggle!("calendar.sideBySide", "Side by side", "Calendar › View", calendars_side_by_side, r#"{"on"?: bool (each calendar in a column of its own in day and week)}"#).agents_free(LOOKS),
        toggle!(
            "calendar.scheduleWorkHours",
            "Only work hours",
            "Calendar › Schedule",
            schedule_work_hours,
            r#"{"on"?: bool (the Schedule view over the hours anyone shown works)}"#
        ).agents_free(LOOKS),
        CommandSpec::new("calendar.months", "Months in the side pane", "Calendar › Side pane", |s, v| {
            let fit = v.get("fit").and_then(Value::as_bool) == Some(true);
            let n = if fit { 1 } else { p::u64(v, "count").ok_or_else(|| CmdError::Params("`count` (1 to 6) or `fit` is required".into()))? };
            s.prefs.calendar_months = u8::try_from(n.clamp(1, 6)).unwrap_or(1);
            s.prefs.months_fit = fit;
            Ok(json!({"count": s.prefs.calendar_months, "fit": fit}))
        }).agents_free(LOOKS).setting("calendar_months,months_fit")
        .params(r#"{"count"?: number (1 to 6), "fit"?: true (as many as there's room for, up to three)}"#),
        toggle!("calendar.weekNumbers", "Show week numbers", "File › Options › Calendar", calendar_week_numbers).agents_free(LOOKS),
        CommandSpec::new("calendar.firstDay", "First day of week", "File › Options › Calendar", |s, v| {
            let day = p::u64(v, "day")
                .and_then(|d| u8::try_from(d).ok())
                .filter(|d| *d < 7)
                .ok_or_else(|| CmdError::Params("`day` is a weekday, 0 (Monday) to 6 (Sunday)".into()))?;
            s.set_first_day(day);
            Ok(json!({"day": day}))
        }).agents_free(LOOKS).setting("first_day")
        .params(r#"{"day": number (0 Monday … 6 Sunday)}"#),
        CommandSpec::new("calendar.workTime", "Work time", "File › Options › Calendar", |s, v| {
            let days: Option<Vec<u32>> = match v.get("days") {
                None | Some(serde_json::Value::Null) => None,
                Some(d) => Some(
                    d.as_array()
                        .ok_or_else(|| CmdError::Params("`days` is a list of days, 0 (Monday) to 6 (Sunday)".into()))?
                        .iter()
                        .map(|x| x.as_u64().and_then(|x| u32::try_from(x).ok()).unwrap_or(u32::MAX))
                        .collect(),
                ),
            };
            let time = |key: &str| -> Result<Option<u16>, CmdError> {
                let Some(t) = p::str(v, key) else { return Ok(None) };
                let minutes = t
                    .trim()
                    .split_once(':')
                    .and_then(|(h, m)| Some((h.parse::<u16>().ok()?, m.parse::<u16>().ok()?)))
                    .filter(|(h, m)| (*h < 24 && *m < 60) || (*h == 24 && *m == 0))
                    .map(|(h, m)| h * 60 + m);
                minutes.map(Some).ok_or_else(|| CmdError::Params(format!("`{key}` is a time of day (HH:MM), not `{t}`")))
            };
            if let Some(on) = p::bool(v, "eachDay") {
                s.set_hours_each_day(on)?;
            }
            let (start, end) = (time("start")?, time("end")?);
            let day = match v.get("day") {
                None | Some(serde_json::Value::Null) => None,
                Some(d) => Some(d.as_u64().and_then(|d| u32::try_from(d).ok()).unwrap_or(u32::MAX)),
            };
            s.set_work_time(days.as_deref(), start, end, day)
        }).setting("work_time,day_hours")
        .params(r#"{"days"?: [number] (0 Monday … 6 Sunday), "start"?: "HH:MM", "end"?: "HH:MM", "eachDay"?: bool (each day its own hours), "day"?: number (the one whose own hours "start" and "end" set)}"#),
        // Gap 9: the work hours taken in a far mailbox's time zone, put back in this computer's.
        CommandSpec::new("calendar.workTimeHere", "Use this computer's time zone", "File › Options › Calendar", |s, _| {
            s.work_time_here();
            Ok(json!({}))
        }),
        CommandSpec::new("account.keepMail", "Mail kept on this computer", "File › Options › Mail", |s, v| {
            if let Some(n) = p::u64(v, "messages") {
                s.prefs.keep_messages = u32::try_from(n.min(1_000_000)).unwrap_or(0);
            }
            if let Some(n) = v.get("offline").and_then(crate::session::offline_count) {
                s.prefs.keep_offline = n;
            }
            s.apply_sync_prefs();
            let offline = if s.prefs.keep_offline == mailcraft_model::OFFLINE_ALL { json!("all") } else { json!(s.prefs.keep_offline) };
            Ok(json!({"messages": s.prefs.keep_messages, "offline": offline}))
        }).setting("keep_messages,keep_offline")
        .params(r#"{"messages"?: number (the newest of each folder kept; 0: all), "offline"?: number | "all" (of those, the newest downloaded in full)}"#),
        // A command of its own, as an organisation locks it on its own: with `account.keepMail`, a
        // lock on the other two greyed it out too, and refused reading them (found in review).
        CommandSpec::new("account.offlineSizeLimit", "Size limit for messages downloaded ahead", "File › Options › Mail", |s, v| {
            if let Some(n) = v.get("mb").and_then(crate::session::offline_mb) {
                s.prefs.keep_offline_mb = n;
            }
            s.apply_sync_prefs();
            Ok(json!({"mb": s.prefs.keep_offline_mb}))
        }).setting("keep_offline_mb")
        .params(r#"{"mb"?: number (the largest downloaded ahead, in MB, up to 64; 0: any size)}"#),
        CommandSpec::new("account.onlineOnly", "Online only", "File › Options › Mail", |s, v| {
            let id = p::req_str(v, "account")?;
            let mut c = s.config_of(id)?;
            c.online_only = p::bool(v, "on").unwrap_or(!c.online_only);
            s.update_account(c, None)?;
            let on = s.account(id).is_some_and(|a| a.config.keeps_online());
            Ok(json!({"account": id, "on": on}))
        })
        .params(r#"{"account": string, "on"?: bool (default: the other way; keep none of its mail on this computer, only in memory while MailCraft runs)}"#)
        // Turned on by an AI agent, what's kept only in MailCraft goes once it closes (found in
        // the twenty-second review: unasked).
        .asks(),
        // Issue #418: each account's own, as a work account's mail may want them and a home one's not.
        CommandSpec::new("account.readReceipt", "Ask for read receipts", "File › Options › Mail", |s, v| {
            let id = p::req_str(v, "account")?;
            let mut c = s.config_of(id)?;
            c.read_receipt = p::bool(v, "on").unwrap_or(!c.read_receipt);
            let on = c.read_receipt;
            s.update_account(c, None)?;
            Ok(json!({"account": id, "on": on}))
        })
        .params(r#"{"account": string, "on"?: bool (default: the other way; its new messages, replies and forwards start asking for a read receipt)}"#)
        // Turned on, every message from the account asks its recipients for a receipt (found in
        // the seventeenth review: unasked).
        .asks(),
        CommandSpec::new("account.checkEvery", "Check for new mail every", "File › Options › Mail", |s, v| {
            let id = p::req_str(v, "account")?;
            // Only when asked (issue #104).
            if p::bool(v, "byHand") == Some(true) {
                let mut c = s.config_of(id)?;
                if !c.has_server() {
                    return Err(CmdError::Params("that account has no server to look at".into()));
                }
                (c.check_every, c.check_by_hand) = (None, true);
                s.update_account(c, None)?;
                return Ok(json!({"account": id, "byHand": true}));
            }
            let minutes = p::u64(v, "minutes").ok_or_else(|| CmdError::Params("`minutes` is required (0: automatically)".into()))?;
            let minutes = u32::try_from(minutes).ok().filter(|m| *m <= mailcraft_model::MAX_CHECK_MINUTES);
            let Some(minutes) = minutes else {
                return Err(CmdError::Params(format!("`minutes` can be at most {}", mailcraft_model::MAX_CHECK_MINUTES)));
            };
            let mut c = s.config_of(id)?;
            if !c.has_server() {
                return Err(CmdError::Params("that account has no server to look at".into()));
            }
            (c.check_every, c.check_by_hand) = ((minutes > 0).then_some(minutes), false);
            s.update_account(c, None)?;
            Ok(json!({"account": id, "minutes": minutes}))
        })
        .params(r#"{"account": string, "minutes": number (0: as soon as the server says, or else every two minutes; up to a day) | "byHand": true (only when asked: Send / Receive on the account)}"#),
        CommandSpec::new("note.arrange", "Arrange notes", "Notes › Arrange by", |s, v| {
            s.prefs.notes_order = match p::req_str(v, "by")? {
                "modified" => crate::session::NotesOrder::Modified,
                "title" => crate::session::NotesOrder::Title,
                "color" => crate::session::NotesOrder::Color,
                other => return Err(CmdError::Params(format!("`by` is modified, title or color, not `{other}`"))),
            };
            Ok(json!({"by": p::req_str(v, "by")?}))
        }).agents_free(LOOKS).setting("notes_order")
        .params(r#"{"by": "modified"|"title"|"color"}"#),
        CommandSpec::new("view.readingOptions", "Reading pane options", "File › Options › Mail", |s, v| {
            if let Some(on) = p::bool(v, "markRead") {
                s.prefs.mark_read_on_open = on;
            }
            match p::str(v, "when") {
                Some("shown") => s.prefs.read_in_pane = crate::session::ReadInPane::Shown,
                Some("left") => s.prefs.read_in_pane = crate::session::ReadInPane::Left,
                Some(other) => return Err(CmdError::Params(format!("`when` is shown or left, not `{other}`"))),
                None => {}
            }
            if let Some(secs) = p::u64(v, "after") {
                s.prefs.read_after_secs = u32::try_from(secs.min(999)).unwrap_or(999);
            }
            let when = match s.prefs.read_in_pane {
                crate::session::ReadInPane::Shown => "shown",
                crate::session::ReadInPane::Left => "left",
            };
            Ok(json!({"markRead": s.prefs.mark_read_on_open, "when": when, "after": s.prefs.read_after_secs}))
        }).setting("mark_read_on_open,read_after_secs,read_in_pane")
        .params(r#"{"markRead"?: bool (in the reading pane at all; opening a message in its own window always does), "when"?: "shown"|"left" (when it's shown, or once another is chosen), "after"?: number (seconds shown first, with "shown")}"#),
        toggle!("view.animations", "Play animations", "File › Options › General", animations, r#"{"on"?: bool (none: switch)}"#).agents_free(LOOKS),
        toggle!(
            "view.remindersOnTop",
            "Reminders over other apps' windows",
            "File › Options › Calendar",
            reminders_on_top,
            r#"{"on"?: bool (none: switch; on, the Reminders window comes up over the app being worked in, without taking the keyboard)}"#
        ),
        toggle!(
            "calendar.askForFiles",
            "Ask where an opened calendar file goes",
            "File › Options › Calendar",
            ask_calendar_file,
            r#"{"on"?: bool (none: switch; on, opening a calendar file asks which of its events go to which calendar, when there's more than one; off, they go to the default calendar of the account on screen)}"#
        ),
        toggle!("view.photoLocation", "Send where photos were taken", "File › Options › Safety", keep_photo_location, r#"{"on"?: bool (none: switch; off, the place is taken out of attached photos as they're sent)}"#)
            // On, every photo sent says where it was taken (found in the seventeenth review:
            // unasked).
            .asks(),
        toggle!("view.cleanLinks", "Open links without their tracking", "File › Options › Safety", clean_links, r#"{"on"?: bool (none: switch; on, a link opens out of its redirect wrapper and without the tags naming the reader)}"#)
            // Off, a link opened reaches its tracker first (found in the seventeenth review:
            // unasked).
            .asks(),
        toggle!("view.autoPictures", "Show web pictures unless a message looks suspicious", "File › Options › Safety", auto_pictures, r#"{"on"?: bool (none: switch; on, a message whose sender the mail server confirmed shows its web pictures as it opens)}"#)
            .asks(),
        // Issue #276: each message asks, those that don't look suspicious load, or every one's.
        CommandSpec::new("view.webPictures", "Show web pictures", "File › Options › Safety", |s, v| {
            let load = p::req_str(v, "load")?;
            let (auto, all) = match load {
                "ask" => (false, false),
                "safe" => (true, false),
                "always" => (true, true),
                other => return Err(CmdError::Params(format!("`load` is ask, safe or always, not `{other}`"))),
            };
            s.prefs.auto_pictures = auto;
            s.prefs.all_pictures = all;
            Ok(json!({"load": load}))
        }).setting("auto_pictures")
        .params(r#"{"load": "ask"|"safe"|"always" (ask: each message asks; safe: a message whose sender the mail server confirmed shows them as it opens; always: every message but those in Junk and from blocked senders)}"#)
        .asks(),
        toggle!("view.messageNotes", "Notes about tracking and hidden text", "File › Options › Safety", message_notes, r#"{"on"?: bool (none: switch; off, a message's tracking pictures, links that report clicks and hidden text aren't said above it)}"#)
            // Off, what tracks the reader and hides from them goes unsaid (found in the
            // nineteenth review: unasked).
            .asks(),
        toggle!("view.checkRevocation", "Check whether certificates were withdrawn", "File › Options › Safety", check_revocation, r#"{"on"?: bool (none: switch; on, a signed message's certificate is checked with its authority as it's shown, which tells the authority)}"#)
            .asks(),
        CommandSpec::new("view.senderAddresses", "Show sender addresses in the message list", "File › Options › Safety", |s, v| {
            let show = p::req_str(v, "show")?;
            s.prefs.sender_addresses = crate::session::SenderAddresses::from_code(show)
                .ok_or_else(|| CmdError::Params(format!("`show` is always, strangers or never, not `{show}`")))?;
            Ok(json!({"show": s.prefs.sender_addresses.code()}))
        }).setting("sender_addresses")
        .params(r#"{"show": "always"|"strangers"|"never" (strangers: for senders who aren't contacts, written to or in the directory)}"#)
        // Never, a stranger's address behind a familiar name isn't shown (found in the
        // nineteenth review: unasked).
        .asks(),
        CommandSpec::new("view.externalTag", "Tag mail from outside the organisation", "File › Options › Safety", external_tag).setting("external_tag,org_domains").params(
            r#"{"on"?: bool (none: as it is), "domains"?: [string] | string (the organisation's domains, separated by commas or spaces; empty: those of your accounts, mail services left out)}"#,
        )
        // Off, or a domain taken for the organisation's, mail from outside it goes untagged
        // (found in the nineteenth review: unasked).
        .asks(),
        CommandSpec::new("view.trustSender", "Show pictures from a sender", "File › Options › Privacy", |s, v| {
            let who = p::req_str(v, "address")?.trim().to_ascii_lowercase();
            if !mailcraft_model::addr::is_valid_email(&who) {
                return Err(CmdError::Params(format!("`{who}` is not an email address")));
            }
            if p::bool(v, "on").unwrap_or(true) {
                s.prefs.trusted_senders.insert(who.clone());
            } else {
                s.prefs.trusted_senders.remove(&who);
            }
            Ok(json!({"trusted": s.prefs.trusted_senders.iter().collect::<Vec<_>>()}))
        }).setting("trusted_senders,auto_pictures")
        .params(r#"{"address": string, "on"?: bool}"#)
        .asks(),
    ]
}

/// The single-line list's columns (issue #345): one shown or hidden, one's width as dragged (or
/// back to its own), or every width back.
fn list_columns(s: &mut Session, v: &Value) -> CmdResult {
    let mut cols = s.prefs.list_columns.clone();
    if p::bool(v, "resetWidths") == Some(true) {
        cols.widths.clear();
    }
    if p::bool(v, "resetOrder") == Some(true) {
        cols.order.clear();
    }
    // Moved (issue #358): those named first, the rest after them as they stand.
    if let Some(order) = v.get("order") {
        let codes = order.as_array().ok_or_else(|| CmdError::Params("`order` is a list of columns".into()))?;
        let mut first = Vec::with_capacity(codes.len());
        for code in codes {
            let c = code.as_str().and_then(crate::ListColumn::from_code).ok_or_else(|| {
                CmdError::Params(format!(
                    "`{code}` in `order` isn't select, importance, attachment, from, subject, received, size, categories or flag"
                ))
            })?;
            first.push(c);
        }
        cols.reorder(&first);
    }
    let column = match p::str(v, "column") {
        Some(code) => Some(crate::ListColumn::from_code(code).ok_or_else(|| {
            CmdError::Params(format!("`{code}` isn't select, importance, attachment, from, subject, received, size, categories or flag"))
        })?),
        None => None,
    };
    if column.is_none() && (v.get("shown").is_some() || v.get("width").is_some()) {
        return Err(CmdError::Params("say which `column`".into()));
    }
    if let Some(c) = column {
        if let Some(shown) = v.get("shown") {
            let shown = shown.as_bool().ok_or_else(|| CmdError::Params("`shown` is true or false".into()))?;
            cols.show(c, shown);
            if cols.hidden.contains(&crate::ListColumn::From) && cols.hidden.contains(&crate::ListColumn::Subject) {
                return Err(CmdError::Params("From and Subject can't both be hidden".into()));
            }
        }
        match v.get("width") {
            None => {}
            Some(Value::Null) => {
                cols.widths.remove(&c);
            }
            Some(w) => {
                let w = crate::ListColumns::width_of(w).ok_or_else(|| CmdError::Params("`width` is a number of points, or null".into()))?;
                cols.widths.insert(c, w);
            }
        }
    }
    s.prefs.list_columns = cols.tidy();
    let c = &s.prefs.list_columns;
    let hidden: Vec<&str> = c.hidden.iter().map(|c| c.code()).collect();
    let widths: serde_json::Map<String, Value> = c.widths.iter().map(|(c, w)| (c.code().to_string(), json!(w))).collect();
    let order: Vec<&str> = c.ordered().into_iter().map(|c| c.code()).collect();
    Ok(json!({"hidden": hidden, "widths": widths, "order": order, "checkboxes": c.checkboxes}))
}

/// The External tag (issue #29): on or off, and the organisation's domains.
/// The organisation's domains `view.externalTag`'s params give, cleaned, each once; `None`:
/// none given.
fn org_domains_given(v: &Value) -> Result<Option<Vec<String>>, CmdError> {
    let Some(given) = v.get("domains").filter(|d| !d.is_null()) else { return Ok(None) };
    let words: Vec<String> = match given {
        Value::String(text) => text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).map(str::to_string).collect(),
        Value::Array(list) => list
            .iter()
            .map(|d| d.as_str().map(str::to_string).ok_or_else(|| CmdError::Params("`domains` lists domains as text".into())))
            .collect::<Result<_, _>>()?,
        _ => return Err(CmdError::Params("`domains` is a list of domains or a text".into())),
    };
    let mut domains: Vec<String> = Vec::new();
    for w in words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()) {
        let d = mailcraft_model::lookalike::clean_domain(w)
            .ok_or_else(|| CmdError::Params(format!("`{}` isn't a domain", w.chars().take(80).collect::<String>())))?;
        if !domains.contains(&d) {
            domains.push(d);
        }
    }
    const MOST: usize = 100;
    if domains.len() > MOST {
        return Err(CmdError::Params(format!("at most {MOST} domains")));
    }
    Ok(Some(domains))
}

impl Session {
    /// The domains `view.externalTag` with `params` would take for the organisation's that
    /// aren't now: mail from them is then no longer tagged as from outside it.
    pub fn org_domains_added(&self, params: &Value) -> Vec<String> {
        let now = self.org_domains_set();
        let given = org_domains_given(params).ok().flatten().unwrap_or_default();
        given.into_iter().filter(|d| !now.contains(d)).collect()
    }
}

fn external_tag(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(domains) = org_domains_given(v)? {
        s.prefs.org_domains = domains;
    }
    if let Some(on) = p::bool(v, "on") {
        s.prefs.external_tag = on;
    }
    let effective: Vec<String> = s.org_domains().into_iter().collect();
    Ok(json!({"on": s.prefs.external_tag, "domains": s.prefs.org_domains, "organisation": effective}))
}

pub(super) fn reading_pane(s: &mut Session, v: &Value) -> CmdResult {
    s.prefs.reading_pane = match p::req_str(v, "value")?.to_ascii_lowercase().as_str() {
        "right" => ReadingPane::Right,
        "bottom" => ReadingPane::Bottom,
        "off" => ReadingPane::Off,
        other => return Err(CmdError::Params(format!("unknown reading pane position `{other}`"))),
    };
    Ok(json!({"value": p::req_str(v, "value")?}))
}

/// A module's toolbar (issue #380): its buttons put in an order of the user's own, some taken off
/// or others added, or its own again; what it holds, and what it can.
fn toolbar(s: &mut Session, v: &Value) -> CmdResult {
    use crate::toolbar::{TOOLBAR_MAX, toolbar_items, toolbar_module, toolbar_shown};
    let code = p::req_str(v, "module")?;
    let module = toolbar_module(code)
        .ok_or_else(|| CmdError::Params(format!("`module` is \"mail\", \"calendar\", \"people\", \"tasks\" or \"notes\", not `{code}`")))?;
    let items = toolbar_items(module);
    if p::bool(v, "reset") == Some(true) {
        s.prefs.toolbars.remove(code);
    } else if let Some(given) = v.get("items") {
        let given = given.as_array().ok_or_else(|| CmdError::Params("`items` is a list of the toolbar's buttons' ids".into()))?;
        if given.len() > TOOLBAR_MAX {
            return Err(CmdError::Params(format!("a toolbar holds at most {TOOLBAR_MAX} buttons")));
        }
        let mut ids: Vec<String> = Vec::with_capacity(given.len());
        for id in given {
            let id = id
                .as_str()
                .filter(|id| items.iter().any(|i| i.id == *id))
                .ok_or_else(|| CmdError::Params(format!("`{id}` can't be on {code}'s toolbar: see `available`")))?;
            if !ids.iter().any(|i| i == id) {
                ids.push(id.to_string());
            }
        }
        // Its own buttons in their own order: nothing of the user's to keep.
        let own: Vec<&str> = items.iter().filter(|i| i.default).map(|i| i.id).collect();
        if ids.iter().map(String::as_str).eq(own) {
            s.prefs.toolbars.remove(code);
        } else {
            s.prefs.toolbars.insert(code.to_string(), ids);
        }
    }
    let shown: Vec<&str> = toolbar_shown(module, s.prefs.toolbars.get(code)).iter().map(|i| i.id).collect();
    let available: Vec<Value> = items.iter().map(|i| json!({"id": i.id, "label": i.label, "default": i.default})).collect();
    Ok(json!({"module": code, "items": shown, "own": !s.prefs.toolbars.contains_key(code), "available": available}))
}
