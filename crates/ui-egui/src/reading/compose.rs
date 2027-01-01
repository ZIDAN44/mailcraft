//! The message being written: its form (from, to, cc, bcc, subject), its ribbon and its body.
//! By topic: the alert over it (`alert`), the options under the ribbon (`options`), Send and
//! the address rows (`addresses`), the attachments (`chips`); here, what they share and the
//! form put together.

use mailcraft_engine::SendBlock;

use super::*;

mod addresses;
mod alert;
mod chips;
pub(crate) mod dragged;
mod options;
pub(crate) mod recipients;
mod tables;
#[cfg(test)]
mod tests;

pub(crate) use addresses::Suggested;
pub use alert::ComposeAlert;
#[cfg(test)]
pub(crate) use options::parse_local;
#[cfg(test)]
pub(crate) use tables::table_id;
pub(crate) use tables::{TableCards, TableGo, table_cell_editor, table_cursor};
pub(super) use tables::{in_a_table, stepped};

/// Height of an attachment chip.
pub(super) const CHIP_H: f32 = 42.0;

/// Width of the labels and label buttons left of the message's fields, at least ([`label_w`]).
const LABEL_W: f32 = 76.0;

/// The labels left of the message's fields.
const LABELS: [&str; 6] = ["From", "To", "Cc", "Bcc", "Replies to", "Subject"];

/// Room for From's chevron after its label.
const CHEVRON_W: f32 = 14.0;

/// Width of the Send button beside the address rows, at least ([`send_w`]), and the gap after it.
const SEND_W: f32 = 84.0;
const SEND_GAP: f32 = 10.0;

/// Room in Send for its icon and the gap after it, and on each side of what it holds.
const SEND_ICON: f32 = 22.0;
const SEND_PAD: f32 = 12.0;

/// How wide `text` is in `font`.
fn text_w(ui: &Ui, text: &str, font: egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), font, egui::Color32::PLACEHOLDER).size().x
}

/// The labels' column: as wide as its longest label in the language shown, as each field starts
/// after it (in Russian "Скрытая копия" ran into its field, its column as wide as "Копия", issue
/// #376).
fn label_w(ui: &Ui) -> f32 {
    let widest = LABELS
        .iter()
        .map(|l| text_w(ui, tl!(l), theme::regular(crate::sizes::BODY)) + if *l == "From" { CHEVRON_W } else { 0.0 })
        .fold(0.0, f32::max);
    // Its button's own gap after it, and a few points before the field.
    (widest.ceil() + 8.0 + 4.0).max(LABEL_W)
}

/// How far in from the labels the boxes start: what's said under a box starts there too (it was
/// the gap between the two short).
fn under_box(ui: &Ui) -> f32 {
    label_w(ui) + ui.spacing().item_spacing.x
}

/// Send's width: as its word and icon need in the language shown, saying Send or Sending… (its
/// icon stood out of it in Russian, "Отправить" past its edge, issue #376).
fn send_w(ui: &Ui) -> f32 {
    let widest = [tl!("Send"), tl!("Sending…")].into_iter().map(|l| text_w(ui, l, theme::semibold(crate::sizes::BODY))).fold(0.0, f32::max);
    (widest.ceil() + SEND_ICON + 2.0 * SEND_PAD).max(SEND_W)
}

/// How far in the rows under Send start (Replies to, Subject, the attachments): past it, as the
/// rows beside it are (after Send and its gap, each followed by a row's spacing, 8, less the one
/// a row under it puts after this).
fn past_send(ui: &Ui) -> f32 {
    send_w(ui) + SEND_GAP + 8.0
}

const ROW_H: f32 = 30.0;

/// Why a message can't be sent from its account, as the window says it.
pub(crate) fn send_block_text(b: SendBlock) -> String {
    match b {
        SendBlock::NoAccount => tl!("Add an account to send mail."),
        SendBlock::DataFile => tl!("Mail can't be sent from an Outlook data file. Add an account to send mail."),
        SendBlock::NoServer => tl!("Mail can't be sent from a mailbox kept only on this computer. Add an account to send mail."),
        SendBlock::NoOutgoingServer => tl!("This account has no outgoing (SMTP) server. Add one in its account settings to send mail."),
    }
    .to_string()
}

/// Why the message can't be sent, over the form, with a way to add an account when one would
/// send it.
fn send_block_bar(ui: &mut Ui, t: &Tokens, b: SendBlock, acts: &mut Vec<Action>) {
    egui::Frame::new().fill(t.warn.gamma_multiply(0.14)).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::symmetric(10, 6)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::paint(ui.painter(), r, Icon::Warning, t.warn);
                ui.add(egui::Label::new(RichText::new(send_block_text(b)).color(t.text)).wrap());
                if b != SendBlock::NoOutgoingServer && ui.button(tl!("Add an account")).clicked() {
                    acts.push(Action::Dialog(crate::Dialog::add_account()));
                }
            });
        },
    );
}

/// What the form needs from the session, read before the message is taken out of it.
struct Form {
    /// Where it's drawn: in a window of its own, or in the reading pane.
    in_window: bool,
    /// From's choices: the account, the address ("" its own), and who that is.
    accounts: Vec<(String, String, String)>,
    /// The people suggested for the recipient box being typed in.
    suggestions: Vec<Contact>,
    clock: dates::Clock,
    /// Delay Delivery holds mail in the Outbox, which only a server account's sends from.
    can_delay: bool,
    /// Whether it can be signed and encrypted, by certificate or OpenPGP key (issue #6).
    has_cert: bool,
    has_pgp: bool,
    /// Why it can't be sent from its account (none set up, or a data file, can't), if it can't.
    blocked: Option<SendBlock>,
    blocked_text: Option<String>,
    /// Whether everyone in it can receive it encrypted.
    reach: Option<mailcraft_engine::Reach>,
    /// The names of its account's signatures.
    signatures: Vec<String>,
    /// The person's templates (issue #327).
    templates: std::sync::Arc<Vec<mailcraft_engine::Template>>,
    /// The groups among its recipients, as its account's server said, and how many people are in
    /// each (issue #321): their addresses in lower case.
    groups: std::collections::HashMap<String, usize>,
}

/// What the form needs from the session (computed before the form borrows the message).
fn form(s: &mut Session, st: &mut UiState, in_window: bool) -> Form {
    let accounts = addresses::from_choices(s);
    let suggestions = addresses::suggestions(s, st);
    let clock = s.clock;
    let can_delay = s.compose.as_ref().and_then(|c| s.account(&c.account)).is_some_and(|a| !a.is_local());
    // Sign and Encrypt, for an account with a certificate or an OpenPGP key; which of the two,
    // when it has both; whether everyone in it can receive it encrypted (issue #6).
    // By the address it's from (issue #81); one with neither of its own can still encrypt
    // with the account's.
    let has_cert = s.compose.as_ref().is_some_and(|c| s.identity_for(&c.account, &c.from).or_else(|| s.identity(&c.account)).is_some());
    // Mail goes only from an account that can send it (none set up, or a data file, can't).
    let blocked = s.compose_send_block();
    let blocked_text = blocked.map(send_block_text);
    let has_pgp = s.compose.as_ref().is_some_and(|c| s.pgp_key_from(&c.account, &c.from).or_else(|| s.pgp_key(&c.account)).is_some());
    let reach = s.encryption_reach();
    let signatures: Vec<String> = s
        .compose
        .as_ref()
        .and_then(|c| s.account(&c.account))
        .map(|a| a.config.signatures.iter().map(|g| g.name.clone()).collect())
        .unwrap_or_default();
    let groups = s.recipient_group_sizes();
    let templates = s.templates();
    Form { in_window, accounts, suggestions, clock, can_delay, has_cert, has_pgp, blocked, blocked_text, reach, signatures, templates, groups }
}

/// The message being written, in a window of its own. Whether Esc was pressed to close it
/// ([`escape`]): the window's to do, as its title bar's close.
pub fn compose_window(s: &mut Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) -> bool {
    compose(s, st, ui, acts, true)
}

/// Esc closes the message being written, as Outlook's does (issue #377): pressed in its window,
/// or in the main window while the keyboard is in it. Not while it has something else to do
/// there, as of the frame before (egui lets go of the keyboard as Esc comes, before anything is
/// drawn): putting away the people suggested, letting go of chips selected, closing a list or a
/// menu or a dialog over it. Nor once something has taken it (the people suggested for a
/// mention). `area`: where the message is drawn; `held`: what's in it takes Esc. Whether it was
/// pressed to close it.
fn escape(ui: &Ui, st: &UiState, id: u64, in_window: bool, area: Rect, held: bool) -> bool {
    let ctx = ui.ctx();
    let ready_id = egui::Id::unique(("compose-escape", id));
    let ready = ctx.data(|d| d.get_temp::<bool>(ready_id)).unwrap_or(false);
    let pressed = ready && st.dialog.is_none() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    // Whether the keyboard is in it (a text box's visible part, which a long text scrolls past).
    let keys_here =
        in_window || ctx.memory(|m| m.focused()).and_then(|f| ctx.read_response(f)).is_some_and(|r| area.contains(r.interact_rect.center()));
    let ready = keys_here && !held && st.dialog.is_none() && !egui::Popup::is_any_open(ctx);
    ctx.data_mut(|d| d.insert_temp(ready_id, ready));
    pressed
}

/// Whether Esc was pressed to close it, in a window of its own ([`escape`]); in the main window
/// it's closed here, as there's no window to close.
pub(super) fn compose(s: &mut Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>, in_window: bool) -> bool {
    let t = st.tokens;
    let area = ui.max_rect();
    if !in_window {
        st.compose_area = Some((ui.ctx().cumulative_pass_nr(), area));
    }
    attach_dropped(ui, &t, acts);
    dragged::onto_message(ui, &t, acts);
    // Where there are no windows of their own (the browser), the other messages being written
    // are a click away above this one.
    if !in_window && !s.composes.is_empty() && ui.ctx().embed_viewports() {
        also_being_written(ui, &t, s, acts);
    }
    let f = form(s, st, in_window);
    // Out of the session while its form is drawn, so the original under a reply can be drawn
    // from the session as the reading pane draws a message; put back after.
    let Some(mut taken) = s.compose.take() else { return false };
    // The pictures from the web the reader was shown, for the ones this message quotes.
    rich_edit::web_loaded(ui.ctx(), &s.pictures);
    // The editor's state belongs to one message.
    if st.editor.as_ref().is_none_or(|e| e.id != taken.id) {
        st.editor = Some(rich_edit::Editor::new(taken.id));
    }
    let Some(mut ed) = st.editor.take() else {
        s.compose = Some(taken);
        return false;
    };
    // The people suggested for an @mention being typed (issue #313).
    rich_edit::refresh_mentions(&mut ed, s);
    // Messages kept light in the dark theme (#109): what's written is on the light page too, in
    // its colours, as it will be read (#404).
    let light_page = t.dark && s.prefs.light_messages;
    let page_ink = light_page.then(|| theme::Tokens::light().text);
    ed.page_ink = page_ink;
    let c = &mut taken;
    let mut quote_eds = std::mem::take(&mut st.quote_editors);
    // The block of the quoted original with the cursor, while there is one: the ribbon works on it.
    let quote_cell = st.quote_focus.filter(|(id, _)| *id == c.id && c.quote.is_some()).map(|(_, n)| n);
    // Why it couldn't go: over the message, in its own window when it has one.
    alert::alert(ui, &t, st, c.id, f.blocked, acts);
    // A newly opened message: start in To (new mail) or the body (replies).
    let fresh = st.compose_shown.insert(c.id);
    let focus_to = fresh && c.to.trim().is_empty();
    let focus_body = fresh && !focus_to;
    shortcuts(ui, s, c, &f, acts);
    super::quote::select_all(st, ui, c, &mut ed, &mut quote_eds);
    super::quote::undo_redo(st, ui, c, &mut ed, &mut quote_eds);
    tables::keys(st, ui, c, &mut ed, acts);
    super::quote::arrows(st, ui, c, &mut ed, &mut quote_eds);
    // Whether the boxes of people take Esc (suggestions shown, chips selected).
    let mut held = false;
    egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 8, bottom: 12 }).show(ui, |ui| {
        // From the right in a right-to-left interface, its rows too (the message's own text goes
        // the way it's written).
        ui.with_layout(crate::bidi::column(), |ui| {
            // The Message ribbon.
            egui::Frame::new().fill(t.chrome).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::symmetric(8, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let on_quote = quote_cell.and_then(|n| {
                    super::quote::with_cell(c, &mut quote_eds, n, |c, ed| {
                        ed.page_ink = page_ink;
                        rich_edit::ribbon(ui, &t, ed, c, (&f.signatures, &f.templates), &f.clock, acts)
                    })
                });
                let on_cell = on_quote.is_none().then(|| {
                    tables::on_cell(st, c, &mut ed, |c, ed| rich_edit::ribbon(ui, &t, ed, c, (&f.signatures, &f.templates), &f.clock, acts))
                });
                if on_quote.is_none() && on_cell.flatten().is_none() {
                    rich_edit::ribbon(ui, &t, &mut ed, c, (&f.signatures, &f.templates), &f.clock, acts);
                }
            });
            ui.add_space(4.0);
            options::options_row(ui, &t, c, &f, acts);
            if let Some(b) = f.blocked {
                ui.add_space(4.0);
                send_block_bar(ui, &t, b, acts);
            }
            if let Some(e) = &c.error {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(t.danger.gamma_multiply(0.12))
                    .corner_radius(crate::sizes::SURFACE_RADIUS)
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(RichText::new(tf!("Not sent: {error}", error = crate::i18n::error(e))).color(t.danger));
                    });
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(!c.sending, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                held = addresses::address_rows(ui, st, c, &f, focus_to, acts);
                if !c.attachments.is_empty() {
                    chips::attachment_chips(ui, &t, s.prefs.keep_photo_location, c, acts);
                }
                ui.add_space(4.0);
                // On a light page, its edge is the line under the addresses: a rule over it made
                // two edges.
                if !light_page {
                    let sep = ui.available_rect_before_wrap();
                    ui.painter().line_segment([sep.left_top(), sep.right_top()], egui::Stroke::new(1.0, t.border));
                }
                ui.add_space(8.0);
                paste_picture(st, ui, c, acts);
                let mut area = egui::ScrollArea::vertical().auto_shrink(false).id_salt("compose-body");
                if let Some(to) = st.compose_shift.remove(&c.id) {
                    // (A place asked for wins over a finger's drag, which goes on from there.)
                    let id = ui.make_persistent_id(egui::IdSalt::new("compose-body")).with("area");
                    let dragged = ui.ctx().read_response(id).is_some_and(|r| r.dragged());
                    let finger = if dragged { ui.input(|i| i.pointer.delta().y) } else { 0.0 };
                    area = area.vertical_scroll_offset((to - finger).max(0.0));
                }
                let shown = area.show(ui, |ui| {
                    if light_page {
                        let light = theme::Tokens::light();
                        st.tokens = light;
                        egui::Frame::new().fill(light.surface).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::same(14)).show(
                            ui,
                            |ui| {
                                ui.set_width(ui.available_width());
                                *ui.visuals_mut() = theme::visuals(&light);
                                compose_body(s, st, ui, c, &mut ed, &mut quote_eds, focus_body, acts);
                            },
                        );
                        st.tokens = t;
                    } else {
                        // (Room for the scroll bar, which was over the ends of lines at the right.)
                        egui::Frame::new().inner_margin(Margin { right: 8, ..Margin::ZERO }).show(ui, |ui| {
                            compose_body(s, st, ui, c, &mut ed, &mut quote_eds, focus_body, acts);
                        });
                    }
                });
                // The reader has the scroll bar, moves the message by touch or marks text: it goes
                // where they say.
                let bar = ui.ctx().read_response(shown.id.with(1usize)).is_some_and(|r| r.is_pointer_button_down_on() || r.dragged());
                if ui.input(|i| i.pointer.any_down()) || shown.state.velocity().y != 0.0 {
                    tables::let_go(st, c.id);
                }
                if bar {
                    st.compose_shift.remove(&c.id);
                }
                // From where it is, for the next frame.
                if let Some(to) = st.compose_shift.get_mut(&c.id) {
                    *to = (*to + shown.state.clamped_offset().y).max(0.0);
                    ui.ctx().request_repaint();
                }
            });
        });
    });
    st.editor = Some(ed);
    // Those of messages no longer being written go.
    quote_eds.retain(|(id, _), _| *id == taken.id || s.composes.iter().any(|c| c.id == *id));
    st.quote_editors = quote_eds;
    st.signature_cards.retain(|id, _| *id == taken.id || s.composes.iter().any(|c| c.id == *id));
    let open = |id: &u64| *id == taken.id || s.composes.iter().any(|c| c.id == *id);
    st.table_cards.retain(|id, _| open(id));
    st.table_focus.retain(|id, _| open(id));
    st.table_go.retain(|id, _| open(id));
    st.compose_shift.retain(|id, _| open(id));
    let escaped = escape(ui, st, taken.id, in_window, area, held);
    s.compose = Some(taken);
    // In the main window, closed as its window would be: asked about first once written in.
    if escaped && !in_window {
        acts.push(if s.compose_written() {
            Action::Dialog(crate::Dialog::SaveChanges)
        } else {
            Action::Run("compose.close", json!({"save": false}))
        });
    }
    escaped
}

/// What's written, under the addresses: the text, its signature and tables, and the original of
/// a reply under it, in the colours of `st.tokens`.
#[allow(clippy::too_many_arguments)]
fn compose_body(
    s: &Session,
    st: &mut UiState,
    ui: &mut Ui,
    c: &mut mailcraft_engine::Compose,
    ed: &mut rich_edit::Editor,
    quote_eds: &mut super::quote::QuoteEditors,
    focus_body: bool,
    acts: &mut Vec<Action>,
) {
    let t = st.tokens;
    // Replies start above the quoted text.
    // A signature written as HTML code is drawn laid out, where its text stands.
    super::signature_card::place(st, ui, c, ed);
    // So are the tables pasted in (issue #268).
    tables::place(st, c, ed);
    ed.tables = true;
    let view = Some(ui.clip_rect().y_range());
    for e in std::iter::once(&mut *ed).chain(quote_eds.iter_mut().filter(|(k, _)| k.0 == c.id).map(|(_, e)| e)) {
        e.view = view;
    }
    rich_edit::body(ui, &t, ed, c, focus_body.then_some(0), acts);
    super::signature_card::show(s, st, ui, c, ed, acts);
    tables::show(s, st, ui, c, ed, acts);
    tables::one_selection(st, ui.ctx(), c, ed, quote_eds);
    if ui.memory(|m| m.has_focus(rich_edit::body_id(c))) {
        st.quote_focus = None;
        st.table_focus.remove(&c.id);
    }
    // The original, as it came, under the text: changed where it stands.
    super::quote::show(s, st, ui, c, quote_eds, acts);
}

/// The other messages being written, each a click away.
fn also_being_written(ui: &mut Ui, t: &Tokens, s: &Session, acts: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tl!("Also being written:")).color(t.dim).small());
        for c in &s.composes {
            let subject = if c.subject.trim().is_empty() { tl!("Untitled").to_string() } else { c.subject.trim().to_string() };
            if ui.small_button(subject).clicked() {
                acts.push(Action::Run("compose.activate", json!({"id": c.id})));
            }
        }
    });
}

/// Send, or first ask about an empty subject. From an account that can't send, Send says why
/// (not first ask about the subject).
fn send(c: &mailcraft_engine::Compose, blocked: Option<SendBlock>, acts: &mut Vec<Action>) {
    if c.subject.trim().is_empty() && blocked.is_none() {
        acts.push(Action::Dialog(crate::Dialog::EmptySubject));
    } else {
        acts.push(Action::Run("compose.send", json!({})));
    }
}

/// Alt+S sends, as in Outlook; in a window of its own the main window's shortcuts don't reach
/// it, so Ctrl+Enter and Ctrl+S are the message's own there.
fn shortcuts(ui: &mut Ui, s: &Session, c: &mailcraft_engine::Compose, f: &Form, acts: &mut Vec<Action>) {
    if c.sending {
        return;
    }
    let (alt_s, send_key, save_key) = ui.input_mut(|i| {
        (
            consume_with_its_letter(i, egui::Modifiers::ALT, egui::Key::S),
            f.in_window && consume_exact(i, egui::Modifiers::COMMAND, egui::Key::Enter),
            f.in_window && consume_exact(i, egui::Modifiers::COMMAND, egui::Key::S),
        )
    });
    let ctrl_enter = s.prefs.ctrl_enter;
    // An AI agent's, untouched: never sent by a key alone.
    if (alt_s || send_key) && s.agents_own(c) {
        acts.push(Action::Dialog(crate::Dialog::CtrlEnter { remember: false, agents: true }));
        return;
    }
    // Ctrl+Enter asks first, or does nothing, as set (issue #115); Alt+S sends as ever.
    if alt_s || (send_key && ctrl_enter == mailcraft_engine::CtrlEnter::Send) {
        send(c, f.blocked, acts);
    } else if send_key && ctrl_enter == mailcraft_engine::CtrlEnter::Ask {
        acts.push(Action::Dialog(crate::Dialog::CtrlEnter { remember: false, agents: false }));
    }
    if save_key {
        acts.push(Action::Run("compose.saveDraft", json!({})));
    }
}

/// [`consume_exact`], with the letter the key types: Alt and a letter comes with its text too,
/// which went into the message as it was sent (and made an AI agent's one the user had changed).
fn consume_with_its_letter(i: &mut egui::InputState, modifiers: egui::Modifiers, key: egui::Key) -> bool {
    let hit = |e: &egui::Event| matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: m, .. } if *k == key && m.matches_exact(modifiers));
    let letter = i.events.iter().position(hit).map(|at| at + 1);
    if let Some(at) = letter.filter(|at| matches!(i.events.get(*at), Some(egui::Event::Text(_)))) {
        i.events.remove(at);
    }
    consume_exact(i, modifiers, key)
}

/// Whether `key` was pressed with `modifiers` and no others, taken from the input if so. egui's
/// `consume_key` takes it with Shift or Alt held besides: Ctrl+Shift+Enter and Ctrl+Alt+Enter sent
/// the message in a window of its own, and Alt+Shift+S anywhere, where the main window's keys
/// are exact (as StencilCraft found, a7f3883).
fn consume_exact(i: &mut egui::InputState, modifiers: egui::Modifiers, key: egui::Key) -> bool {
    let mut found = false;
    i.events.retain(|e| {
        let hit = !found && matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: m, .. } if *k == key && m.matches_exact(modifiers));
        found |= hit;
        !hit
    });
    found
}

/// A picture on the clipboard is pasted as a picture. On the desktop egui takes Ctrl+V as a
/// paste and never passes the key on: a picture alone on the clipboard comes as `PasteImage`
/// (so Ctrl+V pasted nothing); in the browser the key itself comes.
fn paste_picture(st: &UiState, ui: &mut Ui, c: &mailcraft_engine::Compose, acts: &mut Vec<Action>) {
    let in_text = ui.memory(|m| m.has_focus(rich_edit::body_id(c)));
    // In a table's cell or the original under a reply too, where it goes in at the cursor.
    if (in_text || tables::in_a_table(st, ui.ctx(), c) || super::quote::in_a_block(st, ui.ctx(), c))
        && ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::PasteImage(_))
                    || matches!(e, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. } if modifiers.command)
            })
        })
    {
        acts.push(Action::PastePicture);
    }
}

/// Files dragged from the desktop onto the message are attached (read from where they are, as
/// Attach File reads them); while they're held over it, its edge says it takes them. In the
/// browser a dropped file has no path to read from, and nothing is attached.
fn attach_dropped(ui: &mut Ui, t: &Tokens, acts: &mut Vec<Action>) {
    let held_over = ui.ctx().input(|state| !state.raw.hovered_files.is_empty());
    let dropped = ui.ctx().input(|state| state.raw.dropped_files.clone());
    if held_over {
        ui.painter().rect_stroke(
            ui.max_rect().shrink(2.0),
            f32::from(crate::sizes::CONTROL_RADIUS),
            egui::Stroke::new(2.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    for f in dropped.iter().take(100).filter(|f| f.path().is_absolute()) {
        acts.push(Action::Run("compose.attach", json!({"path": f.path().to_string_lossy()})));
    }
}
