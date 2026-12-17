//! Commands: online meetings (issue #25). The user's own rooms (the generic link provider: a
//! BigBlueButton, Jitsi or OpenTalk room's permanent link and access code), the hosts whose links
//! join a meeting, and adding a room's meeting to an event (Outlook's Teams Meeting button).

use mailcraft_model::ical::{CalEvent, HOSTS_MAX, MeetingLabels, MeetingRoom, ROOMS_MAX, host_entry};

use super::*;

impl Session {
    /// The hosts whose links join a meeting beyond the services everyone knows: the user's own
    /// list, and the servers of their rooms.
    pub fn meeting_hosts(&self) -> Vec<String> {
        let mut out = self.prefs.meeting_hosts.clone();
        for h in self.prefs.meeting_rooms.iter().filter_map(MeetingRoom::host_entry) {
            if !out.contains(&h) {
                out.push(h);
            }
        }
        out
    }

    /// The address that joins an event online, counting the user's meeting hosts.
    pub fn join_link(&self, e: &CalEvent) -> Option<String> {
        e.join_link_in(&self.meeting_hosts())
    }

    /// A saved room's link, by its name or link as [`Session::meeting_room`] finds it.
    pub fn meeting_room_link(&self, which: &str) -> Option<String> {
        self.meeting_room(which).map(|r| r.url.clone())
    }

    /// The online meeting `command` (`event.create`, `event.update`) with `params` would leave in
    /// the event, and so in its guests' invitations: its saved room's name (empty: none saved)
    /// and its link. One named, the first room's, or the one "Add an online meeting to all
    /// meetings with guests" adds (found in the seventeenth review: a room an agent made the
    /// default went into every new meeting's invitations, unsaid).
    pub fn meeting_added(&self, command: &str, params: &Value) -> Option<(String, String)> {
        let e = match command {
            "event.create" => {
                let mut e = super::pim::event_from(self, params, CalEvent::default()).ok()?;
                for_all(self, params, &mut e);
                e
            }
            "event.update" if params.get("onlineMeeting").is_some() => {
                let uid = params.get("uid").and_then(Value::as_str)?;
                let current = self.find_event(uid).map(|(_, e)| e.event.clone())?;
                super::pim::event_from(self, params, current).ok()?
            }
            _ => return None,
        };
        let url = e.online_meeting()?;
        let name = self.prefs.meeting_rooms.iter().find(|r| r.url == url).map(|r| r.name.clone()).unwrap_or_default();
        Some((name, url))
    }

    /// A saved room by its name or link (case aside); `""` or `"default"`: the first.
    fn meeting_room(&self, which: &str) -> Option<&MeetingRoom> {
        let w = which.trim();
        if w.is_empty() || w.eq_ignore_ascii_case("default") {
            return self.prefs.meeting_rooms.first();
        }
        self.prefs.meeting_rooms.get(room_index(&self.prefs.meeting_rooms, w)?)
    }
}

/// Which saved room is meant: its link exactly (two rooms' links can differ in case only), else
/// its name or link, case aside.
fn room_index(rooms: &[MeetingRoom], which: &str) -> Option<usize> {
    let w = which.trim();
    rooms.iter().position(|r| r.url == w).or_else(|| rooms.iter().position(|r| r.name.eq_ignore_ascii_case(w) || r.url.eq_ignore_ascii_case(w)))
}

fn listing(s: &Session) -> Value {
    json!({"rooms": s.prefs.meeting_rooms, "hosts": s.prefs.meeting_hosts, "forAll": s.prefs.meeting_for_all})
}

/// A text of a few words from the params, capped.
fn words(v: &Value, k: &str, default: &str) -> String {
    let w: String = p::str(v, k).unwrap_or(default).chars().filter(|c| !c.is_control()).take(60).collect();
    if w.trim().is_empty() { default.to_string() } else { w.trim().to_string() }
}

/// Apply `onlineMeeting` to an event being made or changed: a saved room (by name or link, or
/// `true` for the first), a room given whole (`{"url", "name", "code", "details", "labels"}`), or
/// `false` to take its meeting out.
pub(super) fn apply(s: &Session, v: &Value, e: &mut CalEvent) -> Result<(), CmdError> {
    let Some(m) = v.get("onlineMeeting") else { return Ok(()) };
    // The block's words in the window's language, unless given (issue #235: a saved room's was
    // English).
    let mut labels = s.mail_words.meeting.clone();
    let room = match m {
        Value::Null | Value::Bool(false) => None,
        Value::String(x) if matches!(x.trim(), "" | "none") => None,
        Value::Bool(true) => Some(
            s.meeting_room("").cloned().ok_or_else(|| CmdError::Params("no online meeting rooms yet (File › Options › Online meetings)".into()))?,
        ),
        Value::String(x) => Some(
            s.meeting_room(x)
                .cloned()
                .ok_or_else(|| CmdError::Params(format!("no online meeting room `{}`", x.chars().take(100).collect::<String>())))?,
        ),
        Value::Object(_) => {
            if let Some(l) = m.get("labels") {
                labels = MeetingLabels {
                    heading: words(l, "heading", &labels.heading),
                    join: words(l, "join", &labels.join),
                    code: words(l, "code", &labels.code),
                };
            }
            let get = |k: &str| p::str(m, k).unwrap_or_default();
            Some(
                MeetingRoom::new(get("name"), p::req_str(m, "url")?, get("code"), get("details"))
                    .ok_or_else(|| CmdError::Params("`url` isn't a web link".into()))?,
            )
        }
        _ => return Err(CmdError::Params("`onlineMeeting` is a room's name, true, false, or {\"url\": …}".into())),
    };
    match room {
        Some(r) => e.add_online_meeting(&r, &labels),
        None => {
            e.remove_online_meeting();
        }
    }
    Ok(())
}

/// Outlook's "Add online meeting to all meetings": a new meeting with guests, and no meeting
/// asked for or already in it, gets the first room's.
pub(super) fn for_all(s: &Session, v: &Value, e: &mut CalEvent) {
    if v.get("onlineMeeting").is_none()
        && s.prefs.meeting_for_all
        && !e.attendees.is_empty()
        && s.join_link(e).is_none()
        && let Some(r) = s.prefs.meeting_rooms.first()
    {
        e.add_online_meeting(r, &s.mail_words.meeting);
    }
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("meetings.list", "Online meetings", "File › Options › Online meetings", |s, _| Ok(listing(s))),
        CommandSpec::new("meetings.addRoom", "Add a meeting room", "File › Options › Online meetings", |s, v| {
            let get = |k: &str| p::str(v, k).unwrap_or_default();
            let mut room = MeetingRoom::new(get("name"), p::req_str(v, "url")?, get("code"), get("details"))
                .ok_or_else(|| CmdError::Params("`url` isn't a web link (https://…)".into()))?;
            let named = !get("name").trim().is_empty();
            // The same link, or the same name given: changed in place.
            let rooms = &mut s.prefs.meeting_rooms;
            let same = |r: &MeetingRoom, room: &MeetingRoom| r.url == room.url || (named && r.name.eq_ignore_ascii_case(&room.name));
            // Unnamed, it's named by its server; a second room there by its link.
            if !named && rooms.iter().any(|r| r.url != room.url && r.name.eq_ignore_ascii_case(&room.name)) {
                room.name = room.url.split_once("://").map_or(room.url.as_str(), |(_, r)| r).chars().take(100).collect();
            }
            match rooms.iter().position(|r| same(r, &room)) {
                Some(i) => {
                    if let Some(r) = rooms.get_mut(i) {
                        *r = room;
                    }
                }
                None if rooms.len() >= ROOMS_MAX => return Err(CmdError::Params(format!("at most {ROOMS_MAX} rooms"))),
                None => rooms.push(room),
            }
            Ok(listing(s))
        })
        .params(r#"{"url": string (the room's link), "name"?: string, "code"?: string (its access code), "details"?: string (more lines for invitations: dial-in…)}"#)
        // Its link goes into invitations (found in the seventeenth review: an agent's room went
        // into every new meeting's, never asked about).
        .asks(),
        CommandSpec::new("meetings.removeRoom", "Remove a meeting room", "File › Options › Online meetings", |s, v| {
            let which = p::req_str(v, "room")?;
            let Some(i) = room_index(&s.prefs.meeting_rooms, which) else {
                return Err(CmdError::Params(format!("no room `{}`", which.chars().take(100).collect::<String>())));
            };
            s.prefs.meeting_rooms.remove(i);
            Ok(listing(s))
        }).setting("meeting_rooms")
        .params(r#"{"room": string (its name or link)}"#)
        // What the user set up, gone with no Undo (found in the twenty-third review: unasked).
        .asks(),
        CommandSpec::new("meetings.defaultRoom", "Make a room the default", "File › Options › Online meetings", |s, v| {
            let which = p::req_str(v, "room")?;
            let Some(i) = room_index(&s.prefs.meeting_rooms, which) else {
                return Err(CmdError::Params(format!("no room `{}`", which.chars().take(100).collect::<String>())));
            };
            let r = s.prefs.meeting_rooms.remove(i);
            s.prefs.meeting_rooms.insert(0, r);
            Ok(listing(s))
        }).setting("meeting_rooms")
        .params(r#"{"room": string (its name or link)}"#)
        // The default room's link goes into new meetings' invitations: as `meetings.addRoom`.
        .asks(),
        CommandSpec::new("meetings.addHost", "Add a meeting host", "File › Options › Online meetings", |s, v| {
            let given = p::req_str(v, "host")?;
            let h = host_entry(given).ok_or_else(|| CmdError::Params(format!("`{}` isn't a host name", given.chars().take(100).collect::<String>())))?;
            if !s.prefs.meeting_hosts.contains(&h) {
                if s.prefs.meeting_hosts.len() >= HOSTS_MAX {
                    return Err(CmdError::Params(format!("at most {HOSTS_MAX} hosts")));
                }
                s.prefs.meeting_hosts.push(h);
            }
            Ok(listing(s))
        }).setting("meeting_hosts")
        .params(r#"{"host": string (meet.example.org, or with a path: example.edu/rooms/)}"#)
        // Its links in invitations are then shown as ways to join (found in the twenty-second
        // review: unasked).
        .asks(),
        CommandSpec::new("meetings.removeHost", "Remove a meeting host", "File › Options › Online meetings", |s, v| {
            let given = p::req_str(v, "host")?;
            let h = host_entry(given).unwrap_or_else(|| given.trim().to_string());
            let before = s.prefs.meeting_hosts.len();
            s.prefs.meeting_hosts.retain(|x| *x != h);
            if s.prefs.meeting_hosts.len() == before {
                return Err(CmdError::Params(format!("no host `{}`", given.chars().take(100).collect::<String>())));
            }
            Ok(listing(s))
        }).setting("meeting_hosts")
        .params(r#"{"host": string}"#)
        // What the user set up, gone with no Undo (found in the twenty-third review: unasked).
        .asks(),
        toggle!("meetings.forAll", "Add an online meeting to all meetings with guests", "File › Options › Online meetings", meeting_for_all)
            // Turned on, the default room's link goes into every new meeting's invitations: as
            // `meetings.addRoom`.
            .asks(),
    ]
}
