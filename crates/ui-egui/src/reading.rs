//! The reading pane (the open message with its conversation and attachments) and the inline
//! compose form that replaces it while a message is being written.

use egui::{Align, Color32, Margin, Rect, RichText, Sense, Ui, vec2};
use mailcraft_engine::mime::{self, AttachmentKind};
use mailcraft_engine::model::contacts::Contact;
use mailcraft_engine::model::written_links::{WrittenLink, written_links};
use mailcraft_engine::model::{MessageKey, Summary, addr, dates};
use mailcraft_engine::{InviteProblem, Session, model::EmailAddress};
use serde_json::json;

use crate::icons::{self, Icon};
use crate::rich_edit;
use crate::theme::{self, Tokens};
use crate::{Action, UiState, widgets};

mod attachments;
pub(crate) mod body;
mod compose;
mod folding;
mod frame_lru;
mod header;
pub(crate) use header::subject_box_holds;
#[cfg(test)]
pub(crate) use header::subject_edit_id;
mod invite;
use invite::invite_card;
#[cfg(test)]
pub(crate) use invite::invite_repeats_for_tests;
#[cfg(test)]
pub(crate) use invite::invite_when;
mod long_text;
mod people;
mod pictures;
mod quote;
mod reactions;
mod security;
mod signature_card;
pub(crate) mod text_selection;
mod videos;
#[cfg(test)]
pub(crate) use attachments::Shown;
pub(crate) use attachments::ShownAttachment;
pub(crate) use attachments::VIDEO_THUMBS;
pub(crate) use attachments::bound_video_frames;
pub(crate) use attachments::decode;
pub(crate) use attachments::decode_pixels;
pub(crate) use attachments::decode_pixels as picture_pixels;
#[cfg(test)]
pub(crate) use attachments::previewed_text;
use attachments::*;
#[cfg(test)]
pub(crate) use body::picture_menu_for_tests;
use body::*;
pub(crate) use body::{Filled, WEB_PICTURES};
pub(crate) use body::{Marked, marked_job, subject_marks, text_marks};
pub use compose::compose_window;
#[cfg(test)]
pub(crate) use compose::parse_local;
pub(crate) use compose::recipients as compose_chips;
#[cfg(test)]
pub(crate) use compose::send_block_text;
#[cfg(test)]
pub(crate) use compose::table_id;
use compose::*;
pub(crate) use compose::{ComposeAlert, Suggested, dragged};
pub(crate) use compose::{TableCards, TableGo, table_cell_editor, table_cursor};
pub(crate) use frame_lru::FrameLru;
pub(crate) use long_text::LongText;
#[cfg(test)]
pub(crate) use long_text::{CHUNK, chunks};
use people::*;
pub(crate) use pictures::{Got, Pictures, Want};
pub(crate) use quote::QuoteEditors;
#[cfg(test)]
pub(crate) use quote::cell_id;
pub(crate) use signature_card::SignatureCards;
pub(crate) use text_selection::TextSelection;
pub(crate) use videos::Videos;

pub fn show(s: &mut Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    if s.compose.as_ref().is_some_and(|c| crate::compose_inline(c, ui.ctx())) {
        compose(s, st, ui, acts, false);
        return;
    }
    let t = st.tokens;
    if s.reading.is_none() {
        // Several selected: how many, as Outlook's pane says (issue #26).
        let n = s.selection.len();
        if n > 1 {
            empty(ui, &t, &tf!("{n} messages selected", n = n));
        } else {
            empty(ui, &t, if s.list.is_empty() { "" } else { tl!("Select a message to read it") });
        }
        return;
    }
    // A message just opened comes in: fading up from a few pixels below, quickly.
    let key = s.reading.as_ref().map(|r| r.key.to_id()).unwrap_or_default();
    let k = crate::motion::entrance(ui.ctx(), egui::Id::unique(("reading", key)), crate::motion::NORMAL);
    ui.scope(|ui| {
        ui.multiply_opacity(k);
        ui.add_space(6.0 * (1.0 - k));
        message(s, st, ui, acts, false);
    });
}

/// A message in a window of its own. What it asks for applies to that message, which stands in
/// for the open one as it's done ([`Action::InWindow`]): the main window stays as it is, and
/// needn't have the message in its list.
pub fn window(s: &mut Session, st: &mut UiState, ui: &mut Ui, w: mailcraft_engine::Reading, acts: &mut Vec<Action>) {
    let key = w.key.clone();
    st.read_aside = Some(s.reading.replace(w));
    let mut mine = Vec::new();
    message(s, st, ui, &mut mine, true);
    s.reading = st.read_aside.take().flatten();
    acts.extend(mine.into_iter().map(|a| Action::InWindow(key.clone(), Box::new(a))));
}

/// One message's "Show as plain text", in its More actions (⋯): here rather than over the text,
/// where it was clicked by mistake, and for this message only (File › Options has it for all).
pub(crate) fn plain_text_check(s: &Session, st: &UiState, ui: &mut Ui, key: &MessageKey, p: &mime::Parsed, acts: &mut Vec<Action>) {
    if p.had_html && !p.rich.is_empty() {
        let mut plain = !shown_formatted(s, st, key, p);
        if ui.checkbox(&mut plain, tl!("Show as plain text")).clicked() {
            acts.push(Action::ShowFormatted(key.clone(), !plain));
            ui.close();
        }
    }
}

/// The least height of a pane whose message header stays at its top while the text scrolls.
const PINNED_PANE: f32 = 360.0;

/// The open message, its parts in hand, as the pieces of the reading pane take it.
struct Open<'a> {
    r: &'a mailcraft_engine::Reading,
    p: &'a mime::Parsed,
    summary: Option<&'a Summary>,
    /// In a window of its own (its ribbon has the actions, it has no conversation list).
    in_window: bool,
}

fn message(s: &mut Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>, in_window: bool) {
    let t = st.tokens;
    let Some(r) = s.reading.clone() else { return };
    let summary = if in_window { s.known_summary(&r.key) } else { s.summary(&r.key) }.cloned();
    // Being read and parsed on the reading lane (a frame or a few): its subject and a spinner.
    let getting_ready = s.body_waiting(&r.key);
    // A chip clicked a moment ago: its preview, unless that click became a double-click.
    settle_attachment_click(st, ui);
    // An attachment shown in place of the text (its chip clicked); Escape goes back.
    let viewing = st
        .attachment_view
        .as_ref()
        .filter(|(k, _)| *k == r.key)
        .map(|(_, i)| *i)
        .filter(|i| r.parsed.as_ref().is_some_and(|p| p.attachments.iter().any(|a| a.index == *i)));
    if viewing.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        close_attachment_view(st);
    }
    let viewing = viewing.filter(|_| st.attachment_view.is_some());
    let locked = r.security.as_ref().is_some_and(security::still_locked);
    let shown = (in_window, r.key.to_id());
    text_selection::scrolling::pressed(st, ui, ui.available_rect_before_wrap(), &shown);
    // The header stays at the top while the text scrolls, as Outlook's (issue #151), in a pane
    // with room for it: half of it at most, as it was last drawn; else all of it scrolls.
    let head_id = egui::Id::unique(("reading-head", in_window, r.key.to_id()));
    let head_was: f32 = ui.ctx().data(|d| d.get_temp(head_id)).unwrap_or(0.0);
    let room = ui.available_height();
    let pinned = r.parsed.as_ref().filter(|_| viewing.is_none() && !locked && room >= PINNED_PANE && head_was <= room / 2.0);
    if let Some(p) = pinned {
        let o = Open { r: &r, p, summary: summary.as_ref(), in_window };
        let top = ui.cursor().top();
        // The subject on the list's title's line (READING_TOP: 18 put it 8 points under it).
        egui::Frame::new().inner_margin(Margin { left: 24, right: 24, top: READING_TOP, bottom: 0 }).show(ui, |ui| {
            header::header(s, st, ui, &o, header::Part::Pinned, acts);
            attachments_strip(s, st, ui, &o, shown_formatted(s, st, &r.key, p), acts);
        });
        let edge = ui.cursor().top();
        ui.ctx().data_mut(|d| d.insert_temp(head_id, edge - top));
        let line = ui.available_rect_before_wrap();
        ui.painter().line_segment([egui::pos2(line.left() + 24.0, edge), egui::pos2(line.right() - 24.0, edge)], egui::Stroke::new(1.0, t.border));
    }
    egui::ScrollArea::vertical().auto_shrink(false).id_salt(("reading", in_window, r.key.to_id(), viewing)).show(ui, |ui| {
        // Scrolled by a key of the user's own (issue #414).
        if !in_window && let Some((_, steps, pages)) = s.reading_scroll.take().filter(|(k, ..)| *k == r.key) {
            text_selection::scrolling::by(ui, steps as f32, pages as f32);
        }
        let top = if pinned.is_some() { 12 } else { READING_TOP };
        egui::Frame::new().inner_margin(Margin { left: 24, right: 24, top, bottom: 24 }).show(ui, |ui| {
            let Some(p) = &r.parsed else {
                not_ready(ui, &t, &r, summary.as_ref(), getting_ready, in_window, acts);
                return;
            };
            let o = Open { r: &r, p, summary: summary.as_ref(), in_window };
            if pinned.is_some() {
                let below_edge = ui.cursor().top();
                header::header(s, st, ui, &o, header::Part::Scrolled, acts);
                message_text(s, st, ui, &o, shown_formatted(s, st, &r.key, p), Some(below_edge), acts);
                text_selection::scrolling::scroll(st, ui, &shown, false);
                return;
            }
            // Previewing an attachment: back to the message, and what can be done with the file.
            if let Some(index) = viewing
                && let Some(a) = p.attachments.iter().find(|a| a.index == index)
            {
                preview_header(&t, ui, a, acts, &mut st.attachment_view);
                if st.attachment_view.is_none() {
                    close_attachment_view(st);
                }
            }
            if viewing.is_none() {
                header::header(s, st, ui, &o, header::Part::All, acts);
            }

            // An encrypted message not decrypted: nothing of it (its smime.p7m) is shown.
            if r.security.as_ref().is_some_and(security::still_locked) {
                return;
            }

            let formatted = shown_formatted(s, st, &r.key, p);
            attachments_strip(s, st, ui, &o, formatted, acts);
            if let Some(index) = viewing
                && let Some(a) = p.attachments.iter().find(|a| a.index == index)
            {
                let sep = ui.available_rect_before_wrap();
                ui.painter().line_segment([sep.left_top(), sep.right_top()], egui::Stroke::new(1.0, t.border));
                ui.add_space(12.0);
                attachment_preview(s, st, ui, &r.key, p, a, acts);
                text_selection::scrolling::scroll(st, ui, &shown, true);
                return;
            }
            message_text(s, st, ui, &o, formatted, None, acts);
            text_selection::scrolling::scroll(st, ui, &shown, false);
        });
    });
}

/// A message not read yet: why it couldn't be (and Try again), or its subject and a spinner while
/// it's read and parsed, or downloaded.
fn not_ready(
    ui: &mut Ui,
    t: &Tokens,
    r: &mailcraft_engine::Reading,
    summary: Option<&Summary>,
    getting_ready: bool,
    in_window: bool,
    acts: &mut Vec<Action>,
) {
    if !getting_ready {
        ui.add_space(30.0);
    }
    match &r.error {
        Some(e) => {
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons::paint(ui.painter(), ir, Icon::Warning, t.warn);
                ui.label(RichText::new(tf!("This message couldn't be downloaded: {error}", error = e)).color(t.dim));
            });
            if ui.button(tl!("Try again")).clicked() {
                // In its window, read again there.
                acts.push(if in_window { Action::Run("message.popOut", json!({"key": r.key.to_id()})) } else { Action::Open(r.key.clone()) });
            }
        }
        None if getting_ready => {
            if let Some(m) = summary {
                let subject = if m.subject.is_empty() { tl!("(no subject)") } else { m.subject.as_str() };
                subject_heading(ui, subject, t, &[]);
                ui.add_space(8.0);
            }
            ui.spinner();
        }
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tl!("Downloading the message…")).color(t.dim));
            });
        }
    }
}

/// The attachments, as chips in rows, with how many there are and Save all; not the pictures
/// the formatted message shows in place, nor an invitation shown as its card.
fn attachments_strip(s: &Session, st: &mut UiState, ui: &mut Ui, o: &Open<'_>, formatted: bool, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let (r, p) = (o.r, o.p);
    // Attachments.
    // Pictures the formatted message shows in place aren't listed again as files.
    let shown: Vec<usize> = if formatted { p.images.iter().filter_map(|i| mime::picture_attachment(p, i)).collect() } else { Vec::new() };
    let in_place = |a: &mime::AttachmentInfo| shown.contains(&a.index);
    // An invitation is shown as its card above, not as a file.
    let invitation = st.invite.as_ref().is_some_and(|(k, _, i, _)| k == &r.key && i.is_some()) && !o.in_window;
    let is_invite_file = |a: &mime::AttachmentInfo| {
        invitation && (a.mime.to_ascii_lowercase().starts_with("text/calendar") || a.name.to_ascii_lowercase().ends_with(".ics"))
    };
    let files: Vec<_> =
        p.attachments.iter().filter(|a| (!a.inline || a.kind() == AttachmentKind::Image) && !in_place(a) && !is_invite_file(a)).cloned().collect();
    // What a news feed's item comes with is on the web, not in it.
    feed_files::strip(s, &t, ui, &r.key, acts);
    if files.is_empty() {
        return;
    }
    // How many, over two or more (over one, it said what the chip under it shows); nothing over
    // one but its chip.
    if files.len() > 1 || r.text_first {
        crate::bidi::horizontal(ui, |ui| {
            if files.len() > 1 {
                ui.label(RichText::new(tf!("{n} attachments", n = files.len())).color(t.dim).small());
            }
            // Its text came first (issue #24): the files are on their way.
            if r.text_first {
                ui.add(egui::Spinner::new().size(11.0));
                ui.label(RichText::new(tl!("Downloading the attachments…")).color(t.dim).small());
            } else if files.len() > 1 && ui.link(RichText::new(tl!("Save all…")).small()).clicked() {
                acts.push(Action::SaveAll);
            }
        });
    }
    // Wrapped into rows, scrolling past three, as Outlook's are.
    widgets::chip_grid(ui, egui::Id::unique(("attachments", r.key.to_id())), files.len(), 240.0, 400.0, CHIP_H, 3, |ui, i, w| {
        if let Some(a) = files.get(i) {
            attachment_card(st, ui, &r.key, a, w, acts);
        }
    });
    ui.add_space(10.0);
}

/// The message's text, under the bars about it (words hidden, its formatting, its mailing list):
/// formatted, or plain, selected as one whatever it's drawn as.
/// `edge`: where the kept header's edge (its own line) leaves off, when it's kept at the top: the
/// text's line is drawn only if something came between them.
fn message_text(s: &Session, st: &mut UiState, ui: &mut Ui, o: &Open<'_>, formatted: bool, edge: Option<f32>, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let (r, p) = (o.r, o.p);
    // Unless the notes are turned off (issue #276).
    if p.hidden_words > 0 && s.prefs.message_notes {
        hidden_bar(&t, ui, &r.key, p);
    }
    if p.had_html {
        html_bar(s, &t, ui, &r.key, p, formatted, acts);
    }
    // A mailing list's way out (issue #272): a link, opened as a message's links are (a web page
    // in the browser, a mail address a new message), all of it on hover and copied from its menu.
    if let Some(u) = &p.unsubscribe {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new(tl!("Mailing list:")).color(t.faint).small());
            let link = ui.add(egui::Link::new(RichText::new(tl!("Unsubscribe")).small())).on_hover_text(u.as_str());
            if link.clicked() {
                acts.push(Action::OpenUrl(u.clone()));
            }
            crate::menus::right_click(&link, |ui| {
                if ui.button(tl!("Copy link")).clicked() {
                    ui.ctx().copy_text(u.clone());
                    ui.close();
                }
            });
        });
        ui.add_space(6.0);
    }
    // Right under the kept header's line (the space between two parts of a column apart), a
    // second would make two with nothing between.
    let sep = ui.available_rect_before_wrap();
    let nothing = ui.spacing().item_spacing.y + 1.0;
    if edge.is_none_or(|at| sep.top() > at + nothing) {
        ui.painter().line_segment([sep.left_top(), sep.right_top()], egui::Stroke::new(1.0, t.border));
        ui.add_space(12.0);
    }
    if han_missing(ui, &p.text) {
        st.han_missing = true;
    }
    if t.dark && s.prefs.light_messages {
        // The light theme's colours for the text, on its page: put back once it's drawn.
        let light = theme::Tokens::light();
        st.tokens = light;
        egui::Frame::new().fill(light.surface).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Text drawn in the visuals' colour (plain text, labels) and links too, here only.
            let v = ui.visuals_mut();
            v.override_text_color = Some(light.text);
            v.hyperlink_color = light.accent;
            v.widgets.noninteractive.fg_stroke.color = light.text;
            v.selection.bg_fill = light.accent.gamma_multiply(0.35);
            message_body(s, st, ui, o, formatted, acts);
        });
        st.tokens = t;
        return;
    }
    message_body(s, st, ui, o, formatted, acts);
}

/// The message's text itself, in the reading pane's colours (`st.tokens`).
fn message_body(s: &Session, st: &mut UiState, ui: &mut Ui, o: &Open<'_>, formatted: bool, acts: &mut Vec<Action>) {
    let (r, p) = (o.r, o.p);
    // The text is selected as one, whatever it's drawn as (`text_selection`).
    text_selection::begin(st, ui, ui.scope_id().with(("message-text", r.key.to_id())), o.in_window);
    // A search on: what it found marked (issue #173), the text drawn as formatted lines.
    if let Some(m) = marked(s, st, &r.key, p, formatted) {
        rich_body(s, st, ui, &r.key, &m, acts);
        text_selection::finish(st, ui, long_text::many_lines(&m).then_some(p.text.as_str()));
        return;
    }
    if formatted {
        rich_body(s, st, ui, &r.key, p, acts);
    } else if p.text.len() > long_text::LONG {
        // Laid out by what's in view: whole, a long one took a frame of its own to lay out.
        long_text::plain(st, ui, ui.scope_id().with(("long-text", r.key.to_id())), &p.text, s.prefs.clean_links, acts);
    } else {
        let links = written_links(&p.text);
        let text = PlainText { text: &p.text, links: &links, rtl: crate::bidi::has_rtl(&p.text), clean: s.prefs.clean_links };
        plain(st, ui, &text, 0..p.text.len(), acts);
    }
    // Laid out by what's in view, a long text's copy of all of it is its text.
    let long = if formatted { long_text::many_lines(p) } else { p.text.len() > long_text::LONG };
    text_selection::finish(st, ui, long.then_some(p.text.as_str()));
}

/// The External tag: a sender from outside the organisation (issue #29). One line however
/// narrow the pane: wrapped, its word stood in a column a letter wide.
pub(crate) fn external_tag(ui: &mut Ui, t: &Tokens) -> egui::Response {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(tl!("External")).color(t.dim).small()).wrap_mode(egui::TextWrapMode::Extend));
        })
        .response
        .on_hover_text(tl!("This sender is outside your organisation."))
}

/// A message file opened to be looked at (issue #56): where it's from, and what it's spared.
fn opened_file_bar(t: &Tokens, ui: &mut Ui, name: &str) {
    egui::Frame::new().fill(t.chrome).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::symmetric(10, 6)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::paint(ui.painter(), ir, Icon::File, t.dim);
                // Wrapped in a narrow window (on one line it widened the whole message past it).
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(tf!(
                            "Opened from {file}. It isn't in any folder, its pictures from the web are loaded only if you ask, and closing it leaves no trace.",
                            file = name
                        ))
                        .color(t.dim),
                    );
                });
            });
        },
    );
    ui.add_space(8.0);
}

/// Who the message says it's from doesn't add up: said plainly, above everything it asks for.
pub(crate) fn sender_warning(t: &Tokens, ui: &mut Ui, w: &mailcraft_engine::model::lookalike::SenderWarning) {
    use mailcraft_engine::model::lookalike::SenderWarning;
    let what = match w {
        SenderWarning::Lookalike { domain, like } => {
            tf!("Careful: this comes from {domain}, which looks like {like} but isn't it.", domain = domain, like = like)
        }
        SenderWarning::NameShowsOther { shown, real } => {
            tf!("Careful: the sender's name shows {shown}, but this comes from {real}.", shown = shown, real = real)
        }
        SenderWarning::NameOfKnownPerson { name, known, real } => {
            tf!("Careful: you know {name} as {known}, but this comes from {real}.", name = name, known = known, real = real)
        }
    };
    egui::Frame::new().fill(t.danger.gamma_multiply(0.12)).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::symmetric(10, 8)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::paint(ui.painter(), r, Icon::Warning, t.danger);
                ui.vertical(|ui| {
                    ui.label(RichText::new(what).color(t.text));
                    ui.label(
                        RichText::new(tl!("Don't open its links or attachments, or answer it, unless you're sure who sent it.")).color(t.dim).small(),
                    );
                });
            });
        },
    );
    ui.add_space(8.0);
}

/// How far down the pane the subject starts: as far as the list's title, beside it, so the two
/// headings share a line.
const READING_TOP: i8 = 10;

/// The reading pane with no message in it, saying `msg` (as shown: its callers translate it).
fn empty(ui: &mut Ui, t: &Tokens, msg: &str) {
    widgets::empty_state(ui, t, Icon::Read, msg);
}

/// The messages of the open one's conversation, the oldest first: those in this list, and the
/// user's own from Sent Items (`aside`, issue #148), dimmed with their folder's name and opened
/// in a window of their own, as Outlook shows a conversation's messages from other folders. A long
/// one folds its middle ([`folding`], issue #412).
fn thread_list(
    s: &Session,
    t: &Tokens,
    ui: &mut Ui,
    thread: &[MessageKey],
    aside: &[mailcraft_engine::model::SharedSummary],
    open: &MessageKey,
    acts: &mut Vec<Action>,
) {
    let here: Vec<&Summary> =
        if thread.is_empty() { s.summary(open).into_iter().collect() } else { thread.iter().filter_map(|k| s.summary(k)).collect() };
    let mut rows: Vec<(&Summary, bool)> = here.into_iter().map(|m| (m, false)).chain(aside.iter().map(|m| (&**m, true))).collect();
    rows.sort_by_key(|(m, _)| m.when());
    let folded = folding::lines(ui, &rows, open);
    // A plain list under its caption, as the message's own parts are (it was a box of its own, a
    // fourth kind of container in the pane).
    egui::Frame::new().inner_margin(Margin::symmetric(0, 2)).show(ui, |ui| {
        let caption = RichText::new(tf!("{n} messages in this conversation", n = rows.len())).color(t.dim).small();
        if folded.unfolded {
            // As high as the caption alone, so nothing moves as it unfolds.
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = ui.text_style_height(&egui::TextStyle::Small);
                crate::bidi::horizontal(ui, |ui| {
                    ui.label(caption);
                    if ui.link(RichText::new(tl!("Show fewer")).color(t.accent).small()).clicked() {
                        folding::unfold(ui, false);
                    }
                });
            });
        } else {
            ui.label(caption);
        }
        ui.add_space(2.0);
        for line in folded.lines {
            let (m, sent) = match line {
                folding::Line::More(n) => {
                    if folding::more_row(ui, t, n).clicked() {
                        folding::unfold(ui, true);
                    }
                    continue;
                }
                folding::Line::Message(i) => match rows.get(i) {
                    Some(&row) => row,
                    None => continue,
                },
            };
            let k = &m.key;
            let current = k == open;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
            if current || resp.hovered() {
                ui.painter().rect_filled(rect, 4.0, if current { t.accent_soft } else { t.hover_row });
            }
            let font = if !m.flags.seen && !sent { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) };
            let p = ui.painter_at(rect);
            // Who, the first words and when, each in its own room: the words ran on under
            // the time in a narrow pane, and a long name under the words. One from Sent
            // Items says so before its time.
            let folder = sent
                .then(|| s.account(&k.account).and_then(|a| a.folder(mailcraft_engine::model::FolderRole::Sent)).map(crate::i18n::folder))
                .flatten();
            let date = crate::i18n::date(&dates::list_time(m.when(), &s.clock));
            let when = p.layout_no_wrap(folder.map_or(date.clone(), |f| format!("{f} · {date}")), theme::regular(crate::sizes::CAPTION), t.dim);
            let who = widgets::one_line(ui, m.from.display(), font, if sent { t.dim } else { t.text }, 154.0);
            let mid = |g: &egui::Galley| rect.center().y - g.size().y / 2.0;
            let room = rect.width() - 170.0 - when.size().x - 20.0;
            // Placed as for left to right, mirrored in Arabic and Hebrew: who at the right, when
            // at the left, as the message list has them.
            let mr = crate::bidi::Mirror::new(rect);
            let at = |x: f32, g: &egui::Galley| egui::pos2(mr.start(x, g.size().x), mid(g));
            p.galley(at(rect.left() + 8.0, &who), who, t.text);
            if room > 24.0 {
                let words = widgets::one_line(ui, &m.preview, theme::regular(crate::sizes::CAPTION), t.dim, room);
                p.galley(at(rect.left() + 170.0, &words), words, t.dim);
            }
            p.galley(at(rect.right() - 8.0 - when.size().x, &when), when, t.dim);
            if resp.clicked() && sent {
                acts.push(Action::Run("message.popOut", json!({"key": k.to_id()})));
            } else if resp.clicked() && !current {
                acts.push(Action::Open(k.clone()));
            }
        }
    });
}

/// Whether `text` has Chinese characters (or kana, hangul) that no font installed now can draw:
/// in the browser, which brings only some fonts, the Simplified Chinese one is then fetched. The
/// first few thousand letters are looked at, each distinct character once.
pub(crate) fn han_missing(ui: &Ui, text: &str) -> bool {
    let cjk = |c: char| matches!(u32::from(c), 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF);
    let mut seen: Vec<char> = Vec::new();
    for c in text.chars().take(4000).filter(|c| cjk(*c)) {
        if seen.len() >= 64 {
            break;
        }
        if !seen.contains(&c) {
            seen.push(c);
        }
    }
    if seen.is_empty() {
        return false;
    }
    let font = egui::FontId::proportional(14.5);
    ui.fonts_mut(|f| seen.iter().any(|c| !f.has_glyph(&font, *c)))
}
