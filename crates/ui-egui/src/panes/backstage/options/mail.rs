//! Options' cards about mail: Reading (the panes, the list, marking read, where messages are
//! written), Mail kept on this computer, and Checking for new mail.

use super::*;

/// The buttons a message in the list shows under the pointer (issue #274: Archive among them),
/// each on or off, as many as a row has room for.
fn row_actions(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    use mailcraft_engine::{ROW_ACTIONS_MAX, RowAction};
    let chosen = &s.prefs.row_actions;
    let about = tf!("Shown when the pointer is over a message, up to {n}.", n = ROW_ACTIONS_MAX);
    setting_by(s, "options.rowActions", ui, t, false, tl!("Buttons on a message in the list"), Some(&about), |ui| {
        ui.horizontal_wrapped(|ui| {
            for a in RowAction::ALL {
                let mut on = chosen.contains(&a);
                let room = on || chosen.len() < ROW_ACTIONS_MAX;
                if ui.add_enabled(room, egui::Checkbox::new(&mut on, tl!(a.label()))).changed() {
                    let mut now: Vec<RowAction> = chosen.iter().copied().filter(|x| *x != a).collect();
                    if on {
                        now.push(a);
                    }
                    acts.push(Action::Run("options.rowActions", json!({"actions": RowAction::tidy(now)})));
                }
            }
        });
    });
}

/// The reading pane and the list, marking mail read, the windows messages are written in, and
/// plain text.
pub(super) fn reading(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    card(ui, t, tl!("Reading"), None, |ui| {
        setting_by(s, "view.readingPane", ui, t, true, tl!("Reading pane"), None, |ui| {
            let values = [(ReadingPane::Right, "right"), (ReadingPane::Bottom, "bottom"), (ReadingPane::Off, "off")];
            let now = values.iter().position(|(v, _)| *v == s.prefs.reading_pane).unwrap_or(0);
            if let Some(i) = widgets::segmented(ui, t, "reading-pane", &[tl!("Right"), tl!("Bottom"), tl!("Off")], now)
                && let Some((_, code)) = values.get(i)
            {
                acts.push(Action::Run("view.readingPane", json!({"value": code})));
            }
        });
        start_in(s, t, ui, acts);
        let switches = [
            (tl!("Group messages by conversation"), None, s.prefs.conversations, "view.conversations"),
            (tl!("Show a line of each message in the list"), None, s.prefs.show_preview, "view.preview"),
            (tl!("Compact list"), None, s.prefs.compact, "view.compact"),
            (tl!("Single-line list"), Some(tl!("One line a message: the sender, the subject and the time")), s.prefs.single_line, "view.singleLine"),
            (tl!("Show category names in the list"), None, s.prefs.category_names, "view.categoryNames"),
            (
                tl!("Tint messages in their category's colour"),
                Some(tl!("The first category's, when a message has several")),
                s.prefs.category_tint,
                "view.categoryTint",
            ),
            (tl!("Shade every other message"), None, s.prefs.striped_list, "view.stripedList"),
            (tl!("Show lines between messages"), None, s.prefs.message_lines, "view.messageLines"),
        ];
        for (label, about, on, cmd) in switches {
            switch_row(s, ui, t, false, Switch { label, about, on, cmd }, acts);
        }
        row_actions(s, t, ui, acts);
        // When the reading pane marks mail read, as Outlook's Reading Pane options: when shown
        // (after a wait), once another message is chosen, or not at all (only a message opened
        // in its own window is then).
        let on = s.prefs.mark_read_on_open;
        setting_by(
            s,
            "view.readingOptions",
            ui,
            t,
            false,
            tl!("Mark messages as read in the reading pane"),
            Some(tl!("A message opened in its own window (double-click) is always marked as read.")),
            |ui| {
                let mut v = on;
                if widgets::switch(ui, t, &mut v, tl!("Mark messages as read in the reading pane")).changed() {
                    acts.push(Action::Run("view.readingOptions", json!({"markRead": v})));
                }
            },
        );
        if on {
            // When, one drop-down (two radio buttons and a box for seconds, it was).
            setting(ui, t, false, tl!("Marked as read"), None, |ui| {
                let shown = s.prefs.read_in_pane == mailcraft_engine::ReadInPane::Shown;
                let secs = s.prefs.read_after_secs;
                let said = |shown: bool, secs: u32| match (shown, secs) {
                    (false, _) => tl!("When I choose another message").to_string(),
                    (true, 0) => tl!("As soon as it's shown").to_string(),
                    (true, 1) => tl!("1 second after it's shown").to_string(),
                    (true, n) => tf!("{n} seconds after it's shown", n = n),
                };
                let mut choices: Vec<(bool, u32)> = vec![(true, 0), (true, 5), (true, 15), (false, secs)];
                if shown && ![0, 5, 15].contains(&secs) {
                    choices.insert(3, (true, secs));
                }
                egui::ComboBox::from_id_salt("read-when").selected_text(said(shown, secs)).width(240.0).show_choices(ui, |ui| {
                    for (when, n) in choices {
                        let now = shown == when && (!when || secs == n);
                        if ui.selectable_label(now, said(when, n)).clicked() && !now {
                            let p = if when { json!({"when": "shown", "after": n}) } else { json!({"when": "left"}) };
                            acts.push(Action::Run("view.readingOptions", p));
                        }
                    }
                });
            });
            // The folders whose mail is left unread, from their own menus (issue #203).
            let left: Vec<String> = s.prefs.unread_folders.iter().filter_map(|r| s.folder(&r.account, &r.folder)).map(crate::i18n::folder).collect();
            // None: nothing at all (an indent with nothing in it drew a speck and an empty line).
            if !left.is_empty() {
                ui.indent("read-when", |ui| {
                    let names = left.join(", ");
                    ui.label(
                        egui::RichText::new(tf!("Not in {folders}: a folder's right-click menu turns it off and on.", folders = names))
                            .color(t.faint)
                            .small(),
                    );
                });
                ui.add_space(8.0);
            }
        }
        // Every message as plain text, as Outlook's own setting for all mail: here, out of the
        // way, and View › Plain text; one message's More actions (⋯) and Show formatted switch
        // that message alone.
        setting_by(
            s,
            "view.html",
            ui,
            t,
            false,
            tl!("Read all mail as plain text"),
            Some(tl!("Formatting, colours and pictures are left out. Show formatted, above a message, shows that one as it was sent.")),
            |ui| {
                let mut v = !s.prefs.show_html;
                if widgets::switch(ui, t, &mut v, tl!("Read all mail as plain text")).changed() {
                    acts.push(Action::Run("view.html", json!({"on": !v})));
                }
            },
        );
    });
    writing(s, t, ui, acts);
}

/// How messages are written: in a window or the reading pane, spelling, the font, Ctrl+Enter
/// and Undo Send (they were in the Reading card).
fn writing(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    card(ui, t, tl!("Writing"), None, |ui| {
        let windows = [
            (tl!("Write new messages in a window of their own"), s.prefs.new_mail_window, "view.newMailWindow"),
            (tl!("Write replies and forwards in a window of their own"), s.prefs.reply_window, "view.replyWindow"),
            (tl!("Close a message's window when replying or forwarding from it"), s.prefs.reply_closes_window, "view.replyClosesWindow"),
        ];
        for (i, (label, on, cmd)) in windows.into_iter().enumerate() {
            switch_row(s, ui, t, i == 0, Switch { label, about: None, on, cmd }, acts);
        }
        // Issue #174: in the interface's language, which says when it has no dictionary here.
        let lang = crate::rich_edit::spelling::language();
        let missing = (!crate::rich_edit::spelling::has_dictionary(lang))
            .then(|| tf!("There's no spelling dictionary for {language} on this computer.", language = crate::i18n::current().name()));
        let about = missing.as_deref().unwrap_or(tl!("Misspelled words are underlined in red. Right-click one for suggestions."));
        switch_row(
            s,
            ui,
            t,
            false,
            Switch { label: tl!("Check spelling as you type"), about: Some(about), on: s.prefs.spelling, cmd: "options.spelling" },
            acts,
        );
        compose_font(s, t, ui, acts);
        compose_size(s, t, ui, acts);
        // Issue #305: HTML with nothing formatted too, for a signature the server adds as HTML.
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("Compose messages in HTML"),
                about: Some(tl!("Messages go as HTML even with nothing formatted, so a signature your mail server adds keeps its formatting.")),
                on: s.prefs.compose_html,
                cmd: "options.composeHtml",
            },
            acts,
        );
        // Issue #354: off, a signature goes in without its `-- ` line, as Outlook puts one in.
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("Put a line above signatures"),
                about: Some(tl!("Signatures start with the “-- ” line that tells mail programs where one begins.")),
                on: s.prefs.signature_line,
                cmd: "options.signatureLine",
            },
            acts,
        );
        // Issues #575 and #572: what a reply has over and beside the original.
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("One line above the original in replies"),
                about: Some(tl!("Replies say when the message was sent and who wrote it, in place of From, Sent, To and Subject.")),
                on: s.prefs.reply_one_line,
                cmd: "options.replyOneLine",
            },
            acts,
        );
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("Mark the original in replies"),
                about: Some(tl!("The original has a line at its left. Press Enter in it to write between its paragraphs.")),
                on: s.prefs.reply_quoted,
                cmd: "options.replyQuoted",
            },
            acts,
        );
        // Issue #406: held before sending when the text says a file goes and none does.
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("Remind me of attachments I mention"),
                about: Some(tl!("A message that says something is attached, such as “see attached”, asks before it's sent with nothing attached.")),
                on: s.prefs.attachment_reminder,
                cmd: "options.attachmentReminder",
            },
            acts,
        );
        // Issue #497, and discussion 565.
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("Send a copy of every message to me"),
                about: Some(tl!("Each message you send also goes to the address it's from, in Bcc")),
                on: s.prefs.bcc_myself,
                cmd: "options.bccMyself",
            },
            acts,
        );
        switch_row(
            s,
            ui,
            t,
            false,
            Switch {
                label: tl!("Keep replies with the message they answer"),
                about: Some(tl!(
                    "A reply to a message in one of your folders goes in that folder, not in Sent Items. Replies to mail in the Inbox stay in Sent Items."
                )),
                on: s.prefs.replies_in_folder,
                cmd: "options.repliesInFolder",
            },
            acts,
        );
        // Issue #115: Ctrl+Enter sends at once only when that's chosen.
        setting_by(s, "options.ctrlEnter", ui, t, false, tl!("Ctrl+Enter in a message"), None, |ui| {
            use mailcraft_engine::CtrlEnter;
            let ways = [CtrlEnter::Ask, CtrlEnter::Send, CtrlEnter::Nothing];
            let now = ways.iter().position(|w| *w == s.prefs.ctrl_enter).unwrap_or(0);
            if let Some(i) = widgets::segmented(ui, t, "ctrl-enter", &[tl!("Ask first"), tl!("Send"), tl!("Do nothing")], now)
                && let Some(w) = ways.get(i)
            {
                acts.push(Action::Run("options.ctrlEnter", json!({"does": w})));
            }
        });
        // Issue #135: a message sent waits this long in the Outbox, so it can be taken back.
        setting_by(
            s,
            "options.undoSend",
            ui,
            t,
            false,
            tl!("Undo send"),
            Some(tl!("A message you send waits this long in the Outbox, with Undo, before it goes.")),
            |ui| {
                const WAITS: [u32; 5] = [0, 5, 10, 20, 30];
                let labels: Vec<String> = WAITS.iter().map(|n| if *n == 0 { tl!("Off").to_string() } else { tf!("{n} s", n = n) }).collect();
                let shown: Vec<&str> = labels.iter().map(String::as_str).collect();
                let now = WAITS.iter().position(|n| *n == s.prefs.undo_send_secs).unwrap_or(0);
                if let Some(i) = widgets::segmented(ui, t, "undo-send", &shown, now)
                    && let Some(n) = WAITS.get(i)
                {
                    acts.push(Action::Run("options.undoSend", json!({"seconds": n})));
                }
            },
        );
        // Issue #327: a message being written is saved in Drafts this often while it changes, as
        // Outlook saves items not sent (every 3 minutes unless set). A number an organisation set
        // that isn't among these is shown among them.
        setting_by(
            s,
            "options.saveDrafts",
            ui,
            t,
            false,
            tl!("Save drafts as you write"),
            Some(tl!("A message being written is saved in Drafts this often while it changes")),
            |ui| {
                let now = s.prefs.save_drafts_minutes.min(mailcraft_engine::SAVE_DRAFTS_MAX);
                let mut every = vec![0u32, 1, 3, 5, 10];
                if !every.contains(&now) {
                    every.push(now);
                    every.sort_unstable();
                }
                let labels: Vec<String> = every.iter().map(|n| if *n == 0 { tl!("Off").to_string() } else { tf!("{n} min", n = n) }).collect();
                let shown: Vec<&str> = labels.iter().map(String::as_str).collect();
                let at = every.iter().position(|n| *n == now).unwrap_or(0);
                if let Some(i) = widgets::segmented(ui, t, "save-drafts", &shown, at)
                    && let Some(n) = every.get(i)
                {
                    acts.push(Action::Run("options.saveDrafts", json!({"minutes": n})));
                }
            },
        );
    });
}

/// The size limits offered for messages downloaded ahead, in MB, No limit (0) last; with `now`
/// among them when it's another (set from the CLI or by an organisation), so the drop-down says
/// it (the nearest choice was shown as chosen).
fn size_limits(now: u32) -> Vec<u32> {
    let mut v = vec![2, 5, 10, 20];
    if now != 0 && !v.contains(&now) {
        v.push(now);
        v.sort_unstable();
    }
    v.push(0);
    v
}

/// A size limit as it's written: whole megabytes ("20 MB", as the changelog and docs say; "20.0
/// MB", as `human_size` writes a file's size, it was), or No limit.
fn size_limit(mb: u32) -> String {
    if mb == 0 { tl!("No limit").to_string() } else { format!("{} MB", crate::i18n::number(u64::from(mb))) }
}

/// How much mail is kept on this computer, as Outlook's "Mail to keep offline".
pub(super) fn kept(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    card(
        ui,
        t,
        tl!("Mail kept on this computer"),
        Some(tl!("New mail always comes in. Older mail past these stays on the server; the rest of each message is downloaded when it's opened.")),
        |ui| {
            // Said as the language writes numbers (in English in every one, it was), and what the
            // numbers count in the setting's name.
            setting_by(s, "account.keepMail", ui, t, true, tl!("Messages kept from each folder"), None, |ui| {
                let values = [1000u32, 5000, 20000, 0];
                let now = values.iter().position(|v| *v == s.prefs.keep_messages).unwrap_or(0);
                let shown: Vec<String> = values[..3].iter().map(|v| crate::i18n::number(u64::from(*v))).collect();
                let labels = [shown[0].as_str(), shown[1].as_str(), shown[2].as_str(), tl!("All")];
                if let Some(i) = widgets::segmented(ui, t, "keep", &labels, now)
                    && let Some(n) = values.get(i)
                {
                    acts.push(Action::Run("account.keepMail", json!({"messages": n})));
                }
            });
            setting_by(s, "account.keepMail", ui, t, false, tl!("Messages downloaded in full to read offline"), None, |ui| {
                let all = mailcraft_engine::model::OFFLINE_ALL;
                let values = [40u32, 200, 1000, all];
                let now = values.iter().position(|v| *v == s.prefs.keep_offline).unwrap_or(0);
                let shown: Vec<String> = values[..3].iter().map(|v| crate::i18n::number(u64::from(*v))).collect();
                let labels = [shown[0].as_str(), shown[1].as_str(), shown[2].as_str(), tl!("All")];
                if let Some(i) = widgets::segmented(ui, t, "offline", &labels, now)
                    && let Some(&n) = values.get(i)
                {
                    let n = if n == all { json!("all") } else { json!(n) };
                    acts.push(Action::Run("account.keepMail", json!({"offline": n})));
                }
            });
            // Five choices and more: a drop-down (segments are for two to four).
            let about = tl!("Larger messages are downloaded when opened.");
            setting_by(s, "account.offlineSizeLimit", ui, t, false, tl!("Size limit for messages downloaded ahead"), Some(about), |ui| {
                let now = s.prefs.keep_offline_mb;
                let choices = size_limits(now);
                let r = egui::ComboBox::from_id_salt("offline-mb")
                    .width(120.0)
                    .selected_text(size_limit(now))
                    .show_choices(ui, |ui| {
                        for &mb in &choices {
                            if ui.selectable_label(now == mb, size_limit(mb)).clicked() && now != mb {
                                acts.push(Action::Run("account.offlineSizeLimit", json!({"mb": mb})));
                            }
                        }
                    })
                    .response
                    // The setting's name is beside it in the row, which doesn't hand it on.
                    .accessible_name(tl!("Size limit for messages downloaded ahead"));
                let mut at = now;
                crate::drop_down::keys(ui, &r, &mut at, &choices);
                if at != now {
                    acts.push(Action::Run("account.offlineSizeLimit", json!({"mb": at})));
                }
            });
            // Issue #4: an account kept online only has none of its mail here.
            let servers: Vec<&mailcraft_engine::model::AccountConfig> =
                s.accounts.iter().map(|a| &a.config).filter(|c| c.can_be_online_only()).collect();
            for (i, c) in servers.iter().enumerate() {
                let label = tf!("Online only: {email}", email = c.email);
                setting_by(s, "account.onlineOnly", ui, t, false, &label, (i == 0).then(crate::dialogs::online_only_about), |ui| {
                    let mut on = c.keeps_online();
                    if widgets::switch(ui, t, &mut on, &label).changed() {
                        acts.push(Action::Run("account.onlineOnly", json!({"account": c.id, "on": on})));
                    }
                });
            }
        },
    );
}

/// How often each account looks for new mail (issue #58: each account its own). Not in the
/// browser, which waits on its server's own news.
pub(super) fn checking(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let checked: Vec<&mailcraft_engine::model::AccountConfig> = s.accounts.iter().map(|a| &a.config).filter(|c| !c.is_local()).collect();
    if s.jmap_only || checked.is_empty() {
        return;
    }
    let about = tl!(
        "Automatically gets new mail as soon as the server says there's some, where a server can, and otherwise looks every two minutes. With a set time, an account looks only then. Mail you send goes at once, and Send / Receive looks right away."
    );
    card(ui, t, tl!("Checking for new mail"), Some(about), |ui| {
        for (i, c) in checked.iter().enumerate() {
            setting_by(s, "account.checkEvery", ui, t, i == 0, &c.email, None, |ui| {
                let now = c.check_every.unwrap_or(0);
                let word = |m: u32| match m {
                    0 => tl!("Automatically").to_string(),
                    1 => tl!("Every minute").to_string(),
                    m => tf!("Every {n} minutes", n = m),
                };
                // Only when asked (issue #104): Send / Receive on the account.
                let shown = if c.check_by_hand { tl!("Only when I ask").to_string() } else { word(now) };
                let r = egui::ComboBox::from_id_salt(("check-every", c.id.as_str()))
                    .width(170.0)
                    .selected_text(shown)
                    .show_choices(ui, |ui| {
                        for m in [0u32, 5, 10, 15, 30, 60] {
                            if ui.selectable_label(m == now && !c.check_by_hand, word(m)).clicked() && (m != now || c.check_by_hand) {
                                acts.push(Action::Run("account.checkEvery", json!({"account": c.id, "minutes": m})));
                            }
                        }
                        if ui
                            .selectable_label(c.check_by_hand, tl!("Only when I ask"))
                            .on_hover_text(tl!("Send / Receive on the account looks; Send / Receive for all leaves it out"))
                            .clicked()
                            && !c.check_by_hand
                        {
                            acts.push(Action::Run("account.checkEvery", json!({"account": c.id, "byHand": true})));
                        }
                    })
                    .response
                    // The row's name, the account's address, under the card's Checking for new mail.
                    .accessible_name(c.email.as_str());
                // Minutes, then by hand (None).
                let choices = [Some(0u32), Some(5), Some(10), Some(15), Some(30), Some(60), None];
                let was = if c.check_by_hand { None } else { Some(now) };
                let mut at = was;
                crate::drop_down::keys(ui, &r, &mut at, &choices);
                if at != was {
                    let p = match at {
                        Some(m) => json!({"account": c.id, "minutes": m}),
                        None => json!({"account": c.id, "byHand": true}),
                    };
                    acts.push(Action::Run("account.checkEvery", p));
                }
            });
        }
    });
}

/// Which accounts' mail asks for a read receipt (issue #418: each account its own, as a work
/// account's may and a home one's not), as each message's Options can.
pub(super) fn receipts(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let sending: Vec<&mailcraft_engine::model::AccountConfig> =
        s.accounts.iter().map(|a| &a.config).filter(|c| s.send_block(&c.id).is_none()).collect();
    if sending.is_empty() {
        return;
    }
    let about =
        tl!("New messages, replies and forwards from these accounts ask for a read receipt. You can turn it off for one message as you write it.");
    card(ui, t, tl!("Read receipts"), Some(about), |ui| {
        for (i, c) in sending.iter().enumerate() {
            setting_by(s, "account.readReceipt", ui, t, i == 0, &c.email, None, |ui| {
                let mut on = c.read_receipt;
                if widgets::switch(ui, t, &mut on, &c.email).changed() {
                    acts.push(Action::Run("account.readReceipt", json!({"account": c.id, "on": on})));
                }
            });
        }
    });
}

/// What opens at the start (issue #172), as Outlook's "Start Outlook in this folder": the first
/// account's Inbox, All Inboxes, the folder open last, or any account's folder.
fn start_in(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    use mailcraft_engine::StartIn;
    let folder_name = |account: &str, folder: &str| -> Option<String> {
        let a = s.account(account)?;
        let f = a.folders.iter().find(|f| f.path == folder)?;
        let feeds = crate::feeds::heading(a);
        let who = if a.config.email.is_empty() { a.config.name.as_str() } else { a.config.email.as_str() };
        let who = feeds.as_deref().unwrap_or(who);
        Some(format!("{who} › {}", crate::i18n::folder(f)))
    };
    let shown = match &s.prefs.start_in {
        StartIn::FirstInbox => tl!("The first account's Inbox").to_string(),
        StartIn::AllInboxes => tl!("All Inboxes").to_string(),
        StartIn::Last => tl!("The folder open last").to_string(),
        StartIn::Folder { account, folder } => folder_name(account, folder).unwrap_or_else(|| tl!("The first account's Inbox").to_string()),
    };
    setting_by(s, "options.startIn", ui, t, false, tl!("Start in"), Some(tl!("What opens when MailCraft starts")), |ui| {
        let r = egui::ComboBox::from_id_salt("start-in")
            .width(260.0)
            .height(400.0)
            .selected_text(shown)
            .show_choices(ui, |ui| {
                for (open, label) in [("firstInbox", "The first account's Inbox"), ("allInboxes", "All Inboxes"), ("last", "The folder open last")] {
                    let on = matches!(
                        (&s.prefs.start_in, open),
                        (StartIn::FirstInbox, "firstInbox") | (StartIn::AllInboxes, "allInboxes") | (StartIn::Last, "last")
                    );
                    if ui.selectable_label(on, tl!(label)).clicked() {
                        acts.push(Action::Run("options.startIn", json!({"open": open})));
                    }
                }
                for a in s.accounts.iter().filter(|a| !a.folders.is_empty()) {
                    ui.separator();
                    for f in &a.folders {
                        let on = matches!(&s.prefs.start_in, StartIn::Folder { account, folder } if *account == a.config.id && *folder == f.path);
                        let Some(name) = folder_name(&a.config.id, &f.path) else { continue };
                        if ui.selectable_label(on, name).clicked() {
                            acts.push(Action::Run("options.startIn", json!({"open": "folder", "account": a.config.id, "folder": f.path})));
                        }
                    }
                }
            })
            .response
            // The setting's name is beside it in the row, which doesn't hand it on.
            .accessible_name(tl!("Start in"));
        let mut choices = vec![StartIn::FirstInbox, StartIn::AllInboxes, StartIn::Last];
        for a in s.accounts.iter().filter(|a| !a.folders.is_empty()) {
            choices.extend(
                a.folders
                    .iter()
                    .filter(|f| folder_name(&a.config.id, &f.path).is_some())
                    .map(|f| StartIn::Folder { account: a.config.id.clone(), folder: f.path.clone() }),
            );
        }
        let mut at = s.prefs.start_in.clone();
        crate::drop_down::keys(ui, &r, &mut at, &choices);
        if at != s.prefs.start_in
            && let Ok(p) = serde_json::to_value(&at)
        {
            acts.push(Action::Run("options.startIn", p));
        }
    });
}

/// The size new messages are written in (issue #267), with their font: one the message's size
/// box offers, MailCraft's own 11 points unless chosen.
fn compose_size(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    use mailcraft_engine::mime::rich::{DEFAULT_SIZE, SIZES};
    let about = tl!("New messages, replies and forwards are written in it. Text you set a size on keeps its own.");
    setting_by(s, "options.composeSize", ui, t, false, tl!("Font size for new messages"), Some(about), |ui| {
        let now = s.prefs.compose_size.unwrap_or(DEFAULT_SIZE);
        let r = egui::ComboBox::from_id_salt("compose-size")
            .width(60.0)
            .selected_text(now.to_string())
            .show_choices(ui, |ui| {
                for z in SIZES {
                    if ui.selectable_label(now == z, z.to_string()).clicked() {
                        acts.push(Action::Run("options.composeSize", json!({"size": z})));
                    }
                }
            })
            .response
            // The setting's name is beside it in the row, which doesn't hand it on.
            .accessible_name(tl!("Font size for new messages"));
        let mut at = now;
        crate::drop_down::keys(ui, &r, &mut at, &SIZES);
        if at != now {
            acts.push(Action::Run("options.composeSize", json!({"size": at})));
        }
    });
}

/// The font new messages are written in (issue #166), as Outlook's "New mail messages" font:
/// MailCraft's own, or any installed on the computer (none offered in the browser, nor the row).
fn compose_font(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let families = crate::mail_fonts::families();
    if families.is_empty() {
        return;
    }
    let about = tl!("New messages, replies and forwards are written in it. Text you set a font on keeps its own.");
    setting_by(s, "options.composeFont", ui, t, false, tl!("Font for new messages"), Some(about), |ui| {
        let now = s.prefs.compose_font.clone();
        let r = egui::ComboBox::from_id_salt("compose-font")
            .width(220.0)
            .height(360.0)
            .selected_text(now.clone().unwrap_or_else(|| tl!("Default font").to_string()))
            .truncate()
            .show_choices(ui, |ui| {
                if ui.selectable_label(now.is_none(), tl!("Default font")).clicked() {
                    acts.push(Action::Run("options.composeFont", json!({"font": null})));
                }
                for f in families.iter() {
                    let on = now.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(f));
                    if ui.selectable_label(on, f.as_str()).clicked() {
                        acts.push(Action::Run("options.composeFont", json!({"font": f})));
                    }
                }
            })
            .response
            // The setting's name is beside it in the row, which doesn't hand it on.
            .accessible_name(tl!("Font for new messages"));
        let choices: Vec<Option<String>> = std::iter::once(None).chain(families.iter().cloned().map(Some)).collect();
        let mut at = now.clone();
        crate::drop_down::keys(ui, &r, &mut at, &choices);
        if at != now {
            acts.push(Action::Run("options.composeFont", json!({"font": at})));
        }
    });
}
