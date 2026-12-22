//! A window opening where it was left: inside the part of its monitor the system leaves to windows
//! (its work area), below a taskbar along the top and no bigger than the room beside it
//! (VectorCraft's fix), and full screen if it was left so.

use crate::{Monitors, WindowPlace};

fn rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

/// A window whose outer rect is `outer` and inner `inner`, on a 1920 x 1080 monitor.
fn opened(outer: egui::Rect, inner: egui::Rect) -> egui::ViewportInfo {
    egui::ViewportInfo {
        outer_rect: Some(outer),
        inner_rect: Some(inner),
        monitor_size: Some(egui::vec2(1920.0, 1080.0)),
        native_pixels_per_point: Some(1.0),
        ..Default::default()
    }
}

/// A taskbar 48 points tall along the top of a 1920 x 1080 monitor.
const TOP_BAR: egui::Rect = egui::Rect { min: egui::pos2(0.0, 48.0), max: egui::pos2(1920.0, 1080.0) };

/// A window saved at the top edge, under a taskbar along the top, comes down below it, staying
/// where it was across; one below the taskbar stays put. Its title bar can be grabbed again.
#[test]
fn a_window_under_a_taskbar_along_the_top_comes_down_below_it() {
    let under = opened(rect(100.0, 0.0, 1000.0, 700.0), rect(100.0, 0.0, 1000.0, 700.0));
    assert_eq!(WindowPlace::fit_in(&under, true, TOP_BAR), Some((egui::pos2(100.0, 48.0), egui::vec2(1000.0, 700.0))));
    let below = opened(rect(100.0, 200.0, 1000.0, 700.0), rect(100.0, 200.0, 1000.0, 700.0));
    assert_eq!(WindowPlace::fit_in(&below, true, TOP_BAR), None);
    // Its title bar past the top of a screen with no taskbar there: brought down onto it.
    let whole = rect(0.0, 0.0, 1920.0, 1040.0);
    let past_top = opened(rect(300.0, -20.0, 1000.0, 700.0), rect(300.0, -20.0, 1000.0, 700.0));
    assert_eq!(WindowPlace::fit_in(&past_top, true, whole), Some((egui::pos2(300.0, 0.0), egui::vec2(1000.0, 700.0))));
}

/// A window taller than the room below the taskbar, its system frame included, is made to fit
/// it and centred there; one that fits but for the borders Windows leaves unseen round a framed
/// window (a window snapped to half the screen) is left as it is.
#[test]
fn a_window_too_tall_for_the_work_area_is_made_to_fit_it() {
    // 1900 x 1060 inside a 16 x 39 frame (title bar and borders).
    let tall = opened(rect(0.0, 0.0, 1916.0, 1099.0), rect(8.0, 31.0, 1900.0, 1060.0));
    let (pos, size) = WindowPlace::fit_in(&tall, true, TOP_BAR).unwrap();
    assert_eq!(size, egui::vec2(1900.0, 1032.0 - 39.0));
    assert_eq!(pos, egui::pos2(2.0, 48.0));
    // Snapped to the left half of a screen with its taskbar at the bottom: 7 unseen pixels at
    // the left, right and bottom.
    let work = rect(0.0, 0.0, 1920.0, 1032.0);
    let snapped = opened(rect(-7.0, 0.0, 974.0, 1039.0), rect(1.0, 31.0, 958.0, 1000.0));
    assert_eq!(WindowPlace::fit_in(&snapped, true, work), None);
    // Never smaller than the smallest window, where the work area has room for it.
    let huge = opened(rect(0.0, 0.0, 4000.0, 3000.0), rect(0.0, 0.0, 4000.0, 3000.0));
    assert_eq!(WindowPlace::fit_in(&huge, true, rect(0.0, 0.0, 1366.0, 728.0)).map(|f| f.1), Some(egui::vec2(1366.0, 728.0)));
    assert_eq!(WindowPlace::fit_in(&huge, true, rect(0.0, 0.0, 640.0, 400.0)).map(|f| f.1), Some(egui::vec2(640.0, 400.0)));
    // Maximized: the system keeps it to the work area itself.
    let maximized = egui::ViewportInfo { maximized: Some(true), ..tall };
    assert_eq!(WindowPlace::fit_in(&maximized, true, TOP_BAR), None);
}

/// A window the system placed past the work area's edge is centred in it; restored there (the
/// user put it so), it stays.
#[test]
fn a_window_placed_past_the_work_area_is_centred_in_it() {
    let past = opened(rect(1200.0, 400.0, 1000.0, 700.0), rect(1200.0, 400.0, 1000.0, 700.0));
    assert_eq!(WindowPlace::fit_in(&past, false, TOP_BAR), Some((egui::pos2(460.0, 214.0), egui::vec2(1000.0, 700.0))));
    assert_eq!(WindowPlace::fit_in(&past, true, TOP_BAR), None);
}

/// Issue #316: on a Mac, a window that filled the screen's work area, its title bar included,
/// came back 20 points short at the right and the bottom, as macOS opens a window that size. Once
/// it has opened it's put back at the size it was left at, which fits there; one that opened at
/// its size is left as it is, and so is one left bigger than the work area (made to fit it).
#[test]
fn a_window_opened_smaller_than_it_was_left_is_put_back() {
    // A Mac's 1024 x 768 screen at 100 %: the menu bar 31 points tall, the Dock under the work
    // area; a window's title bar 32 points tall.
    let screen = rect(0.0, 0.0, 1024.0, 768.0);
    let work = rect(0.0, 31.0, 1024.0, 674.0);
    let monitors = Monitors { all: vec![screen], primary: Some(screen), work: vec![work] };
    let left =
        WindowPlace { x: 0.0, y: 31.0, w: 1024.0, h: 642.0, maximized: false, full_screen: false, monitor: Some([1024.0, 768.0]), scale: None };
    // What the window asks once it has opened at `outer`, left at `place`.
    let asked = |place: WindowPlace, outer: egui::Rect| {
        let inner = egui::Rect::from_min_max(outer.min + egui::vec2(0.0, 32.0), outer.max);
        let ctx = egui::Context::default();
        crate::set_monitors(&ctx, Some(monitors.clone()));
        let info = egui::ViewportInfo { monitor_size: Some(screen.size()), ..opened(outer, inner) };
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, inner.size())),
            viewports: std::iter::once((egui::ViewportId::ROOT, info)).collect(),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| crate::after_open(ui, Some(place)));
        out.textures_delta.clear();
        // Its title bar's theme egui tells every window as it opens.
        out.viewport_output.into_values().flat_map(|v| v.commands).filter(|c| !matches!(c, egui::ViewportCommand::SetTheme(_))).collect::<Vec<_>>()
    };
    // As macOS opened it: 1004 x 654, its title bar included.
    let short = asked(left, rect(0.0, 31.0, 1004.0, 654.0));
    assert!(short.contains(&egui::ViewportCommand::InnerSize(egui::vec2(1024.0, 642.0))), "back to its size: {short:?}");
    assert!(short.contains(&egui::ViewportCommand::OuterPosition(egui::pos2(0.0, 31.0))), "where it was: {short:?}");
    // Opened as it was left: nothing asked.
    assert_eq!(asked(left, rect(0.0, 31.0, 1024.0, 674.0)), []);
    // Smaller and away from the edges, opened so: nothing asked.
    let small = WindowPlace { x: 60.0, y: 90.0, w: 900.0, h: 568.0, ..left };
    assert_eq!(asked(small, rect(60.0, 90.0, 900.0, 600.0)), []);
    // Left taller than the work area has room for, title bar included: not put back to that.
    let tall = WindowPlace { h: 700.0, ..left };
    assert!(!asked(tall, rect(0.0, 31.0, 1004.0, 654.0)).iter().any(|c| matches!(c, egui::ViewportCommand::InnerSize(s) if s.y > 642.0)));
}

/// The window opens inside the work area of the monitor most of it is on, in its points; with
/// none listed it keeps room for a panel on each side of its monitor, as before.
#[test]
fn the_work_area_is_the_one_of_the_monitor_its_on() {
    let left = rect(0.0, 0.0, 3840.0, 2160.0);
    let right = rect(3840.0, 0.0, 1920.0, 1080.0);
    let monitors = Monitors {
        all: vec![left, right],
        primary: Some(left),
        // A taskbar along the top of the right-hand monitor, 48 pixels tall.
        work: vec![rect(0.0, 0.0, 3840.0, 2064.0), rect(3840.0, 48.0, 1920.0, 1032.0)],
    };
    // On the right-hand monitor at its title bar's height, at 100 %.
    let on_right = opened(rect(4000.0, 0.0, 1000.0, 700.0), rect(4000.0, 0.0, 1000.0, 700.0));
    assert_eq!(crate::app::work_area(&on_right, Some(&monitors), 1.0), Some(rect(3840.0, 48.0, 1920.0, 1032.0)));
    // On the left-hand one, at 200 %: its work area in points.
    let on_left =
        egui::ViewportInfo { native_pixels_per_point: Some(2.0), ..opened(rect(100.0, 100.0, 800.0, 600.0), rect(100.0, 100.0, 800.0, 600.0)) };
    assert_eq!(crate::app::work_area(&on_left, Some(&monitors), 1.0), Some(rect(0.0, 0.0, 1920.0, 1032.0)));
    assert_eq!(crate::app::work_area(&on_left, Some(&Monitors { work: vec![], ..monitors }), 1.0), None);
    assert_eq!(crate::app::work_area(&on_left, None, 1.0), None);
}

/// On a Mac, a window quit while full screen came back as a normal window filling the screen:
/// its full-screen frame was noted as its place. Full screen, its place before is kept and it's
/// noted full screen; it opens at that place and is asked full screen once shown, as other Mac
/// apps come back; out of full screen again, it's noted as it is.
#[test]
fn a_window_left_full_screen_opens_full_screen_again() {
    let screen = rect(0.0, 0.0, 1440.0, 900.0);
    let raw = |info: egui::ViewportInfo| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, info.inner_rect.map_or(screen.size(), |r| r.size()))),
        viewports: std::iter::once((egui::ViewportId::ROOT, info)).collect(),
        ..Default::default()
    };
    let noted = |info: egui::ViewportInfo, place: &mut Option<WindowPlace>| {
        let ctx = egui::Context::default();
        ctx.run_ui(raw(info), |ui| WindowPlace::note(place, ui)).textures_delta.clear();
    };
    let at = |outer: egui::Rect, full: bool| egui::ViewportInfo {
        fullscreen: Some(full),
        maximized: Some(false),
        monitor_size: Some(screen.size()),
        ..opened(outer, egui::Rect::from_min_max(outer.min + egui::vec2(0.0, 32.0), outer.max))
    };
    let normal = rect(100.0, 80.0, 1000.0, 732.0);
    let mut place = None;
    noted(at(normal, false), &mut place);
    let before = place.expect("noted");
    assert_eq!((before.x, before.y, before.w, before.h, before.full_screen), (100.0, 80.0, 1000.0, 700.0, false));
    // Full screen: the screen's whole size, its title bar hidden.
    let full = egui::ViewportInfo { inner_rect: Some(screen), outer_rect: Some(screen), ..at(screen, true) };
    noted(full.clone(), &mut place);
    let left = place.expect("still noted");
    assert_eq!(left, WindowPlace { full_screen: true, ..before }, "its place before kept");
    // Kept so, and read back so; a place kept before full screen was is read as not.
    let kept = serde_json::to_value(left).unwrap();
    assert_eq!(kept["fullScreen"], serde_json::json!(true));
    assert_eq!(serde_json::from_value::<WindowPlace>(kept).unwrap(), left);
    assert!(serde_json::to_value(before).unwrap().get("fullScreen").is_none());
    // Opened again: at its place, not maximized, then asked full screen once it's shown.
    let opened_at = left.apply(crate::os_window(), 1.0);
    assert_eq!((opened_at.inner_size, opened_at.maximized), (Some(egui::vec2(1000.0, 700.0)), Some(false)));
    let asked = |info: egui::ViewportInfo| {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(raw(info), |ui| crate::after_open(ui, Some(left)));
        out.textures_delta.clear();
        out.viewport_output.into_values().flat_map(|v| v.commands).filter(|c| matches!(c, egui::ViewportCommand::Fullscreen(_))).collect::<Vec<_>>()
    };
    assert_eq!(asked(at(normal, false)), [egui::ViewportCommand::Fullscreen(true)]);
    assert_eq!(asked(full.clone()), [], "already full screen");
    // Out of full screen: noted where it is, not full screen.
    noted(at(rect(200.0, 100.0, 900.0, 632.0), false), &mut place);
    assert_eq!(place.map(|p| (p.x, p.w, p.full_screen)), Some((200.0, 900.0, false)));
    // Full screen from its very first frame (never placed): its size noted, full screen.
    let mut first = None;
    noted(full, &mut first);
    assert!(first.is_some_and(|p| p.full_screen && !p.maximized && p.usable().is_some()), "{first:?}");
}

/// A window left on a monitor of another scale than the main one's goes back to it: made from
/// points at the main one's 150 %, one at -1,080 pixels opened at -1,620, past the left monitor's
/// edge, and was centred on the main one. In place, or with its monitor gone, it isn't moved here.
#[test]
fn a_window_goes_back_to_a_monitor_of_another_scale() {
    let rect = |x: f32, y: f32, w: f32, h: f32| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    let (main, left) = (rect(0.0, 0.0, 3840.0, 2160.0), rect(-1080.0, 0.0, 1080.0, 1920.0));
    let both = Monitors { all: vec![main, left], primary: Some(main), ..Default::default() };
    let one = Monitors { all: vec![main], primary: Some(main), ..Default::default() };
    let info = |scale: f32, outer: egui::Rect| egui::ViewportInfo {
        native_pixels_per_point: Some(scale),
        outer_rect: Some(egui::Rect::from_min_max(outer.min / scale, outer.max / scale)),
        ..Default::default()
    };
    let saved = WindowPlace { x: -1060.0, y: 100.0, w: 1000.0, h: 800.0, maximized: false, full_screen: false, monitor: None, scale: Some(1.0) };
    let opened = info(1.5, rect(-1590.0, 150.0, 1500.0, 1200.0));
    let back = saved.misplaced(&opened, Some(&both), 1.0).expect("moved back");
    assert!((back * 1.5 - egui::pos2(-1060.0, 100.0)).length() < 0.01, "in the pixels it was at: {back:?}");
    assert_eq!(saved.misplaced(&info(1.0, rect(-1060.0, 100.0, 1016.0, 839.0)), Some(&both), 1.0), None, "there");
    assert_eq!(saved.misplaced(&opened, Some(&one), 1.0), None, "its monitor went");
    assert_eq!(saved.misplaced(&opened, None, 1.0), None, "monitors not known");
    assert_eq!(WindowPlace { scale: None, ..saved }.misplaced(&opened, Some(&both), 1.0), None, "saved before scales were kept");
    // At a larger text size, the same pixels.
    let back = saved.at_zoom(2.0).misplaced(&info(1.5, rect(-1590.0, 150.0, 1500.0, 1200.0)), Some(&both), 2.0).expect("moved back");
    assert!((back * 3.0 - egui::pos2(-1060.0, 100.0)).length() < 0.01, "{back:?}");
    // The other way round: a window on a monitor at 150 % right of a main one at 100 %, made with
    // the main one's scale, opened on that one.
    let (small, wide) = (rect(0.0, 0.0, 1920.0, 1080.0), rect(1920.0, 0.0, 3840.0, 2160.0));
    let sides = Monitors { all: vec![small, wide], primary: Some(small), ..Default::default() };
    let on_wide = WindowPlace { x: 1400.0, y: 100.0, scale: Some(1.5), ..saved };
    let back = on_wide.misplaced(&info(1.0, rect(1400.0, 100.0, 1000.0, 800.0)), Some(&sides), 1.0);
    assert_eq!(back, Some(egui::pos2(2100.0, 150.0)));
    // Maximized: on its own monitor is there, wherever its normal place is on it.
    let big = WindowPlace { maximized: true, ..saved };
    assert_eq!(big.misplaced(&info(1.0, rect(-1088.0, -8.0, 1096.0, 1888.0)), Some(&both), 1.0), None);
    assert!(big.misplaced(&info(1.5, rect(-12.0, -12.0, 3864.0, 2112.0)), Some(&both), 1.0).is_some(), "maximized on the main one");
}

/// A window left maximized on the monitor of another scale is restored where it was: its normal
/// place, made with the main monitor's 150 %, was half past the left one's edge. One restored by
/// dragging its title bar stays where it was dragged.
#[test]
fn a_maximized_window_is_restored_on_a_monitor_of_another_scale() {
    let rect = |x: f32, y: f32, w: f32, h: f32| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    let both = Monitors { all: vec![rect(0.0, 0.0, 3840.0, 2160.0), rect(-1080.0, 0.0, 1080.0, 1920.0)], ..Default::default() };
    let at =
        |x: f32, y: f32| egui::ViewportInfo { native_pixels_per_point: Some(1.0), outer_rect: Some(rect(x, y, 1000.0, 900.0)), ..Default::default() };
    let saved = WindowPlace { x: -1050.0, y: 150.0, w: 984.0, h: 861.0, maximized: true, full_screen: false, monitor: None, scale: Some(1.0) };
    assert_eq!(saved.mis_scaled(&at(-1575.0, 225.0), Some(&both), 1.0), Some(egui::pos2(-1050.0, 150.0)));
    assert_eq!(saved.mis_scaled(&at(-1050.0, 150.0), Some(&both), 1.0), None, "where it was");
    assert_eq!(saved.mis_scaled(&at(-700.0, 12.0), Some(&both), 1.0), None, "dragged there");
    assert_eq!(WindowPlace { scale: None, ..saved }.mis_scaled(&at(-1575.0, 225.0), Some(&both), 1.0), None, "saved before scales were kept");
}
