//! The calendar view: the days it shows and moving it, which calendars show and in what
//! colour, and the occurrences it draws.

use super::*;

/// One occurrence of an event, ready to draw. Times are Unix seconds; all-day events start at
/// local midnight of their first day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgendaItem {
    pub account: String,
    pub calendar: String,
    pub uid: String,
    /// When this occurrence starts as the event's rule has it (names it for edits).
    pub occurrence: i64,
    pub recurring: bool,
    pub summary: String,
    pub location: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub color: CalColor,
    /// The colour of its first category (an index into the category palette), which Outlook
    /// draws an appointment in rather than its calendar's.
    pub category: Option<u8>,
    /// `TENTATIVE`, `CANCELLED`…
    pub status: String,
    /// The user's reply is awaited (`NEEDS-ACTION`).
    pub needs_reply: bool,
    /// Who sees what of it, and how it shows its time (issue #32).
    pub privacy: ical::Privacy,
    pub show_as: ical::ShowAs,
    /// A task due that day ([`Session::task_items`]), not an event: `uid` is the task's.
    pub task: bool,
    /// A time a colleague's calendar shared for its free/busy time alone has taken (issue
    /// #140): its subject only when they share that, and nothing to open.
    pub busy_only: bool,
}

/// What a calendar is drawn in, with its events ([`Session::calendar_color`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalColor {
    /// The account's own colour (its index, as its mail shows it).
    Account(u8),
    /// The calendar palette's, by index: the one the user chose, or one given in turn.
    Palette(u8),
    /// The server's own (red, green, blue: issue #337).
    Rgb([u8; 3]),
}

/// How many colours the calendar palette has to choose from (`calendar.color`).
pub const CALENDAR_COLORS: u8 = 8;

impl Session {
    // ----- the calendar view -----

    /// The local day (days since the epoch) the calendar shows.
    pub fn cal_day(&self) -> i64 {
        self.cal_day.unwrap_or_else(|| mailcraft_model::dates::today(&self.clock))
    }

    /// The local days on screen: a day (the Schedule view's too), the work week (from its first
    /// worked day to its last, issue #185: `cal_day_list` has those alone), the week (from its
    /// first day, Monday unless another is chosen, issue #444) or the weeks of the month.
    pub fn cal_days(&self) -> (i64, i64) {
        let d = self.cal_day();
        let week = |x: i64| self.clock.week_of(x);
        match self.cal_mode {
            CalMode::Day | CalMode::Schedule => (d, d + 1),
            CalMode::WorkWeek => match self.work_week_days()[..] {
                [first, .., last] => (first, last + 1),
                [only] => (only, only + 1),
                [] => (week(d), week(d) + 5),
            },
            CalMode::Week => (week(d), week(d) + 7),
            CalMode::Month => {
                let (y, m, _) = civil_from_days(d);
                let first = week(days_from_civil(y, m, 1));
                (first, first + 42)
            }
        }
    }

    /// The Unix time a local day starts.
    pub fn local_midnight(&self, day: i64) -> i64 {
        self.clock.midnight(day)
    }

    /// Move the calendar: to a date, today, or by `step` days, weeks or months (its mode).
    pub fn cal_goto(&mut self, date: Option<&str>, step: i64) -> CmdResult {
        let mut d = self.cal_day();
        match date.map(str::trim) {
            Some("today") | Some("") => d = mailcraft_model::dates::today(&self.clock),
            Some(s) => {
                d = parse_local(s, &Clock::default())
                    .map(|(t, _)| t.div_euclid(86_400))
                    .ok_or_else(|| CmdError::Params(format!("`{s}` is not a date (YYYY-MM-DD)")))?;
            }
            None => {}
        }
        let step = step.clamp(-1200, 1200);
        // Moved by hand (not the view changed): a time found free is looked for from the days
        // shown again.
        if date.is_some() || step != 0 {
            self.free_slot = None;
        }
        d = match self.cal_mode {
            CalMode::Day | CalMode::Schedule => d + step,
            CalMode::WorkWeek | CalMode::Week => d + 7 * step,
            CalMode::Month => {
                let (y, m, day) = civil_from_days(d);
                let total = i64::from(m) - 1 + step;
                let (yy, mm) = (y + total.div_euclid(12), u32::try_from(total.rem_euclid(12) + 1).unwrap_or(1));
                days_from_civil(yy, mm, day.min(28))
            }
        };
        self.cal_day = Some(d);
        Ok(serde_json::json!({"date": day_string(d), "mode": self.cal_mode}))
    }

    /// The key a calendar is shown or hidden under (`Prefs::hidden_calendars`).
    pub fn calendar_key(account: &str, calendar: &str) -> String {
        format!("{account}/{calendar}")
    }

    /// Whether a calendar is shown (ticked) in the calendar.
    pub fn calendar_shown(&self, account: &str, calendar: &str) -> bool {
        let key = Session::calendar_key(account, calendar);
        !self.prefs.hidden_calendars.contains(&key) && self.calendar_listed(account, calendar)
    }

    /// Whether a calendar is in the side pane's list, ticked or not (issue #496): one left out
    /// of it isn't, nor an unused one ([`Session::unused_calendar`]).
    pub fn calendar_listed(&self, account: &str, calendar: &str) -> bool {
        let is_default = || self.pim.get(account).and_then(|p| p.default_calendar()).is_some_and(|c| c.id == calendar);
        if self.unused_calendar(account) {
            return false;
        }
        !self.prefs.unlisted_calendars.contains(&Session::calendar_key(account, calendar)) || is_default()
    }

    /// The calendars shown, in the order the side pane lists them: (account, id, name, colour).
    pub fn shown_calendars(&self) -> Vec<(String, String, String, CalColor)> {
        self.accounts
            .iter()
            .filter_map(|a| self.pim.get(&a.config.id).map(|p| (a, p)))
            .flat_map(|(a, p)| p.calendars.iter().map(move |c| (a.config.id.clone(), c.id.clone(), c.name.clone(), Session::calendar_color(a, p, c))))
            .filter(|(a, c, _, _)| self.calendar_shown(a, c))
            .collect()
    }

    /// The colour a calendar is drawn in (with its events): the one the user chose for it here,
    /// else the server's own, as its other programs show it (issue #337); else one given in
    /// turn, the account's own calendar in the account's colour, as its mail shows it, so each
    /// account's calendar can be told apart (they used to share one).
    pub fn calendar_color(a: &AccountState, p: &Pim, c: &mailcraft_model::pim::CalendarInfo) -> CalColor {
        match p.chosen_colors.get(&c.id) {
            Some(&i) => CalColor::Palette(i % CALENDAR_COLORS),
            None => Session::own_calendar_color(a, c),
        }
    }

    /// A calendar's own colour, with none chosen for it here (Automatic): the server's, else
    /// the one given it in turn ([`Session::calendar_color`]).
    pub fn own_calendar_color(a: &AccountState, c: &mailcraft_model::pim::CalendarInfo) -> CalColor {
        if let Some(rgb) = c.server_color {
            CalColor::Rgb(rgb)
        } else if c.color == 0 {
            CalColor::Account(a.config.color)
        } else {
            CalColor::Palette(c.color.saturating_sub(1))
        }
    }

    /// Draw a calendar in a colour of the palette (`color`), as Outlook's Color on a calendar's
    /// menu; `None`: its own again (Automatic: the server's, or the one given it). Kept on this
    /// computer, as which calendars are shown is: a calendar can be someone else's, or shared
    /// with others who'd see its colour change on the server.
    pub fn set_calendar_color(&mut self, account: &str, calendar: &str, color: Option<u8>) -> CmdResult {
        if let Some(c) = color.filter(|c| *c >= CALENDAR_COLORS) {
            return Err(CmdError::Params(format!("`color` is 0 to {} (not {c})", CALENDAR_COLORS - 1)));
        }
        let found = self.pim.get(account).map(|p| super::calendar_named(p, calendar)).transpose()?.flatten().map(|c| c.id.clone());
        let id = found.ok_or_else(|| CmdError::Params(format!("no calendar `{calendar}` in `{account}`")))?;
        let p = self.pim_mut(account);
        match color {
            Some(c) => p.chosen_colors.insert(id.clone(), c),
            None => p.chosen_colors.remove(&id),
        };
        self.save_pim(account);
        Ok(serde_json::json!({"account": account, "calendar": id, "color": color}))
    }

    /// The occurrences overlapping `[from, to)`, by start, from every calendar that's shown.
    /// (Each with its calendar's colour: [`Session::calendar_color`].)
    pub fn agenda(&self, from: i64, to: i64) -> Vec<AgendaItem> {
        self.agenda_of(from, to, |account, calendar| self.calendar_shown(account, calendar))
    }

    /// As [`Session::agenda`], for AI agents: from every calendar listed, ticked or not. One
    /// unticked is out of sight in the window, and an agent would take its days to be free.
    pub(crate) fn agenda_ticked_or_not(&self, from: i64, to: i64) -> Vec<AgendaItem> {
        self.agenda_of(from, to, |account, calendar| self.calendar_listed(account, calendar))
    }

    /// The occurrences of the calendars `keep` takes (an account's id, a calendar's), by start.
    fn agenda_of(&self, from: i64, to: i64, keep: impl Fn(&str, &str) -> bool) -> Vec<AgendaItem> {
        let mut out = self.agenda_where(from, to, |account, cal| keep(account, &cal.id));
        self.free_busy_items(from, to, keep, &mut out);
        // Those that tie (a meeting in two accounts) in one order too: the accounts come in none of
        // their own, and an agent reads the calendar a page at a time.
        let place = |i: &AgendaItem| (i.account.clone(), i.calendar.clone(), i.uid.clone(), i.occurrence);
        out.sort_by(|a, b| (b.all_day, a.start, &a.summary).cmp(&(a.all_day, b.start, &b.summary)).then_with(|| place(a).cmp(&place(b))));
        out
    }

    /// The events between `from` and `to` of the calendars `keep` takes (an account's id, the
    /// calendar), unsorted.
    pub(crate) fn agenda_where(&self, from: i64, to: i64, keep: impl Fn(&str, &mailcraft_model::pim::CalendarInfo) -> bool) -> Vec<AgendaItem> {
        // Every address of the accounts' (their others too: an invitation to one needs its
        // answer like any).
        let mine = self.my_addresses();
        let mut out = Vec::new();
        for (account, p) in &self.pim {
            // An agent's: the accounts it sees alone (found in review).
            let Some(acc) = self.account(account).filter(|_| self.reaches(account)) else { continue };
            for cal in p.calendars.iter().filter(|c| keep(account, c)) {
                // Borrowed, not copied: this runs each frame the calendar is drawn, and an
                // imported event can carry files.
                let events: Vec<&CalEvent> = p.events.iter().chain(&p.twins).filter(|e| e.calendar == cal.id).map(|e| &e.event).collect();
                // All-day events are dates, not times: widen the window by a day each way.
                for o in ical::occurrences(&events, from.saturating_sub(86_400), to.saturating_add(86_400)) {
                    let Some(e) = events.get(o.event) else { continue };
                    let (start, end) = if e.all_day { (self.clock.utc(o.start), self.clock.utc(o.end)) } else { (o.start, o.end) };
                    if start >= to || end.max(start.saturating_add(1)) <= from || super::invite::declined_occurrence(e, &mine) {
                        continue;
                    }
                    let needs_reply = e.attendees.iter().any(|a| a.partstat == "NEEDS-ACTION" && super::invite::is_mine(&a.email, &mine));
                    let (privacy, show_as) = ical::showing(e);
                    out.push(AgendaItem {
                        account: account.clone(),
                        calendar: cal.id.clone(),
                        uid: e.uid.clone(),
                        occurrence: e.recurrence_id.unwrap_or(o.start),
                        recurring: e.rrule.is_some() || e.recurrence_id.is_some(),
                        summary: e.summary.clone(),
                        location: e.location.clone(),
                        start,
                        end,
                        all_day: e.all_day,
                        color: Session::calendar_color(acc, p, cal),
                        category: e.categories.first().map(|c| self.category_color_of(c)),
                        status: e.status.clone(),
                        needs_reply,
                        privacy,
                        show_as,
                        task: false,
                        busy_only: false,
                    });
                }
            }
        }
        out
    }

    /// A category's colour by its name: the one made with that name (mail and events share
    /// them), else one picked from the name (a category from the server MailCraft has no colour
    /// for still gets the same one every time).
    pub fn category_color_of(&self, name: &str) -> u8 {
        if let Some(c) = self.prefs.categories.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim())) {
            return c.color;
        }
        super::organize::categories::color_from_name(name)
    }
}

/// The day's events (in order of start), each with its lane and how many lanes its group has: a
/// group is the events that overlap one another, directly or through others, and shares the
/// column among itself alone, as Outlook draws them (issue #155: every event of a day took the
/// width of the most that overlapped anywhere in it, a morning meeting a third of the column for
/// three in the afternoon). An event is taken as long as it's drawn: `least` seconds at least (a
/// short one is drawn taller). The window's day and week views and their print share it.
pub fn side_by_side<'a>(todays: &[&'a AgendaItem], least: i64) -> Vec<(&'a AgendaItem, usize, usize)> {
    let mut out: Vec<(&AgendaItem, usize, usize)> = Vec::with_capacity(todays.len());
    // The group being laid out: where it starts in `out`, each lane's end, and its own end.
    let (mut first, mut lane_end, mut group_end): (usize, Vec<i64>, i64) = (0, Vec::new(), i64::MIN);
    let close = |out: &mut Vec<(&AgendaItem, usize, usize)>, first: usize, lanes: usize| {
        for o in out.iter_mut().skip(first) {
            o.2 = lanes;
        }
    };
    for it in todays {
        if !lane_end.is_empty() && it.start >= group_end {
            close(&mut out, first, lane_end.len());
            first = out.len();
            lane_end.clear();
            group_end = i64::MIN;
        }
        let end = it.end.max(it.start.saturating_add(least));
        let lane = lane_end.iter().position(|e| *e <= it.start).unwrap_or(lane_end.len());
        match lane_end.get_mut(lane) {
            Some(e) => *e = end,
            None => lane_end.push(end),
        }
        group_end = group_end.max(end);
        out.push((*it, lane, 0));
    }
    close(&mut out, first, lane_end.len());
    out
}
