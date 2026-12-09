//! UI tests: the message form in each of its states (new, suggesting, a reply with everything
//! shown, attachments, narrow, dark, an alert over it, two being written, signed, in a window
//! of its own with a delay, from an account that can't send), each drawn with what it shows.

use super::*;

/// The texts a frame of this size draws.
fn drawn(ctx: &egui::Context, a: &mut MailApp, size: egui::Vec2) -> Vec<String> {
    drawn_strings(ctx, a, size)
}

/// Each state of the form: its name, and what it draws (settled over a few frames).
fn states() -> Vec<(&'static str, Vec<String>)> {
    let (mut a, _) = app("form-states");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    let wide = egui::vec2(1280.0, 800.0);
    let mut out = Vec::new();
    let mut settle = |a: &mut MailApp, name: &'static str, size: egui::Vec2| {
        for _ in 0..3 {
            drawn(&ctx, a, size);
        }
        out.push((name, drawn(&ctx, a, size)));
    };
    // An account with a server too: From offers both, and Delay delivery shows.
    a.run("account.add", json!({"email": "zoe@example.org", "password": "pw"}));
    a.session.take_jobs();
    let zoe = a.session.accounts.iter().find(|x| x.config.email == "zoe@example.org").map(|x| x.config.id.clone()).unwrap();
    frame(&ctx, &mut a, vec![]);
    // A new message: To has the focus.
    a.run("mail.new", json!({}));
    settle(&mut a, "new", wide);
    // Typing in To: the people suggested.
    frame(&ctx, &mut a, vec![Event::Text("zo".into())]);
    settle(&mut a, "suggesting", wide);
    a.run("compose.discard", json!({}));
    // A reply, with Bcc, replies to, high importance, a read receipt, plain text, and an error.
    let k = a.session.list.first().map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": k.to_id()}));
    a.run("mail.reply", json!({}));
    if let Some(c) = a.session.compose.as_mut() {
        c.show_bcc = true;
        c.show_reply_to = true;
        c.reply_to = "desk@example.org".into();
        c.importance = 1;
        c.read_receipt = true;
        c.plain = true;
        c.cc = "ann@".into();
        c.error = Some("the server said no".into());
    }
    settle(&mut a, "reply", wide);
    // Attachments, one a photo that says where it was taken, and a delay.
    a.run("compose.attach", json!({"name": "notes.txt", "data": [1, 2, 3]}));
    a.run("compose.attach", json!({"name": "report.pdf", "data": [4, 5]}));
    a.run("compose.update", json!({"sendAfter": NOW + 3600}));
    settle(&mut a, "attachments", wide);
    // Narrow: the option rows one under the other.
    settle(&mut a, "narrow", egui::vec2(640.0, 800.0));
    // Dark.
    a.ui.dark = Some(true);
    settle(&mut a, "dark", wide);
    a.ui.dark = Some(false);
    // An alert over it: to no one, then in the engine's words.
    a.ui.compose_alert = Some(crate::reading::ComposeAlert::NoRecipient);
    settle(&mut a, "alert", wide);
    a.ui.compose_alert = Some(crate::reading::ComposeAlert::Other("the subject is empty".into()));
    settle(&mut a, "alert-other", wide);
    a.ui.compose_alert = None;
    a.run("compose.discard", json!({}));
    // Two being written: the other a click away above it (no windows of their own here).
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"subject": "First thoughts"}));
    a.run("mail.new", json!({}));
    settle(&mut a, "two", wide);
    a.run("compose.discard", json!({}));
    a.run("compose.discard", json!({}));
    // With an OpenPGP key of its own: Sign and Encrypt, and who can read it encrypted.
    let secret = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata/riley-secret.asc")).unwrap();
    let k = mailcraft_engine::pgp::read_secret_key(&secret, "").unwrap();
    let event = MailEvent::PgpKeys { account: "sample".into(), keys: vec![k.public], imported: Some(k.info.fingerprint), error: None };
    a.session.apply(event);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ana@studio.example", "subject": "Signed"}));
    // Sign and Encrypt are in its Options.
    let options = drawn_text(&ctx, &mut a, wide).into_iter().rev().find(|d| d.text == "Options").map(|d| d.rect.center()).expect("Options");
    click(&ctx, &mut a, options);
    settle(&mut a, "signed", wide);
    a.run("compose.discard", json!({}));
    // In a window of its own.
    a.session.prefs.new_mail_window = true;
    a.run("mail.new", json!({"account": zoe}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Window", "sendAfter": NOW + 3600}));
    settle(&mut a, "window", wide);
    a.run("compose.discard", json!({}));
    a.session.prefs.new_mail_window = false;
    // From a data file, with no account that can send: the bar, and the alert offering one.
    let file = a.session.run("account.importPst", &json!({"path": r"C:\Mail\Archive.pst"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.accounts.retain(|x| x.config.id == file);
    a.run("mail.new", json!({"account": file}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans"}));
    settle(&mut a, "blocked", wide);
    a.ui.compose_alert = Some(crate::reading::ComposeAlert::Blocked(mailcraft_engine::SendBlock::DataFile));
    settle(&mut a, "blocked-alert", wide);
    out
}

#[test]
fn the_message_form_draws_in_each_state() {
    let all = states();
    let get = |name: &str| all.iter().find(|(n, ..)| *n == name).map(|(_, texts)| texts.clone()).unwrap_or_default();
    let has = |name: &str, what: &str| get(name).iter().any(|t| t == what);
    for name in ["new", "reply", "attachments", "dark", "window", "blocked"] {
        // The rest of the options are in Options; Discard and Pop out are icons.
        for what in ["Send", "To", "Cc", "Subject", "Save draft", "Options"] {
            assert!(has(name, what), "{name}: {what}: {:?}", get(name));
        }
    }
    // From only with accounts to choose from (the one left in "blocked" has none to pick).
    assert!(has("new", "From") && !has("blocked", "From"), "{:?}", get("blocked"));
    assert!(has("suggesting", "Zoe Park") && has("suggesting", "zoe@studio.example"), "{:?}", get("suggesting"));
    assert!(has("reply", "Bcc") && has("reply", "Hide Bcc") && has("reply", "desk@example.org"), "{:?}", get("reply"));
    assert!(has("reply", "Not sent: the server said no") && has("reply", "Not an email address: ann@"), "{:?}", get("reply"));
    assert!(get("attachments").iter().any(|t| t.starts_with("notes.txt (")), "{:?}", get("attachments"));
    assert!(get("window").iter().any(|t| t.starts_with("Sends ")), "{:?}", get("window"));
    for what in ["Send", "From", "To", "Save draft", "notes.txt (3 B)"] {
        assert!(has("narrow", what), "narrow: {what}: {:?}", get("narrow"));
    }
    assert!(has("alert", "Add at least one name in To, Cc or Bcc before sending.") && has("alert", "OK"));
    assert!(has("alert-other", "The subject is empty.") && !has("alert-other", "Add an account"));
    assert!(has("two", "Also being written:") && has("two", "First thoughts"), "{:?}", get("two"));
    assert!(has("window", "Window") || has("window", "ann@example.org"), "{:?}", get("window"));
    assert!(has("signed", "Sign") && has("signed", "Encrypt"), "{:?}", get("signed"));
    let why = crate::reading::send_block_text(mailcraft_engine::SendBlock::DataFile);
    assert!(has("blocked", &why) && has("blocked", "Add an account"), "{:?}", get("blocked"));
    assert_eq!(get("blocked-alert").iter().filter(|t| *t == "Add an account").count(), 2, "in the bar and in the alert");
}

/// A reply in the reading pane: its ribbon is one row (its buttons' words given up as the width
/// needs: it wrapped onto three rows, over half the pane before the text), and Send is the one
/// button in the app colour (a white tile, quieter than New mail).
#[test]
fn a_replys_ribbon_is_one_row_and_send_stands_out() {
    let (mut a, _) = app("reply-chrome");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let k = a.session.list.first().map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": k.to_id()}));
    a.run("mail.reply", json!({}));
    for _ in 0..4 {
        let _ = sized_frame(&ctx, &mut a, size, vec![]);
    }
    let out = sized_frame(&ctx, &mut a, size, vec![]);
    let nodes = named_in(&out);
    let at = |name: &str| nodes.iter().filter(|n| n.name() == Some(name)).filter_map(|n| n.rect).max_by(|x, y| x.left().total_cmp(&y.left()));
    let tops: Vec<f32> = ["Bold (Ctrl+B)", "Numbering", "Attach file", "Link", "More actions"]
        .iter()
        .map(|n| at(n).unwrap_or_else(|| panic!("no {n}")).top())
        .collect();
    assert!(tops.iter().all(|y| (y - tops[0]).abs() < 4.0), "one row: {tops:?}");
    let send = at("Send").expect("Send");
    let accent = a.ui.tokens.accent;
    let filled = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == accent && r.rect.contains(send.center())));
    assert!(filled, "Send filled in the app colour");
}

/// Follow up while writing (issue #297): in Options, as the Follow Up menu flags a message; a day
/// picked flags it, said on the row with its day ("Follow up · Due …"), and that opens the same
/// menu again; Custom… asks for the day and reminder in the Custom form, whose OK sets them;
/// Clear flag takes it off.
#[test]
fn a_message_being_written_is_flagged_to_follow_up() {
    let (mut a, _) = app("form-follow-up");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    let wide = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"subject": "Budget"}));
    let pick = |ctx: &egui::Context, a: &mut MailApp, what: &str| {
        for _ in 0..3 {
            drawn(ctx, a, wide);
        }
        // The menu's, drawn over the rest last (the ribbon has a Follow up too).
        let shown = drawn_text(ctx, a, wide);
        let at = shown.iter().rev().find(|d| d.text == what).map(|d| d.rect.center());
        let at = at.unwrap_or_else(|| panic!("no {what:?}: {:?}", shown.iter().map(|d| &d.text).collect::<Vec<_>>()));
        click(ctx, a, at);
    };
    let follow_up = |a: &MailApp| a.session.compose.as_ref().and_then(|c| c.follow_up);
    let today = mailcraft_engine::model::dates::today(&a.session.clock);
    pick(&ctx, &mut a, "Options");
    pick(&ctx, &mut a, "Follow up");
    pick(&ctx, &mut a, "Tomorrow");
    assert_eq!(follow_up(&a), Some(mailcraft_engine::SentFollowUp { due: Some(today + 1), reminder: None }));
    let day = mailcraft_engine::model::dates::day_short(today + 1, &a.session.clock);
    let said = format!("Follow up · Due {day}");
    for _ in 0..3 {
        drawn(&ctx, &mut a, wide);
    }
    assert!(drawn(&ctx, &mut a, wide).contains(&said), "{said}: {:?}", drawn(&ctx, &mut a, wide));

    // Custom… from the row's own: the form, for this message; its OK sets the day and reminder.
    pick(&ctx, &mut a, &said);
    pick(&ctx, &mut a, "Custom…");
    let Some(Dialog::FollowUp(f)) = a.ui.dialog.as_mut() else { panic!("the Custom form: {:?}", a.ui.dialog.is_some()) };
    assert_eq!((f.subject.as_str(), &f.target), ("Budget", &crate::pim_dialogs::follow_up::FollowUpTarget::Compose));
    assert_eq!(f.due, mailcraft_engine::model::dates::day_string(today + 1), "as it's flagged");
    f.due = "2026-12-24".into();
    f.remind = true;
    f.reminder_date = "2026-12-23".into();
    pick(&ctx, &mut a, "OK");
    let f = follow_up(&a).expect("flagged");
    assert_eq!(f.due, Some(mailcraft_engine::model::dates::days_from_civil(2026, 12, 24)));
    assert!(f.reminder.is_some());

    // Clear flag: not flagged, nothing said on the row.
    pick(&ctx, &mut a, "Options");
    pick(&ctx, &mut a, "Follow up");
    pick(&ctx, &mut a, "Clear flag");
    assert_eq!(follow_up(&a), None);
}

/// The text's right-click menu says its keys in the interface's language (Strg+X in German), as
/// PdfCraft's menus do; they were English in every language.
#[test]
fn the_text_menus_keys_are_in_the_interfaces_language() {
    let size = egui::vec2(1280.0, 800.0);
    let _german = crate::tests::windows::layout::Dressed::new(size, "de");
    let (mut a, _) = app("text-menu-keys");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"body": "Hello"}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let body = crate::rich_edit::body_id(a.session.compose.as_ref().unwrap());
    let at = ctx.read_response(body).map(|r| r.rect.center()).expect("the message's text");
    click_at(&ctx, &mut a, at, egui::PointerButton::Secondary, Modifiers::NONE);
    let texts = drawn(&ctx, &mut a, size);
    assert!(has(&texts, "Strg+X") && has(&texts, "Strg+V"), "{texts:?}");
}

/// Issue #376: in every language, Send holds its word and icon, and each label (To, Cc, Bcc,
/// Subject) ends before its field starts. In Russian the icon stood out of Send, "Отправить"
/// past its edge, and "Скрытая копия" ran into its field, the labels' column as wide as "Копия".
#[test]
fn send_and_the_labels_fit_their_words_in_every_language() {
    let (mut a, _) = app("form-languages");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    if let Some(c) = a.session.compose.as_mut() {
        c.show_bcc = true;
    }
    for lang in crate::i18n::Lang::all() {
        a.ui.language = lang.code().into();
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let told = named(&ctx, &mut a, size);
        let out = sized_frame(&ctx, &mut a, size, vec![]);
        let texts = crate::tests::texts_in(&out.shapes);
        // The fields' lines under them, across: where each field is.
        let lines: Vec<(f32, egui::Rangef)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points: [p, q], .. } if (p.y - q.y).abs() < 0.5 => {
                    Some((p.y, egui::Rangef::new(p.x.min(q.x), p.x.max(q.x))))
                }
                _ => None,
            })
            .collect();
        let code = lang.code();
        // Send: its word inside it, with room for its icon.
        let send = told.iter().find(|n| n.role == egui::accesskit::Role::Button && n.name() == Some(tl!("Send"))).and_then(|n| n.rect);
        let send = send.unwrap_or_else(|| panic!("{code}: Send"));
        let word = texts.iter().find(|d| d.text == tl!("Send") && send.contains_rect(d.rect.shrink(1.0))).map(|d| d.ink);
        let word = word.unwrap_or_else(|| panic!("{code}: Send's word inside it {send:?}"));
        assert!(word.width() + 16.0 + 6.0 <= send.width(), "{code}: room in Send {send:?} for its icon and {word:?}");
        // Each label clear of its field (the line under it, beside it).
        for label in ["To", "Cc", "Bcc", "Subject"] {
            let name = tl!(label);
            // The label beside Send's column (the list and the ribbon say some of these too).
            let ink = texts.iter().find(|d| d.text == name && d.rect.top() >= send.top() - 2.0 && d.rect.left() > send.left() - 400.0).map(|d| d.ink);
            let ink = ink.unwrap_or_else(|| panic!("{code}: {label}'s label"));
            let field = lines
                .iter()
                .filter(|(y, x)| *y > ink.bottom() && *y < ink.bottom() + 12.0 && x.span() > 200.0)
                .map(|(_, x)| *x)
                .max_by(|a, b| a.span().total_cmp(&b.span()));
            let field = field.unwrap_or_else(|| panic!("{code}: {label}'s field under {ink:?}"));
            assert!(ink.max.x <= field.min || ink.min.x >= field.max, "{code}: {label}'s label {ink:?} into its field {field:?}");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Esc closes a message written in the main window, as closing its window does (issue #377):
/// while the keyboard is in it, and once the people suggested are put away (the first Esc's).
/// Nothing written, it closes; written, it asks first, as closing does. The keyboard elsewhere,
/// Esc is not the message's.
#[test]
fn escape_closes_a_message_written_in_the_main_window() {
    let (mut a, _) = app("escape-inline");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    let esc = || vec![key(Key::Escape, Modifiers::NONE)];
    a.run("contact.create", json!({"name": "Quinn Saved", "emails": "quinn.saved@example.org"}));
    frame(&ctx, &mut a, vec![]);
    // Nothing written: To has the keyboard, and Esc closes it.
    a.run("mail.new", json!({}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    frame(&ctx, &mut a, esc());
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.compose.is_none() && a.ui.dialog.is_none(), "closed, nothing asked");
    // People suggested for what's typed: Esc puts them away, the message stays.
    a.run("mail.new", json!({}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    frame(&ctx, &mut a, vec![Event::Text("qu".into())]);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn(&ctx, &mut a, size);
    assert!(has(&texts, "quinn.saved@example.org"), "suggested: {texts:?}");
    frame(&ctx, &mut a, esc());
    frame(&ctx, &mut a, vec![]);
    let texts = drawn(&ctx, &mut a, size);
    assert!(a.session.compose.is_some() && !has(&texts, "quinn.saved@example.org"), "only the suggestions put away: {texts:?}");
    // Then Esc: written in, so the question closing asks.
    frame(&ctx, &mut a, esc());
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.compose.is_some() && matches!(a.ui.dialog, Some(crate::Dialog::SaveChanges)), "asked first");
    // Esc puts the question away, and the message stays.
    frame(&ctx, &mut a, esc());
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.compose.is_some() && a.ui.dialog.is_none(), "the question put away");
    // The keyboard in the search box over it: Esc isn't the message's.
    a.ui.focus_search = true;
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    frame(&ctx, &mut a, esc());
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.compose.is_some() && a.ui.dialog.is_none(), "the keyboard elsewhere: the message stays");
}

/// Issue #404: in the dark theme with messages kept light, what's written is on a light page
/// too, in dark text, as what's read is, and the font colour's Automatic shows that text's
/// colour; without the setting, or in the light theme, as before.
#[test]
fn a_message_is_written_on_a_light_page_when_messages_are_kept_light() {
    let (mut a, _) = app("compose-light");
    let ctx = egui::Context::default();
    a.session.prefs.new_mail_window = false;
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    let words = "Frames for the festival poster";
    if let Some(c) = a.session.compose.as_mut() {
        c.body = words.into();
    }
    a.ui.dark = Some(true);
    let size = egui::vec2(1280.0, 800.0);
    // How light the text written is drawn (0 black to 255 white), and whether a light page is
    // drawn behind it.
    let look = |a: &mut MailApp| {
        frame(&ctx, a, vec![]);
        let out = sized_frame(&ctx, a, size, vec![]);
        let shapes: Vec<&egui::Shape> = out.shapes.iter().map(|s| &s.shape).collect();
        let text = shapes.iter().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.job.text.contains(words) => {
                let own = t.galley.job.sections.first().map(|x| x.format.color).filter(|c| *c != egui::Color32::PLACEHOLDER);
                Some((t.override_text_color.or(own).unwrap_or(t.fallback_color), t.pos))
            }
            _ => None,
        });
        let (color, at) = text.expect("the text written is drawn");
        let [r, g, b, _] = color.to_array();
        let page = crate::theme::Tokens::light().surface;
        let on_page = shapes.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == page && r.rect.contains(at)));
        // Automatic's bar under the font colour's A (16 by 3.5; the highlight's beside it is
        // clear).
        let automatic = shapes.iter().find_map(|s| match s {
            egui::Shape::Rect(r) if (r.rect.width() - 16.0).abs() < 0.1 && (r.rect.height() - 3.5).abs() < 0.1 && r.fill.a() > 0 => Some(r.fill),
            _ => None,
        });
        ((u32::from(r) + u32::from(g) + u32::from(b)) / 3, on_page, automatic)
    };
    let (ink, page, automatic) = look(&mut a);
    assert!(ink > 150 && !page, "light text on the dark page: {ink}");
    assert_eq!(automatic, Some(crate::theme::Tokens::dark().text));
    a.run("view.lightMessages", json!({}));
    let (ink, page, automatic) = look(&mut a);
    assert!(ink < 110 && page, "dark text on a light page: {ink}, {page}");
    assert_eq!(automatic, Some(crate::theme::Tokens::light().text), "Automatic in the page's text colour");
    a.ui.dark = Some(false);
    assert!(look(&mut a).0 < 110, "the light theme as ever");
}

/// Issue #436: Tab from Subject put the cursor at the end of the text, under the signature in a
/// new message and under the quote in a reply, where egui's text box starts one it gains with
/// the keyboard. It's at the text's start, where the window puts it opening in the text, so
/// what's typed comes first.
#[test]
fn tab_from_the_subject_starts_at_the_texts_top() {
    for reply in [false, true] {
        let (mut a, _) = app(if reply { "tab-to-text-reply" } else { "tab-to-text-new" });
        a.session.prefs.new_mail_window = false;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        frame(&ctx, &mut a, vec![]);
        if reply {
            let k = a.session.list.first().map(|m| m.key.clone()).unwrap();
            a.run("list.open", json!({"key": k.to_id()}));
            a.run("mail.reply", json!({}));
        } else {
            a.run("mail.new", json!({}));
        }
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let before = a.session.compose.as_ref().expect("written").body.clone();
        assert!(!before.trim().is_empty(), "reply {reply}: a signature or a quote below: {before:?}");
        // The subject's box: the text box on the row of the form's "Subject" (the list's
        // column has the name too).
        let size = windows::layout::SIZE.with(std::cell::Cell::get);
        let all = named(&ctx, &mut a, size);
        let boxes: Vec<egui::Rect> = all
            .iter()
            .filter(|n| matches!(n.role, egui::accesskit::Role::TextInput | egui::accesskit::Role::MultilineTextInput))
            .filter_map(|n| n.rect)
            .collect();
        let at = all
            .iter()
            .filter(|n| n.value.as_deref() == Some("Subject") && n.role == egui::accesskit::Role::Label)
            .filter_map(|n| n.rect)
            .find_map(|l| boxes.iter().find(|b| b.y_range().contains(l.center().y) && b.left() > l.left()))
            .map(|b| b.center())
            .unwrap_or_else(|| panic!("reply {reply}: the subject's box"));
        click(&ctx, &mut a, at);
        frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![]);
        frame(&ctx, &mut a, vec![Event::Text("Hi Ana".into())]);
        frame(&ctx, &mut a, vec![]);
        let c = a.session.compose.as_ref().expect("written");
        assert!(!c.subject.contains("Hi Ana"), "reply {reply}: typed in the text, not the subject: {:?}", c.subject);
        assert!(c.body.starts_with("Hi Ana"), "reply {reply}: at the text's top: {:?}", c.body);
    }
}
