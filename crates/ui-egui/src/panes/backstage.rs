//! The File page: everything about accounts and the app that isn't about one message. It
//! replaces the ribbon and panes until the user goes back: Info (the account's settings, its
//! automatic replies, the space it uses and its rules), Open & Export (Outlook data files),
//! Options and About.

use crate::menus::Choices as _;
use std::collections::{HashMap, HashSet};

use egui::{Margin, RichText, Sense, Ui, vec2};
use mailcraft_engine::{AccountState, ReadingPane, Session, VacationState};
use serde_json::json;

use crate::icons::{self, Icon};
use crate::theme::{self, Tokens};
use crate::{Action, Dialog, UiState, UpdateState, widgets};

mod backup;
mod data_file;
mod info;
#[cfg(test)]
pub(crate) use data_file::report_line;
mod meetings;
mod options;
mod organisation;
mod pgp;
mod security;
#[cfg(test)]
mod tests;
use info::info;
use options::options;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Info,
    Open,
    Options,
    About,
}

pub use options::Section;

#[derive(Clone, Debug)]
pub struct Backstage {
    pub page: Page,
    /// The account Info shows (the first one until another is picked).
    pub account: Option<String>,
    /// Accounts whose automatic replies were asked for since the page opened.
    asked: HashSet<String>,
    /// Bytes cached per account, measured once per visit (and again once a compaction ends).
    cached: HashMap<String, (u64, Option<data_file::Stamp>)>,
    /// Accounts whose data file was measured since the page opened.
    measured: HashSet<String>,
    /// The account Export writes (the one being looked at until another is picked).
    export: Option<String>,
    /// The part of Options shown, and a search over all of it.
    pub section: options::Section,
    pub(crate) find: String,
    /// Info's Security part opened (S/MIME and OpenPGP, closed until it's wanted).
    security_open: bool,
    /// What AI agents did, as opened there.
    agents_log: options::AgentsLog,
}

impl Backstage {
    pub fn new(page: Page) -> Backstage {
        Backstage {
            page,
            account: None,
            asked: HashSet::new(),
            cached: HashMap::new(),
            measured: HashSet::new(),
            export: None,
            section: options::Section::default(),
            security_open: false,
            agents_log: options::AgentsLog::default(),
            find: String::new(),
        }
    }
}

/// An account as the File page's pickers name it: its name, where it has one, its address and
/// what kind it is.
fn account_label(a: &AccountState) -> String {
    // Its name first, where it has one (issue #450), as the folder pane shows it.
    match a.config.account_name.trim() {
        "" => format!("{}   ·   {}", a.config.email, tl!(kind(a))),
        named => format!("{named}   ·   {}   ·   {}", a.config.email, tl!(kind(a))),
    }
}

/// Whose a certificate or key is, as its row names it: its first address, else its name.
fn whose<'a>(emails: &'a [String], name: &'a str) -> &'a str {
    emails.first().map_or(name, String::as_str)
}

/// The day of `at` (a certificate or key running out, say), as the interface writes dates.
fn day_shown(s: &Session, at: i64) -> String {
    crate::i18n::date(&mailcraft_engine::model::dates::day_text(at.saturating_add(i64::from(s.clock.offset)).div_euclid(86_400), &s.clock))
}

/// What kind of account it is, for the picker.
fn kind(a: &AccountState) -> &'static str {
    if a.is_data_file() {
        "Outlook data file"
    } else if a.config.is_calendar_only() {
        "Calendars and contacts"
    } else if a.is_local() {
        "Sample mailbox"
    } else if a.config.graph.is_some() {
        "Exchange (Microsoft Graph)"
    } else if a.config.ews.is_some() {
        "Exchange server (EWS)"
    } else if a.config.jmap.is_some() {
        "JMAP"
    } else if a.config.pop.is_some() {
        "POP and SMTP"
    } else {
        match a.config.oauth.as_deref() {
            Some("google") => "Google (IMAP)",
            Some("microsoft") => "Microsoft 365 (IMAP)",
            _ => "IMAP and SMTP",
        }
    }
}

/// What the File page's rail lists, top to bottom.
pub(crate) const RAIL_LABELS: [&str; 9] = ["Back", "Info", "Open & Export", "Save as", "Save attachments", "Print", "Options", "About", "Exit"];

pub fn show(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let Some(mut b) = st.backstage.take() else { return };
    let mut close = false;
    let rail = rail_width(ui, &t);
    // Where the interface's lines start, as the folder pane is: the right in Arabic and Hebrew
    // (it stayed at the left there, its names against its left edge).
    let side = if crate::i18n::current().rtl() { egui::Panel::right("backstage-rail") } else { egui::Panel::left("backstage-rail") };
    side.exact_size(rail).frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(0, 10))).show(ui, |ui| {
        // It scrolls in a short window: Options' parts under it took the rest past the
        // window's bottom, out of reach (About, Exit and the last parts, at the smallest).
        egui::ScrollArea::vertical().id_salt("backstage-rail").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let r = rail_item(ui, &t, Icon::Back, "Back", false);
            if r.clicked() {
                close = true;
            }
            // Its groups apart by a line (by space alone, they ran together).
            rail_divider(ui, &t);
            for (page, icon, label) in [(Page::Info, Icon::Info, "Info"), (Page::Open, Icon::Folder, "Open & Export")] {
                if rail_item(ui, &t, icon, label, b.page == page).clicked() {
                    b.page = page;
                }
            }
            // The open message, as Outlook's File › Save As, Save Attachments and Print.
            rail_divider(ui, &t);
            let open = s.reading.as_ref().and_then(|r| r.parsed.as_ref());
            let attachments = open.is_some_and(|p| !p.attachments.is_empty());
            for (icon, label, on, action) in [
                (Icon::File, "Save as", open.is_some(), Action::SaveMessage),
                (Icon::Attach, "Save attachments", attachments, Action::SaveAll),
                (Icon::Print, "Print", open.is_some(), Action::Print),
            ] {
                let r = ui.add_enabled_ui(on, |ui| rail_item(ui, &t, icon, label, false)).inner;
                if on && r.clicked() {
                    acts.push(action);
                    close = true;
                }
            }
            rail_divider(ui, &t);
            for (page, icon, label) in [(Page::Options, Icon::Gear, "Options"), (Page::About, Icon::Unread, "About")] {
                if rail_item(ui, &t, icon, label, b.page == page).clicked() {
                    b.page = page;
                }
                // Options' parts under it, while it's open.
                if page == Page::Options && b.page == Page::Options {
                    for section in options::Section::ALL {
                        let on = b.section == section && b.find.trim().is_empty();
                        if rail_sub_item(ui, &t, section.label(), on).clicked() {
                            b.section = section;
                            b.find.clear();
                        }
                    }
                }
            }
            // Close MailCraft (the desktop app; a browser tab is closed by the browser): apart from
            // the pages (it sat with Options and About).
            if st.has_files {
                rail_divider(ui, &t);
            }
            if st.has_files && rail_item(ui, &t, Icon::Close, "Exit", false).clicked() {
                // Exit ends MailCraft, where closing the window only hides it (issue #67).
                st.quit_wanted = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    });
    egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg)).show(ui, |ui| {
        egui::ScrollArea::vertical().auto_shrink(false).id_salt("backstage").show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin { left: 36, right: 36, top: 24, bottom: 32 }).show(ui, |ui| {
                // Against the side the text starts on, as every row on the page: in Arabic and
                // Hebrew its headings and cards were at the left.
                crate::bidi::vertical(ui, |ui| {
                    // At most this wide, and never wider than the window (`set_max_width` alone widens
                    // the page past a narrow window's edge, where it was cut off rather than wrapped).
                    ui.set_max_width(ui.available_width().min(820.0));
                    match b.page {
                        Page::Info => info(s, &t, (st.has_files, &st.agents.noted), ui, &mut b, acts),
                        Page::Open => open(s, &t, ui, &mut b, acts),
                        Page::Options => options(s, st, ui, b.section, &mut b.find, acts),
                        Page::About => {
                            // The organisation's logo (issue #245), made a texture once.
                            if st.org_logo_tex.is_none()
                                && let Some(img) = &st.org_logo
                            {
                                st.org_logo_tex = Some(ui.ctx().load_texture("organisation-logo", img.clone(), egui::TextureOptions::LINEAR));
                            }
                            about(s, &t, (&st.update, st.update_failed.as_deref(), st.org_logo_tex.as_ref()), ui, acts)
                        }
                    }
                });
            });
        });
    });
    if !close {
        st.backstage = Some(b);
    }
}

/// The rail is at least this wide.
const RAIL_LEAST: f32 = 200.0;
/// And at most this, however long its names.
const RAIL_MOST: f32 = 360.0;
/// What the rail leaves the page beside it, at least, in a narrow window.
const PAGE_LEAST: f32 = 440.0;
/// Where a name starts in the rail, from its edge (after the icon), and the room after it.
const NAME_AT: f32 = 46.0;
const NAME_AFTER: f32 = 14.0;

/// The rail's width: as wide as its longest name in the language shown (bold, as the page open
/// is), as far as the window leaves room. "Enregistrer les pièces jointes" was cut at its edge,
/// then Options' parts ("Datenschutz und Sicherheit"); in Russian "Конфиденциальность и
/// безопасность" still was at the 280 points it went to (issue #340).
fn rail_width(ui: &Ui, t: &Tokens) -> f32 {
    let longest = RAIL_LABELS
        .iter()
        .copied()
        .chain(options::Section::ALL.iter().map(|s| s.label()))
        .map(|l| ui.painter().layout_no_wrap(tl!(l).to_string(), theme::semibold(crate::sizes::BODY), t.text).size().x)
        .fold(0.0, f32::max);
    let most = (ui.available_width() - PAGE_LEAST).clamp(RAIL_LEAST, RAIL_MOST);
    // A point over: a name as wide as its room, to the last fraction, was cut short to "…".
    (longest.ceil() + 1.0 + NAME_AT + NAME_AFTER).clamp(RAIL_LEAST, most)
}

/// A rail row's name, from after its icon: on one line, ending in "…" where the rail is too
/// narrow for it, the whole of it then on hover (a screen reader is told it whole by the row).
/// It ran past the rail's edge, cut mid-letter (issue #340). Right to left, from the row's right.
fn rail_name(ui: &Ui, row: egui::Rect, resp: egui::Response, label: &str, font: egui::FontId, color: egui::Color32) -> egui::Response {
    let at = row.left() + NAME_AT;
    let galley = crate::widgets::one_line(ui, label, font, color, row.right() - NAME_AFTER - at);
    let elided = galley.elided;
    let x = crate::bidi::Mirror::new(row).start(at, galley.size().x);
    ui.painter().galley(egui::pos2(x, row.center().y - galley.size().y / 2.0), galley, color);
    if elided { resp.on_hover_text(label) } else { resp }
}

fn rail_item(ui: &mut Ui, t: &Tokens, icon: Icon, label: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    crate::widgets::named(ui, &resp, tl!(label), true, Some(on));
    // Inset and rounded, a short bar at its start for the page open (a square block across the
    // rail, it was, its bar the block's whole height).
    let inner = r.shrink2(vec2(8.0, 1.0));
    if on || resp.hovered() {
        ui.painter().rect_filled(inner, f32::from(crate::sizes::CONTROL_RADIUS), if on { t.accent_soft } else { t.hover_row });
    }
    // Right to left, the bar and the icon at the row's right.
    let m = crate::bidi::Mirror::new(r);
    if on {
        let bar = egui::Rect::from_center_size(egui::pos2(inner.left() + 2.0, inner.center().y), vec2(3.0, 16.0));
        ui.painter().rect_filled(m.rect(bar), 1.5, t.accent);
    }
    let ir = m.rect(egui::Rect::from_center_size(r.left_center() + vec2(26.0, 0.0), vec2(18.0, 18.0)));
    let enabled = ui.is_enabled();
    icons::paint(
        ui.painter(),
        ir,
        icon,
        if on {
            t.accent
        } else if enabled {
            t.dim
        } else {
            t.faint
        },
    );
    let font = if on { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) };
    rail_name(ui, r, resp, tl!(label), font, if enabled { t.text } else { t.faint })
}

/// A thin line between the rail's groups, set in from its edges.
fn rail_divider(ui: &mut Ui, t: &Tokens) {
    ui.add_space(5.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range().shrink(16.0), r.center().y, egui::Stroke::new(1.0, t.border));
    ui.add_space(5.0);
}

/// One of Options' parts in the rail, under it: indented, a line tall.
fn rail_sub_item(ui: &mut Ui, t: &Tokens, label: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    crate::widgets::named(ui, &resp, tl!(label), true, Some(on));
    let inner = r.shrink2(vec2(8.0, 1.0));
    if on || resp.hovered() {
        ui.painter().rect_filled(inner, f32::from(crate::sizes::CONTROL_RADIUS), if on { t.accent_soft } else { t.hover_row });
    }
    let font = if on { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) };
    rail_name(ui, r, resp, tl!(label), font, if on { t.text } else { t.dim })
}

fn heading(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(tl!(text)).font(theme::semibold(crate::sizes::TITLE)).color(t.text));
    ui.add_space(14.0);
}

/// A card on a File page: its title and a line about it, then its rows.
fn card(ui: &mut Ui, t: &Tokens, title: &str, about: Option<&str>, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0, t.border))
        // A surface's corners, as every dialog's and menu's (10, it was); its title the type
        // ramp's subtitle, which stands over its rows' names (15 points against their 14).
        .corner_radius(crate::sizes::SURFACE_RADIUS)
        .inner_margin(Margin { left: 20, right: 20, top: 16, bottom: 10 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(theme::semibold(crate::sizes::SUBTITLE)).color(t.text));
            if let Some(about) = about {
                ui.add_space(2.0);
                // As a row's line: one sentence without its stop.
                ui.label(note(t, about).color(t.dim));
            }
            ui.add_space(6.0);
            body(ui);
        });
    ui.add_space(14.0);
}

/// One row of a card: its name (and a line under it) at the start, its controls against the
/// end, centred on each other; a thin line above every row but the first. The text takes what
/// the controls leave; when that's too little (a narrow window, wide controls), the controls go
/// under the text instead, so the two never overlap.
fn setting_row(ui: &mut Ui, t: &Tokens, first: bool, label: RichText, about: Option<RichText>, control: impl FnOnce(&mut Ui)) {
    let _ = setting_row_at(ui, t, first, label, about.map(Into::into), control);
}

/// [`setting_row`], saying where the text and the controls went; its line under the name may be
/// in more than one colour (a note, then what went wrong).
fn setting_row_at(
    ui: &mut Ui,
    t: &Tokens,
    first: bool,
    label: RichText,
    about: Option<egui::WidgetText>,
    control: impl FnOnce(&mut Ui),
) -> (egui::Rect, egui::Rect) {
    if !first {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, t.border.gamma_multiply(0.6));
    }
    // 12 points above and below, rows at least 56 points tall, 64 with a line under the name
    // (they were 7 points apart, 42 and 52 tall).
    ui.add_space(ROW_PAD);
    // How wide the controls and how tall the text were last time (they're laid out after the
    // decision to stack, which they decide).
    let id = ui.scope_id().with(("setting-row", label.text().to_string()));
    let (controls_w, text_h): (f32, f32) = ui.data(|d| d.get_temp(id)).unwrap_or((300.0, 0.0));
    let full = ui.available_width();
    let gap = 24.0;
    let text = |ui: &mut Ui, label: RichText, about: Option<egui::WidgetText>| {
        ui.spacing_mut().item_spacing.y = 2.0;
        match about {
            Some(about) => {
                ui.add(egui::Label::new(label).wrap());
                ui.add(egui::Label::new(about).wrap());
            }
            // One line, cut short before the controls (all of it on hover).
            None => {
                ui.add(egui::Label::new(label).truncate());
            }
        }
    };
    if full - controls_w - gap < SETTING_TEXT_MIN {
        let left = ui.scope_builder(egui::UiBuilder::new().layout(crate::bidi::column()), |ui| text(ui, label, about)).response.rect;
        ui.add_space(8.0);
        // Against the end, in the order they have beside the text.
        let row = ui.scope_builder(egui::UiBuilder::new().layout(crate::bidi::row_from_end(egui::Align::Min).with_main_wrap(true)), control);
        let w = row.response.rect.width();
        remember(ui, id, (controls_w, text_h), (if w + gap + SETTING_TEXT_MIN < full { w } else { controls_w.max(w) }, left.height()));
        ui.add_space(ROW_PAD);
        (left, row.response.rect)
    } else {
        let height = text_h.max(if about.is_some() { 40.0 } else { 32.0 });
        let top = ui.cursor().min;
        let rect = egui::Rect::from_min_size(top, vec2(full, height));
        let rtl = crate::i18n::current().rtl();
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(crate::bidi::row_from_end(egui::Align::Center)));
        control(&mut right);
        let controls = right.min_rect();
        let w = controls.width();
        let room = (full - w - gap).max(0.0);
        let mut text_rect = if rtl { rect.with_min_x(rect.max.x - room) } else { rect.with_max_x(rect.min.x + room) };
        // Centred on the controls (a short text), or the controls on it (a long one).
        if text_h > 0.0 {
            text_rect.min.y += ((height - text_h) / 2.0).max(0.0);
        }
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(crate::bidi::column()));
        text(&mut left, label, about);
        let h = left.min_rect().height();
        let text = left.min_rect();
        ui.advance_cursor_after_rect(rect.union(text).union(controls));
        remember(ui, id, (controls_w, text_h), (w, h));
        ui.add_space(ROW_PAD);
        (text, controls)
    }
}

/// Narrowest the text of a setting row gets beside its controls; any narrower and they go under it.
const SETTING_TEXT_MIN: f32 = 240.0;

/// Keep a setting row's measures for the next frame, and draw again when they changed (the row
/// was laid out by the old ones).
fn remember(ui: &Ui, id: egui::Id, old: (f32, f32), new: (f32, f32)) {
    if (old.0 - new.0).abs() > 0.5 || (old.1 - new.1).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, new));
        ui.ctx().request_repaint();
    }
}

/// A row's name and the line under it, in the page's colours.
fn name(t: &Tokens, s: &str) -> RichText {
    RichText::new(s).color(t.text)
}

/// A setting's line under its name: one sentence without its full stop, as Windows writes them
/// (about half ended in one); more than one sentence, as written.
fn note(t: &Tokens, s: &str) -> RichText {
    let one = !s.trim_end_matches(['.', '。']).contains(". ") && !s.trim_end_matches(['.', '。']).contains('。');
    let s = if one && !s.ends_with("...") { s.trim_end_matches(['.', '。']) } else { s };
    RichText::new(s).color(t.faint).size(crate::sizes::CAPTION)
}

/// Room above and below a setting's row.
const ROW_PAD: f32 = 12.0;

/// Open & Export: Outlook data files, and the rules as a file.
fn open(s: &Session, t: &Tokens, ui: &mut Ui, b: &mut Backstage, acts: &mut Vec<Action>) {
    heading(ui, t, "Open & Export");
    ui.set_max_width(ui.available_width().min(760.0));
    backup::backup(s, t, ui, acts);
    // Not in the browser: it reads no file by its path, and keeps no data files to open or write.
    if !s.jmap_only {
        card(
            ui,
            t,
            tl!("Open a data file"),
            Some(tl!(
                "Bring in an Outlook data file (.pst, .ost) or a MailCraft one (.mailcraft). It opens as a mailbox of its own, with its folders, kept on this computer."
            )),
            |ui| {
                let files: Vec<&str> = s.accounts.iter().filter(|a| a.is_data_file() && !a.is_feeds()).map(|a| a.config.email.as_str()).collect();
                let open_now = (!files.is_empty()).then(|| tf!("Open now: {files}", files = files.join(", ")));
                // A row named for what it opens, what's open now under it (the faint status was its
                // only label, beside a second "Open…").
                let now = open_now.as_deref().unwrap_or(tl!("No data file is open."));
                setting_row(ui, t, true, name(t, tl!("Outlook or MailCraft data file")), Some(note(t, now)), |ui| {
                    if ui.button(tl!("Open data file…")).clicked() {
                        acts.push(Action::OpenDataFile);
                    }
                });
            },
        );
        // Only where MailCraft keeps its mail in data files (not the sample mailbox's cache).
        if s.store.as_ref().is_some_and(|st| st.data_files_dir().is_some()) {
            card(
                ui,
                t,
                tl!("Make a data file"),
                Some(tl!(
                    "An empty data file on this computer: a mailbox of its own, with no server. Mail you move or copy into it is kept here, off the server."
                )),
                |ui| {
                    setting_row(ui, t, true, name(t, tl!("MailCraft data file (.mailcraft)")), None, |ui| {
                        if ui.button(tl!("New data file…")).clicked() {
                            acts.push(Action::NewDataFile);
                        }
                    });
                },
            );
        }
        card(
            ui,
            t,
            tl!("Open a mail file"),
            Some(tl!(
                "See a saved message (.eml or Outlook's .msg) in a window of its own, without adding it to a folder. Its pictures from the web are loaded only if you ask, and nothing in it runs."
            )),
            |ui| {
                let about = note(t, tl!("Nothing is kept: closing it leaves no trace in your mail."));
                setting_row(ui, t, true, name(t, tl!("Saved message (.eml or .msg)")), Some(about), |ui| {
                    if ui.button(tl!("Open message file…")).clicked() {
                        acts.push(Action::OpenMailFile);
                    }
                });
            },
        );
        // The account to export: picked in the list (one line, however many accounts there are),
        // else the one being looked at.
        let chosen = b
            .export
            .as_deref()
            .and_then(|id| s.account(id))
            .or_else(|| s.current_account())
            .or_else(|| s.mail_accounts().next())
            .map(|a| (a.config.id.clone(), account_label(a)));
        card(
            ui,
            t,
            tl!("Export to Outlook data file"),
            Some(tl!("Write an account's mail, with its folders, to an Outlook data file (.pst) that Outlook and other mail apps can open.")),
            |ui| {
                let Some((id, label)) = &chosen else { return };
                setting_row(
                    ui,
                    t,
                    true,
                    name(t, tl!("Account")),
                    Some(note(t, tl!("Its contacts, calendar, notes and tasks go inside it too."))),
                    |ui| {
                        if ui.button(tl!("Export…")).clicked() {
                            acts.push(Action::ExportDataFile(id.clone()));
                        }
                        let r = egui::ComboBox::from_id_salt("export-account")
                            .width(300.0)
                            .selected_text(label)
                            .show_choices(ui, |ui| {
                                for a in s.mail_accounts() {
                                    if ui.selectable_label(&a.config.id == id, account_label(a)).clicked() {
                                        b.export = Some(a.config.id.clone());
                                    }
                                }
                            })
                            .response
                            .accessible_name(tl!("Account"));
                        let ids: Vec<&String> = s.mail_accounts().map(|a| &a.config.id).collect();
                        let mut at = id;
                        crate::drop_down::keys(ui, &r, &mut at, &ids);
                        if at != id {
                            b.export = Some(at.clone());
                        }
                    },
                );
            },
        );
    }
    // News feeds (issue #543): the way to the first one that says what they are.
    card(
        ui,
        t,
        tl!("News feeds"),
        Some(tl!("Follow the RSS and Atom feeds of websites: each new article comes into a folder beside your mail, under RSS feeds.")),
        |ui| {
            let n = s.feeds().len();
            let now = if n == 0 { tl!("You follow no feed.").to_string() } else { tf!("Feeds you follow: {n}", n = crate::i18n::number(n as u64)) };
            setting_row(ui, t, true, name(t, tl!("News feed")), Some(note(t, &now)), |ui| {
                if ui.add_enabled(!s.prefs.work_offline, egui::Button::new(tl!("Add feed…"))).clicked() {
                    acts.push(Action::Dialog(Dialog::add_feed(None)));
                }
            });
            let about = tl!("The feeds you follow in another reader, from the file it exports (OPML).");
            setting_row(ui, t, false, name(t, tl!("Import feeds")), Some(note(t, about)), |ui| {
                if ui.add_enabled(!s.prefs.work_offline, egui::Button::new(tl!("Import…"))).clicked() {
                    acts.push(Action::ImportFeeds);
                }
            });
            let about = tl!("Save the list of your feeds in a file (OPML), to keep it or to follow them in another reader.");
            let about = format!("{about} {}", tl!("An address made for you alone, as a paid podcast's, is in it too."));
            setting_row(ui, t, false, name(t, tl!("Export feeds")), Some(note(t, &about)), |ui| {
                if ui.add_enabled(n > 0, egui::Button::new(tl!("Export…"))).clicked() {
                    acts.push(Action::ExportFeeds);
                }
            });
        },
    );
    // Rules to a file and back, as Outlook's Import and Export Rules.
    card(ui, t, tl!("Rules"), None, |ui| {
        setting_row(
            ui,
            t,
            true,
            name(t, tl!("Export rules")),
            // Why it's off, when it is (greyed with no reason, it was).
            Some(note(
                t,
                if s.rules.is_empty() {
                    tl!("No rules yet: make one in Rules, on the Home tab.")
                } else {
                    tl!("Save your rules in a file, to keep them or to use them on another computer.")
                },
            )),
            |ui| {
                if ui.add_enabled(!s.rules.is_empty(), egui::Button::new(tl!("Export…"))).clicked() {
                    acts.push(Action::ExportRules);
                }
            },
        );
        setting_row(
            ui,
            t,
            false,
            name(t, tl!("Import rules")),
            Some(note(t, tl!("Add the rules from a file saved by MailCraft. A rule for an account this computer doesn't have comes in turned off."))),
            |ui| {
                if ui.button(tl!("Import…")).clicked() {
                    acts.push(Action::ImportRules);
                }
            },
        );
    });
}

/// Check for updates, and what it found: a newer release to download (in place where this copy
/// updates itself, issue #386; else its installer for this system, or its page) and what's new
/// in it. `update`: the download, once it's under way (its progress is said under the card).
fn updates(s: &Session, t: &Tokens, (update, failed): (&UpdateState, Option<&str>), ui: &mut Ui, acts: &mut Vec<Action>) {
    use mailcraft_engine::UpdateCheck;
    if s.jmap_only {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let checking = s.update == UpdateCheck::Checking;
        if ui.add_enabled(!checking, egui::Button::new(tl!("Check for updates"))).clicked() {
            acts.push(Action::Run("app.checkUpdates", json!({})));
        }
        match &s.update {
            UpdateCheck::NotAsked => {}
            UpdateCheck::Checking => {
                ui.spinner();
                ui.label(RichText::new(tl!("Checking…")).color(t.dim));
            }
            UpdateCheck::UpToDate(_) => {
                ui.label(RichText::new(tl!("You have the newest version.")).color(t.dim));
            }
            UpdateCheck::Available(r) => {
                let name = r.tag.trim_start_matches('v').to_string();
                ui.label(RichText::new(tf!("MailCraft {version} is available.", version = name)).color(t.text).strong());
                let target = if r.download.is_empty() { r.page.clone() } else { r.download.clone() };
                // On its way, or ready: said under the card, with Restart to update.
                if *update == UpdateState::None && widgets::accent_button(ui, Icon::Download, "Download", t, true).clicked() {
                    acts.push(Action::UpdateNow(target));
                }
                if ui.link(tl!("What's new")).on_hover_text(&r.page).clicked() {
                    acts.push(Action::OpenUrl(r.page.clone()));
                }
            }
            UpdateCheck::Failed(e) => {
                ui.label(RichText::new(tf!("Couldn't check for updates: {error}", error = e)).color(t.danger));
            }
        }
    });
    if let Some(e) = failed {
        ui.label(RichText::new(tf!("Couldn't download the update: {error}", error = e)).color(t.danger));
    }
}

fn about(
    s: &Session,
    t: &Tokens,
    (update, failed, logo): (&UpdateState, Option<&str>, Option<&egui::TextureHandle>),
    ui: &mut Ui,
    acts: &mut Vec<Action>,
) {
    heading(ui, t, "About MailCraft");
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        ui.painter().rect_filled(r, 12.0, t.accent);
        icons::paint(ui.painter(), icons::centered(r, 34.0), Icon::Unread, egui::Color32::WHITE);
        ui.add_space(10.0);
        crate::bidi::vertical(ui, |ui| {
            ui.label(
                RichText::new(tf!("MailCraft {version}", version = env!("CARGO_PKG_VERSION")))
                    .font(theme::semibold(crate::sizes::SUBTITLE))
                    .color(t.text),
            );
            ui.label(RichText::new(tl!("Free and open source · MIT OR Apache-2.0")).color(t.dim));
        });
    });
    // The organisation that set MailCraft up here (issue #245), beside MailCraft's own name.
    if let Some(name) = &s.org.organisation {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if let Some(tex) = logo {
                ui.add(egui::Image::new(tex).max_height(48.0).max_width(160.0).alt_text(name.as_str()));
                ui.add_space(10.0);
            }
            crate::bidi::vertical(ui, |ui| {
                ui.label(RichText::new(tf!("Set up for {organisation}", organisation = name)).color(t.text));
                if let Some(c) = &s.org.contact {
                    ui.label(RichText::new(c.as_str()).color(t.dim));
                }
            });
        });
    }
    ui.add_space(14.0);
    // In cards with rows, as the other File pages are (a layout of its own, it had).
    card(ui, t, tl!("Updates"), None, |ui| updates(s, t, (update, failed), ui, acts));
    // A test build that updates itself: its next version on the way, or downloaded.
    match update {
        UpdateState::Ready { version, .. } => {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tf!("MailCraft {version} is downloaded. It installs when you close MailCraft.", version = version)).color(t.text),
                );
                if widgets::accent_button(ui, Icon::Sync, "Restart to update", t, true).clicked() {
                    acts.push(Action::RestartToUpdate);
                }
            });
        }
        UpdateState::Downloading { version, done, total } => {
            ui.add_space(6.0);
            let percent = if *total > 0 { (done.saturating_mul(100) / total).min(100) } else { 0 };
            ui.label(RichText::new(tf!("Downloading MailCraft {version}… {percent}%", version = version, percent = percent)).color(t.dim));
        }
        UpdateState::None => {}
    }
    ui.add_space(14.0);
    card(ui, t, tl!("How MailCraft works"), None, |ui| {
        for (i, line) in [
            "Local-first: mail is cached on this computer for fast offline search. Passwords stay in the system keychain.",
            "MailCraft talks only to your own mail servers, over encrypted connections. Pictures from the web load only when you ask.",
            "Built in the open from the email standards: no code, icons or assets from other mail apps.",
        ]
        .into_iter()
        .enumerate()
        {
            // Whole, wrapped, a line between them as between rows.
            if i > 0 {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(r, 0.0, t.border.gamma_multiply(0.6));
            }
            ui.add_space(ROW_PAD);
            ui.add(egui::Label::new(RichText::new(tl!(line)).color(t.text)).wrap());
            ui.add_space(ROW_PAD);
        }
        setting_row(ui, t, false, name(t, tl!("Source code and issues")), None, |ui| {
            if ui.button(tl!("Open on GitHub")).clicked() {
                acts.push(Action::OpenUrl("https://github.com/ZIDAN44/mailcraft".into()));
            }
        });
    });
    // Fonts built in from craft-fonts travel with their licences.
    if !crate::craft_fonts::CRAFT_FONTS.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new(tl!("Fonts")).font(theme::semibold(crate::sizes::BODY)).color(t.text));
        for f in crate::craft_fonts::CRAFT_FONTS {
            egui::CollapsingHeader::new(RichText::new(format!("{} {} · {}", f.family, f.style, f.licence)).color(t.dim))
                .id_salt(("craft-font", f.family, f.style))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(220.0).id_salt(("craft-font-licence", f.family, f.style)).show(ui, |ui| {
                        ui.label(RichText::new(f.licence_text).small().color(t.dim));
                    });
                });
        }
    }
    // So do the English spelling dictionaries built in from craft-i18n (SCOWL): the upstream
    // README, with SCOWL's notice, the Ispell BSD licence of the affix files and Benjamin
    // Titze's notice for the Australian words.
    if let Some(notice) = craft_proof::scowl::notice() {
        ui.add_space(12.0);
        ui.label(RichText::new(tl!("Spelling dictionaries")).font(theme::semibold(crate::sizes::BODY)).color(t.text));
        egui::CollapsingHeader::new(RichText::new("SCOWL · LicenseRef-SCOWL AND BSD-3-Clause").color(t.dim)).id_salt("scowl").show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(220.0).id_salt("scowl-notice").show(ui, |ui| {
                ui.label(RichText::new(notice).small().color(t.dim));
            });
        });
    }
}

/// An address as people read it: `%40` and the like written as what they stand for (a server
/// writes `zoe%40posteo.de`); one that isn't valid UTF-8 once decoded stays as it is.
fn readable_url(url: &str) -> String {
    let b = url.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b.get(i), b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (Some(b'%'), Some(h), Some(l)) => {
                out.push(u8::try_from(h * 16 + l).unwrap_or(b'?'));
                i += 3;
            }
            (Some(c), _, _) => {
                out.push(*c);
                i += 1;
            }
            (None, _, _) => break,
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| url.to_string())
}

#[cfg(test)]
#[test]
fn addresses_read_as_written() {
    assert_eq!(readable_url("https://p.example:8443/zoe%40posteo.example/"), "https://p.example:8443/zoe@posteo.example/");
    assert_eq!(readable_url("https://p.example/caf%C3%A9/"), "https://p.example/café/");
    assert_eq!(readable_url("https://p.example/%FF%"), "https://p.example/%FF%", "not UTF-8 once decoded");
    assert_eq!(readable_url("%4"), "%4");
}

/// A part of a page that opens and closes, by its name in a row of its own as wide as the page:
/// whether it was clicked.
fn disclosure(ui: &mut Ui, t: &Tokens, name: &str, open: bool, size: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), size + 16.0), egui::Sense::click());
    crate::widgets::named(ui, &resp, name, true, Some(open));
    if resp.hovered() {
        ui.painter().rect_filled(rect, crate::sizes::CONTROL_RADIUS, t.hover_row);
    }
    let m = crate::bidi::Mirror::new(rect);
    let chevron = if open { crate::icons::Icon::ChevronDown } else { m.closed() };
    let icon = m.rect(egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), egui::vec2(14.0, 14.0)));
    crate::icons::paint(ui.painter(), icon, chevron, t.dim);
    let name = crate::widgets::one_line(ui, name, crate::theme::semibold(size), t.text, rect.width() - 40.0);
    let at = m.rect(egui::Rect::from_min_size(egui::pos2(rect.left() + 28.0, rect.center().y - name.size().y / 2.0), name.size()));
    ui.painter().galley(at.min, name, t.text);
    resp.clicked()
}
