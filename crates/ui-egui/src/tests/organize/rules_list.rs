//! The Rules list: what it's worked with, where; and what it says with no rules yet.

use super::*;

/// Audit D18: the Rules list has New rule, Run all, Import and Export over it and Close alone
/// under it (Close was on a row of its own under them); with no rules yet it says what a rule is
/// for where the list would be ("No rules yet." alone sat over an empty line).
#[test]
fn the_rules_list_is_worked_from_above_and_says_what_a_rule_is_for() {
    let (mut a, _) = app("rules-tidy");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    assert!(a.session.rules.is_empty(), "the sample has none");
    a.ui.dialog = Some(Dialog::Rules);
    for _ in 0..4 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    let at = |what: &str| texts.iter().find(|d| d.text == what).map(|d| d.rect).unwrap_or_else(|| panic!("no {what}"));
    let (new, empty, close) = (at("New rule…"), at("No rules yet."), at("Close"));
    assert!(new.bottom() < empty.top(), "New rule over the list");
    for over in ["Run all", "Import…", "Export…"] {
        assert!((at(over).center().y - new.center().y).abs() < 1.0, "{over} beside New rule");
    }
    assert!(texts.iter().any(|d| d.text.starts_with("A rule files, flags or answers mail")), "what a rule is for");
    assert!(close.top() > empty.bottom(), "Close under it");
}

/// Issue #338: scrolled down past the last rule with a Mac's trackpad, or a mouse that scrolls
/// smoothly as one does, the pointer left resting on the list: the last rule stays at the list's
/// end, as a wheel that stops hard leaves it. The list went on a third of its height further,
/// blank under the last rule, as the panes did before #150: a dialog's scroll style put back the
/// stretch past the end that MailCraft's style turns off.
#[test]
fn scrolling_past_the_last_rule_leaves_no_room_under_it() {
    let (mut a, _) = app("rules-overscroll");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    a.session.rules = many_rules(30);
    a.ui.dialog = Some(Dialog::Rules);
    let row = |texts: &[Drawn], name: &str| texts.iter().filter(|d| d.seen()).find(|d| d.text.starts_with(name)).map(|d| d.rect);
    let mut texts = Vec::new();
    for _ in 0..4 {
        texts = drawn_with(&ctx, &mut a, size, vec![]);
    }
    let over = row(&texts, "Rule 0").expect("the first rule").center();
    let wheel = |dy: f32, source, phase| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: Modifiers::NONE,
        phase,
        source,
    };
    let scroll = |a: &mut MailApp, dy: f32, source| {
        let _ = drawn_with(&ctx, a, size, vec![Event::PointerMoved(over), wheel(dy, source, egui::TouchPhase::Start)]);
        for _ in 0..40 {
            let _ = drawn_with(&ctx, a, size, vec![Event::PointerMoved(over), wheel(dy, source, egui::TouchPhase::Move)]);
        }
        let mut texts = Vec::new();
        for _ in 0..30 {
            texts = drawn_with(&ctx, a, size, vec![Event::PointerMoved(over)]);
        }
        row(&texts, "Rule 29").map(|r| r.bottom())
    };
    // To the end with a wheel that stops there (as every wheel on Windows and Linux does).
    let end = scroll(&mut a, -60.0, egui::MouseWheelSource::Unknown).expect("the last rule, at the end");
    let _ = scroll(&mut a, 60.0, egui::MouseWheelSource::Unknown);
    // Down from the top with a Mac's trackpad, past the end, the pointer resting there (by steps that
    // don't land on the end itself: from there egui hands them to the dialog's own scrolling).
    let after = scroll(&mut a, -37.0, egui::MouseWheelSource::Trackpad).expect("the last rule, still drawn");
    assert!((after - end).abs() < 1.0, "the last rule's bottom went from {end} to {after}: blank space under it");
}

/// The folder a rule or a Quick Step moves to is named as the folder pane names it: the Archive
/// folder took the Archive command's word, a verb in most languages (German's "Archivieren" for
/// "Archiv"), in **Then move to** and in what a rule is said to do.
#[test]
fn the_archive_moved_to_is_the_folder_not_the_command() {
    use crate::dialogs::{QuickStepForm, StepMove};
    use mailcraft_engine::model::{FolderRole, organize::RuleAction};
    let (mut a, _) = app("rules-archive-folder");
    let ctx = egui::Context::default();
    let mut apart = 0;
    for lang in crate::i18n::Lang::all() {
        a.ui.language = lang.code().to_string();
        crate::i18n::set_current(lang);
        for role in [FolderRole::Archive, FolderRole::Trash, FolderRole::Junk] {
            let pane = a.session.accounts[0].folders.iter().find(|f| f.role == role).map(crate::i18n::folder).expect("the sample's");
            assert_eq!(QuickStepForm::move_label(&a.session, &StepMove::Role(role)), pane, "{}", lang.code());
            let said = crate::dialogs::describe_actions(&a.session, &[RuleAction::MoveToRole(role)]);
            assert_eq!(said, tf!("move to {folder}", folder = pane), "{}", lang.code());
        }
        apart += usize::from(crate::i18n::tc("folder", "Archive") != crate::i18n::t("Archive"));
    }
    assert!(apart > 10, "{apart} languages tell the folder from the command");
    // As the dialog draws it: a new step moves to the Archive.
    a.ui.language = "de".into();
    crate::i18n::set_current(crate::i18n::Lang::all().find(|l| l.code() == "de").expect("German"));
    a.ui.dialog = Some(Dialog::QuickStep(Box::new(QuickStepForm::new(&a.session))));
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..4 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    let label = texts.iter().find(|d| d.text == crate::i18n::t("Then move to")).map(|d| d.rect).expect("Then move to");
    let beside: Vec<&str> = texts
        .iter()
        .filter(|d| (d.rect.center().y - label.center().y).abs() < 4.0 && d.rect.left() > label.right())
        .map(|d| d.text.as_str())
        .collect();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(beside.contains(&"Archiv"), "{beside:?}");
}

/// **Then move to** names the user's own folders as people read them, as the rule dialog and the
/// folder pane do, in the order of those names: it listed them by their paths on the server, as
/// IMAP spells them (`R&AOQ-kningar`, `INBOX`, `Projects/Short film`).
#[test]
fn a_quick_steps_folders_are_named_as_people_read_them() {
    use crate::dialogs::{QuickStepForm, StepMove};
    let (mut a, _) = app("quick-step-folders");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    for path in ["R&AOQ-kningar", "&AMQ-renden"] {
        let mut f = a.session.folder("sample", "Projects").cloned().expect("the sample's");
        f.path = path.into();
        a.session.accounts[0].folders.push(f);
    }
    a.ui.language = "sv".into();
    crate::i18n::set_current(crate::i18n::Lang::all().find(|l| l.code() == "sv").expect("Swedish"));
    let mut form = QuickStepForm::new(&a.session);
    let names: Vec<String> = form.folders.iter().map(|p| QuickStepForm::move_label(&a.session, &StepMove::Folder(p.clone()))).collect();
    form.move_to = StepMove::Folder("R&AOQ-kningar".into());
    a.ui.dialog = Some(Dialog::QuickStep(Box::new(form)));
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    // The one it moves to; then the whole list, dropped down.
    let said = named(&ctx, &mut a, size);
    let label = said.iter().find(|n| n.name() == Some(crate::i18n::t("Then move to"))).and_then(Named::centre).expect("Then move to");
    let list = said
        .iter()
        .filter(|n| n.role == egui::accesskit::Role::ComboBox)
        .filter_map(|n| n.rect)
        .find(|r| (r.center().y - label.y).abs() < 4.0)
        .expect("the list beside it");
    let chosen: Vec<String> = drawn_text(&ctx, &mut a, size).into_iter().filter(|d| list.contains(d.rect.center())).map(|d| d.text).collect();
    click(&ctx, &mut a, list.center());
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts: Vec<String> = drawn_text(&ctx, &mut a, size).into_iter().map(|d| d.text).collect();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    let from = texts.iter().position(|t| t == "Flytta inte").unwrap_or_else(|| panic!("the list didn't open: {texts:?}"));
    let offered: Vec<&str> = texts[from..].iter().map(String::as_str).take(7).collect();
    let expected = ["Flytta inte", "Arkiv", "Borttaget", "Skräppost", "Inkorg", "Projects", "Projects › Short film"];
    assert_eq!(offered, expected, "the rows with room to show");
    assert_eq!(names, ["Inkorg", "Projects", "Projects › Short film", "Räkningar", "Ärenden"]);
    assert_eq!(chosen, ["Räkningar"], "the one it moves to, by its name");
    // What it does is as it was: the folder by its path.
    let Some(Dialog::QuickStep(f)) = &a.ui.dialog else { panic!("the dialog") };
    assert_eq!(f.actions(), [json!({"do": "markRead"}), json!({"do": "moveTo", "value": "R&AOQ-kningar"})]);
}
