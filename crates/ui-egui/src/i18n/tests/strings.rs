//! Every interface string, gathered from the UI's code and what it looks up.

use std::collections::BTreeSet;

/// The UI crate's own Rust files, read from disk.
pub(super) fn ui_sources() -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<std::path::PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for p in paths {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                // `i18n/` too: the meeting mail's words are there (`mail.rs`).
                if name != "tests" {
                    walk(&p, out);
                }
            // Not `screens.rs`: what it writes is made-up content the dialogs are filled with for
            // screenshots (an error a server sent, a file's name), never the interface's wording.
            } else if name.ends_with(".rs") && name != "tests.rs" && name != "screens.rs" {
                out.push(std::fs::read_to_string(&p).unwrap_or_default());
            }
        }
    }
    let mut out = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
    assert!(out.len() > 20, "the UI's sources weren't found");
    out
}

/// Every interface string: literals in the UI code (`tl!`, `tf!` and the helpers that translate
/// their label), the names the model hands up, and whatever a tour of the interface looks up.
pub(crate) fn interface_strings() -> BTreeSet<String> {
    // Every UI source file, wherever it sits (a file split into a folder stays covered); tests
    // and the catalogs' own code left out.
    let sources = ui_sources();
    // (prefix, which string literals after it are interface text)
    let prefixes: [(&str, &[usize]); 33] = [
        ("tl!(", &[0]),
        ("tf!(", &[0]),
        ("tool_button(ui, Icon::", &[0]),
        ("accent_button(ui, Icon::", &[0]),
        ("pill_button(ui, Icon::", &[0]),
        ("bar_icon_button(ui, ", &[0]),
        ("tiny_icon_button(ui, Icon::", &[0]),
        ("title(ui, t, ", &[0]),
        ("buttons(ui, t, ", &[0]),
        ("primary_button(ui, ", &[0]),
        ("secondary_button(ui, ", &[0]),
        ("dialog_button(ui, widgets::ButtonKind::Danger, ", &[0]),
        ("secondary(ui, ", &[0]),
        ("icon_action(ui, Icon::", &[0]),
        ("menu_tool_button(ui, Icon::", &[0]),
        ("split_arrow(ui, ", &[0]),
        ("label_over(ui, t, ", &[0]),
        ("label_over(ui, &Tokens::of(ui), ", &[0]),
        ("icon_more(ui, ", &[0]),
        ("row(ui, t, Icon::", &[0]),
        ("section(ui, t, ", &[0]),
        ("empty(ui, &t, ", &[0]),
        ("label(ui, ", &[0]),
        ("field(ui, &t, ", &[0, 1]),
        ("recipient_field(ui, st, ", &[1, 2]),
        ("tile(ui, t, Icon::", &[0, 1, 2]),
        ("rail_item(ui, &t, Icon::", &[0]),
        ("heading(ui, ", &[0]),
        ("group(ui, ", &[0]),
        ("check(ui, s.prefs.", &[0]),
        ("disclosure(ui, t, ", &[0]),
        // A form's labels: `form_row(ui, t, true, Some(Icon::Clock), "Starts", |ui|`.
        ("form_row(ui, t, ", &[0]),
        // Labels in tables of buttons drawn in a loop: `(Icon::Send, "Sent to", "to:")`.
        ("(Icon::", &[0]),
    ];
    let mut out = BTreeSet::new();
    for src in sources.iter().map(String::as_str) {
        for (p, which) in prefixes {
            let mut rest = src;
            while let Some(i) = rest.find(p) {
                rest = &rest[i + p.len()..];
                // String literals up to the end of the line (the next line, when rustfmt put the
                // text there).
                let mut line = &rest[..rest.find('\n').unwrap_or(rest.len())];
                if line.trim().is_empty()
                    && let Some(next) = rest.get(line.len() + 1..)
                {
                    line = &next[..next.find('\n').unwrap_or(next.len())];
                }
                let mut lits: Vec<String> = Vec::new();
                let mut chars = line.chars();
                while let Some(c) = chars.next() {
                    if c != '"' {
                        continue;
                    }
                    let mut lit = String::new();
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                if let Some(e) = chars.next() {
                                    lit.push(if e == 'n' { '\n' } else { e });
                                }
                            }
                            '"' => break,
                            c => lit.push(c),
                        }
                    }
                    lits.push(lit);
                }
                for &w in which {
                    if let Some(l) = lits.get(w)
                        && l.chars().filter(|c| c.is_alphabetic()).count() >= 2
                        && !l.starts_with("mail.")
                        && !l.starts_with("compose.")
                    {
                        out.insert(l.clone());
                    }
                }
            }
        }
    }
    use mailcraft_engine::model::dates::DateGroup;
    use mailcraft_engine::model::organize::SnoozeUntil;
    for g in [
        DateGroup::Today,
        DateGroup::Yesterday,
        DateGroup::ThisWeek(0),
        DateGroup::ThisWeek(1),
        DateGroup::ThisWeek(2),
        DateGroup::ThisWeek(3),
        DateGroup::ThisWeek(4),
        DateGroup::ThisWeek(5),
        DateGroup::ThisWeek(6),
        DateGroup::LastWeek,
        DateGroup::TwoWeeksAgo,
        DateGroup::ThreeWeeksAgo,
        DateGroup::ThisMonth,
        DateGroup::LastMonth,
        DateGroup::Older,
        DateGroup::Future,
    ] {
        out.insert(g.label().to_string());
    }
    use mailcraft_engine::model::FolderRole;
    for r in [FolderRole::Inbox, FolderRole::Drafts, FolderRole::Sent, FolderRole::Archive, FolderRole::Junk, FolderRole::Trash] {
        out.extend(r.label().map(str::to_string));
    }
    for f in mailcraft_engine::ListFilter::EVERY {
        out.insert(f.label().to_string());
    }
    for p in SnoozeUntil::ALL {
        out.insert(p.label().to_string());
    }
    for a in mailcraft_engine::Arrange::ALL {
        out.insert(a.label().to_string());
    }
    for a in mailcraft_engine::RowAction::ALL {
        out.insert(a.label().to_string());
    }
    for c in mailcraft_engine::ListColumn::ALL {
        out.insert(c.label().to_string());
    }
    // What can be on each module's toolbar, as Customize toolbar lists them (issue #380).
    for (m, _) in mailcraft_engine::toolbar::TOOLBAR_MODULES {
        out.extend(mailcraft_engine::toolbar::toolbar_items(m).iter().map(|i| i.label.to_string()));
    }
    // Every command's name: Keyboard shortcuts lists what each key does (issue #414), and the
    // "An AI agent asks" window, Options › AI agents and the screen reader name a command (#474).
    out.extend(mailcraft_engine::cmd::registry().all().iter().map(|c| c.label.to_string()));
    // Every refusal `sign_in_address` gives for a pasted sign-in address.
    out.extend(["", &"x".repeat(20_000), "?code=c", "?state=s"].into_iter().filter_map(|bad| mailcraft_engine::model::sign_in_address(bad).err()));
    out.extend(mailcraft_engine::ARRANGE_HEADINGS.map(str::to_string));
    out.insert(mailcraft_engine::PINNED_HEADING.to_string());
    // What a printed event, contact, task or list says (issue #329).
    out.extend(mailcraft_engine::PRINT_WORDS.iter().map(|s| s.to_string()));
    // The forms' labels, those given to a row by a variable too (a contact's emails and phones).
    out.extend(crate::pim_dialogs::ICON_FORM_LABELS.iter().chain(&crate::pim_dialogs::CONTACT_FORM_LABELS).map(|s| s.to_string()));
    // The message editor's ribbon and dialogs; labels chosen at run time.
    for s in [
        "Ignore the conversation",
        "Minimize the folder pane",
        "Save as",
        "Save attachments",
        "Exit",
        "Show the folder pane",
        "Stop ignoring the conversation",
        "Bold (Ctrl+B)",
        "Italic (Ctrl+I)",
        "Underline (Ctrl+U)",
        "Strikethrough",
        "Text highlight color",
        "Font color",
        "No color",
        "Automatic",
        "Bullets (Ctrl+Shift+L)",
        "Numbering",
        "Decrease indent (Ctrl+Shift+T)",
        "Increase indent (Ctrl+T)",
        "Align left (Ctrl+L)",
        "Center (Ctrl+E)",
        "Align right (Ctrl+R)",
        "Clear all formatting (Ctrl+Space)",
        "Address book",
        "Attach file",
        "Link",
        "Pictures",
        "To ->",
        "Cc ->",
        "Bcc ->",
        "All addresses",
        "Contacts",
        "Yes",
        "No",
    ] {
        out.insert(s.to_string());
    }
    for c in mailcraft_engine::model::organize::default_categories() {
        out.insert(c.name);
    }
    // MailCraft's own words for a refusal, said whole wherever they're found in an error.
    out.insert(mailcraft_engine::model::DRAFT_NOT_ENCRYPTED.to_string());
    out.insert(mailcraft_engine::model::DRAFT_NO_KEY.to_string());
    out.insert(mailcraft_engine::model::DRAFT_KEY_NOT_READY.to_string());
    out.insert(mailcraft_engine::model::DRAFT_NOT_KEPT.to_string());
    out.insert(mailcraft_engine::model::DRAFTS_HELD.to_string());
    for w in [
        "Mon",
        "Tue",
        "Wed",
        "Thu",
        "Fri",
        "Sat",
        "Sun",
        "Jan",
        "Feb",
        "Mar",
        "Apr",
        "May",
        "Jun",
        "Jul",
        "Aug",
        "Sep",
        "Oct",
        "Nov",
        "Dec",
        "{time} AM",
        "{time} PM",
        "{hour} AM",
        "{hour} PM",
        "All Inboxes",
        "Outbox",
        "Picture",
        "Video",
        "Audio",
        "Text",
        "Archive",
        "Document",
        "File",
        "Home",
        "View",
        "Right",
        "Bottom",
        "Off",
        "System",
        "Light",
        "Dark",
        "Focused",
        "Other",
        "Message sent",
        "Draft saved",
        "Saved in the Outbox: it will be sent when you're back online",
        "Calendar and contacts couldn't be read: changes to them won't be saved",
        "Your rules couldn't be read: changes to them won't be saved",
        "Snoozed mail couldn't be read: changes to it won't be saved",
        "What replies waiting in the Outbox answer couldn't be read: that mail may not be marked as answered",
        "Opened as a PDF: print it from the viewer",
        "Reply",
        "Reply all",
        "Forward",
        "Reply (Ctrl+R)",
        "Reply all (Ctrl+Shift+R)",
        "Forward (Ctrl+F)",
        "Mark read",
        "Mark unread",
        "Not junk",
        "Report junk",
        "Unpin",
        "Pin",
        "Public Folders",
        "Blue",
        "Green",
        "Pink",
        "Yellow",
        "White",
        "Cards",
        "Phone list",
        "Full name",
        "Company",
        "Job title",
        "Email",
        "Phone",
        "Cut",
        "Copy",
        "Paste",
        "Paste as plain text",
        "Select all",
        "Link…",
        "Edit link…",
        "Open link",
        "Remove link",
        "Clear formatting",
        "Edit link",
        "Insert link",
        "In 1 hour",
        "Tomorrow morning",
        "Monday morning",
        "Today",
        "Tomorrow",
        "This week",
        "Next week",
        "Always move to Focused",
        "Always move to Other",
        "Messages in this conversation",
        "Messages from sender",
        "Delete all",
        "More actions",
        "Sending…",
        "Send",
        "Rename",
        "Create",
        "Rename folder",
        "New folder",
        "Edit rule",
        "New rule",
        "Remove from Favorites",
        "Show in Favorites",
        "Mark as unread",
        "Mark as read",
        "Unflag",
        "Flag",
        "Sign in again…",
        "Password…",
        "From contains",
        "To or Cc contains",
        "Subject contains",
        "Sender, recipients or subject contain",
        "Has attachments",
        "MailCraft – Sample mailbox",
        // The File page: lists and calls laid out over several lines.
        "Info",
        "Options",
        "About",
        "Back",
        "Sample mailbox",
        "JMAP",
        "Google (IMAP)",
        "Microsoft 365 (IMAP)",
        "IMAP and SMTP",
        "Same as the system",
        "Empty Deleted Items…",
        "Empty Junk Email…",
        "Automatic replies",
        "Account settings",
        "Mailbox",
        "Mailbox settings",
        "Manage rules",
        "Rules",
        "Change this account's name, servers and sign-in, or its signature.",
        "Tell people you're away: each sender gets one reply while they're on, even when this computer is off.",
        "See how much space your mail takes, and empty Deleted Items and Junk Email.",
        "Sort mail as it arrives, or as you send it: move it, flag it, categorize it.",
        "Local-first: mail is cached on this computer for fast offline search. Passwords stay in the system keychain.",
        "MailCraft talks only to your own mail servers, over encrypted connections. Pictures from the web load only when you ask.",
        "Built in the open from the email standards: no code, icons or assets from other mail apps.",
        // Calendar and People: names in lists.
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
        "Mail",
        "Calendar",
        "People",
        "Day",
        "Week",
        "Month",
        "Accept",
        "Tentative",
        "Decline",
        "Don't answer",
        "Accepted",
        "Declined",
        "No answer yet",
        "Event",
        "New event",
        "Edit contact",
        "New contact",
        "Never",
        "Every day",
        "Every week",
        "Every month",
        "Every year",
        "Custom",
        "No contacts yet.",
        "No one matches.",
        "Close",
        "Cancel",
        "You accepted.",
        "You said maybe.",
        "You declined.",
        "Is a newsletter or list mail",
        "Move to folder",
        "Delete",
        "Categorize",
    ] {
        out.insert(w.to_string());
    }
    out
}
