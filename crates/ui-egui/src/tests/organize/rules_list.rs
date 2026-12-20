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
            assert_eq!(QuickStepForm::move_label(&StepMove::Role(role)), pane, "{}", lang.code());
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
