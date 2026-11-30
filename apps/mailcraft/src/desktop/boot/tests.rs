//! The window before MailCraft is in it, started put away.

use super::*;

/// A start with the window put away (in the notification area), its data files opened: one
/// that couldn't be when `problem`.
fn booting(problem: bool) -> Booting {
    let progress = Arc::new(OpenProgress::finished());
    if problem {
        progress.fail("ann@studio.example.mailcraft", "The process cannot access the file because it is being used by another process.".into());
    }
    let (_, opened) = mpsc::channel();
    Booting {
        card: BootCard::new("en", None),
        progress,
        opened,
        came: Some(Opened { store: None, session: None, moved: None }),
        start: None,
        instance: None,
        updater: None,
        handed: args::Handed::default(),
        native_wayland: false,
        frame_guard: None,
        put_away: true,
        away: None,
    }
}

/// What one pass of `b` asks of the window.
fn pass(b: &mut Booting, ctx: &egui::Context) -> Vec<egui::ViewportCommand> {
    ctx.begin_pass(egui::RawInput::default());
    let _ = b.follow(ctx);
    let mut out = ctx.end_pass();
    // Nothing is drawn here: the font atlas it made is let go.
    out.textures_delta.clear();
    out.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
}

/// #260: MailCraft set to start in the notification area, a data file couldn't be opened (held
/// by another program): the card saying so waits for Continue, and the window was hidden, with
/// no icon in the notification area yet. MailCraft ran unseen for good, and only Task Manager
/// could end it. The window comes up for the card; with nothing to ask, it stays put away.
#[test]
fn a_card_that_asks_brings_the_window_up() {
    let ctx = egui::Context::default();
    let mut b = booting(true);
    let first = pass(&mut b, &ctx);
    assert!(first.contains(&egui::ViewportCommand::Visible(true)), "the window comes up: {first:?}");
    assert_eq!(b.away, None, "not put away any more, once MailCraft is in the window");
    assert!(pass(&mut b, &ctx).is_empty(), "asked once");

    let mut b = booting(false);
    let first = pass(&mut b, &ctx);
    assert!(!first.contains(&egui::ViewportCommand::Visible(true)), "nothing to ask: put away still, {first:?}");
    assert!(b.away.is_some());
}
