//! macOS document opening: an `.eml`, `.ics` or `.vcf` sent to MailCraft from the Finder
//! (double-click, Open With, dropped on the Dock tile) or from `open -a MailCraft invite.ics`;
//! and any other file dropped on the Dock tile, attached to a new message (issue #96), as
//! `packaging/macos/Info.plist.in` lets it be dropped there.
//!
//! Such files never show up in `argv`. LaunchServices delivers them as an `odoc` Apple event,
//! and winit 0.30 drops that event on the floor. Catching it means declaring an Objective-C
//! class, which can't be done without `unsafe`, and this workspace forbids `unsafe`. The
//! `fmv-macos-events` crate (shared with the other Craft apps) does that part and gives back a
//! plain queue we read from the egui thread.
//!
//! Links are out of scope here: a `mailto:` click arrives as a `GURL` event, which the crate
//! queues as `Event::Url` since 0.2.0, but `packaging/macos/Info.plist.in` doesn't register the
//! scheme yet, so one only comes from a program that sends it unasked, and it is dropped.
//!
//! And quitting: an app menu whose Quit (⌘Q) asks first, and the quit itself through
//! `terminate:` ([`install_menu`], [`quit`]); the menu in the window's language ([`relabel`]), with
//! File's Close (⌘W) and an Edit menu done by the window in front ([`feed`]).

use fmv_macos_events::{Event, Inbox, Registration};

/// Hooks MailCraft into the Apple event manager. Call it on the main thread, before eframe
/// spins up its loop, so a file that is the reason for this very launch still gets queued.
///
/// The returned guard unregisters on drop: keep it in scope until `run_native` comes back.
pub fn listen() -> (Registration, Inbox) {
    Registration::install()
}

/// Ask for a repaint whenever an event lands in `queue`, so it's handled even while idle.
pub fn repaint_on_arrival(queue: &Inbox, ctx: &egui::Context) {
    let waker = ctx.clone();
    queue.set_wake(move || mailcraft_ui_egui::wake(&waker));
}

/// Called once per frame: every queued file goes to the app just like a path given at
/// start-up (a message, calendar or contacts file opened, the others of one drop attached to a
/// new message), and a Quit from the Dock or the menu closes the window the normal way (so a
/// draft still gets its "save?" question).
pub fn deliver(queue: &Inbox, app: &mut mailcraft_ui_egui::MailApp, ctx: &egui::Context) {
    relabel();
    for event in queue.drain() {
        let files = match event {
            Event::Quit => {
                // Quit ends MailCraft, where a close of its window may only put it away.
                app.exit(ctx);
                continue;
            }
            Event::Open(files) => files,
            // A link (`Event::Url`), and whatever a later version of the crate adds: its `Event`
            // is `#[non_exhaustive]`.
            _ => continue,
        };
        let files = files.iter().map(|file| file.to_string_lossy().into_owned()).collect();
        crate::args::Handed::from_finder(files).give(app);
    }
}

/// The Dock icon's badge: the Inboxes' unread mail, as the window's title counts it (issue #93),
/// none when there's none. All safe objc2 calls, on the main thread (where the window's logic
/// runs; elsewhere nothing happens).
pub fn dock_badge(unread: u32) {
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let label = (unread > 0).then(|| objc2_foundation::NSString::from_str(&if unread > 9999 { "9999+".to_string() } else { unread.to_string() }));
    objc2_app_kit::NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
}

thread_local! {
    /// The installed app menu: muda's items must outlive the native menu that shows them.
    static MENU: std::cell::RefCell<Option<muda::Menu>> = const { std::cell::RefCell::new(None) };
    /// The menu bar's Edit menu of MailCraft's own items, taken out while a file dialog shows.
    static EDIT: std::cell::RefCell<Option<muda::Submenu>> = const { std::cell::RefCell::new(None) };
    /// The Edit items picked, with when, waiting for the window being typed in ([`feed`]).
    static PICKED: std::cell::RefCell<Vec<(mailcraft_ui_egui::EditItem, std::time::Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// File's Close picked, with when, waiting for the window in front ([`feed`]).
    static CLOSE_PICKED: std::cell::RefCell<Option<std::time::Instant>> = const { std::cell::RefCell::new(None) };
    /// The app menu's items with their words in English, and the language they're in now.
    static LABELLED: std::cell::RefCell<(Vec<(muda::MenuItemKind, &'static str)>, &'static str)> =
        const { std::cell::RefCell::new((Vec::new(), "")) };
}

/// A menu bar item's words in the window's language (WordCraft's application menu stayed
/// English, 9e68fdb7; MailCraft's was English always).
fn word(english: &str) -> String {
    mailcraft_ui_egui::i18n::app_menu_word(english)
}

/// Puts the app menu in the window's language when it isn't: at its first frame (the menu is
/// made before the settings are read) and once the language is changed in Options. A look at
/// the language a frame, nothing more while it stays.
fn relabel() {
    let lang = mailcraft_ui_egui::i18n::current().code();
    LABELLED.with_borrow_mut(|(items, now)| {
        if *now == lang {
            return;
        }
        for (item, english) in items.iter() {
            let text = word(english);
            match item {
                muda::MenuItemKind::MenuItem(i) => i.set_text(text),
                muda::MenuItemKind::Predefined(i) => i.set_text(text),
                muda::MenuItemKind::Submenu(i) => i.set_text(text),
                muda::MenuItemKind::Check(i) => i.set_text(text),
                muda::MenuItemKind::Icon(i) => i.set_text(text),
            }
        }
        *now = lang;
    });
}

/// muda's id for the menu's Quit.
const QUIT_ITEM: &str = "mailcraft.quit";

/// muda's id for File's Close.
const CLOSE_ITEM: &str = "mailcraft.close";

/// The Edit menu's items: muda's id, the words, the key, and what each does.
const EDIT_ITEMS: [(&str, &str, bool, muda::accelerator::Code, mailcraft_ui_egui::EditItem); 6] = {
    use mailcraft_ui_egui::EditItem;
    use muda::accelerator::Code;
    [
        ("mailcraft.edit.undo", "Undo", false, Code::KeyZ, EditItem::Undo),
        ("mailcraft.edit.redo", "Redo", true, Code::KeyZ, EditItem::Redo),
        ("mailcraft.edit.cut", "Cut", false, Code::KeyX, EditItem::Cut),
        ("mailcraft.edit.copy", "Copy", false, Code::KeyC, EditItem::Copy),
        ("mailcraft.edit.paste", "Paste", false, Code::KeyV, EditItem::Paste),
        ("mailcraft.edit.select_all", "Select all", false, Code::KeyA, EditItem::SelectAll),
    ]
};

/// How long an Edit item picked waits for a window being typed in: one that comes later is no
/// longer the one it was picked for.
const PICK_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Gives `raw`, the input of a window about to be drawn, the Edit items and Close picked since,
/// when it's the window in front (the key window: the menu bar's items are for it). Call it from
/// the window's input hook (`window/clipboard.rs`), which runs for each window's input, before
/// Cut, Copy and Paste's keys are run.
pub fn feed(raw: &mut egui::RawInput) {
    let focused = raw.viewports.get(&raw.viewport_id).and_then(|v| v.focused) == Some(true);
    PICKED.with_borrow_mut(|picked| {
        picked.retain(|(_, when)| when.elapsed() < PICK_WAIT);
        if focused {
            for (item, _) in picked.drain(..) {
                mailcraft_ui_egui::edit_item_input(raw, item);
            }
        }
    });
    let close = CLOSE_PICKED.with_borrow_mut(|at| {
        if at.as_ref().is_some_and(|when| when.elapsed() >= PICK_WAIT) {
            *at = None;
        }
        focused && at.take().is_some()
    });
    if close {
        mailcraft_ui_egui::window_close_input(raw);
    }
}

/// Runs `show`, a file dialog, with an Edit menu of the system's own items in the menu bar: the
/// dialog's fields take ⌘A, ⌘C, ⌘V, ⌘X and ⌘Z only through the menu bar's Select All, Copy and
/// the rest, and MailCraft's has none, so ⌘A in the Save As panel's name did nothing (as
/// EffectCraft found in its Open panel). It's there only while the dialog is: MailCraft's own
/// windows take those keys themselves.
///
/// MailCraft's own Edit menu is out meanwhile: its keys would be taken from the dialog's fields
/// for MailCraft's window.
pub fn with_edit_menu<T>(show: impl FnOnce() -> T) -> T {
    use muda::{PredefinedMenuItem, Submenu};
    let own = EDIT.with_borrow(Clone::clone);
    let own_out = own.as_ref().is_some_and(|own| MENU.with_borrow(|m| m.as_ref().is_some_and(|m| m.remove(own).is_ok())));
    let edit = Submenu::new(word("Edit"), true);
    let added = edit
        .append_items(&[
            &PredefinedMenuItem::undo(Some(&word("Undo"))),
            &PredefinedMenuItem::redo(Some(&word("Redo"))),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(Some(&word("Cut"))),
            &PredefinedMenuItem::copy(Some(&word("Copy"))),
            &PredefinedMenuItem::paste(Some(&word("Paste"))),
            &PredefinedMenuItem::select_all(Some(&word("Select all"))),
        ])
        .is_ok()
        && MENU.with_borrow(|m| m.as_ref().is_some_and(|m| m.append(&edit).is_ok()));
    let shown = show();
    MENU.with_borrow(|m| {
        if let Some(m) = m {
            if added {
                let _ = m.remove(&edit);
            }
            if let Some(own) = own.as_ref().filter(|_| own_out) {
                let _ = m.append(own);
            }
        }
    });
    shown
}

/// Puts in place of winit's app menu one with the same items, but whose Quit (⌘Q) asks the
/// window to close: winit's sends `terminate:` straight away, and winit's
/// `applicationShouldTerminate:` always answers "now", so ⌘Q ended MailCraft with a message half
/// written and no "save?" question. Now ⌘Q goes the close button's way: the question when
/// something would be lost, then [`quit`]. `ask_exit` is the app's Exit (`desktop/tray.rs`): false
/// when MailCraft isn't in the window yet. Call it once, from the app creator (winit builds its
/// menu before then).
pub fn install_menu(ctx: &egui::Context, ask_exit: fn(&egui::Context) -> bool) -> muda::Result<()> {
    use muda::accelerator::{Accelerator, Code, Modifiers};
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
    if MENU.with_borrow(Option::is_some) {
        return Ok(());
    }
    // In English until the first frame puts them in the window's language ([`relabel`]).
    let quit = MenuItem::with_id(QUIT_ITEM, "Quit MailCraft", true, Some(Accelerator::new(Modifiers::META, Code::KeyQ)));
    let close = MenuItem::with_id(CLOSE_ITEM, "Close", true, Some(Accelerator::new(Modifiers::META, Code::KeyW)));
    let about = PredefinedMenuItem::about(Some("About MailCraft"), None);
    let services = PredefinedMenuItem::services(Some("Services"));
    let hide = PredefinedMenuItem::hide(Some("Hide MailCraft"));
    let hide_others = PredefinedMenuItem::hide_others(Some("Hide others"));
    let show_all = PredefinedMenuItem::show_all(Some("Show all"));
    let app_menu = Submenu::new("MailCraft", true);
    app_menu.append_items(&[
        &about,
        &PredefinedMenuItem::separator(),
        &services,
        &PredefinedMenuItem::separator(),
        &hide,
        &hide_others,
        &show_all,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    // File: Close, given to the window in front as its key ([`feed`]).
    let file = Submenu::new("File", true);
    file.append(&close)?;
    // Edit: MailCraft's own items, done by the text box being typed in ([`feed`]); the system's
    // send their selectors to the window, which doesn't answer them.
    let edit = Submenu::new("Edit", true);
    let mut edit_items = Vec::new();
    for (i, (id, english, shift, code, _)) in EDIT_ITEMS.into_iter().enumerate() {
        let modifiers = if shift { Modifiers::META | Modifiers::SHIFT } else { Modifiers::META };
        let item = MenuItem::with_id(id, english, true, Some(Accelerator::new(modifiers, code)));
        // Undo and Redo, then the clipboard's, then Select all.
        if i == 2 || i == 5 {
            edit.append(&PredefinedMenuItem::separator())?;
        }
        edit.append(&item)?;
        edit_items.push((muda::MenuItemKind::MenuItem(item), english));
    }
    let menu = Menu::new();
    menu.append_items(&[&app_menu, &file, &edit])?;
    menu.init_for_nsapp();
    let ctx = ctx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if let Some((.., item)) = EDIT_ITEMS.iter().find(|(id, ..)| event.id.as_ref() == *id) {
            // Kept few: the window takes them at its next frame. This wakes the main window,
            // whose pass has each window of its own drawn after it.
            PICKED.with_borrow_mut(|picked| {
                if picked.len() < 16 {
                    picked.push((*item, std::time::Instant::now()));
                }
            });
            mailcraft_ui_egui::wake(&ctx);
        } else if event.id.as_ref() == CLOSE_ITEM {
            CLOSE_PICKED.with_borrow_mut(|at| *at = Some(std::time::Instant::now()));
            mailcraft_ui_egui::wake(&ctx);
        } else if event.id.as_ref() == QUIT_ITEM {
            // Quit ends MailCraft, where a close of its window may only put it away
            // (`desktop/tray.rs`); before MailCraft is in the window, the window closes.
            if !ask_exit(&ctx) {
                // Between frames: egui keeps the command for the next one, which this wakes.
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                mailcraft_ui_egui::wake(&ctx);
            }
        }
    })));
    MENU.set(Some(menu));
    EDIT.set(Some(edit.clone()));
    let mut labelled = vec![
        (muda::MenuItemKind::Predefined(about.clone()), "About MailCraft"),
        (muda::MenuItemKind::Predefined(services.clone()), "Services"),
        (muda::MenuItemKind::Predefined(hide.clone()), "Hide MailCraft"),
        (muda::MenuItemKind::Predefined(hide_others.clone()), "Hide others"),
        (muda::MenuItemKind::Predefined(show_all.clone()), "Show all"),
        (muda::MenuItemKind::MenuItem(quit.clone()), "Quit MailCraft"),
        (muda::MenuItemKind::Submenu(file), "File"),
        (muda::MenuItemKind::MenuItem(close.clone()), "Close"),
        (muda::MenuItemKind::Submenu(edit), "Edit"),
    ];
    labelled.extend(edit_items);
    LABELLED.set((labelled, "en"));
    Ok(())
}
