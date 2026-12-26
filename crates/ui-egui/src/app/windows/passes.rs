//! Windows of their own drawn each in a pass of its own (issue #287).
//!
//! Drawn inside the main window's pass (egui's immediate viewports), a window of its own had
//! eframe draw the main window again for every key typed in it: eframe can't draw such a window
//! by itself, so it draws its parent, which draws it. On a laptop's Intel graphics under Linux,
//! typing fast in a message written in its own window lagged where the reading pane kept up.
//!
//! On the desktop each is now an egui deferred viewport, which eframe draws by itself: its pass
//! locks the window's state ([`MailApp::shared`]), as the main window's pass does; both run on
//! the window's thread one after the other, so neither waits. A key typed in one draws that
//! window alone. The main window still says which windows there are, each pass, and has them
//! drawn after it: what it did, or what came from the network, may change what they show. A
//! window's pass that did something has the main window drawn too, for the same reason.
//!
//! Inside a page (the browser), and in the tests' contexts, a window is drawn inside the main
//! window's pass, as before.

use std::any::Any;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Mutex, MutexGuard, TryLockError, Weak};

use super::*;

/// What a window of its own draws in its pass; the actions it asks for go in the list.
pub(crate) type Draw = std::sync::Arc<dyn Fn(&mut MailApp, &mut Ui, &mut Vec<Action>) + Send + Sync>;

/// MailCraft's window state, shared with the passes of its windows of their own.
#[cfg(not(target_arch = "wasm32"))]
pub type SharedApp = Arc<Mutex<MailApp>>;

/// The window state the windows' passes lock, once it's shared ([`MailApp::shared`]).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(crate) struct Passes {
    app: Option<Weak<Mutex<MailApp>>>,
}

impl MailApp {
    /// The window state shared with its windows of their own, which from now on are drawn each
    /// in a pass of its own where the platform has windows (not inside a page). The app locks it
    /// for each of the main window's passes ([`MailApp::lock`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn shared(self) -> SharedApp {
        let app = Arc::new(Mutex::new(self));
        MailApp::lock(&app).ui.passes.app = Some(Arc::downgrade(&app));
        app
    }

    /// The shared window state, for one pass. A panic let go while it was held (to end MailCraft)
    /// leaves it as it was, to be closed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn lock(app: &Mutex<MailApp>) -> MutexGuard<'_, MailApp> {
        crate::lock(app)
    }

    /// Window `id`, drawn by `draw`: by itself in a pass of its own where it can be, inside this
    /// pass otherwise (its actions then in `acts`, done as the main window's).
    pub(crate) fn own_window(
        &mut self,
        ctx: &egui::Context,
        id: egui::ViewportId,
        builder: egui::ViewportBuilder,
        draw: Draw,
        acts: &mut Vec<Action>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        if !ctx.embed_viewports()
            && let Some(app) = self.ui.passes.app.clone()
        {
            ctx.show_viewport_deferred(id, builder, move |ui, _| own_pass(&app, ui, &draw));
            // Drawn again after the main window: what it did may change what the window shows.
            ctx.request_repaint_of(id);
            return;
        }
        let mut caught = None;
        ctx.show_viewport_immediate(id, builder, |ui, _| caught = self.drawn_by(ui, &draw, acts));
        self.window_drawn(ctx, caught);
    }

    /// `draw` run under the guard (a panic in it is given back, for the guard to say), the message
    /// acted on left as it was found.
    fn drawn_by(&mut self, ui: &mut Ui, draw: &Draw, acts: &mut Vec<Action>) -> Option<Box<dyn Any + Send>> {
        let before = self.session.compose.as_ref().map(|c| c.id);
        let mut caught = None;
        super::super::frame::guarded_window(&mut caught, || draw(self, ui, acts));
        // Its text boxes' right-click menu, in its own pass (drawn in the main window's, the main
        // window's end has it).
        if ui.ctx().viewport_id() != egui::ViewportId::ROOT {
            super::super::text_box_menu(ui.ctx());
        }
        if let Some(id) = before {
            self.use_compose(id);
        }
        caught
    }

    /// A window's own pass: drawn, then what it asked for done, as the main window's pass ends;
    /// all of it under the guard, as the main window's pass is (what's done, Send or Attach, can
    /// panic as much as what's drawn).
    #[cfg(not(target_arch = "wasm32"))]
    fn own_pass(&mut self, ui: &mut Ui, draw: &Draw) {
        let ctx = ui.ctx().clone();
        let mut acted = false;
        let mut caught = None;
        super::super::frame::guarded_window(&mut caught, || {
            self.refresh_dialog(&ctx);
            let mut acts = Vec::new();
            if let Some(payload) = self.drawn_by(ui, draw, &mut acts) {
                // Said once, below: what the drawing asked for isn't done.
                std::panic::resume_unwind(payload);
            }
            acted = !acts.is_empty();
            self.after_drawing(&ctx, acts);
        });
        self.window_pass_ended(&ctx, caught);
        let dark = self.is_dark(&ctx);
        self.services.title_bars(dark);
        if acted {
            // What was done may show here and in the main window (a dialog, a toast, the list).
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

/// eframe draws a window of its own: its pass, with the window state locked.
#[cfg(not(target_arch = "wasm32"))]
fn own_pass(app: &Weak<Mutex<MailApp>>, ui: &mut Ui, draw: &Draw) {
    // MailCraft closing.
    let Some(app) = app.upgrade() else { return };
    let mut app = match app.try_lock() {
        Ok(app) => app,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        // Only the window's thread draws, a pass at a time: held now, this pass would be inside
        // another's, and waiting would never end. Drawn again after it instead.
        Err(TryLockError::WouldBlock) => {
            log::warn!("a window's pass came while another held the window's state: drawn again after it");
            ui.ctx().request_repaint();
            return;
        }
    };
    app.own_pass(ui, draw);
}
