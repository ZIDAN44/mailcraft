//! A sync of an account's calendars and address books with its server: what changed here is
//! sent, then what the server has is read.

use super::*;

mod answers;
mod pushing;
mod reading;

fn defer_untrusted<T>(
    result: Result<Option<T>>,
    certificate_refused: &mut Vec<mailcraft_model::UntrustedCertificate>,
    notify: &mut dyn FnMut(&mailcraft_model::UntrustedCertificate),
) -> Result<Option<T>> {
    match result {
        Err(NetError::Untrusted(certificate)) => {
            notify(&certificate);
            certificate_refused.push(*certificate);
            Ok(None)
        }
        other => other,
    }
}

/// The longest uid used as a file name as it is.
pub(super) const NAME_KEEP: usize = 100;

/// An event's type, as it's stored.
const CALENDAR_DATA: &str = "text/calendar; charset=utf-8";
/// A contact's.
const CARD_DATA: &str = "text/vcard; charset=utf-8";

/// A file name for a new item (one already on the server keeps the address it has). A short
/// uid of plain characters is the name; any other keeps its readable start and adds `~` and a
/// hash of the whole uid, so two uids alike in what's kept still get names of their own (a plain
/// name never has a `~`). `@` is plain (an address's path may have it, RFC 3986): MailCraft's own
/// uids have one, and Zimbra takes an event only by its uid's name (#401).
pub(super) fn resource_name(uid: &str, ext: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@');
    if !uid.is_empty() && uid.len() <= NAME_KEEP && uid.chars().all(plain) {
        return format!("{uid}.{ext}");
    }
    let safe: String = uid.chars().map(|c| if plain(c) { c } else { '-' }).take(NAME_KEEP).collect();
    format!("{safe}~{:016x}.{ext}", mailcraft_store::fnv64(uid))
}

/// What a sync works with: the server, the account, and what the engine last saved.
struct Run<'a> {
    dav: &'a Dav,
    at: Where<'a>,
    /// The account's own calendar, when it's a Google account's ([`google::own`]).
    google: Option<&'a str>,
    pim: &'a Pim,
    now: i64,
    local: mailcraft_model::zone::Zone,
    /// Whether the calendar server schedules meetings itself.
    schedules: bool,
    /// The servers the homes are on: the only ones written to. An item from another one (the
    /// calendar server changed, its old items not yet moved out of the way) isn't sent there
    /// with this server's password.
    origins: Vec<String>,
}

impl Run<'_> {
    fn ours(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|u| self.origins.contains(&u.origin()))
    }
}

/// A home the engine kept (`home`), if it's where one would be taken now: on a host of the
/// account's own, or on the site of the address the user gave (`given`; a home found on a host of
/// the account's, where that address sent MailCraft on, is kept too: found in review, it was
/// looked for again at every sync). One kept
/// before that was so (GHSA-fqq8-f723-24r4: a host that never asked for the password could name
/// it) is dropped, and `true` says it's looked for again now: it would have the password sent
/// to it at every sync.
pub(crate) fn stored(home: Option<&str>, at: &Where, given: Option<&str>, found_at: Option<&str>) -> (Option<String>, bool) {
    let Some(home) = home.filter(|h| !h.is_empty()) else { return (None, false) };
    let host = Url::parse(home).map(|u| u.host).unwrap_or_default();
    let given = given.filter(|g| !g.trim().is_empty()).and_then(given_url);
    // None given: found from the other kind's (iCloud's), it's on that one's site.
    let given = given.or_else(|| others_server(Kind::Contacts, at)).or_else(|| others_server(Kind::Calendars, at));
    let given = given.and_then(|g| Url::parse(&g).ok());
    let own = guard::Guard::new(at.email, at.imap_host).own(&host);
    // On the site of the given address's host, or of the host it was found at from there (where
    // a redirect sent MailCraft on, which took it on that host's site: found in the ninth review,
    // `a.x.example` sending on to `b.x.example`, the home at `c.b.x.example` was found there,
    // then dropped at every sync, the rooms, free/busy and work time with it).
    // Only while that host is itself on the given address's site (found in the tenth review: one
    // only of the account's own, `caldav.ovh.net`, kept homes on its neighbours, anyone's
    // `vps123456.ovh.net`, and kept them after the account's address changed); one only of the
    // account's own covers its own hosts, as `own` says.
    let found_at = found_at.filter(|f| !f.is_empty() && given.as_ref().is_some_and(|g| http::same_site(f, &g.host)));
    let taken = own || given.is_some_and(|g| http::same_site(&host, &g.host)) || found_at.is_some_and(|f| http::same_site(&host, f));
    if taken {
        return (Some(home.to_string()), false);
    }
    log::info!("calendars and contacts: the home kept is on {host}, not a server of the account's: looked for again");
    (None, true)
}

/// Where to look for `kind` when no address was given for it and nothing was found: its server
/// at the service whose address was given for the other kind (iCloud's, issue #535).
fn others_server(kind: Kind, at: &Where) -> Option<String> {
    let other = if kind == Kind::Calendars { at.carddav } else { at.caldav };
    guard::other_kinds_server(kind, &given_url(other?)?)
}

/// Sync an account's calendars and address books with its server. `pim` is what the engine
/// last saved; nothing is written here: the result is for the engine to merge.
pub fn sync(dav: &Dav, at: &Where, pim: &Pim, now: i64, local: mailcraft_model::zone::Zone) -> Result<DavSync> {
    sync_with_certificate_refused(dav, at, pim, now, local, |_| {})
}

pub(crate) fn sync_with_certificate_refused(
    dav: &Dav,
    at: &Where,
    pim: &Pim,
    now: i64,
    local: mailcraft_model::zone::Zone,
    mut notify: impl FnMut(&mailcraft_model::UntrustedCertificate),
) -> Result<DavSync> {
    let mut out = DavSync::default();
    // Where the collections live (looked up once; again a day after finding none, or after
    // signing in again). An address the user gave is followed instead of looking, and what's
    // wrong with it is said.
    let retry = pim.dav_checked.is_none_or(|t| now.saturating_sub(t) > 86_400);
    // A given address that holds nothing is said once and remembered as none, as one that wasn't
    // found is (looked at again a day on, or when it's changed); a refused sign-in stops the sync.
    // Google refusing the access token a permission it lacks (an account signed in before
    // MailCraft asked for calendars) is said the same way: the rest syncs, and signing in again
    // looks again.
    let google = google::own(dav, at);
    let find = |kind: Kind,
                given: Option<&str>,
                nothing: &mut Vec<String>,
                errors: &mut Vec<String>,
                certificate_refused: &mut Vec<mailcraft_model::UntrustedCertificate>,
                notify: &mut dyn FnMut(&mailcraft_model::UntrustedCertificate)|
     -> Result<Option<(String, Option<String>)>> {
        let given = given.filter(|g| !g.trim().is_empty());
        let found = match given {
            // Google's: the home of all the account's calendars, else its own one alone (#546).
            Some(g) if kind == Kind::Calendars && google.is_some() => match dav.google_home(g) {
                Ok(None) => dav.home_given_at(kind, g).map(Some),
                r => r.map(|h| h.map(|h| (h, None))),
            },
            Some(g) => dav.home_given_at(kind, g).map(Some),
            None => {
                let discovered = dav.discover(kind, at.email, at.imap_host);
                let discovered = if dav.has_token() { discovered } else { defer_untrusted(discovered, certificate_refused, notify) };
                match (discovered, others_server(kind, at)) {
                    (Ok(None), Some(other)) => match dav.home_given_at(kind, &other) {
                        Ok((home, found_at)) => Ok(Some((home, found_at))),
                        Err(NetError::Untrusted(certificate)) => {
                            if !dav.has_token() {
                                notify(&certificate);
                                certificate_refused.push(*certificate);
                            }
                            log::info!("calendar discovery at {other} was skipped because its certificate isn't trusted");
                            Ok(None)
                        }
                        Err(e) => {
                            log::info!("nothing at {other}: {e}");
                            Ok(None)
                        }
                    },
                    (found, _) => found.map(|h| h.map(|h| (h, None))),
                }
            }
        };
        let found = match found {
            Err(NetError::No(e)) if given.is_some() => {
                nothing.push(e);
                Ok(None)
            }
            Err(e @ NetError::Untrusted(_)) if given.is_some() && !dav.has_token() => Err(e),
            Err(NetError::Untrusted(_)) => Ok(None),
            Err(e) => match dav.permission_refused(&e) {
                Some(why) => {
                    errors.push(why);
                    Ok(None)
                }
                None => Err(e),
            },
            r => r,
        };
        if given.is_some() && !dav.has_token() { defer_untrusted(found, certificate_refused, notify) } else { found }
    };
    let (mut looked, mut nothing) = (false, Vec::new());
    let (caldav_home, dropped_cal) = stored(pim.caldav_home.as_deref(), at, at.caldav, pim.caldav_found_at.as_deref());
    (out.caldav_home, out.caldav_found_at) = match caldav_home {
        // Google's own calendar alone, as every version before found it: the others looked for
        // again a day on, it staying meanwhile whatever comes of that (#546).
        Some(h) if retry && google.is_some_and(|g| google::is_own(&h, g)) => {
            looked = true;
            let all = dav.google_home(&h).unwrap_or_else(|e| {
                log::info!("Google's other calendars weren't looked for: {e}");
                None
            });
            (all.or(Some(h)), None)
        }
        Some(h) => (Some(h), pim.caldav_found_at.clone()),
        _ if retry || dropped_cal => {
            looked = true;
            find(Kind::Calendars, at.caldav, &mut nothing, &mut out.errors, &mut out.certificate_refused, &mut notify)?
                .map_or((None, None), |(h, f)| (Some(h), f))
        }
        _ => (None, None),
    };
    let (carddav_home, dropped_card) = stored(pim.carddav_home.as_deref(), at, at.carddav, pim.carddav_found_at.as_deref());
    (out.carddav_home, out.carddav_found_at) = match carddav_home {
        Some(h) => (Some(h), pim.carddav_found_at.clone()),
        _ if retry || dropped_card => {
            looked = true;
            find(Kind::Contacts, at.carddav, &mut nothing, &mut out.errors, &mut out.certificate_refused, &mut notify)?
                .map_or((None, None), |(h, f)| (Some(h), f))
        }
        _ => (None, None),
    };
    // One address given for both, as a calendars and contacts account's is (issue #558): a server
    // of contacts alone, or of calendars alone, is nothing amiss.
    let one_of_both = at.caldav.is_some() && at.caldav == at.carddav && out.caldav_home.is_some() != out.carddav_home.is_some();
    if !one_of_both {
        out.errors.append(&mut nothing);
    }
    // A home kept that isn't the account's any more and none found instead: said, rather than
    // syncing nothing without a word (found in review: a mail service's calendars on a server
    // under another name of its were dropped so).
    for (dropped, kept, found, what) in [
        (dropped_cal, pim.caldav_home.as_deref(), out.caldav_home.is_some(), "Calendars"),
        (dropped_card, pim.carddav_home.as_deref(), out.carddav_home.is_some(), "Contacts"),
    ] {
        if dropped && !found {
            let host = kept.and_then(|h| Url::parse(h).ok()).map(|u| u.host).unwrap_or_default();
            out.errors.push(format!(
                "{what}: their server, {host}, isn't one of the account's, so MailCraft won't send it the password. To use it, type its address in the account's calendar and contacts settings"
            ));
        }
    }
    out.checked = now;
    // The day is counted from the last look, not from this sync.
    out.homes_kept = !looked;
    // Whether the calendar server schedules meetings itself (asked at every sync: it's one short
    // request, and a server's settings change). Not known, what was known stays. Google refusing
    // the token the calendars (a later sign-in that granted the contacts alone): said, and they're
    // looked for again as when none were found, the contacts syncing meanwhile; nothing of the
    // calendars is sent or read, as their server isn't the sync's any more.
    if let Some(home) = &out.caldav_home {
        // Google's is asked at the account's own calendar, as before its home was known.
        out.auto_schedule = match dav.schedules(google.unwrap_or(home)) {
            Ok(b) => Some(b),
            Err(e) if unasked(dav, at, pim, Kind::Calendars, &e) => {
                out.caldav_home = None;
                None
            }
            Err(e) => match dav.permission_refused(&e) {
                Some(why) => {
                    out.errors.push(why);
                    out.caldav_home = None;
                    None
                }
                None if matches!(e, NetError::Auth(_)) => return Err(e),
                None => None,
            },
        };
    }
    // Calendars are sent to only with their server known: not after a refusal, though their
    // server may be the contacts' too, nor at the syncs after it, until they're found again.
    let calendars = out.caldav_home.is_some();
    let schedules = out.auto_schedule.unwrap_or(pim.auto_schedule);
    let origins: Vec<String> =
        [&out.caldav_home, &out.carddav_home].into_iter().flatten().filter_map(|h| Url::parse(h).ok()).map(|u| u.origin()).collect();
    let run = Run { dav, at: *at, google, pim, now, local, schedules, origins };

    // Items whose change the server refused for good: read again below, whatever their etag.
    let mut refetch: Vec<String> = Vec::new();
    run.push_deletions(&mut out, &mut refetch)?;
    if calendars {
        run.push_events(&mut out, &mut refetch)?;
    }
    if let Err(e) = run.push_cards(&mut out, &mut refetch) {
        contacts_refused(dav, e, &mut out)?;
    }
    if calendars {
        run.push_tasks(&mut out, &mut refetch)?;
        run.make_task_lists(&mut out)?;
    }
    match run.read_calendars(&refetch, &mut out) {
        Err(e) if unasked(dav, at, pim, Kind::Calendars, &e) => out.caldav_home = None,
        r => r?,
    }
    let asked = match (google, &out.calendars) {
        (Some(own), Some(all)) => {
            out.own_calendar = google::own_of(own, all).map(str::to_string);
            out.own_calendar.clone().map(Some)
        }
        _ => server_default(dav, pim, &out, schedules),
    };
    out.default_calendar_failed = asked.as_ref().is_some_and(Option::is_none);
    out.default_calendar = asked.flatten();
    match run.read_books(&refetch, &mut out) {
        Err(e) if unasked(dav, at, pim, Kind::Contacts, &e) => out.carddav_home = None,
        Err(e) => contacts_refused(dav, e, &mut out)?,
        Ok(()) => {}
    }
    Ok(out)
}

/// Whether `e` is a refused sign-in of a server the user never asked for: found by itself from the
/// mail account's domain, and refusing the mail's password (issue #485: an account's calendar
/// server was another account's alone, and the error came at every sync). It's taken as none
/// found, looked for again a day on. One whose address or user name was given, whose calendars or
/// contacts were read before (the password changed since), or an account's that has nothing else,
/// is said.
fn unasked(dav: &Dav, at: &Where, pim: &Pim, kind: Kind, e: &NetError) -> bool {
    let (given, read) = match kind {
        Kind::Calendars => (
            at.caldav,
            pim.calendars.iter().any(|c| mailcraft_model::pim::is_server_calendar(&c.id)) || pim.task_lists.iter().any(|l| !l.id.is_empty()),
        ),
        Kind::Contacts => (at.carddav, pim.books.iter().any(|b| b.id != LOCAL)),
    };
    let theirs = given.is_some_and(|g| !g.trim().is_empty()) || read || at.own_sign_in || !at.mails;
    let quiet = matches!(e, NetError::Auth(_)) && !theirs && !dav.has_token();
    if quiet {
        log::info!("{kind:?}: the server found for the account's domain refused the mail's password: taken as none");
    }
    quiet
}

/// The calendar a server that schedules takes as the user's default (issue #278): asked the first
/// time, again when its calendars aren't the ones they were (one made or removed may be the
/// default now), and a day after it last answered (another program may have set another),
/// `Some("")` when it names none. `None`: not asked; `Some(None)`: asked and not answered.
fn server_default(dav: &Dav, pim: &Pim, out: &DavSync, schedules: bool) -> Option<Option<String>> {
    let (true, Some(home), Some(list)) = (schedules, &out.caldav_home, &out.calendars) else { return None };
    let was: std::collections::BTreeSet<&str> =
        pim.calendars.iter().map(|c| c.id.as_str()).filter(|id| mailcraft_model::pim::is_server_calendar(id)).collect();
    let now: std::collections::BTreeSet<&str> =
        list.iter().map(|c| c.id.as_str()).filter(|id| mailcraft_model::pim::is_server_calendar(id)).collect();
    // An answer "later" than now (the clock set back since) isn't lately: asked again.
    let lately = pim.server_default_at.is_some_and(|at| (0..=86_400).contains(&out.checked.saturating_sub(at)));
    if pim.server_default.is_some() && was == now && lately {
        return None;
    }
    Some(dav.default_calendar(home).ok().map(Option::unwrap_or_default))
}

impl Run<'_> {
    /// The task lists asked for (issue #294), each a collection of its own under the calendars'
    /// home, named for it (another name beside one there already); read with the others below.
    fn make_task_lists(&self, out: &mut DavSync) -> Result<()> {
        let Some(home) = out.caldav_home.clone().filter(|h| !h.is_empty()) else { return Ok(()) };
        for name in self.pim.new_task_lists.iter().take(10) {
            out.made_task_lists.push(name.clone());
            let slug: String = name
                .chars()
                .filter_map(|c| if c.is_ascii_alphanumeric() { Some(c.to_ascii_lowercase()) } else { c.is_whitespace().then_some('-') })
                .take(40)
                .collect();
            let slug = if slug.trim_matches('-').is_empty() { "tasks".to_string() } else { slug.trim_matches('-').to_string() };
            let mut made = Err(0);
            for n in 1..=5 {
                let url =
                    if n == 1 { format!("{}/{slug}/", home.trim_end_matches('/')) } else { format!("{}/{slug}-{n}/", home.trim_end_matches('/')) };
                made = self.dav.make_task_list(&url, name)?;
                // Something there already by that name: the next one.
                if made != Err(405) {
                    break;
                }
            }
            if let Err(s) = made {
                out.errors.push(format!("{name}: the server didn't make this task list (HTTP {s})"));
            }
        }
        Ok(())
    }
}

/// A contacts step's error. Google refusing the token its contacts (a sign-in that granted the
/// calendars alone) is said, and the contacts are looked for again as when none were found (a
/// day on, or once signed in again), the calendars syncing meanwhile. Anything else stops the sync.
fn contacts_refused(dav: &Dav, e: NetError, out: &mut DavSync) -> Result<()> {
    let Some(why) = dav.permission_refused(&e) else { return Err(e) };
    if !out.errors.contains(&why) {
        out.errors.push(why);
    }
    // What was read of them before is dropped: none of it is merged.
    (out.carddav_home, out.books) = (None, None);
    out.cards.clear();
    out.synced_books.clear();
    out.unchanged_books.clear();
    Ok(())
}

/// The server's copy of an item comes in place of the one here: it's read again, whatever its
/// etag.
fn theirs_kept(uid: &str, href: String, out: &mut DavSync, refetch: &mut Vec<String>) {
    out.refused.push(uid.to_string());
    refetch.push(href);
}

/// A calendar or address book read, or `None` when it couldn't be (one the user may not read,
/// an error of the server's): said, unless it was (`said`) the last time it failed, and what's here
/// of it kept as it is, while the others sync.
/// A refused sign-in, or no connection, is the whole sync's.
fn unreadable<T>(read: Result<T>, name: &str, said: bool, errors: &mut Vec<String>) -> Result<Option<T>> {
    match read {
        Ok(t) => Ok(Some(t)),
        Err(e @ (NetError::Auth(_) | NetError::Io(_) | NetError::Tls(_) | NetError::Untrusted { .. })) => Err(e),
        Err(e) => {
            if said {
                log::info!("a calendar or address book still can't be read: {e}");
            } else {
                errors.push(format!("{name} couldn't be read: {e}"));
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untrusted_discovery_is_notified_before_sync_continues() {
        let certificate =
            mailcraft_model::UntrustedCertificate { host: "contacts.example".into(), fingerprint: "ab".repeat(32), dav: true, ..Default::default() };
        let mut refused = Vec::new();
        let mut notified = Vec::new();
        let found: Result<Option<String>> = Err(NetError::Untrusted(Box::new(certificate.clone())));

        assert!(matches!(defer_untrusted(found, &mut refused, &mut |certificate| notified.push(certificate.clone())), Ok(None)));
        assert_eq!(refused, [certificate]);
        assert_eq!(notified, refused, "refusal is reported before later sync work can fail");
    }
}
