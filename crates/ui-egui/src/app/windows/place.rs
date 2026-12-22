//! Where MailCraft's windows open and are kept: each kind's place and size from last time, kept
//! on a screen that's there and inside its work area, and noted as the window moves; and their
//! title bars in MailCraft's light or dark.

use super::*;

/// Where a window was and how big (in points), and whether it was maximized: its normal place is
/// kept while maximized, so Restore goes back to it, as Outlook does.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
/// Where a window was and its size, in its monitor's own points (as the system has them, whatever
/// the interface's text size): a window keeps its size and place on the screen as the text is made
/// larger or smaller, and opens again so.
pub struct WindowPlace {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    #[serde(default)]
    pub maximized: bool,
    /// Full screen (a Mac's green button, or a Wayland desktop's), its normal place kept as while
    /// maximized: it opens there, then goes full screen once it's shown ([`after_open`]).
    #[serde(default, rename = "fullScreen", skip_serializing_if = "std::ops::Not::not")]
    pub full_screen: bool,
    /// The size of the monitor it was on, so a window whose monitor went (an external one
    /// unplugged) is brought back on screen ([`WindowPlace::rescue`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<[f32; 2]>,
    /// The pixels in one of those points, on the monitor it was on, for a window that opened on
    /// another ([`WindowPlace::misplaced`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
}

/// Room a window leaves on each side of its monitor for the taskbar, the Dock or a desktop panel,
/// which the monitor size (all egui reports) includes, where the system doesn't say where they are
/// ([`Monitors::work`]).
pub(crate) const SYSTEM_BAR: egui::Vec2 = egui::vec2(48.0, 48.0);

/// How far past a work area's sides and bottom a window it fits may reach: Windows draws the
/// resize border of a window it frames outside it, unseen (7 pixels at 100 %, in the outer rect).
const UNSEEN_BORDERS: f32 = 16.0;

/// The smallest a window is made to fit its monitor (the main window's minimum size).
pub(crate) const FIT_MIN: egui::Vec2 = egui::vec2(760.0, 480.0);

/// The monitors as the system lists them, in physical pixels: every one, and the primary one
/// where the system says which (not on Wayland, nor in the browser).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Monitors {
    pub all: Vec<egui::Rect>,
    pub primary: Option<egui::Rect>,
    /// The part of each that windows may use, without the taskbar, the Dock or the menu bar,
    /// where the system says (Windows, macOS).
    pub work: Vec<egui::Rect>,
}

fn monitors_id() -> egui::Id {
    egui::Id::unique("system-monitors")
}

/// Tell every window where the monitors are (the app asks the system every so often), for a
/// window opening where none is any more ([`WindowPlace::rescue`]).
pub fn set_monitors(ctx: &egui::Context, monitors: Option<Monitors>) {
    ctx.data_mut(|d| d.insert_temp(monitors_id(), monitors.map(std::sync::Arc::new)));
}

/// What [`set_monitors`] said last.
fn monitors(ctx: &egui::Context) -> Option<std::sync::Arc<Monitors>> {
    ctx.data(|d| d.get_temp::<Option<std::sync::Arc<Monitors>>>(monitors_id())).flatten()
}

/// The farthest left or up a window is put back, monitors being on those sides of the main one
/// too: short of where Windows keeps a minimized window (-32,000 pixels, so -8,000 points at
/// 200 % with the text at 200 %). One where no monitor is comes back ([`WindowPlace::rescue`]).
const FARTHEST: f32 = -7_000.0;

/// Whether most of `was` and most of `now` are on one monitor.
fn on_same(was: egui::Rect, now: egui::Rect, monitors: &Monitors) -> bool {
    let most = |r: egui::Rect| {
        let area = |m: &egui::Rect| Some(m.intersect(r)).filter(|b| b.is_positive()).map_or(0.0, |b| b.area());
        monitors.all.iter().max_by(|a, b| area(a).total_cmp(&area(b)))
    };
    most(was) == most(now)
}

/// How much of a window's top edge must be on one monitor for the pointer to drag it back.
const GRIP: egui::Vec2 = egui::vec2(96.0, 16.0);

/// Whether a [`GRIP`] of `window`'s top edge is on one of `monitors` (all in one unit).
pub(crate) fn reachable(window: egui::Rect, monitors: &[egui::Rect]) -> bool {
    let top = egui::Rect::from_min_size(window.min, egui::vec2(window.width(), window.height().min(GRIP.y)));
    let need = GRIP.min(top.size());
    monitors.iter().any(|m| {
        let on = top.intersect(*m);
        on.is_positive() && on.width() >= need.x && on.height() >= need.y
    })
}

/// Light or dark as chosen in MailCraft (none: as the system is), for the title bars the system
/// draws on its windows: they followed the system alone, a dark bar on a light MailCraft (issue
/// #74). Said once a frame by the main window; each window tells the system when it changes.
pub(crate) fn title_bars_in(ctx: &egui::Context, dark: Option<bool>) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("title-bars-in"), dark));
}

/// This window's title bar in MailCraft's light or dark ([`title_bars_in`]).
fn title_bar_follows(ctx: &egui::Context) {
    let Some(dark) = ctx.data(|d| d.get_temp::<Option<bool>>(egui::Id::unique("title-bars-in"))) else { return };
    // Told again over a window's first frames: one that's just opening doesn't take it yet (on
    // X11 it stayed as it opened).
    const TIMES: u8 = 3;
    let told = egui::Id::unique(("title-bar-told", ctx.viewport_id()));
    let times = match ctx.data(|d| d.get_temp::<(Option<bool>, u8)>(told)) {
        Some((was, times)) if was == dark => times,
        _ => 0,
    };
    if times >= TIMES {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(told, (dark, times + 1)));
    ctx.request_repaint();
    let theme = match dark {
        Some(true) => egui::SystemTheme::Dark,
        Some(false) => egui::SystemTheme::Light,
        None => egui::SystemTheme::SystemDefault,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
}

impl WindowPlace {
    /// Note where a window is now (nothing while it's minimized; while maximized, only that).
    /// Every window comes by here each frame: its title bar is kept in MailCraft's light or dark.
    ///
    /// On Wayland no window knows where it is (issue #310: KDE Plasma), so its size is noted
    /// without a place, the last place kept, as the system places it anyway; and maximized, as
    /// the first thing known of it. Neither was noted, and every start opened a small window.
    pub fn note(place: &mut Option<WindowPlace>, ui: &Ui) {
        title_bar_follows(ui.ctx());
        let v = ui.input(|i| i.viewport().clone());
        if v.minimized == Some(true) {
            return;
        }
        let zoom = ui.ctx().zoom_factor();
        let size = ui.input(|i| i.viewport_rect().size());
        // Full screen: its place as it was before, so it opens there next time and goes full
        // screen from it, as other Mac apps do; noted as a window filling the screen, it came back
        // as one, not full screen.
        if v.fullscreen == Some(true) {
            match place.as_mut() {
                Some(p) => p.full_screen = true,
                None => {
                    let monitor = monitor_of(&v).map(|m| [m.x, m.y]);
                    *place = Some(WindowPlace { w: size.x, h: size.y, full_screen: true, monitor, ..WindowPlace::default() }.scaled(zoom));
                }
            }
            return;
        }
        let maximized = v.maximized == Some(true);
        if maximized {
            match place.as_mut() {
                Some(p) => (p.maximized, p.full_screen) = (true, false),
                // Never placed: its size as it is, for when it's no longer maximized.
                None => {
                    let monitor = monitor_of(&v).map(|m| [m.x, m.y]);
                    *place = Some(WindowPlace { w: size.x, h: size.y, maximized: true, monitor, ..WindowPlace::default() }.scaled(zoom));
                }
            }
            return;
        }
        let monitor = monitor_of(&v).map(|m| [m.x, m.y]);
        let scale = v.native_pixels_per_point.filter(|s| s.is_finite() && *s > 0.0);
        match (v.outer_rect, v.inner_rect) {
            (Some(outer), Some(inner)) => {
                let here =
                    WindowPlace { x: outer.min.x, y: outer.min.y, w: inner.width(), h: inner.height(), monitor, scale, ..WindowPlace::default() };
                *place = Some(here.scaled(zoom));
            }
            _ if size.is_finite() && size.x > 0.0 && size.y > 0.0 => {
                let mut here = WindowPlace { w: size.x, h: size.y, maximized: false, monitor, ..WindowPlace::default() }.scaled(zoom);
                if let Some(was) = place.as_ref() {
                    (here.x, here.y) = (was.x, was.y);
                }
                *place = Some(here);
            }
            _ => {}
        }
    }

    /// Where to move a restored window, once its monitor is known (the other Craft apps' fix): a
    /// window whose monitor differs from the one it was saved on (an external monitor unplugged),
    /// or that the system's `monitors` say no monitor holds enough of to be dragged by, is
    /// centred on the primary monitor (whose top-left corner is the origin where the system
    /// doesn't say where it is). Sizes alone can't tell: a monitor unplugged can leave one of
    /// the same size (WordCraft found). A maximized window fills whichever monitor the system
    /// picks.
    /// The place and `monitors` in the window's points at text size `zoom` (egui's zoom factor).
    pub fn rescue(self, info: &egui::ViewportInfo, monitors: Option<&Monitors>, zoom: f32) -> Option<egui::Pos2> {
        if self.maximized {
            return None;
        }
        let now = monitor_of(info)?;
        let other = self.monitor.is_some_and(|saved| (now - egui::Vec2::from(saved)).length() > 1.0);
        // In the monitors' physical pixels.
        let ppp = pixels_per_point(info, zoom);
        let lost = match (monitors.filter(|m| !m.all.is_empty()), info.outer_rect.filter(|r| r.is_finite())) {
            (Some(m), Some(outer)) => !reachable(egui::Rect::from_min_max(outer.min * ppp, outer.max * ppp), &m.all),
            _ => false,
        };
        if !other && !lost {
            return None;
        }
        let primary = monitors.and_then(|m| m.primary).map(|r| egui::Rect::from_min_max(r.min / ppp, r.max / ppp));
        let area = primary.unwrap_or_else(|| egui::Rect::from_min_size(egui::Pos2::ZERO, now));
        let free = area.size() - egui::vec2(self.w, self.h);
        Some(area.min + (free / 2.0).max(egui::Vec2::ZERO))
    }

    /// Where to move a window that opened somewhere else than it was, on Windows with monitors at
    /// different scales: Windows places windows in pixels, and winit makes them from points with
    /// the scale of the monitor it starts on, so a window left on the other monitor opened past
    /// its edge or on the wrong one (FigCraft and DesignCraft found). None when it's there, or
    /// when no monitor is any more ([`WindowPlace::rescue`]). In the points of text size `zoom`,
    /// as the place is.
    pub fn misplaced(self, info: &egui::ViewportInfo, monitors: Option<&Monitors>, zoom: f32) -> Option<egui::Pos2> {
        let saved = self.scale.filter(|s| s.is_finite() && *s > 0.0)? * zoom_or_own(zoom);
        let was = egui::Rect::from_min_size(egui::pos2(self.x, self.y) * saved, egui::vec2(self.w, self.h) * saved);
        let ppp = pixels_per_point(info, zoom);
        let outer = info.outer_rect.filter(|r| r.is_finite())?;
        let now = egui::Rect::from_min_max(outer.min * ppp, outer.max * ppp);
        let there = if self.maximized { on_same(was, now, monitors?) } else { (now.min - was.min).length() <= 2.0 };
        (!there && reachable(was, &monitors?.all)).then(|| (was.min.to_vec2() / ppp).to_pos2())
    }

    /// Where to move a window that opened maximized, now it's restored for the first time, if its
    /// normal place was made with another monitor's scale (Windows, as [`WindowPlace::misplaced`]):
    /// left at -1,050 pixels on a monitor at 100 %, it was restored at -1,575, half of it past the
    /// edge, the main monitor being at 150 %. Known by both its sides being out by one factor, so
    /// a window restored by dragging its title bar stays where it was dragged.
    pub fn mis_scaled(self, info: &egui::ViewportInfo, monitors: Option<&Monitors>, zoom: f32) -> Option<egui::Pos2> {
        let saved = self.scale.filter(|s| s.is_finite() && *s > 0.0)? * zoom_or_own(zoom);
        let ppp = pixels_per_point(info, zoom);
        let now = info.outer_rect.filter(|r| r.is_finite())?.min.to_vec2() * ppp;
        let place = egui::vec2(self.x, self.y);
        let factor = now.length() / place.length().max(1.0);
        let by_a_factor = (now - place * factor).length() <= 2.0 && (now - place * saved).length() > 2.0;
        let was = egui::Rect::from_min_size((place * saved).to_pos2(), egui::vec2(self.w, self.h) * saved);
        (by_a_factor && reachable(was, &monitors?.all)).then(|| (was.min.to_vec2() / ppp).to_pos2())
    }

    /// Once the monitor is known, a smaller size and a centred position for a window that doesn't
    /// fit on it, frame included: one saved on a bigger screen, or the default size on a laptop,
    /// reached under the taskbar or past the screen's edge (WordCraft found). `restored`: it was
    /// put where a saved place says (perhaps another monitor), so only its size counts; one the
    /// system placed is on the primary monitor, so its position counts too.
    pub fn fit(info: &egui::ViewportInfo, restored: bool) -> Option<(egui::Pos2, egui::Vec2)> {
        if info.maximized == Some(true) || info.fullscreen == Some(true) || info.minimized == Some(true) {
            return None;
        }
        let monitor = monitor_of(info)?;
        let inner = info.inner_rect.filter(|r| r.is_finite())?;
        let outer = info.outer_rect.filter(|r| r.is_finite()).unwrap_or(inner);
        let frame = (outer.size() - inner.size()).max(egui::Vec2::ZERO);
        let room = monitor - 2.0 * SYSTEM_BAR;
        let too_big = outer.width() > room.x || outer.height() > room.y;
        let edge = monitor - SYSTEM_BAR;
        let past_edge = !restored && (outer.max.x > edge.x || outer.max.y > edge.y);
        if !too_big && !past_edge {
            return None;
        }
        let size = (room - frame).min(inner.size()).max(FIT_MIN);
        let free = monitor - (size + frame);
        Some((egui::pos2((free.x / 2.0).max(0.0), (free.y / 2.0).max(0.0)), size))
    }

    /// As [`WindowPlace::fit`], where the system says what part of the monitor windows may use
    /// (`work`, in points): a window that doesn't fit in it, frame included, is made smaller and
    /// centred there; one whose title bar is above it (under a taskbar or the menu bar along the
    /// top, or past the screen's top) is moved down into it, as little as it takes; one the system
    /// placed past its edge is centred there. A window that fits it to within the borders the
    /// system leaves unseen round a window it frames is left as it is.
    pub fn fit_in(info: &egui::ViewportInfo, restored: bool, work: egui::Rect) -> Option<(egui::Pos2, egui::Vec2)> {
        if info.maximized == Some(true) || info.fullscreen == Some(true) || info.minimized == Some(true) {
            return None;
        }
        let inner = info.inner_rect.filter(|r| r.is_finite())?;
        let outer = info.outer_rect.filter(|r| r.is_finite()).unwrap_or(inner);
        let frame = (outer.size() - inner.size()).max(egui::Vec2::ZERO);
        let too_big = outer.width() > work.width() + UNSEEN_BORDERS || outer.height() > work.height() + UNSEEN_BORDERS;
        // The top edge has no unseen border: a title bar above the work area can't be grabbed.
        let above = outer.min.y < work.min.y - 1.0;
        let past = !restored
            && (outer.min.x < work.min.x - UNSEEN_BORDERS || outer.max.x > work.max.x + UNSEEN_BORDERS || outer.max.y > work.max.y + UNSEEN_BORDERS);
        if !too_big && !above && !past {
            return None;
        }
        let room = (work.size() - frame).max(egui::Vec2::ZERO);
        let size = if too_big { inner.size().min(room).max(FIT_MIN.min(room)) } else { inner.size() };
        let free = (work.size() - (size + frame)).max(egui::Vec2::ZERO);
        let pos = if too_big || past {
            work.min + free / 2.0
        } else {
            egui::pos2(outer.min.x.clamp(work.min.x, work.min.x + free.x), outer.min.y.clamp(work.min.y, work.min.y + free.y))
        };
        Some((pos, size))
    }

    /// Where and how big to put back a window restored from this place (in points) that the
    /// system opened smaller than it, though it fits the work area `work`, frame included: its
    /// size, where it is, moved in only as far as that takes (issue #316: on a Mac, a window that
    /// filled the work area, its title bar included, came back 20 points short at the right and
    /// the bottom, as macOS opens a window that size). None when it opened at its size, or the
    /// size doesn't fit ([`WindowPlace::fit_in`] makes it).
    pub fn regrown(self, info: &egui::ViewportInfo, work: egui::Rect) -> Option<(egui::Pos2, egui::Vec2)> {
        if self.maximized || info.maximized == Some(true) || info.fullscreen == Some(true) || info.minimized == Some(true) {
            return None;
        }
        let inner = info.inner_rect.filter(|r| r.is_finite())?;
        let outer = info.outer_rect.filter(|r| r.is_finite()).unwrap_or(inner);
        let frame = (outer.size() - inner.size()).max(egui::Vec2::ZERO);
        let size = egui::vec2(self.w, self.h);
        let short = inner.width() < size.x - 1.0 || inner.height() < size.y - 1.0;
        let room = work.size() + egui::Vec2::splat(UNSEEN_BORDERS) - frame;
        if !short || size.x > room.x || size.y > room.y {
            return None;
        }
        let free = (work.size() - (size + frame)).max(egui::Vec2::ZERO);
        let pos = egui::pos2(outer.min.x.clamp(work.min.x, work.min.x + free.x), outer.min.y.clamp(work.min.y, work.min.y + free.y));
        Some((pos, size))
    }

    /// A place that's sensible to open at: a real size, and on a screen as far as can be told.
    pub fn usable(self) -> Option<WindowPlace> {
        let fine = |v: f32| v.is_finite();
        (fine(self.x) && fine(self.y) && self.w >= 200.0 && self.h >= 150.0 && self.w < 20_000.0 && self.h < 20_000.0)
            .then_some(self)
            .filter(|p| p.x > FARTHEST && p.y > FARTHEST && p.x < 20_000.0 && p.y < 20_000.0)
    }

    /// This place, kept in the monitor's own points, in the points of text size `zoom` (egui's
    /// zoom factor), which windows are placed and measured in; or back, by `1 / zoom`.
    pub fn at_zoom(self, zoom: f32) -> WindowPlace {
        self.scaled(1.0 / zoom_or_own(zoom))
    }

    fn scaled(self, by: f32) -> WindowPlace {
        let by = zoom_or_own(by);
        WindowPlace {
            x: self.x * by,
            y: self.y * by,
            w: self.w * by,
            h: self.h * by,
            maximized: self.maximized,
            full_screen: self.full_screen,
            monitor: self.monitor.map(|[w, h]| [w * by, h * by]),
            scale: self.scale,
        }
    }

    /// Open a window where this place says, at text size `zoom` (egui's zoom factor; 1 for the
    /// main window, opened before the text size is set).
    pub fn apply(self, b: egui::ViewportBuilder, zoom: f32) -> egui::ViewportBuilder {
        match self.at_zoom(zoom).usable() {
            // On Windows, winit 0.30.13 showed a window created maximized at once, though eframe
            // keeps it hidden until its first frame: it appeared, vanished and appeared again. The
            // patched winit (storytold/winit) maximizes a hidden window only as it's shown.
            Some(p) => b.with_position([p.x, p.y]).with_inner_size([p.w, p.h]).with_maximized(p.maximized),
            None => b,
        }
    }
}

/// What a window does once it has opened, from its place as it opened (`place`), called at the
/// top of each of its frames before the place is noted again: on the first frame that knows its
/// monitor, one restored where no monitor is any more is brought back ([`WindowPlace::rescue`]),
/// one too big for its screen is made to fit ([`WindowPlace::fit`]), and one left full screen goes
/// full screen again.
///
/// [`forget_open`] when it closes, so it does the same when it opens again.
pub fn after_open(ui: &Ui, place: Option<WindowPlace>) {
    let ctx = ui.ctx();
    let id = egui::Id::unique(("after-open", ctx.viewport_id()));
    let zoom = ctx.zoom_factor();
    let place = place.map(|p| p.at_zoom(zoom)).and_then(WindowPlace::usable);
    // Absent: its first frame; Some(pending): still to check once the monitor is known.
    let pending: Option<Option<WindowPlace>> = ctx.data(|d| d.get_temp(id));
    // A window with no place (the system put it) is checked too.
    let pending = pending.unwrap_or_else(|| Some(place.unwrap_or_default()));
    let info = ui.input(|i| i.viewport().clone());
    let known = monitor_of(&info).is_some();
    // Opened maximized: looked at once more as it's first restored.
    let unrestored = egui::Id::unique(("opened-maximized", ctx.viewport_id()));
    if cfg!(windows)
        && info.maximized == Some(false)
        && let Some(p) = ctx.data_mut(|d| d.remove_temp::<WindowPlace>(unrestored))
        && let Some(pos) = p.mis_scaled(&info, monitors(ctx).as_deref(), zoom)
    {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
    }
    let pending = match pending {
        Some(p) if known => {
            // Before anything is measured against the monitor it's on: put on its own one first,
            // a few frames at most, as it changes scale on the way.
            let moves = egui::Id::unique(("moved-back", ctx.viewport_id()));
            let moved = ctx.data(|d| d.get_temp::<u8>(moves)).unwrap_or(0);
            if cfg!(windows)
                && moved < 3
                && let Some(pos) = p.misplaced(&info, monitors(ctx).as_deref(), zoom)
            {
                ctx.data_mut(|d| {
                    d.insert_temp(moves, moved + 1);
                    d.insert_temp(id, Some(p));
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                ctx.request_repaint();
                return;
            }
            ctx.data_mut(|d| d.remove_temp::<u8>(moves));
            if cfg!(windows) && p.maximized && info.maximized == Some(true) {
                ctx.data_mut(|d| d.insert_temp(unrestored, p));
            }
            let restored = place.is_some();
            // Maximized as it opened, and not now: an X11 window manager (KWin under XWayland,
            // issue #310) passes over maximizing a window that isn't shown yet, which is how it
            // was asked; asked again now it's shown.
            if p.maximized && info.maximized == Some(false) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
            let work = work_area(&info, monitors(ctx).as_deref(), zoom);
            if let Some(pos) = p.rescue(&info, monitors(ctx).as_deref(), zoom) {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            } else if !p.maximized
                && let Some((pos, size)) = match work {
                    Some(work) => WindowPlace::fit_in(&info, restored, work),
                    None => WindowPlace::fit(&info, restored),
                }
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            } else if restored && let Some((pos, size)) = work.and_then(|work| p.regrown(&info, work)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            }
            // Left full screen: asked now, as macOS takes a window full screen only once it's
            // shown (eframe shows it before this frame's commands), from its normal place, which
            // it goes back to on leaving full screen.
            if p.full_screen && info.fullscreen != Some(true) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
            None
        }
        other => other,
    };
    ctx.data_mut(|d| d.insert_temp(id, pending));
}

/// What every window does at the top of each of its frames: [`after_open`] from where windows of
/// its `kind` ("main", "message", "compose", "source") were last, then where it is now noted
/// there for the next one.
pub(crate) fn track_place(places: &mut std::collections::BTreeMap<String, WindowPlace>, kind: &str, ui: &Ui) {
    let mut place = places.get(kind).copied();
    after_open(ui, place);
    WindowPlace::note(&mut place, ui);
    if let Some(p) = place {
        // The kind's key made only the once, not at every frame.
        match places.get_mut(kind) {
            Some(kept) => *kept = p,
            None => {
                places.insert(kind.to_string(), p);
            }
        }
    }
}

/// The work area ([`Monitors::work`]) of the monitor most of a window is on, in its points at
/// text size `zoom` (egui's zoom factor).
pub(crate) fn work_area(info: &egui::ViewportInfo, monitors: Option<&Monitors>, zoom: f32) -> Option<egui::Rect> {
    let ppp = pixels_per_point(info, zoom);
    let outer = info.outer_rect.filter(|r| r.is_finite())?;
    let window = egui::Rect::from_min_max(outer.min * ppp, outer.max * ppp);
    let on = |w: &egui::Rect| {
        let both = w.intersect(window);
        if both.is_positive() { both.area() } else { 0.0 }
    };
    let work = monitors?.work.iter().filter(|w| w.is_finite() && w.is_positive() && on(w) > 0.0).max_by(|a, b| on(a).total_cmp(&on(b)))?;
    Some(egui::Rect::from_min_max(work.min / ppp, work.max / ppp))
}

/// The physical pixels in one of a window's points: the monitor's scale, times the text size
/// (egui's zoom factor), as egui measures windows and monitors.
fn pixels_per_point(info: &egui::ViewportInfo, zoom: f32) -> f32 {
    info.native_pixels_per_point.filter(|p| p.is_finite() && *p > 0.0).unwrap_or(1.0) * zoom_or_own(zoom)
}

/// A zoom factor to measure by: one that makes no sense is the interface's own.
fn zoom_or_own(zoom: f32) -> f32 {
    if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 }
}

/// A window's size in the monitor's own points as egui's points at text size `zoom`: the size a
/// window opens at, and the least it can be, stay as they are on the screen at any text size (at
/// 200 % a message window's least height was taller than a laptop's screen).
pub(crate) fn at_zoom(size: [f32; 2], zoom: f32) -> [f32; 2] {
    let zoom = zoom_or_own(zoom);
    [size[0] / zoom, size[1] / zoom]
}

/// The size of the monitor a window is on, when the system has told a sensible one.
fn monitor_of(info: &egui::ViewportInfo) -> Option<egui::Vec2> {
    info.monitor_size.filter(|m| m.is_finite() && m.x > 0.0 && m.y > 0.0)
}

/// The builder of window `viewport` with its size and place: while it's opening, `place` (where
/// windows of its kind were last) or, with none, `size` (in the monitor's own points); once open,
/// neither. eframe makes a window the size each pass's builder says when it differs from the
/// last, so a size given on every pass put a window the user had sized back to the first one,
/// as it opened at the last one's (issue #390).
pub(crate) fn placed(
    ctx: &egui::Context,
    viewport: egui::ViewportId,
    b: egui::ViewportBuilder,
    size: [f32; 2],
    place: Option<WindowPlace>,
) -> egui::ViewportBuilder {
    if !opening(ctx, viewport) {
        return b;
    }
    let zoom = ctx.zoom_factor();
    let b = b.with_inner_size(at_zoom(size, zoom));
    match place {
        Some(p) => p.apply(b, zoom),
        None => b,
    }
}

/// True until [`after_open`] has run for this viewport. Saved geometry goes into the builder
/// only then; egui turns a changed builder position into a move command, and windows of one
/// kind share a saved place, so passing it on later frames dragged sibling windows around.
pub(crate) fn opening(ctx: &egui::Context, viewport: egui::ViewportId) -> bool {
    ctx.data(|d| d.get_temp::<Option<WindowPlace>>(egui::Id::unique(("after-open", viewport))).is_none())
}

/// A closed window opens afresh next time ([`after_open`]).
pub(crate) fn forget_open(ctx: &egui::Context, viewport: egui::ViewportId) {
    ctx.data_mut(|d| {
        d.remove::<Option<WindowPlace>>(egui::Id::unique(("after-open", viewport)));
        d.remove::<Raised>(egui::Id::unique(("raised", viewport)));
        // Its title bar told MailCraft's light or dark again ([`title_bar_follows`]): a window
        // that opens again under the same id (the Reminders window, issue #299) is a new one,
        // which egui first tells the system's.
        d.remove::<(Option<bool>, u8)>(egui::Id::unique(("title-bar-told", viewport)));
    });
}
