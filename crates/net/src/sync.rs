//! Folder synchronisation (RFC 4549 §4.3, with CONDSTORE from RFC 7162).
//!
//! For each folder, the cache keeps UIDVALIDITY, UIDNEXT, HIGHESTMODSEQ and the summaries.
//! A sync then costs a handful of round trips however large the folder:
//!
//! 1. `SELECT`. A different UIDVALIDITY means every cached UID is meaningless: drop the cache.
//! 2. **New mail**: headers for `UID FETCH <cached UIDNEXT>:*`. On the first sync, only the newest
//!    [`SyncOptions::window`] messages are fetched (found with `UID SEARCH ALL`).
//! 3. **Flag changes**: with CONDSTORE, `UID FETCH … (FLAGS) (CHANGEDSINCE <modseq>)` returns only
//!    what changed, and nothing at all when HIGHESTMODSEQ hasn't moved. Without it, the flags of
//!    the cached range are fetched.
//! 4. **Deletions**: `UID SEARCH UID <cached range>` lists the survivors; the rest are gone.
//! 5. The newest few message sources are downloaded so they can be read (and searched) offline.
//!
//! With QRESYNC (RFC 7162 §3.2) steps 3 and 4 collapse into the `SELECT`: the server lists the
//! UIDs expunged since the cached HIGHESTMODSEQ (`VANISHED (EARLIER)`) and the changed flags, so
//! a large folder no longer needs a UID search over everything cached.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};

use mailcraft_mime as mime;
use mailcraft_model::{Flags, MessageKey, SharedSummary, Summary, SyncProgress, sort_newest_first};
use mailcraft_store::{FolderState, Store};

use crate::exchange::window::{kept_numbers, places};
use crate::imap::{Client, Fetched, uid_set};
use crate::{NetError, Result};

pub use mailcraft_jmap::{Midway, SyncOptions, SyncReport, fill_from_source, keep_source, progress_again, progress_of, to_list};

/// Downloading ahead, one message at a time: whether to go on after one failed. A message the
/// server won't give (gone meanwhile, or failing on its side) is left for when it's opened, and
/// the rest still come down; a refused sign-in, or several failures running (the connection,
/// then), stop it.
pub struct AheadFailures {
    running: u32,
}

impl AheadFailures {
    pub fn new() -> AheadFailures {
        AheadFailures { running: 0 }
    }

    /// One went well.
    pub fn ok(&mut self) {
        self.running = 0;
    }

    /// One failed: `Ok` to go on with the next, or the error to stop with.
    pub fn failed(&mut self, what: &str, e: NetError) -> Result<()> {
        self.running += 1;
        if matches!(e, NetError::Auth(_)) || self.running >= 3 {
            return Err(e);
        }
        log::info!("{what}: left for when it's opened: {e}");
        Ok(())
    }
}

impl Default for AheadFailures {
    fn default() -> AheadFailures {
        AheadFailures::new()
    }
}

const HEADER_ITEMS: &str = "UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER]";

fn summary(account: &str, folder: &str, validity: u32, f: &Fetched) -> Summary {
    let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity, uid: f.uid };
    let flags = Flags::from_imap(f.flags.iter().flatten().map(String::as_str));
    let raw = f.body.as_deref().or(f.header.as_deref()).unwrap_or_default();
    let mut s = mime::summary_from_header(raw, key, flags, f.size, f.internal_date.unwrap_or(0));
    s.modseq = f.modseq;
    s
}

/// Bring one folder's cache up to date.
pub fn sync_folder<S: Read + Write>(c: &mut Client<S>, store: &Store, account: &str, folder: &str, opts: &SyncOptions) -> Result<SyncReport> {
    sync_folder_as(c, store, account, folder, opts, store.removals(account))
}

/// A change to `account`'s cache, unless the account was removed since [`Store::removals`] said
/// `seen` ([`Store::while_kept`]): an error then, which ends the sync.
pub(crate) fn if_kept<T>(store: &Store, account: &str, seen: u64, write: impl FnOnce() -> mailcraft_store::Result<T>) -> Result<T> {
    Ok(store.while_kept(account, seen, write).ok_or_else(|| NetError::Closed("the account was removed".into()))??)
}

/// [`sync_folder`] for a worker that started when its account had been removed `seen` times: a
/// removal since, while the sync talks to the server, has it write nothing of the account again
/// (found in review: the account's folder came back with the Inbox in it).
pub fn sync_folder_as<S: Read + Write>(
    c: &mut Client<S>,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
) -> Result<SyncReport> {
    let listed = list_folder_as(c, store, account, folder, opts, seen)?;
    finish_folder_as(c, store, account, folder, listed, opts, seen, &mut || {})
}

/// A folder's list read from the server and saved: what [`finish_folder_as`] goes on from.
pub struct Listed {
    /// What changed in the list.
    pub report: SyncReport,
    st: FolderState,
    exists: u32,
}

/// [`sync_folder_as`]'s first part: the folder's list brought up to date and saved, which the
/// window can show from here on (issue #357: a new message showed only once the folder's newest
/// messages were downloaded, as many as 40 of up to 2 MB each, and its unread mail counted).
pub fn list_folder_as<S: Read + Write>(
    c: &mut Client<S>,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
) -> Result<Listed> {
    let mut st = store.load_folder(account, folder)?;
    // The cached UIDs' range: what's asked of the server about the cache.
    let (mut known_min, mut known_max) = uid_range(&st);
    // QRESYNC: expunges and flag changes arrive with the SELECT itself (RFC 7162 §3.2.5).
    let quick = c.qresync() && st.validity != 0 && st.highest_modseq > 0 && known_max > 0;
    let (info, quick) = if quick {
        let (info, vanished, changed) = c.select_qresync(folder, st.validity, st.highest_modseq, &format!("{known_min}:{known_max}"))?;
        (info, Some((vanished, changed)))
    } else {
        (c.select(folder, false)?, None)
    };
    let mut report = SyncReport::default();

    if st.validity != info.validity && (st.validity != 0 || !st.messages.is_empty()) {
        log::info!("{account}/{folder}: UIDVALIDITY {} → {}, dropping the cache", st.validity, info.validity);
        if_kept(store, account, seen, || store.clear_folder(account, folder))?;
        st = FolderState::default();
        (known_min, known_max) = (0, 0);
        report.reset = true;
    }
    let quick = if report.reset { None } else { quick };
    st.validity = info.validity;

    if info.exists == 0 {
        report.removed = st.messages.len();
        st.messages.clear();
    } else if let Some((vanished, changed)) = quick {
        // 3 + 4 from what the server just said.
        apply_flag_changes(&mut st, changed, &mut report);
        drop_gone(store, (account, seen), &mut st, |uid| !vanished.iter().any(|r| r.contains(&uid)), &mut report)?;
        new_mail(c, &mut st, account, folder, known_max, info.uid_next, &mut report)?;
        keep_more(c, &mut st, account, folder, opts.window, &mut report)?;
    } else {
        // 3 + 4: changes to what we have (before adding new mail, so only cached UIDs are asked).
        if known_max > 0 {
            let range = format!("{known_min}:{known_max}");
            let condstore = c.has("CONDSTORE") && st.highest_modseq > 0 && info.highest_modseq > 0;
            let changed = if condstore {
                if info.highest_modseq == st.highest_modseq {
                    Vec::new()
                } else {
                    c.uid_fetch(&range, "UID FLAGS", &format!("(CHANGEDSINCE {})", st.highest_modseq))?
                }
            } else {
                c.uid_fetch(&range, "UID FLAGS", "")?
            };
            apply_flag_changes(&mut st, changed, &mut report);
            let alive = c.uid_search(&format!("UID {range}"))?;
            drop_gone(store, (account, seen), &mut st, |uid| alive.binary_search(&uid).is_ok(), &mut report)?;
        }

        // 2: new mail.
        if st.uid_next == 0 && known_max == 0 {
            let all = c.uid_search("ALL")?;
            let skip = all.len().saturating_sub(opts.window);
            let first: Vec<u32> = all.into_iter().skip(skip).collect();
            fetch_headers(c, &mut st, account, folder, &first, &mut report)?;
            st.window = opts.window;
        } else {
            new_mail(c, &mut st, account, folder, known_max, info.uid_next, &mut report)?;
            keep_more(c, &mut st, account, folder, opts.window, &mut report)?;
        }
    }

    sort_newest_first(&mut st.messages);
    let (_, max_uid) = uid_range(&st);
    st.uid_next = if info.uid_next > 0 { info.uid_next } else { max_uid.saturating_add(1) };
    st.highest_modseq = info.highest_modseq;
    if_kept(store, account, seen, || store.save_folder(account, folder, &st))?;
    Ok(Listed { report, st, exists: info.exists })
}

/// [`sync_folder_as`]'s second part, after [`list_folder_as`]: the newest sources downloaded
/// ahead, and the folder's mail counted.
#[allow(clippy::too_many_arguments)]
pub fn finish_folder_as<S: Read + Write>(
    c: &mut Client<S>,
    store: &Store,
    account: &str,
    folder: &str,
    listed: Listed,
    opts: &SyncOptions,
    seen: u64,
    midway: &mut dyn Midway,
) -> Result<SyncReport> {
    let Listed { mut report, mut st, exists } = listed;
    // 5: prefetch the newest sources (in small batches, saving as we go), how far the sync has
    // come said first (the list was shown as it was saved, `list_folder_as`).
    let mut so_far = SyncProgress { total: to_list(exists, opts), ..progress_of(store, &st, opts, |m| m.size <= opts.prefetch_max_bytes) };
    midway.progress(so_far);
    (report.fetched, report.more_ahead) = prefetch(c, store, account, folder, &mut st, opts, seen, (midway, &mut so_far))?;

    report.total = exists;
    report.unread = if exists == 0 { 0 } else { u32::try_from(c.uid_search("UNSEEN")?.len()).unwrap_or(u32::MAX) };
    Ok(report)
}

/// The lowest and highest UID a folder's list holds; `(0, 0)` when it's empty.
fn uid_range(st: &FolderState) -> (u32, u32) {
    let uids = st.messages.iter().map(|m| m.key.uid);
    (uids.clone().min().unwrap_or(0), uids.max().unwrap_or(0))
}

/// The flags (and modseqs) the server says of kept messages, put on them: those that differ
/// counted as changed.
fn apply_flag_changes(st: &mut FolderState, changed: Vec<Fetched>, report: &mut SyncReport) {
    let at = places(st);
    for f in changed {
        if let (Some(m), Some(fl)) = (at.get(&f.uid).and_then(|&i| st.messages.get_mut(i)).map(SharedSummary::make_mut), &f.flags) {
            let flags = Flags::from_imap(fl.iter().map(String::as_str));
            if m.flags != flags {
                m.flags = flags;
                report.changed += 1;
            }
            m.modseq = m.modseq.max(f.modseq);
        }
    }
}

/// The kept messages the server no longer has (`still` says which it has) taken out of the list,
/// their sources with them; nothing written once the account was removed since it had been
/// removed `seen` times ([`if_kept`]).
fn drop_gone(store: &Store, (account, seen): (&str, u64), st: &mut FolderState, still: impl Fn(u32) -> bool, report: &mut SyncReport) -> Result<()> {
    let (kept, gone): (Vec<SharedSummary>, Vec<SharedSummary>) = std::mem::take(&mut st.messages).into_iter().partition(|m| still(m.key.uid));
    if_kept(store, account, seen, || {
        gone.iter().for_each(|m| store.remove_body(&m.key));
        Ok(())
    })?;
    report.removed = gone.len();
    st.messages = kept;
    Ok(())
}

/// An argument of an IMAP `SEARCH`: a search key, or a string it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchArg {
    Atom(String),
    Str(String),
}

/// The search box's query as IMAP `SEARCH` keys (RFC 3501 §6.4.4), for mail past what's kept
/// (issue #4): words anywhere are `TEXT`, `from:` `FROM` and so on, `is:unread` `UNSEEN`, a
/// leading `-` `NOT`; and the days of `period` ([`Query::server_period`]) as `SENTSINCE` and
/// `SENTBEFORE`, by the Date: the list dates IMAP mail by (issue #179). What IMAP can't ask
/// (attachments, importance) is left to the list; `None` when nothing is left to ask.
///
/// [`Query::server_period`]: mailcraft_model::search::Query::server_period
pub fn imap_criteria(query: &str, period: Option<(Option<i64>, Option<i64>)>) -> Option<Vec<SearchArg>> {
    use mailcraft_model::search::{Field, Query, Term};
    let q = Query::parse(query);
    let mut out = Vec::new();
    // A day as a SEARCH date (`2-Nov-2026`); none outside the years a server takes.
    let day = |t: i64| crate::imap::internal_date(t).and_then(|d| d.split(' ').next().map(|d| d.trim_start_matches('0').to_string()));
    if let Some((from, to)) = period {
        if let Some(d) = from.and_then(day) {
            out.extend([SearchArg::Atom("SENTSINCE".into()), SearchArg::Atom(d)]);
        }
        // Before the day after the last one asked: SENTBEFORE leaves its own day out.
        if let Some(d) = to.and_then(|t| day(t.saturating_add(86_399))) {
            out.extend([SearchArg::Atom("SENTBEFORE".into()), SearchArg::Atom(d)]);
        }
    }
    let atom = |s: &str| SearchArg::Atom(s.to_string());
    // `-attachment:x` as NOT TEXT x would also leave out mail that only mentions x.
    for c in q.clauses.iter().filter(|c| !(c.negated && c.term.asks_names())).take(16) {
        let not = |out: &mut Vec<SearchArg>| {
            if c.negated {
                out.push(atom("NOT"));
            }
        };
        let key = |f: &Field| match f {
            Field::Any => "TEXT",
            Field::From => "FROM",
            Field::To => "TO",
            Field::Subject => "SUBJECT",
            Field::Body => "BODY",
            // IMAP has no key for the files' names, which are in the parts' headers.
            Field::Attachment => "TEXT",
        };
        match &c.term {
            Term::Words(f, words) => {
                for w in words.iter().filter(|w| !w.is_empty()).take(8) {
                    not(&mut out);
                    out.extend([atom(key(f)), SearchArg::Str(w.chars().take(200).collect())]);
                }
            }
            Term::Phrase(f, p) if !p.is_empty() => {
                not(&mut out);
                out.extend([atom(key(f)), SearchArg::Str(p.chars().take(200).collect())]);
            }
            Term::Unread(on) => out.push(atom(if *on != c.negated { "UNSEEN" } else { "SEEN" })),
            Term::Flagged(on) => out.push(atom(if *on != c.negated { "FLAGGED" } else { "UNFLAGGED" })),
            Term::Size(larger, bytes) => {
                not(&mut out);
                out.extend([atom(if *larger { "LARGER" } else { "SMALLER" }), atom(&bytes.to_string())]);
            }
            // `from:ana,jun`: OR ana OR jun …, when each is one key (a word or a phrase).
            Term::AnyOf(any) => {
                let keys: Vec<(&str, String)> = any
                    .iter()
                    .filter_map(|t| match t {
                        Term::Words(f, w) if w.len() == 1 => w.first().map(|w| (key(f), w.chars().take(200).collect())),
                        Term::Phrase(f, p) if !p.is_empty() => Some((key(f), p.chars().take(200).collect())),
                        _ => None,
                    })
                    .take(16)
                    .collect();
                if keys.len() == any.len() && !keys.is_empty() {
                    not(&mut out);
                    let last = keys.len() - 1;
                    for (i, (k, v)) in keys.into_iter().enumerate() {
                        if i < last {
                            out.push(atom("OR"));
                        }
                        out.extend([atom(k), SearchArg::Str(v)]);
                    }
                }
            }
            // Any keyword atom: Thunderbird's `to=20do` and `&x-moz-…` too (issue #28), which
            // were left out, so the server was asked without the category.
            Term::Keyword(k) if mailcraft_model::is_keyword(k) => {
                not(&mut out);
                out.extend([atom("KEYWORD"), atom(k)]);
            }
            // Complete and not flagged again (asked negated, it's checked here).
            Term::Complete if !c.negated => out.extend([atom("KEYWORD"), atom(mailcraft_model::FOLLOW_UP_COMPLETE), atom("UNFLAGGED")]),
            _ => {}
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The search box's query for Exchange's searches (issue #4): the words as KQL (Microsoft
/// Graph's `$search`) or AQS (EWS's `QueryString`), which read the same for what MailCraft
/// asks, and the read, flag and attachment conditions, which neither searches: those are asked
/// as a filter when there are no words, and checked on what comes back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WordQuery {
    /// `from:ana subject:"short film" NOT budget`; empty when the query has no words.
    pub text: String,
    pub unread: Option<bool>,
    pub flagged: Option<bool>,
    pub attachment: Option<bool>,
    /// Received from (on) and before these times, Unix seconds (issue #179): asked as a filter
    /// with the conditions above.
    pub after: Option<i64>,
    pub before: Option<i64>,
}

impl WordQuery {
    /// Whether a message's flags and attachments meet the query's conditions.
    pub fn admits(&self, flags: &Flags, has_attachments: bool) -> bool {
        self.unread.is_none_or(|u| u != flags.seen)
            && self.flagged.is_none_or(|f| f == flags.flagged)
            && self.attachment.is_none_or(|a| a == has_attachments)
    }
}

/// [`WordQuery`] for a search box query, with `period` ([`imap_criteria`]'s); `None` when
/// nothing is left to ask.
pub fn word_query(query: &str, period: Option<(Option<i64>, Option<i64>)>) -> Option<WordQuery> {
    use mailcraft_model::search::{Field, Query, Term};
    let q = Query::parse(query);
    let mut out = WordQuery::default();
    if let Some((after, before)) = period {
        (out.after, out.before) = (after, before);
    }
    let mut parts: Vec<String> = Vec::new();
    let prefix = |f: &Field| match f {
        Field::Any => "",
        Field::From => "from:",
        Field::To => "to:",
        Field::Subject => "subject:",
        Field::Body => "body:",
        Field::Attachment => "attachment:",
    };
    // A word as written when it's plain (a prefix match, as the list's own search), quoted
    // otherwise; quotes and backslashes can't be asked for and are dropped.
    let word = |w: &str| {
        let w: String = w.chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).take(200).collect();
        let plain =
            w.chars().all(|c| c.is_alphanumeric() || matches!(c, '@' | '.' | '_' | '-' | '\'')) && !matches!(w.as_str(), "AND" | "OR" | "NOT");
        if plain && !w.starts_with('-') { w } else { format!("\"{w}\"") }
    };
    for c in q.clauses.iter().take(16) {
        let not = if c.negated { "NOT " } else { "" };
        match &c.term {
            Term::Words(f, words) => {
                for w in words.iter().filter(|w| !w.is_empty()).take(8) {
                    parts.push(format!("{not}{}{}", prefix(f), word(w)));
                }
            }
            Term::Phrase(f, p) if !p.is_empty() => {
                let p: String = p.chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).take(200).collect();
                parts.push(format!("{not}{}\"{p}\"", prefix(f)));
            }
            Term::Unread(on) => out.unread = Some(*on != c.negated),
            Term::Flagged(on) => out.flagged = Some(*on != c.negated),
            Term::HasAttachment(on) => out.attachment = Some(*on != c.negated),
            _ => {}
        }
    }
    // Words that were nothing but quotes.
    parts.retain(|p| !p.ends_with("\"\"") && !p.ends_with(':') && !p.trim_start_matches("NOT ").is_empty());
    out.text = parts.join(" ");
    let asks = out.unread.is_some() || out.flagged.is_some() || out.attachment.is_some() || out.after.is_some() || out.before.is_some();
    (!out.text.is_empty() || asks).then_some(out)
}

/// How many messages one `SEARCH` of a folder covers at first; it grows while the server answers
/// quickly and shrinks when it's slow (a server without a text index reads every message).
const SEARCH_STEP: u32 = 500;
const SEARCH_STEP_MAX: u32 = 20_000;

/// The messages of `folder` the server finds for `criteria`, the newest `cap` of them: those not
/// kept yet come into its list (issue #4). The folder is searched newest first, a range of
/// message numbers at a time (`UID SEARCH 9501:10000 TEXT …`), and what each range finds goes to
/// `found` with how many came into the list, as it's found; `found` answers whether to go on
/// (the search can be stopped between two ranges). How many were found in all. A folder never
/// synced (or whose UIDVALIDITY changed) is left to its sync. Nothing written once the account
/// was removed since it had been removed `seen` times ([`if_kept`]): an error then, which ends it.
pub fn find_on_server<S: Read + Write>(
    c: &mut Client<S>,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    criteria: &[SearchArg],
    cap: usize,
    found: &mut dyn FnMut(Vec<MessageKey>, usize) -> bool,
) -> Result<usize> {
    let info = c.select(folder, true)?;
    let mut st = store.load_folder(account, folder)?;
    if st.validity == 0 || st.validity != info.validity {
        return Ok(0);
    }
    let (mut hi, mut step, mut total) = (info.exists, SEARCH_STEP, 0usize);
    while hi > 0 && total < cap {
        let lo = hi.saturating_sub(step - 1).max(1);
        let began = std::time::Instant::now();
        let mut args = vec![SearchArg::Atom(format!("{lo}:{hi}"))];
        args.extend(criteria.iter().cloned());
        let mut uids = c.uid_search_args(&args)?;
        // How long the server took to answer: what the next range's size follows (not the
        // headers fetched after, nor what the caller does with the finds).
        let took = began.elapsed();
        let uids = uids.split_off(uids.len().saturating_sub(cap - total));
        total += uids.len();
        let kept = kept_numbers(&st);
        let missing: Vec<u32> = uids.iter().filter(|u| !kept.contains(*u)).copied().collect();
        let mut report = SyncReport::default();
        fetch_headers(c, &mut st, account, folder, &missing, &mut report)?;
        if report.new > 0 {
            sort_newest_first(&mut st.messages);
            if_kept(store, account, seen, || store.save_folder(account, folder, &st))?;
        }
        let at = places(&st);
        let keys = uids.iter().filter_map(|u| at.get(u).and_then(|&i| st.messages.get(i)).map(|m| m.key.clone())).collect();
        if !found(keys, report.new) {
            break;
        }
        hi = lo - 1;
        step = if took < std::time::Duration::from_secs(1) {
            step.saturating_mul(2).min(SEARCH_STEP_MAX)
        } else if took > std::time::Duration::from_secs(4) {
            (step / 2).max(100)
        } else {
            step
        };
    }
    Ok(total)
}

/// Kept more since the folder was filled (Options, or Show more on the server): the newest of
/// what isn't kept yet, once. Not only what's older than the oldest kept: a message found by
/// searching the server can be older than the ones skipped. Both ways of syncing come here (the
/// QRESYNC one too, issue #4: Dovecot's Show more did nothing).
fn keep_more<S: Read + Write>(
    c: &mut Client<S>,
    st: &mut FolderState,
    account: &str,
    folder: &str,
    window: usize,
    report: &mut SyncReport,
) -> Result<()> {
    if window <= st.window || st.messages.len() >= window {
        return Ok(());
    }
    let all = c.uid_search("ALL")?;
    let want = window - st.messages.len();
    let kept = kept_numbers(st);
    let take: Vec<u32> = all.iter().rev().filter(|u| !kept.contains(*u)).take(want).copied().collect();
    fetch_headers(c, st, account, folder, &take, report)?;
    st.window = window;
    Ok(())
}

/// Headers for every message at or above the cached UIDNEXT.
fn new_mail<S: Read + Write>(
    c: &mut Client<S>,
    st: &mut FolderState,
    account: &str,
    folder: &str,
    known_max: u32,
    server_next: u32,
    report: &mut SyncReport,
) -> Result<()> {
    // Nothing new since the last sync: a folder's UIDNEXT grows with every message that comes
    // (RFC 3501 §2.3.1.1), so the search for new mail, a round trip per folder at each sync, is
    // left out (issue #357). A server that gives none is asked.
    if server_next > 0 && st.uid_next == server_next {
        return Ok(());
    }
    let from = st.uid_next.max(known_max.saturating_add(1)).max(1);
    // `n:*` always returns at least the last message (RFC 3501 §6.4.8): filter.
    let uids: Vec<u32> = c.uid_search(&format!("UID {from}:*"))?.into_iter().filter(|u| *u >= from).collect();
    fetch_headers(c, st, account, folder, &uids, report)
}

pub(crate) fn fetch_headers<S: Read + Write>(
    c: &mut Client<S>,
    st: &mut FolderState,
    account: &str,
    folder: &str,
    uids: &[u32],
    report: &mut SyncReport,
) -> Result<()> {
    // The numbers kept, in a set (looked up in the list, each new one was a pass over the folder).
    let mut kept = kept_numbers(st);
    for chunk in uids.chunks(200) {
        for f in c.uid_fetch(&uid_set(chunk), HEADER_ITEMS, "")? {
            // A flag change the server tells of in passing (with QRESYNC it names the UID) is
            // no header: it made an empty message, and its real header was then skipped.
            if f.header.is_none() || !chunk.contains(&f.uid) {
                continue;
            }
            if kept.insert(f.uid) {
                st.messages.push(summary(account, folder, st.validity, &f).into());
                report.new += 1;
            }
        }
    }
    Ok(())
}

/// How many sources came in. Nothing written once the account was removed (`seen`, as
/// [`sync_folder_as`]).
#[allow(clippy::too_many_arguments)]
fn prefetch<S: Read + Write>(
    c: &mut Client<S>,
    store: &Store,
    account: &str,
    folder: &str,
    st: &mut FolderState,
    opts: &SyncOptions,
    seen: u64,
    (midway, so_far): (&mut dyn Midway, &mut SyncProgress),
) -> Result<(usize, bool)> {
    let mut wanted: Vec<(u32, u32)> = st
        .messages
        .iter()
        .take(opts.prefetch)
        .filter(|m| m.size <= opts.prefetch_max_bytes && !store.has_body(&m.key))
        .take(opts.ahead_per_sync)
        .map(|m| (m.key.uid, m.size))
        .collect();
    // Reactions (issue #39): their emoji is in their small body, wanted whatever else is. Inside
    // the one sync's cap: a full batch took up to 200 more past it, a sync longer than it says.
    let room = opts.ahead_per_sync.saturating_sub(wanted.len()).min(200);
    let reactions: Vec<(u32, u32)> = st
        .messages
        .iter()
        .filter(|m| {
            m.reaction == mailcraft_model::summary::REACTION_TO_READ
                && m.size <= mailcraft_model::summary::REACTION_MAX_BYTES
                && !store.has_body(&m.key)
                && !wanted.iter().any(|(u, _)| *u == m.key.uid)
        })
        .take(room)
        .map(|m| (m.key.uid, m.size))
        .collect();
    wanted.extend(reactions);
    let full = wanted.len() >= opts.ahead_per_sync;
    if wanted.is_empty() {
        return Ok((0, false));
    }
    let mut fetched = 0;
    let mut said = 0;
    // Only those asked for, each once: a server answering with others (or the same twice) had
    // them counted as come, and the folder synced again for more, forever.
    let mut asked: HashSet<u32> = wanted.iter().map(|(uid, _)| *uid).collect();
    // The bytes downloaded, and whether the batch stopped at the sync's cap with more to come.
    let (mut bytes, mut cut) = (0u64, false);
    let sizes: HashMap<u32, u32> = wanted.iter().copied().collect();
    for chunk in body_chunks(&wanted) {
        if bytes >= opts.ahead_bytes_per_sync || !midway.going_on() {
            cut = true;
            break;
        }
        // No more of it asked than the sizes listed leave room for (a chunk of ten went far past
        // the cap), one at least, so one past it on its own still comes.
        let room = opts.ahead_bytes_per_sync.saturating_sub(bytes);
        let mut asking = 0u64;
        let within: Vec<u32> = chunk
            .iter()
            .enumerate()
            .take_while(|(i, uid)| {
                asking = asking.saturating_add(u64::from(sizes.get(uid).copied().unwrap_or(0)));
                *i == 0 || asking <= room
            })
            .map(|(_, uid)| *uid)
            .collect();
        // The rest of the chunk, and those after it, wait for the next sync.
        cut = within.len() < chunk.len();
        for f in c.uid_fetch(&uid_set(&within), "UID BODY.PEEK[]", "")? {
            let Some(raw) = &f.body else { continue };
            if !asked.remove(&f.uid) {
                continue;
            }
            bytes = bytes.saturating_add(u64::try_from(raw.len()).unwrap_or(u64::MAX));
            let Some(m) = st.find_mut(f.uid) else { continue };
            if_kept(store, account, seen, || store.write_body(&m.key, raw))?;
            fill_from_source(m, raw);
            fetched += 1;
            so_far.downloaded = so_far.downloaded.saturating_add(1);
        }
        midway.waiting(st);
        if_kept(store, account, seen, || store.save_folder(account, folder, st))?;
        midway.saved();
        // Saved after each chunk already: shown every hundred or so (a chunk holds up to ten).
        if fetched >= said + opts.shown_every() {
            said = fetched;
            midway.shown();
            progress_again(store, st, opts, |m| m.size <= opts.prefetch_max_bytes, so_far);
            midway.progress(*so_far);
        }
        if cut {
            break;
        }
    }
    Ok((fetched, (full || cut) && fetched > 0))
}

/// Prefetch chunks: ten messages at most, and no more than one literal's worth of sources
/// together, keeping each `UID FETCH` well inside the per-command cap ([`crate::imap::Limits`]).
fn body_chunks(wanted: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = Vec::new();
    let mut bytes = 0usize;
    for &(uid, size) in wanted {
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        match out.last_mut() {
            Some(last) if last.len() < 10 && bytes.saturating_add(size) <= crate::imap::MAX_LITERAL => {
                last.push(uid);
                bytes = bytes.saturating_add(size);
            }
            _ => {
                out.push(vec![uid]);
                bytes = size;
            }
        }
    }
    out
}

/// Download one message's source (and cache it), with its summary as its folder now has it, filled
/// from it ([`keep_source`]); one cached already comes as it is, with no summary. Not kept once
/// the account was removed since it had been removed `seen` times ([`if_kept`]): an error then.
pub fn fetch_body<S: Read + Write>(c: &mut Client<S>, store: &Store, key: &MessageKey, seen: u64) -> Result<(Vec<u8>, Option<Summary>)> {
    if let Some(raw) = store.read_body(key) {
        return Ok((raw, None));
    }
    let info = if c.selected() == Some(key.folder.as_str()) { None } else { Some(c.select(&key.folder, false)?) };
    if let Some(i) = &info
        && i.validity != key.validity
    {
        return Err(crate::NetError::No("the folder changed on the server; refresh and try again".into()));
    }
    let fetched = c.uid_fetch(&key.uid.to_string(), "UID BODY.PEEK[]", "")?;
    let raw = fetched
        .into_iter()
        .find(|f| f.uid == key.uid)
        .and_then(|f| f.body)
        .ok_or_else(|| crate::NetError::No("the message is no longer on the server".into()))?;
    let filled = if_kept(store, &key.account, seen, || keep_source(store, key, &raw))?;
    Ok((raw, filled))
}

/// A big message's text first (issue #24): its header and text parts only, its files listed but
/// not downloaded; `None` when it's here already, small, or has no files to leave for later
/// (then [`fetch_body`] brings it whole).
pub fn fetch_text<S: Read + Write>(c: &mut Client<S>, store: &Store, key: &MessageKey) -> Result<Option<Vec<u8>>> {
    if store.has_body(key) {
        return Ok(None);
    }
    let fs = store.load_folder(&key.account, &key.folder)?;
    if !fs.find(key.uid).is_some_and(|m| m.size >= crate::imap::TEXT_FIRST_OVER) {
        return Ok(None);
    }
    if c.selected() != Some(key.folder.as_str()) {
        let info = c.select(&key.folder, false)?;
        if info.validity != key.validity {
            return Ok(None);
        }
    }
    c.text_first(key.uid)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloading ahead goes past a message that fails, but not a refused sign-in, nor three
    /// failures running.
    #[test]
    fn ahead_failures_go_on_until_they_mean_the_connection() {
        let mut f = AheadFailures::new();
        assert!(f.failed("m1", NetError::No("gone".into())).is_ok());
        f.ok();
        assert!(f.failed("m2", NetError::Protocol("x".into())).is_ok());
        assert!(f.failed("m3", NetError::Closed("HTTP 500".into())).is_ok());
        assert!(f.failed("m4", NetError::Closed("HTTP 500".into())).is_err(), "three running");
        assert!(AheadFailures::new().failed("m", NetError::Auth("expired".into())).is_err());
    }

    /// Prefetch chunks stay small enough for the per-command cap, whatever the sizes.
    #[test]
    fn prefetch_chunks_fit_the_command_cap() {
        let small: Vec<(u32, u32)> = (1..=25).map(|u| (u, 1000)).collect();
        assert_eq!(body_chunks(&small).iter().map(Vec::len).collect::<Vec<_>>(), vec![10, 10, 5]);
        let big: Vec<(u32, u32)> = (1..=5).map(|u| (u, 40 << 20)).collect();
        assert_eq!(body_chunks(&big).len(), 5);
        assert_eq!(body_chunks(&[(1, u32::MAX), (2, 1)]), vec![vec![1], vec![2]]);
        assert!(body_chunks(&[]).is_empty());
    }
}
