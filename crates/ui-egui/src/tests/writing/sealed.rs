//! A message to be encrypted whose draft can't be (GHSA-8cfv-w723-3rmf), as the window says it
//! and closes: never said to be kept where it isn't, and never lost as the window closes.

use super::*;

/// A server account (not the sample's own mailbox), and a message to be encrypted from it with
/// something written in it; the account has no certificate and no OpenPGP key.
fn to_encrypt(a: &mut MailApp) -> String {
    let id = a.session.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.run("mail.new", json!({"account": id}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "for Ann alone"}));
    if let Some(c) = a.session.compose.as_mut() {
        (c.encrypt, c.encrypt_auto) = (true, false);
    }
    id
}

/// `unsent.json` holding twenty others: no room for one more.
fn unsent_full(a: &MailApp) {
    let others: Vec<mailcraft_engine::Compose> =
        (0..20).map(|i| mailcraft_engine::Compose { id: 1000 + i, subject: format!("Other {i}"), ..Default::default() }).collect();
    a.session.store.as_ref().unwrap().save_doc("unsent.json", &others).unwrap();
}

/// Found in review: closing a message to be encrypted said it's kept in Drafts, encrypted, though
/// with nothing to encrypt it with Save is refused, and keeps it on this computer. Said so.
#[test]
fn closing_a_message_with_nothing_to_encrypt_it_says_where_its_kept() {
    let (mut a, _) = app("sealed-save-changes");
    let ctx = egui::Context::default();
    to_encrypt(&mut a);
    a.ui.dialog = Some(Dialog::SaveChanges);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    let said = "With no certificate or key to encrypt it with, it isn't saved in Drafts: it's kept on this computer if you save it.";
    assert!(texts.iter().any(|t| t == said), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("kept in Drafts, encrypted")), "{texts:?}");
}

/// Found in review: a message to nobody yet, its encryption following its recipients, was saved in
/// plain text. It's kept encrypted, and the question says so.
#[test]
fn closing_a_message_to_nobody_yet_says_its_draft_is_encrypted() {
    let (mut a, _) = app("sealed-save-changes-nobody");
    let ctx = egui::Context::default();
    let zoe = to_encrypt(&mut a);
    let p12 = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley-aes.p12")).unwrap();
    let chain = mailcraft_engine::smime::read_p12(&p12, "secret").unwrap().chain;
    a.session.apply(MailEvent::Identity { account: zoe, chain, older: Vec::new(), for_reading: false, error: None });
    let said = |a: &mut MailApp, to: &str| {
        // Cancelled, the one before: the message is changed with no question open over it.
        a.ui.dialog = None;
        frame(&ctx, a, vec![]);
        a.run("compose.update", json!({"to": to}));
        if let Some(c) = a.session.compose.as_mut() {
            (c.encrypt, c.encrypt_auto) = (false, true);
        }
        a.ui.dialog = Some(Dialog::SaveChanges);
        for _ in 0..2 {
            frame(&ctx, a, vec![]);
        }
        let texts = drawn_strings(&ctx, a, egui::vec2(1280.0, 800.0));
        texts.into_iter().find(|t| t.starts_with("The message is kept in Drafts")).unwrap_or_default()
    };
    assert_eq!(said(&mut a, ""), "The message is kept in Drafts, encrypted, if you save it.");
    assert_eq!(said(&mut a, "bob@example.org"), "The message is kept in Drafts if you save it.", "Bob can't receive it encrypted");
}

/// How many drafts an earlier version kept still wait is said in the language shown.
#[test]
fn how_many_drafts_are_held_is_translated() {
    let text = mailcraft_engine::model::DRAFTS_HELD.replace("{n}", "1234");
    crate::i18n::set_current(crate::i18n::Lang::all().find(|l| l.code() == "de").unwrap());
    let shown = crate::i18n::notice(&text);
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(shown.starts_with("Entwürfe, die") && shown.contains("1.234."), "{shown}");
}

/// Found in review: a message held for its encrypted save, which this computer couldn't keep as
/// MailCraft closed, was lost while the window closed. It stays open, the message still held,
/// and says why.
#[test]
fn a_close_that_couldnt_keep_a_held_message_stays_open() {
    let (mut a, _) = app("sealed-close-held");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let id = to_encrypt(&mut a);
    let held = a.session.compose.take().map(|c| mailcraft_engine::Compose { account: id, ..c }).unwrap();
    a.session.saving.push(held);
    unsent_full(&a);
    let before = a.session.notices.len();
    let commands = close(&ctx, &mut a).viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose), "{commands:?}");
    assert_eq!(a.session.saving.len(), 1, "still held");
    assert!(a.session.notices.len() > before, "said why");
}

/// Found in the tenth review: the window's own close keeps those held alone, and failing, left
/// what it had handed out to be kept as a close's: its refusal later cancelled the next close once
/// for nothing; and what it handed out was held again too. Zoe's message, with its certificate,
/// is handed out to be kept encrypted; Bo's, with none, can't be kept here (`unsent.json` full).
#[test]
fn a_close_that_failed_holds_no_later_one() {
    let (mut a, _) = app("sealed-close-failed-later");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let zoe = to_encrypt(&mut a);
    let p12 = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley-aes.p12")).unwrap();
    let chain = mailcraft_engine::smime::read_p12(&p12, "secret").unwrap().chain;
    a.session.apply(MailEvent::Identity { account: zoe, chain, older: Vec::new(), for_reading: false, error: None });
    let first = a.session.compose.take().unwrap();
    let bo = a.session.run("account.add", &json!({"email": "bo@example.net", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    a.session.take_jobs();
    a.run("mail.new", json!({"account": bo}));
    a.run("compose.update", json!({"to": "ann@example.org", "subject": "Notes", "body": "for Ann too"}));
    let mut second = a.session.compose.take().unwrap();
    (second.encrypt, second.encrypt_auto) = (true, false);
    a.session.saving.extend([first, second]);
    a.backend = Box::new(Refusing::default());
    unsent_full(&a);
    let commands = close(&ctx, &mut a).viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose), "{commands:?}");
    assert_eq!(a.session.saving.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Notes"], "held once");
    // Zoe's refusal comes, with no room for it here: it holds no later close.
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.session.all_composes().any(|c| c.subject == "Plans" && c.window), "open again");
    assert!(!a.session.take_unkept_on_close());
}

/// Found in review: a draft this computer couldn't keep either was said, translated, as the
/// refusal that says it's kept here. Its own words, in every language.
#[test]
fn a_draft_not_kept_either_is_said_in_its_own_words() {
    let wrapped = format!("The draft couldn't be kept: {}. The message is open again, so nothing is lost.", mailcraft_engine::model::DRAFT_NOT_KEPT);
    crate::i18n::set_current(crate::i18n::Lang::from_code("de").unwrap());
    let shown = crate::i18n::notice(&wrapped);
    let own = crate::i18n::t(mailcraft_engine::model::DRAFT_NOT_KEPT).to_string();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert_eq!(shown, own);
    assert!(own.starts_with("Der Entwurf"), "{own}");
}

/// A backend that refuses to encrypt a draft kept as MailCraft closes (the card taken out), and
/// says so at once, as the network layer does (it encrypts as the job is handed to it).
#[derive(Clone, Default)]
struct Refusing(std::sync::Arc<std::sync::Mutex<Vec<MailEvent>>>);

impl crate::Backend for Refusing {
    fn submit(&mut self, job: mailcraft_engine::model::Job) {
        if let mailcraft_engine::model::Job::SealDraft { account, raw, keep: true, .. } = job {
            let message_id = mailcraft_engine::mime::written_message_id(&raw.0);
            let error = Some(mailcraft_engine::model::DRAFT_NOT_ENCRYPTED.to_string());
            // As the network layer answers a keep it can't encrypt: as a keep.
            self.0.lock().unwrap().push(MailEvent::DraftKept { account: account.id, message_id, error });
        }
    }
    fn poll(&mut self) -> Vec<MailEvent> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// Found in review: a message to be encrypted was kept on this computer in plain text at every
/// quit, its encrypted copy filed too. Now it's kept here only when its encryption is refused,
/// taken in before the window goes; and when it can't be kept here either, the window stays
/// open, saying so.
#[test]
fn a_close_whose_encryption_is_refused_keeps_the_message_or_stays_open() {
    let (mut a, _) = app("sealed-close-refused");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let account = to_encrypt(&mut a);
    let p12 = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley-aes.p12")).unwrap();
    let chain = mailcraft_engine::smime::read_p12(&p12, "secret").unwrap().chain;
    a.session.apply(MailEvent::Identity { account, chain, older: Vec::new(), for_reading: false, error: None });
    a.backend = Box::new(Refusing::default());
    unsent_full(&a);
    a.ui.dialog = Some(Dialog::SaveOnClose(1));
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Save");
    assert!(!a.ui.close_now && !a.ui.closing_anyway, "kept nowhere: still open");
    // With room: kept, and the window closes.
    a.session.store.as_ref().unwrap().save_doc("unsent.json", &Vec::<mailcraft_engine::Compose>::new()).unwrap();
    a.ui.dialog = Some(Dialog::SaveOnClose(1));
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Save");
    let kept: Vec<mailcraft_engine::Compose> = a.session.store.as_ref().unwrap().load_doc("unsent.json").unwrap();
    assert_eq!(kept.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Plans"]);
    assert!(a.ui.close_now || a.ui.closing_anyway, "closes");
}

/// A message to be encrypted, with the account's certificate (one the test's backend refuses to
/// encrypt with, as a card pulled out would), and room in `unsent.json`.
fn refused_to_encrypt(name: &str, pop: bool) -> MailApp {
    let (mut a, _) = app(name);
    let account = if pop {
        let id = a.session.run("account.add", &json!({"email": "zoe@pop.example", "password": "pw", "pop": true})).unwrap()["account"]
            .as_str()
            .unwrap()
            .to_string();
        a.session.take_jobs();
        a.run("mail.new", json!({"account": id}));
        a.run("compose.update", json!({"to": "ann@example.org", "subject": "Plans", "body": "for Ann alone"}));
        if let Some(c) = a.session.compose.as_mut() {
            (c.encrypt, c.encrypt_auto) = (true, false);
        }
        id
    } else {
        to_encrypt(&mut a)
    };
    let p12 = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley-aes.p12")).unwrap();
    let chain = mailcraft_engine::smime::read_p12(&p12, "secret").unwrap().chain;
    a.session.apply(MailEvent::Identity { account, chain, older: Vec::new(), for_reading: false, error: None });
    a.backend = Box::new(Refusing::default());
    a
}

fn unsent(a: &MailApp) -> Vec<String> {
    let kept: Vec<mailcraft_engine::Compose> = a.session.store.as_ref().unwrap().load_doc("unsent.json").unwrap_or_default();
    kept.into_iter().map(|c| c.subject).collect()
}

/// Found in the eighth review: as the graphics were lost, a message whose encryption was refused
/// right then was handed out and its answer never read: kept neither in Drafts nor on this
/// computer, a POP account's too. The answer is taken in, and it's kept here.
#[test]
fn graphics_lost_keeps_a_message_whose_encryption_is_refused() {
    for pop in [false, true] {
        let mut a = refused_to_encrypt(&format!("sealed-graphics-lost-{pop}"), pop);
        let ctx = egui::Context::default();
        frame(&ctx, &mut a, vec![]);
        a.graphics_lost(&ctx);
        assert_eq!(unsent(&a), ["Plans"], "POP: {pop}");
    }
}

/// Found in review: a message this computer couldn't keep either held the close, though the
/// graphics were lost: the window, dead, went on running with nobody to see why.
#[test]
fn graphics_lost_closes_though_a_message_couldnt_be_kept() {
    let (mut a, _) = app("sealed-graphics-unkept");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let id = to_encrypt(&mut a);
    let held = a.session.compose.take().map(|c| mailcraft_engine::Compose { account: id, ..c }).unwrap();
    a.session.saving.push(held);
    unsent_full(&a);
    a.graphics_lost(&ctx);
    // The frame that closes it, and the close it asked for.
    frame(&ctx, &mut a, vec![]);
    for _ in 0..2 {
        let commands = close(&ctx, &mut a).viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
        assert!(!commands.contains(&egui::ViewportCommand::CancelClose), "{commands:?}");
    }
}

/// Found in the eighth review: the same at the last panic in a row, which ends MailCraft.
#[test]
fn the_last_panic_keeps_a_message_whose_encryption_is_refused() {
    let mut a = refused_to_encrypt("sealed-panicking", false);
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let mut let_go = false;
    for _ in 0..3 {
        a.frame_part_starts(crate::FramePart::Logic);
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            a.frame_part_ended(&ctx, crate::FramePart::Logic, Err(Box::new("a test's panic")));
        }));
        let_go |= ended.is_err();
    }
    assert!(let_go, "the third lets the panic go");
    assert_eq!(unsent(&a), ["Plans"]);
}
