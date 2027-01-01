//! One message's row in the list: what a screen reader hears of it, its ground, the sender line,
//! the subject line with its markers, the buttons shown on hover, clicks and drags, and its
//! right-click menu.

use mailcraft_engine::model::Meeting;
use mailcraft_engine::{ListColumn, RowAction};

use super::*;

mod labels;
mod single;

/// The message a row shows, and where.
pub(super) struct RowOf<'a> {
    pub(super) m: &'a Summary,
    pub(super) r: Rect,
    /// How many messages its conversation has in the list, and how many of them are unread.
    pub(super) count: usize,
    pub(super) unread_in_thread: usize,
    /// In Sent, Drafts or the Outbox: the row says who it went to.
    pub(super) sent_view: bool,
    /// A reply or forward to it was begun and left in Drafts.
    pub(super) drafting: bool,
    /// The list holds several folders' mail (a search over more than this one, or the unified
    /// Inbox): each row says where it is.
    pub(super) several_folders: bool,
    /// Tab stops here: the list is one stop, on the message it's on (issue #175).
    pub(super) tab_stop: bool,
    /// The single-line list's columns (issue #345), as its header lays them out.
    pub(super) cols: Option<&'a Columns>,
    /// On the light shade every other row has when the list is striped.
    pub(super) shaded: bool,
}

/// What a row's pieces share, worked out once.
struct MessageRow<'a> {
    s: &'a Session,
    t: &'a theme::Tokens,
    m: &'a Summary,
    id: egui::Id,
    r: Rect,
    /// Laid out left to right, mirrored for a right-to-left interface: the avatar on the right,
    /// the time and markers on the left.
    mr: crate::bidi::Mirror,
    count: usize,
    sent_view: bool,
    drafting: bool,
    several_folders: bool,
    unread: bool,
    selected: bool,
    hovered: bool,
    marks: mailcraft_engine::SenderMarks,
    /// Where the text starts (past the avatar) and ends, and the top of its first line.
    x: f32,
    right: f32,
    line1: f32,
    /// The whole row on that first line (the single-line list): the sender in a column of its
    /// own, then the subject, the markers and the time.
    single: bool,
    /// The single-line list's columns.
    cols: Option<&'a Columns>,
    shaded: bool,
}

/// How far apart a row's lines are: two sizes of text (14 for who and the subject, 12 for the rest),
/// 20 points apart (19, with four sizes from 11 to 14).
const LINE_PITCH: f32 = 20.0;
/// The unread dot, across, and where its centre is from the row's start (issues #413, #475): in
/// the row's own room before its avatar or text ([`columns::ROW_LEAD`]).
const UNREAD_DOT: f32 = 8.0;
const UNREAD_DOT_AT: f32 = 11.0;
/// A row's button, a pane's control (it was 22, small to aim at: issue #431).
const BUTTON: f32 = crate::sizes::PANE_CONTROL_H;

pub(super) fn message_row(s: &Session, t: &theme::Tokens, ui: &mut Ui, of: RowOf<'_>, acts: &mut Vec<Action>) -> egui::Response {
    let RowOf { m, r, count, unread_in_thread, sent_view, drafting, several_folders, tab_stop, cols, shaded } = of;
    let id = ui.make_persistent_id(("row", &m.key));
    let mut sense = Sense::click_and_drag();
    if !tab_stop {
        sense -= Sense::FOCUSABLE;
    }
    let resp = ui.interact(r, id, sense);
    // The pointer anywhere on the row, its own buttons included (egui hovers only the button
    // under the pointer, and the buttons must stay while they're pointed at).
    let hovered = ui.rect_contains_pointer(r) && !ui.ctx().is_being_dragged(id) || resp.hovered();
    // A conversation's row stands for all of it: selected while the one message selected is
    // any of its own (an older one, picked in the reading pane's conversation, or opened from
    // elsewhere; no row was selected).
    let selected = s.selection.contains(&m.key)
        || count > 1 && s.selection.len() == 1 && s.reading.as_ref().is_some_and(|r| s.selection.contains(&r.key) && r.thread.contains(&m.key));
    let unread = if count > 1 { unread_in_thread > 0 } else { !m.flags.seen };
    // Who the sender is (issue #29): their address beside their name, a warning, External.
    let marks = if sent_view { mailcraft_engine::SenderMarks::default() } else { s.sender_marks(m) };
    let single = s.prefs.single_line && cols.is_some();
    let compact = s.prefs.compact || single;
    let first_line = match (single, compact) {
        (true, _) => 5.0,
        (false, true) => 6.0,
        (false, false) => 9.0,
    };
    let row = MessageRow {
        s,
        t,
        m,
        id,
        r,
        mr: crate::bidi::Mirror::new(r),
        count,
        sent_view,
        drafting,
        several_folders,
        unread,
        selected,
        hovered,
        marks,
        x: r.min.x + columns::ROW_LEAD + if compact { 0.0 } else { 44.0 },
        right: r.max.x - 14.0,
        line1: r.min.y + first_line,
        single,
        cols,
        shaded,
    };
    resp.widget_info(|| row.spoken());
    let p = ui.painter_at(r);
    row.ground(ui, &p);
    let end = match cols {
        Some(cols) => row.columns(ui, &p, cols),
        None => row.sender(ui, &p),
    };
    let icons_w = row.markers(&p, end);
    row.subject(ui, &p, end, icons_w);
    let ticked = row.checkbox(ui, acts);
    let clicked_action = ticked || (hovered && row.hover_actions(ui, end, acts));
    row.clicks(ui, &resp, clicked_action, acts);
    row.menu(&resp, acts);
    // Reply actions need the message open; not one of several selected, which the menu acts on
    // all of (opening it selected it alone: Delete took only that one).
    let one_of_several = selected && s.selection.len() > 1;
    if resp.secondary_clicked() && !one_of_several && !s.reading.as_ref().is_some_and(|r| r.key == m.key) {
        acts.push(Action::Open(m.key.clone()));
    }
    resp
}

impl MessageRow<'_> {
    /// To a screen reader a row is one item of the list: who, the subject, when, and what its
    /// markers show (unread, flagged, attachments).
    fn spoken(&self) -> egui::WidgetInfo {
        let (s, m, marks) = (self.s, self.m, self.marks);
        let mut who = if self.sent_view { m.to.first().map(|a| a.display().to_string()).unwrap_or_default() } else { m.from.display().to_string() };
        if marks.address {
            who = format!("{who} <{}>", m.from.email.trim());
        }
        let subject = if m.subject.is_empty() { tl!("(no subject)") } else { m.subject.as_str() };
        let mut spoken = vec![who, subject.to_string(), crate::i18n::date(&dates::list_time(m.when(), &s.clock))];
        if self.drafting {
            spoken.insert(0, tl!("[Draft]").to_string());
        }
        for (on, word) in [
            (marks.warning, "Check who sent it"),
            (marks.external, "External"),
            (self.unread, "Unread"),
            (m.flags.flagged, "Flagged"),
            (m.flags.follow_up_complete(), "Completed"),
            (m.has_attachments, "Has attachments"),
            (m.meeting == Meeting::Request, "Meeting request"),
            (m.meeting == Meeting::Cancel, "Meeting cancelled"),
            (m.meeting == Meeting::Reply, "Meeting response"),
        ] {
            if on {
                spoken.push(tl!(word).to_string());
            }
        }
        // Its categories by name, as its dots or labels show them.
        spoken.extend(s.categories_of(m).iter().map(|c| crate::i18n::category(&c.name).to_string()));
        egui::WidgetInfo::selected(egui::Role::ListItem, true, self.selected, spoken.join(", "))
    }

    /// The row's fill (striped, selected, pointed at), the unread dot and the rule under it.
    fn ground(&self, ui: &Ui, p: &egui::Painter) {
        let (t, r, mr, id) = (self.t, self.r, self.mr, self.id);
        let sel = crate::motion::toward(ui.ctx(), id.with("selected"), self.selected, crate::motion::NORMAL);
        let hover = crate::motion::toward(ui.ctx(), id.with("hover"), self.hovered, crate::motion::FAST);
        // The row at rest: a tagged message on a wash of its category's colour, when asked;
        // else a striped list's shade, a step from the pane toward its lines, plain in light
        // and dark. The pointer's and the selection's over it.
        let rest = match self.category_tint() {
            Some(tint) => tint,
            None if self.shaded => crate::motion::mix(t.surface, t.border, 0.3),
            None => egui::Color32::TRANSPARENT,
        };
        let fill = crate::motion::mix(crate::motion::mix(rest, t.hover_row, hover), t.accent_soft, sel);
        p.rect_filled(r.shrink2(vec2(4.0, 1.0)), f32::from(crate::sizes::CONTROL_RADIUS), fill);
        // Unread: a dot in the app colour at the row's start, in the middle of the sender's line,
        // where a row is read from (issues #413, #475). A shape, so it's seen without its colour
        // and in any font; the bar it was, thin at the row's edge, was hard to see, and is the
        // selected folder's in the folder pane.
        if self.unread {
            let middle = self.line1 + ui.fonts_mut(|f| f.row_height(&theme::regular(crate::sizes::BODY))) / 2.0;
            p.circle_filled(mr.pos(egui::pos2(r.min.x + UNREAD_DOT_AT, middle)), UNREAD_DOT / 2.0, t.accent);
        }
        let rule = [mr.pos(r.left_bottom() + vec2(columns::ROW_LEAD, 0.0)), mr.pos(r.right_bottom() - vec2(8.0, 0.0))];
        if self.s.prefs.message_lines {
            // Asked for, one seen at a glance, as wide as the list (Discussion 618): whole in the
            // row, where half of the hint's is cut off at its foot.
            let line = Rect::from_min_max(egui::pos2(r.min.x, r.max.y - 1.0), r.max);
            p.rect_filled(line, 0.0, crate::motion::mix(t.border, t.faint, 0.35));
        } else {
            p.line_segment(rule, egui::Stroke::new(1.0, t.border.gamma_multiply(0.6)));
        }
    }

    /// A line between `from` and `to`, at its start: right-to-left text starts at the right, as
    /// everything does in a right-to-left interface. What doesn't fit is cut from its end.
    fn place(&self, rtl: bool, from: f32, to: f32, w: f32) -> f32 {
        self.mr.start(if rtl && !self.mr.on() { to - w } else { from }, w)
    }

    /// The conversation's count, `badge` laid out, in a small pill from `x` on the sender's line.
    fn count_badge(&self, p: &egui::Painter, badge: Option<std::sync::Arc<egui::Galley>>, x: f32) {
        let Some(g) = badge else { return };
        let w = g.size().x + 10.0;
        let pill = self.mr.rect(Rect::from_min_size(egui::pos2(x, self.line1 + 1.0), vec2(w, 17.0)));
        p.rect_filled(pill, 8.0, self.t.chrome);
        p.rect_stroke(pill, 8.0, egui::Stroke::new(1.0, self.t.border), egui::StrokeKind::Inside);
        p.galley(pill.center() - g.size() / 2.0, g, self.t.dim);
    }

    /// Where the subject's line is: the second, or the first in the single-line list.
    fn line2(&self) -> f32 {
        if self.single { self.line1 } else { self.line1 + LINE_PITCH }
    }

    /// Where the subject starts: under the sender, or in its column in the single-line list.
    fn subject_x(&self) -> f32 {
        self.span(ListColumn::Subject).map_or(self.x, |(x0, _)| x0)
    }

    /// Where column `c` of the single-line list is in this row, from and to, when it's shown.
    fn span(&self, c: ListColumn) -> Option<(f32, f32)> {
        self.cols.and_then(|cols| cols.get(c)).map(|sp| (self.x + sp.x0, self.x + sp.x1))
    }

    /// Where the message is, in a list of several folders' mail: in All Inboxes (or All Sent…)
    /// the account it's in, as every row's folder is its Inbox (issue #106); in a search over
    /// several folders, its folder. At most 24 letters: a folder's name cut at its end, an
    /// account's in its middle, as two addresses alike differ at their ends.
    fn whereabouts(&self) -> Option<String> {
        if !self.several_folders {
            return None;
        }
        let (s, k) = (self.s, &self.m.key);
        let by_account =
            matches!(s.view, mailcraft_engine::View::Unified { .. }) && s.search.as_ref().is_none_or(|(_, scope)| *scope == SearchScope::Current);
        if by_account {
            return account_short(s, &k.account).map(|name| cut_middle(&name, PLACE_MOST));
        }
        let name = crate::i18n::folder(s.folder(&k.account, &k.folder)?);
        Some(match name.char_indices().nth(PLACE_MOST) {
            Some((at, _)) => format!("{}…", name.get(..at).unwrap_or_default().trim_end()),
            None => name,
        })
    }

    /// The avatar, then the first line: the sender (or recipients in Sent), with the folder of a
    /// search's result, the External tag, a warning and [Draft]; and the time at the subject's
    /// line's end. Where the subject's line ends: before it. (The single-line list's are in its
    /// columns.)
    fn sender(&self, ui: &mut Ui, p: &egui::Painter) -> f32 {
        let (s, t, m, r, mr, marks) = (self.s, self.t, self.m, self.r, self.mr, self.marks);
        let (x, right, line1) = (self.x, self.right, self.line1);
        if !s.prefs.compact && !self.single {
            let nobody = mailcraft_engine::model::EmailAddress::default();
            let who_addr = if self.sent_view { m.to.first().unwrap_or(&nobody) } else { &m.from };
            // 32 points across, as the reading pane's is 40 (it was 34, off the scale).
            let c = mr.pos(egui::pos2(r.min.x + columns::ROW_LEAD + 17.0, r.min.y + 26.0));
            crate::photos::avatar(ui, s, c, 16.0, &who_addr.email, &who_addr.initials(), theme::avatar_color(&who_addr.email, t.dark));
        }
        // The time on the subject's line, pointed at or not, as Outlook has it: at its very end,
        // the times one under another down the list (issue #515: on the sender's, it went down
        // there as the buttons took its place, and jumped from row to row with the pointer).
        let time_g = self.time(p);
        let time_w = time_g.size().x;
        p.galley(egui::pos2(mr.start(right - time_w, time_w), self.line2() + 2.0), time_g, t.dim);
        let end = right - time_w - 6.0;
        // Pointed at, the row's buttons have the first line's end (issue #431), and its tags give
        // way.
        if self.buttons_up() {
            self.who(ui, p, x, right - self.buttons_w() - 10.0);
            return end;
        }
        // What the tags take of the line's end, 10 points before each but the last.
        let mut tw = -10.0;
        // In a narrow list the sender comes first: where a tag would leave the name
        // (and the address beside it) no room to be read, the tag isn't drawn.
        let who_least = if marks.address { 150.0 } else { 90.0 };
        let fits = |tw: f32, w: f32| right - tw - 10.0 - w - 10.0 - x >= who_least;
        // A list of several folders' mail: each row says where it is.
        if let Some(name) = self.whereabouts() {
            let fg = p.layout_no_wrap(name, theme::regular(crate::sizes::CAPTION), t.faint);
            let fw = fg.size().x;
            if fits(tw, fw) {
                p.galley(egui::pos2(mr.start(right - tw - 10.0 - fw, fw), line1 + 2.0), fg, t.faint);
                tw += fw + 10.0;
            }
        }
        // From outside the organisation: a small tag.
        if marks.external {
            let eg = p.layout_no_wrap(tl!("External").to_string(), theme::regular(crate::sizes::CAPTION), t.dim);
            let ew = eg.size().x + 10.0;
            if fits(tw, ew) {
                let er = mr.rect(Rect::from_min_size(egui::pos2(right - tw - 10.0 - ew, line1), vec2(ew, 17.0)));
                p.rect_stroke(er, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                p.galley(er.center() - eg.size() / 2.0, eg, t.dim);
                tw += ew + 10.0;
            }
        }
        self.who(ui, p, x, right - tw - 10.0);
        end
    }

    /// When it came, as the list writes it: quiet, read or not (the dot and the sender say
    /// unread; the time in the app colour, and the subject, made it four marks).
    fn time(&self, p: &egui::Painter) -> std::sync::Arc<egui::Galley> {
        let time = crate::i18n::date(&dates::list_time(self.m.when(), &self.s.clock));
        p.layout_no_wrap(time, theme::regular(crate::sizes::CAPTION), self.t.dim)
    }

    /// Whether the row's buttons are on its first line, the sender's (a row of two lines,
    /// pointed at: issue #431); else they're at the subject's end.
    fn buttons_up(&self) -> bool {
        self.hovered && !self.single && self.cols.is_none()
    }

    /// Who it's from (or who it went to, in Sent), from `who_x` to `who_right`: a warning sign
    /// and [Draft] before the name, the address after it when it's shown, then the
    /// conversation's count.
    fn who(&self, ui: &mut Ui, p: &egui::Painter, mut who_x: f32, who_right: f32) {
        let (t, m, mr, marks) = (self.t, self.m, self.mr, self.marks);
        let (unread, count, line1, single) = (self.unread, self.count, self.line1, self.single);
        // Something about the sender doesn't add up: a warning sign before the name (the reading
        // pane says what).
        if marks.warning {
            let ir = mr.rect(Rect::from_min_size(egui::pos2(who_x, line1 + 1.0), vec2(15.0, 15.0)));
            icons::paint(p, ir, Icon::Warning, t.danger);
            who_x += 19.0;
        }
        // A reply begun and left in Drafts: [Draft] before the name, in red, as Outlook writes it.
        if self.drafting {
            let dg = p.layout_no_wrap(
                tl!("[Draft]").to_string(),
                if unread { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) },
                t.danger,
            );
            let dw = dg.size().x;
            p.galley(egui::pos2(mr.start(who_x, dw), line1), dg, t.danger);
            who_x += dw + 6.0;
        }
        let who = if self.sent_view { tf!("To: {names}", names = addr::display_list(&m.to)) } else { m.from.display().to_string() };
        // How many in the conversation: a small badge after the name ("Sam Okafor  (2)" read as
        // part of the name).
        let badge = (count > 1).then(|| p.layout_no_wrap(count.to_string(), theme::regular(crate::sizes::CAPTION), t.dim));
        let badge_w = badge.as_ref().map_or(0.0, |g| g.size().x + 10.0 + 6.0);
        let who_rtl = crate::bidi::reads_rtl(&who);
        let who_font = if unread { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) };
        // The single-line list's sender column too narrow for both: the name alone ("Com… <…@g…"
        // said neither), the address on hover.
        if marks.address && !(single && who_right - who_x < 220.0) {
            // The name, then the address it really came from, dimmer. The address is what tells, so
            // it's laid out first (cut to its domain if it must be: `<…@example.com>`), but the name
            // keeps up to nine twentieths of the room, so a narrow row still says who.
            let room = (who_right - who_x - badge_w).max(1.0);
            let email = m.from.email.trim();
            let font = theme::regular(crate::sizes::CAPTION);
            let name_w = p.layout_no_wrap(who.to_string(), who_font.clone(), t.text).size().x;
            let cap = (room - name_w.min(room * 0.45) - 6.0).clamp(1.0, room * 0.7);
            let full = format!("<{email}>");
            let fits = p.layout_no_wrap(full.clone(), font.clone(), t.dim).size().x <= cap;
            let address = match email.rsplit_once('@') {
                Some((_, domain)) if !fits => format!("<…@{domain}>"),
                _ => full,
            };
            let ag = widgets::one_line(ui, &address, font, t.dim, cap);
            let aw = ag.size().x;
            let who_g = widgets::one_line(ui, &who, who_font, t.text, (room - aw - 6.0).max(1.0));
            let nw = who_g.size().x;
            p.galley(egui::pos2(mr.start(who_x, nw), line1), who_g, t.text);
            p.galley(egui::pos2(mr.start(who_x + nw + 6.0, aw), line1 + 1.5), ag, t.dim);
            self.count_badge(p, badge, who_x + nw + 6.0 + aw + 6.0);
        } else {
            let who_g = widgets::one_line(ui, &who, who_font, t.text, (who_right - who_x - badge_w).max(1.0));
            let nw = who_g.size().x;
            let at = self.place(who_rtl, who_x, who_right - badge_w, nw);
            p.galley(egui::pos2(at, line1), who_g, t.text);
            // After the name, the way it reads.
            let after = if who_rtl && !mr.on() { who_right - badge_w + 6.0 } else { who_x + nw + 6.0 };
            self.count_badge(p, badge, after);
        }
    }

    /// The subject line's markers at its end (`right`), unless the row's buttons are there
    /// (pointed at, in a list of one line a message): pinned, flagged, attachments, S/MIME, importance, answered, then a dot per
    /// category. How wide they are. In the single-line list the flag, the clip, the importance
    /// and the categories have columns of their own ([`MessageRow::columns`]).
    fn markers(&self, p: &egui::Painter, right: f32) -> f32 {
        let (t, m, mr) = (self.t, self.m, self.mr);
        let line2 = self.line2();
        let own = !self.single;
        let shown = !self.hovered || self.buttons_up();
        let mut icons_w = 0.0;
        let marker = |ic: Icon, color: Color32, w: &mut f32| {
            *w += 18.0;
            let ir = mr.rect(Rect::from_min_size(egui::pos2(right - *w + 3.0, line2 + 1.0), vec2(14.0, 14.0)));
            icons::paint(p, ir, ic, color);
        };
        if shown {
            if m.flags.pinned() {
                marker(Icon::Pin, t.accent, &mut icons_w);
            }
            if let Some((icon, color)) = self.flag_mark().filter(|_| own) {
                marker(icon, color, &mut icons_w);
            }
            if m.has_attachments && own {
                marker(Icon::Attach, t.dim, &mut icons_w);
            }
            // A meeting's mail (an invitation, a cancellation, an answer): the calendar, beside
            // the paperclip, as Outlook marks it (issue #424); what kind is said to a reader.
            if !m.meeting.is_none() && own {
                marker(Icon::Calendar, t.dim, &mut icons_w);
            }
            // S/MIME, as the header says (checked once it's opened).
            match m.smime {
                mailcraft_engine::model::Smime::Encrypted => marker(Icon::Lock, t.dim, &mut icons_w),
                mailcraft_engine::model::Smime::Signed => marker(Icon::Seal, t.dim, &mut icons_w),
                mailcraft_engine::model::Smime::None => {}
            }
            if m.importance != 0 && own {
                icons_w += 12.0;
                self.importance_mark(p, right - icons_w + 6.0);
            }
            if m.flags.answered {
                marker(Icon::Reply, t.faint, &mut icons_w);
            } else if m.flags.forwarded {
                marker(Icon::Forward, t.faint, &mut icons_w);
            }
        }
        // Categories, before the markers: by name when asked, in at most four tenths of the line;
        // else a coloured dot each.
        if shown && own && self.s.prefs.category_names {
            let end = right - icons_w;
            let w = self.category_labels(p, (end - (end - self.x) * 0.4, end), line2, true);
            if w > 0.0 {
                icons_w += w + 4.0;
            }
        } else if shown && own {
            for c in self.s.categories_of(m).into_iter().rev().take(4) {
                icons_w += 13.0;
                p.circle_filled(mr.pos(egui::pos2(right - icons_w + 7.0, line2 + 8.0)), 5.0, theme::category_color(c.color, t.dark));
            }
        }
        icons_w
    }

    /// The flag's mark: flagged, or its follow-up done.
    fn flag_mark(&self) -> Option<(Icon, Color32)> {
        let f = &self.m.flags;
        if f.flagged {
            Some((Icon::Flag, self.t.flag))
        } else if f.follow_up_complete() {
            Some((Icon::Done, self.t.dim))
        } else {
            None
        }
    }

    /// Importance the sender set, centred on `x`: a red ! for high, a ↓ for low.
    fn importance_mark(&self, p: &egui::Painter, x: f32) {
        let (mark, color) = if self.m.importance > 0 { ("!", self.t.danger) } else { ("↓", self.t.accent) };
        p.text(self.mr.pos(egui::pos2(x, self.line2() + 8.0)), egui::Align2::CENTER_CENTER, mark, theme::semibold(crate::sizes::BODY), color);
    }

    /// The subject, before the markers (`icons_w` wide, ending at `end`), and under it the
    /// preview.
    fn subject(&self, ui: &mut Ui, p: &egui::Painter, end: f32, icons_w: f32) {
        let (t, m, x, right) = (self.t, self.m, self.x, self.right);
        let (line2, subject_x) = (self.line2(), self.subject_x());
        let unread = self.unread;
        let end_w = icons_w.max(if self.hovered && !self.buttons_up() { self.buttons_w() } else { 0.0 });
        let subj_right = end - end_w - 4.0;
        // The single-line list with its subject hidden: the sender has its room (issue #345).
        if self.single && self.span(ListColumn::Subject).is_none() {
            if let Some((from, _)) = self.span(ListColumn::From) {
                self.who(ui, p, from, subj_right);
            }
            return;
        }
        let subject = if m.subject.is_empty() { tl!("(no subject)").to_string() } else { m.subject.clone() };
        let subj_color = t.text;
        let subj_rtl = crate::bidi::reads_rtl(&subject);
        let subj_font = if unread { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) };
        let marks = crate::reading::subject_marks(self.s, &subject);
        let subj_g = marked_line(ui, &subject, &marks, subj_font, subj_color, subj_right - subject_x);
        p.galley(egui::pos2(self.place(subj_rtl, subject_x, subj_right, subj_g.size().x), line2), subj_g, subj_color);
        if self.s.prefs.show_preview && !self.s.prefs.compact && !self.single && !m.preview.is_empty() {
            let pv_rtl = crate::bidi::reads_rtl(&m.preview);
            let marks = crate::reading::text_marks(self.s, &m.preview);
            let pv = marked_line(ui, &m.preview, &marks, theme::regular(crate::sizes::CAPTION), t.dim, right - x);
            p.galley(egui::pos2(self.place(pv_rtl, x, right, pv.size().x), line2 + LINE_PITCH), pv, t.dim);
        }
    }

    /// The buttons chosen for a row (File › Options; issue #274), as many as it has room for.
    fn buttons(&self) -> impl Iterator<Item = RowAction> + '_ {
        // (On a row selected with others, a button is for them all: none is for a mix with a feed's item.)
        let archives = crate::feeds::for_message(self.s, "mail.archive", &self.m.key)
            && (!self.s.selection.contains(&self.m.key) || crate::feeds::for_the_selection(self.s, "mail.archive"));
        self.s.prefs.row_actions.iter().copied().take(mailcraft_engine::ROW_ACTIONS_MAX).filter(move |a| archives || *a != RowAction::Archive)
    }

    /// How wide the buttons are, from the line's end.
    fn buttons_w(&self) -> f32 {
        self.buttons().map(|_| BUTTON + 2.0).sum::<f32>() - 2.0
    }

    /// The buttons chosen (Delete, Flag and Mark read at first), at the end (`end`) of the
    /// sender's line while the row is pointed at (issue #431), of the one line in a list of one
    /// line a message. Whether one was clicked.
    fn hover_actions(&self, ui: &mut Ui, end: f32, acts: &mut Vec<Action>) -> bool {
        let (t, m, mr, id) = (self.t, self.m, self.mr, self.id);
        // Centred on the line's words (14 points high); on the first line, clear of the subject's.
        let top = if self.buttons_up() { self.line1 - 1.0 } else { self.line2() } + 8.0 - BUTTON / 2.0;
        let mut clicked_action = false;
        let mut bx = if self.buttons_up() { self.right } else { end } - BUTTON;
        let pinned = m.flags.pinned();
        for action in self.buttons() {
            let (ic, tip, cmd, params) = match action {
                RowAction::Delete => (Icon::Delete, tl!("Delete"), "mail.delete", json!({})),
                RowAction::Archive => (Icon::Archive, tl!("Archive"), "mail.archive", json!({})),
                RowAction::Flag => (Icon::Flag, tl!(if m.flags.flagged { "Unflag" } else { "Flag" }), "mail.flag", json!({})),
                RowAction::Read => (
                    if m.flags.seen { Icon::Unread } else { Icon::Read },
                    tl!(if m.flags.seen { "Mark unread" } else { "Mark read" }),
                    "mail.toggleRead",
                    json!({}),
                ),
                RowAction::Pin => (Icon::Pin, tl!(if pinned { "Unpin" } else { "Pin" }), "mail.pin", json!({"on": !pinned})),
            };
            let br = mr.rect(Rect::from_min_size(egui::pos2(bx, top), vec2(BUTTON, BUTTON)));
            let bresp = ui.interact(br, id.with(cmd), Sense::click()).on_hover_text(tip);
            crate::widgets::named(ui, &bresp, tip, true, None);
            if bresp.hovered() {
                ui.painter().rect_filled(br, 4.0, t.border);
            }
            let lit = match action {
                RowAction::Flag => m.flags.flagged.then_some(t.flag),
                RowAction::Pin => pinned.then_some(t.accent),
                _ => None,
            };
            icons::paint(ui.painter(), icons::centered(br, 16.0), ic, lit.unwrap_or(t.dim));
            if bresp.clicked() {
                clicked_action = true;
                // A row selected: what's selected, as the ribbon's. Another: that message alone,
                // the selection kept (issue #216: it was selected first, and the user's was lost).
                if self.selected {
                    acts.push(Action::Run(cmd, params));
                } else {
                    acts.push(Action::Run("list.rowAction", json!({"key": m.key.to_id(), "action": action.code()})));
                }
            }
            bx -= BUTTON + 2.0;
        }
        clicked_action
    }

    /// A click opens or selects (Ctrl, Shift), a double click opens in a window (or carries on
    /// writing a draft), a drag carries the selection to a folder.
    fn clicks(&self, ui: &Ui, resp: &egui::Response, clicked_action: bool, acts: &mut Vec<Action>) {
        let (s, m, selected) = (self.s, self.m, self.selected);
        if resp.clicked() && !clicked_action {
            let mods = ui.input(|i| i.modifiers);
            // Shift: from the anchor to here (with Ctrl, added to what's selected); Ctrl: this one in
            // or out (issue #26).
            if mods.shift {
                acts.push(Action::Run("list.selectRange", json!({"key": m.key.to_id(), "add": mods.command || mods.ctrl})));
            } else if mods.command || mods.ctrl {
                acts.push(Action::Run("list.select", json!({"key": m.key.to_id(), "add": true})));
            } else {
                acts.push(Action::Open(m.key.clone()));
            }
        }
        if resp.double_clicked() {
            // Drafts carry on being written; other mail opens in a window of its own.
            if s.view_role() == Some(FolderRole::Drafts) || m.flags.draft {
                acts.push(Action::Run("draft.edit", json!({"key": m.key.to_id()})));
            } else {
                acts.push(Action::Run("message.popOut", json!({"key": m.key.to_id()})));
            }
        }
        if resp.drag_started() {
            if !selected {
                acts.push(Action::Run("list.select", json!({"key": m.key.to_id()})));
            }
            resp.dnd_set_drag_payload(DragKeys);
        }
        if resp.dragged() {
            let n = if selected { s.selection.len() } else { 1 };
            let attaching = if n == 1 { tl!("Attach 1 message").to_string() } else { tf!("Attach {n} messages", n = n) };
            crate::reading::dragged::note_label(ui.ctx(), attaching.clone());
            // Out of the main window, the window under the pointer says it (issue #438).
            if !crate::reading::dragged::label_in_main(ui.ctx()) {
                return;
            }
            egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), self.id.with("drag"), egui::PopupAnchor::Pointer).show(|ui| {
                // With Ctrl held, dropped on a folder they're copied there. Over a message being
                // written they're attached to it (issue #270).
                let copy = ui.input(|i| i.modifiers.command);
                let attach = crate::reading::dragged::over_message(ui.ctx());
                ui.label(match (copy, n) {
                    _ if attach => attaching,
                    (false, 1) => tl!("Move 1 message").to_string(),
                    (false, n) => tf!("Move {n} messages", n = n),
                    (true, 1) => tl!("Copy 1 message").to_string(),
                    (true, n) => tf!("Copy {n} messages", n = n),
                });
            });
        }
    }

    /// The row's right-click menu.
    fn menu(&self, resp: &egui::Response, acts: &mut Vec<Action>) {
        let (s, t, m, selected) = (self.s, self.t, self.m, self.selected);
        let (key, flags) = (&m.key, &m.flags);
        crate::menus::right_click(resp, |ui| {
            if !s.selection.contains(key) {
                acts.push(Action::Run("list.select", json!({"key": key.to_id()})));
            }
            let item = |ui: &mut Ui, acts: &mut Vec<Action>, label: &str, act: Action| {
                if ui.button(label).clicked() {
                    acts.push(act);
                    ui.close();
                }
            };
            // One of several selected: answering and printing are for one message (they failed, or
            // asked where to save a PDF and then said nothing is open).
            let several = selected && s.selection.len() > 1;
            // What's done most, as a row of icons first (issue #439): the menu is shorter by them.
            let most = [
                (Icon::Reply, tl!("Reply"), !several, "mail.reply"),
                (Icon::ReplyAll, tl!("Reply all"), !several, "mail.replyAll"),
                (Icon::Forward, tl!("Forward"), !several, "mail.forward"),
                (Icon::Archive, tl!("Archive"), true, "mail.archive"),
                (Icon::Delete, tl!("Delete"), true, "mail.delete"),
            ];
            // (An item of a news feed is from nobody: what answers a sender or judges them is for mail.)
            let feed = s.is_feed_item(key) || (selected && crate::feeds::any_selected(s));
            let most: Vec<_> = most
                .into_iter()
                .filter(|(.., id)| !feed || crate::feeds::for_message(s, id, key) && (!selected || crate::feeds::for_the_selection(s, id)))
                .collect();
            let row: Vec<(Icon, &str, bool)> = most.iter().map(|(icon, label, on, _)| (*icon, *label, *on)).collect();
            if let Some(i) = crate::menus::icon_row(ui, t, &row)
                && let Some((.., id)) = most.get(i)
            {
                acts.push(Action::Run(id, json!({})));
                ui.close();
            }
            ui.separator();
            item(ui, acts, tl!("Open in new window"), Action::Run("message.popOut", json!({"key": key.to_id()})));
            if ui.add_enabled(!several, egui::Button::new(tl!("Quick print"))).clicked() {
                acts.push(Action::QuickPrint);
                ui.close();
            }
            ui.separator();
            item(
                ui,
                acts,
                tl!(if flags.seen { "Mark as unread" } else { "Mark as read" }),
                Action::Run(if flags.seen { "mail.markUnread" } else { "mail.markRead" }, json!({})),
            );
            crate::menus::submenu(ui, tl!("Follow up"), |ui| crate::organize::follow_up_menu(ui, s, t, acts));
            ui.separator();
            item(ui, acts, tl!("Move to…"), Action::Dialog(Dialog::move_to()));
            item(ui, acts, tl!("Copy to…"), Action::Dialog(Dialog::copy_to()));
            if !feed {
                item(ui, acts, tl!("Report junk"), Action::Run("mail.junk", json!({})));
                crate::menus::submenu(ui, tl!("Junk"), |ui| crate::junk_menu(ui, s, acts));
                item(ui, acts, tl!("Ignore"), Action::Run("mail.ignore", json!({})));
            }
            ui.separator();
            // Find related, as Outlook's: the conversation, or everything from the sender.
            crate::menus::submenu(ui, tl!("Find related"), |ui| {
                let topic = mailcraft_engine::model::thread::base_subject(&m.subject);
                let searches = [
                    ("Messages in this conversation", format!("subject:\"{}\"", topic.replace('"', ""))),
                    ("Messages from sender", format!("from:{}", m.from.email)),
                ];
                for (label, query) in searches {
                    if ui.button(tl!(label)).clicked() {
                        acts.push(Action::Search(query));
                        ui.close();
                    }
                }
                // Everything with the sender, of every kind (issue #178).
                if !feed && ui.button(tl!("Everything with sender…")).clicked() {
                    acts.push(Action::Person(m.from.email.clone()));
                    ui.close();
                }
            });
            crate::organize::context_items(ui, s, t, acts, flags.pinned());
            ui.separator();
            item(ui, acts, tl!("View message source"), Action::Run("message.source", json!({"key": key.to_id()})));
        });
    }
}

/// A line of a row ([`widgets::one_line`]), what the search on found in it marked (issue #173).
fn marked_line(
    ui: &Ui,
    text: &str,
    marks: &[std::ops::Range<usize>],
    font: egui::FontId,
    color: egui::Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    if marks.is_empty() {
        return widgets::one_line(ui, text, font, color, width);
    }
    let mut job = crate::reading::marked_job(text, marks, font, color);
    job.wrap = egui::text::TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// The most letters a row's folder or account takes (issue #106).
const PLACE_MOST: usize = 24;

/// `name` in at most `most` letters: past them, its start and its end with "…" between, the
/// end the longer (an address's domain, a file's name and kind).
fn cut_middle(name: &str, most: usize) -> String {
    let n = name.chars().count();
    if n <= most {
        return name.to_string();
    }
    let keep = most.saturating_sub(1);
    let head = keep / 3;
    let tail = keep - head;
    let start: String = name.chars().take(head).collect();
    let end: String = name.chars().skip(n - tail).collect();
    format!("{start}…{end}")
}

/// An account as a row of All Inboxes names it: the name given to it (issue #450), else its
/// address up to the @, as Favorites names it, unless another account's starts the same, when
/// it's the whole address.
fn account_short(s: &Session, id: &str) -> Option<String> {
    let a = s.account(id)?;
    if let Some(feeds) = crate::feeds::heading(a) {
        return Some(feeds);
    }
    if !a.config.account_name.trim().is_empty() {
        return Some(a.shown_name().to_string());
    }
    let email = a.mailbox_name();
    let local = |e: &str| e.split('@').next().unwrap_or_default().to_lowercase();
    let mine = local(email);
    let shared = s.accounts.iter().any(|a| a.config.id != id && !a.config.is_calendar_only() && local(a.mailbox_name()) == mine);
    Some(if shared || mine.is_empty() { email.to_string() } else { email.split('@').next().unwrap_or_default().to_string() })
}
