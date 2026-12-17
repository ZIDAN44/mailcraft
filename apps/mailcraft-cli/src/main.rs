//! MailCraft on the command line.
//!
//! Its commands and options are in `help.txt`, which `mailcraft-cli --help` prints.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_engine::model::dates::{Clock, full_time};
use mailcraft_engine::model::job::Secret;
use mailcraft_engine::model::{Event, Job, SyncStatus};
use mailcraft_engine::store::Store;
use mailcraft_net::worker::{MemoryCredentials, Pool};
use serde_json::{Value, json};

// Output that a closed pipe can't turn into a panic (`mailcraft-cli list | head` closes it
// early; `println!` panicked there).
// What's printed is made printable first (`printable`): a subject, a sender, a folder's name or
// a server's error can't drive the terminal.
macro_rules! outln {
    ($($t:tt)*) => {{
        let _ = writeln!(std::io::stdout(), "{}", crate::printable(&format!($($t)*)));
    }};
}
macro_rules! errln {
    ($($t:tt)*) => {{
        let _ = writeln!(std::io::stderr(), "{}", crate::printable(&format!($($t)*)));
    }};
}

/// `text` as it's shown in a terminal: a control character in it (an escape, a lone carriage
/// return, one of C1's) written as its escape (`\u{1b}`), so mail and what a server says can't
/// move the cursor, change the colours, retitle the window or rewrite a line that was printed
/// (a subject is a header anyone sends, and its encoded words decode to any character). Line
/// ends and tabs stay. As figcraft's CLI does for its errors; the log does it too.
pub(crate) fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let kept = !c.is_control() || matches!(c, '\n' | '\t') || (c == '\r' && chars.peek() == Some(&'\n'));
        if kept {
            out.push(c);
        } else {
            out.extend(c.escape_default());
        }
    }
    out
}

mod commands;
mod mcp;

/// The organisation's profile on this computer (issue #245).
fn organisation() -> mailcraft_engine::policy::Organisation {
    let o = mailcraft_engine::policy::sources::read(None);
    for why in &o.ignored {
        errln!("organisation's profile: {why}");
    }
    o
}

use commands::call;

struct Args {
    rest: Vec<String>,
}

/// The options that take no value. A switch was taken as the others, and swallowed what followed
/// it (`source --headers KEY` lost its KEY).
const SWITCHES: [&str; 6] = ["--headers", "--checked", "--help", "-h", "--version", "-V"];

/// The options that take the word after them, whatever it starts with (`--body "--Riley"`).
const OPTIONS: [&str; 24] = [
    "--data",
    "--email",
    "--name",
    "--username",
    "--imap",
    "--smtp",
    "--imap-security",
    "--smtp-security",
    "--sign-in",
    "--smtp-sign-in",
    "--jmap",
    "--ews",
    "--oauth",
    "--account",
    "--timeout",
    "--folder",
    "--limit",
    "--to",
    "--cc",
    "--subject",
    "--body",
    "--signature",
    "--from",
    "--attach",
];

/// Whether `a` is one of the CLI's options or switches.
fn is_known(a: &str) -> bool {
    OPTIONS.contains(&a) || SWITCHES.contains(&a)
}

/// Whether `a` is written as an option (`--to`), not as a value that starts with dashes
/// (`-- Riley`, a signature's).
fn is_option(a: &str) -> bool {
    a.strip_prefix("--").is_some_and(|n| n.starts_with(|c: char| c.is_ascii_alphabetic()))
}

impl Args {
    /// Every option is one the CLI has, and each that takes a value has one: one given none took
    /// the next option for it (`--to --subject x` sent to "--subject"). A value is the word after
    /// its option, dashes or not; only another option's name there says it was left out.
    fn check(&self) -> Result<(), String> {
        let mut it = self.rest.iter();
        while let Some(a) = it.next() {
            if OPTIONS.contains(&a.as_str()) {
                if !it.next().is_some_and(|v| !is_known(v)) {
                    return Err(format!("{a} needs a value"));
                }
            } else if is_option(a) && !SWITCHES.contains(&a.as_str()) {
                return Err(format!("no option {a} (see --help)"));
            }
        }
        Ok(())
    }
    fn opt(&self, name: &str) -> Option<String> {
        self.rest.iter().position(|a| a == name).and_then(|i| self.rest.get(i + 1)).cloned()
    }
    /// A switch given (`--headers`), anywhere among the arguments.
    fn flag(&self, name: &str) -> bool {
        self.rest.iter().any(|a| a == name)
    }
    /// The number given with `name`, else `default`. One that isn't a number is an error: it was
    /// dropped for the default without a word.
    fn number(&self, name: &str, default: u64) -> Result<u64, String> {
        self.opt(name).map_or(Ok(default), |v| v.trim().parse().map_err(|_| format!("{name} takes a number, not {v:?}")))
    }
    fn positional(&self, n: usize) -> Option<String> {
        let mut skip = false;
        let mut i = 0;
        for a in &self.rest {
            if skip {
                skip = false;
                continue;
            }
            if is_known(a) {
                skip = OPTIONS.contains(&a.as_str());
                continue;
            }
            if i == n {
                return Some(a.clone());
            }
            i += 1;
        }
        None
    }
}

/// The session the commands run in, on `store` in the data folder `root`: now, and weeks from
/// the first day chosen in the app (issue #444: `received:thisweek` as it reads there). The
/// organisation's profile `org` (issue #245) holds in it, its Microsoft registrations among the
/// ways to sign in.
fn session(store: &Store, root: &std::path::Path, org: mailcraft_engine::policy::Organisation) -> Session {
    // Its Microsoft registrations, each for the accounts of its domains.
    let apps = org.microsoft_apps().into_iter().map(|(domains, app)| mailcraft_net::oauth::OrganisationApp {
        domains,
        client_id: app.client_id,
        tenant: app.tenant,
    });
    mailcraft_net::oauth::set_organisation_apps(apps.collect());
    let mut s = Session::open(Some(store.clone()), clock());
    s.set_first_day(saved_first_day(root));
    s.oauth_available = mailcraft_net::oauth::available();
    s.set_organisation(org);
    s
}

/// The day weeks start on, as the app keeps it in the data folder's settings (0 Monday … 6
/// Sunday); Monday when it keeps none.
fn saved_first_day(root: &std::path::Path) -> u8 {
    let saved = mcp::saved_settings(root);
    saved["prefs"]["firstDay"].as_u64().and_then(|d| u8::try_from(d).ok()).filter(|d| *d < 7).unwrap_or(0)
}

fn clock() -> Clock {
    let now = chrono::Local::now();
    let zone = iana_time_zone::get_timezone().ok().and_then(|z| mailcraft_engine::model::zone::Zone::named(&z));
    Clock::new(now.timestamp(), now.offset().local_minus_utc())
        .in_zone(zone.filter(|z| z.offset_at(now.timestamp()) == i64::from(now.offset().local_minus_utc())))
}

fn password(prompt_for: &str) -> Result<String, String> {
    if let Ok(p) = std::env::var("MAILCRAFT_PASSWORD")
        && !p.is_empty()
    {
        return Ok(p);
    }
    let _ = write!(std::io::stderr(), "Password for {prompt_for}: ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    let p = line.trim_end_matches(['\r', '\n']).to_string();
    if p.is_empty() { Err("no password given".into()) } else { Ok(p) }
}

fn pick_account(s: &Session, args: &Args) -> Result<String, String> {
    match args.opt("--account") {
        Some(a) if s.account(&a).is_some() => Ok(a),
        Some(a) => Err(format!("no account `{a}` (see `accounts`)")),
        None => s
            .accounts
            .iter()
            .find(|a| a.config.has_server())
            .or(s.accounts.first())
            .map(|a| a.config.id.clone())
            .ok_or_else(|| "no accounts yet: use `add`".into()),
    }
}

/// Where a command's jobs go and its events come from: the pool of workers, or a test's own.
pub(crate) trait Workers {
    fn submit(&mut self, job: Job);
    fn wait(&mut self, timeout: Duration) -> Option<Event>;
}

impl Workers for Pool {
    fn submit(&mut self, job: Job) {
        Pool::submit(self, job);
    }
    fn wait(&mut self, timeout: Duration) -> Option<Event> {
        Pool::wait(self, timeout)
    }
}

/// Where the address a sign-in ends on is read from, opened only when one is asked for.
pub(crate) type Lines = Box<dyn FnOnce() -> Result<mpsc::Receiver<String>, String>>;

/// Standard input read line by line on a thread of its own, so a command waiting for a pasted
/// address still takes what the sign-in says and its own time still runs out.
fn stdin_lines() -> Result<mpsc::Receiver<String>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("stdin".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        })
        .map_err(|e| format!("what you type couldn't be read: {e}"))?;
    Ok(rx)
}

/// The jobs the session has asked for, given to the workers. A start among them is this
/// command's own asking: an account that looks only when asked (issue #104) would stay offline,
/// and the command time out. What the user chose stays as it is.
fn submit_jobs(s: &mut Session, pool: &mut impl Workers) {
    for j in s.take_jobs() {
        pool.submit(match j {
            Job::Start { account, password } => {
                Job::Start { account: mailcraft_engine::model::AccountConfig { check_by_hand: false, ..account }, password }
            }
            other => other,
        });
    }
}

/// Run until `done` says so (or the timeout passes), printing progress and feeding events to the
/// session.
fn drive(s: &mut Session, pool: &mut Pool, timeout: Duration, done: impl FnMut(&Event) -> Option<Result<(), String>>) -> Result<(), String> {
    drive_on(s, pool, Box::new(stdin_lines), timeout, done)
}

fn drive_on<W: Workers>(
    s: &mut Session,
    pool: &mut W,
    lines: Lines,
    timeout: Duration,
    mut done: impl FnMut(&Event) -> Option<Result<(), String>>,
) -> Result<(), String> {
    submit_jobs(s, pool);
    let mut end = Instant::now() + timeout;
    // The account whose sign-in waits for the address its page ends on, and where to read it.
    let (mut awaiting, mut reader, mut lines) = (None::<String>, None::<mpsc::Receiver<String>>, Some(lines));
    while Instant::now() < end {
        if let (Some(account), Some(rx)) = (&awaiting, &reader) {
            match rx.try_recv() {
                Ok(line) => {
                    let account = account.clone();
                    match commands::call(s, "account.pasteSignIn", &json!({"account": account, "address": line.trim()})) {
                        Ok(_) => {
                            awaiting = None;
                            end = Instant::now() + timeout;
                        }
                        Err(e) => {
                            errln!("{e}");
                            ask_for_address();
                        }
                    }
                    submit_jobs(s, pool);
                    continue;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => return Err("no address given".into()),
            }
        }
        let Some(e) = pool.wait(Duration::from_millis(250)) else { continue };
        match &e {
            // The time to sign in isn't the command's.
            Event::OpenUrl { url } => {
                errln!("Sign in on this page:\n{url}");
                end = Instant::now() + SIGN_IN_WAIT + timeout;
            }
            Event::PasteSignIn { account, url } => {
                errln!("Sign in on this page (copy it into a browser):\n\n{url}\n");
                errln!("When the sign-in ends, the browser shows a page that doesn't open: copy its whole address from the address bar.");
                if reader.is_none()
                    && let Some(open) = lines.take()
                {
                    reader = Some(open()?);
                }
                ask_for_address();
                awaiting = Some(account.clone());
                end = Instant::now() + SIGN_IN_WAIT + timeout;
            }
            Event::Status { status, .. } => match status {
                SyncStatus::Connecting => errln!("connecting…"),
                SyncStatus::Syncing { folder } => errln!("updating {}…", mailcraft_engine::model::utf7::decode(folder)),
                SyncStatus::Online { .. } => errln!("up to date"),
                SyncStatus::NeedsPassword { error } => errln!("sign-in failed: {error}"),
                SyncStatus::Error { error, .. } => errln!("error: {error}"),
                SyncStatus::Offline => {}
            },
            Event::SignInEnded { account } if awaiting.as_ref() == Some(account) => awaiting = None,
            Event::Notice { message, .. } => errln!("note: {message}"),
            Event::OpFailed { error, .. } => errln!("change refused: {error}"),
            _ => {}
        }
        let verdict = done(&e);
        s.apply(e);
        submit_jobs(s, pool);
        if let Some(v) = verdict {
            return v;
        }
    }
    Err("timed out".into())
}

/// How long signing in on a page may take.
const SIGN_IN_WAIT: Duration = Duration::from_secs(5 * 60);

fn ask_for_address() {
    let _ = write!(std::io::stderr(), "Paste that address here: ");
    let _ = std::io::stderr().flush();
}

fn start(s: &mut Session, store: &Store, account: &str) -> Result<Pool, String> {
    let config = s.account(account).map(|a| a.config.clone()).ok_or("no such account")?;
    if !config.has_server() {
        return Err("the sample account has no server".into());
    }
    // The CLI keeps no sign-in: an account that signs in through the browser does so each time.
    let password = match config.oauth {
        Some(_) => None,
        None => Some(Secret(password(&config.email)?)),
    };
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    // Session::open queued Start jobs without passwords; replace them with this command's.
    let _ = s.take_jobs();
    start_on(s, &mut pool, config, password, Box::new(stdin_lines))?;
    Ok(pool)
}

/// Start `account`'s worker, signing it in through the browser first where that's how it signs
/// in: the worker starts only once it's signed in, and a job sent before that reaches no worker.
fn start_on<W: Workers>(
    s: &mut Session,
    pool: &mut W,
    account: mailcraft_engine::model::AccountConfig,
    password: Option<Secret>,
    lines: Lines,
) -> Result<(), String> {
    let account = mailcraft_engine::model::AccountConfig { check_by_hand: false, ..account };
    if account.oauth.is_none() {
        pool.submit(Job::Start { account, password });
        return Ok(());
    }
    let id = account.id.clone();
    pool.submit(Job::SignIn { account });
    drive_on(s, pool, lines, SIGN_IN_WAIT, |e| match e {
        Event::SignedIn { account, .. } if *account == id => Some(Ok(())),
        Event::Status { account, status: SyncStatus::NeedsPassword { error } } if *account == id => Some(Err(format!("sign-in failed: {error}"))),
        _ => None,
    })
}

fn print(v: &Value) {
    outln!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

/// The data files sealed as the command ends ([`Store::seal_all`]), so they reopen at once.
struct SealOnExit(Store);

impl Drop for SealOnExit {
    fn drop(&mut self) {
        if let Err(e) = self.0.seal_all() {
            errln!("{e}");
        }
    }
}

/// Say on standard error when a data file is checked as it opens (it wasn't closed properly,
/// which can take minutes for a big one). Data files open when a command first uses them, so
/// `help` and `commands` wait for none; this watches for as long as the command runs.
fn tell_checks(store: &Store) {
    use mailcraft_engine::store::OpenStage;
    let watch = store.open_progress();
    // No thread for it: the command still runs, untold.
    let _ = std::thread::Builder::new().name("checks".into()).spawn(move || {
        let mut told = String::new();
        loop {
            let file = watch.file();
            if watch.stage() == OpenStage::Checking && file != told {
                errln!("Checking {file}: it wasn't closed properly last time (a large file can take a minute or two)…");
                told = file;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}

fn run() -> Result<(), String> {
    // `args()` panics on an argument that isn't Unicode (a file name in another encoding).
    let raw: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if raw.iter().any(|a| a == "--version" || a == "-V") {
        // The version, plus the commit and date of release builds (packaging/common.sh).
        outln!("{}", mailcraft_engine::version_line("mailcraft-cli"));
        return Ok(());
    }
    let args = Args { rest: raw };
    args.check()?;
    if args.flag("--help") || args.flag("-h") {
        // Before the data folder is opened: the help needs none.
        outln!("{}", include_str!("help.txt"));
        return Ok(());
    }
    let env_data = std::env::var_os("MAILCRAFT_DATA").filter(|d| !d.is_empty());
    // A portable copy's own folder, beside it, as the app beside it keeps (issue #255: its MCP
    // server looked in the user's folder, and found no window); a folder chosen comes first.
    let portable = (args.opt("--data").is_none() && env_data.is_none())
        .then(std::env::current_exe)
        .and_then(Result::ok)
        .and_then(|exe| exe.parent().and_then(mailcraft_engine::store::location::portable_data));
    let root = args
        .opt("--data")
        .map(std::path::PathBuf::from)
        .or_else(|| portable.clone())
        .or_else(mailcraft_engine::store::default_root)
        .ok_or("no data folder: pass --data DIR")?;
    // The same data files as the app: in Documents\MailCraft Files (or where they were moved),
    // or beside a folder given with --data, or a portable copy's.
    let files = match (args.opt("--data"), env_data, portable) {
        (None, None, None) => mailcraft_engine::store::location::files_dir(&root),
        _ => root.join(mailcraft_engine::store::location::FILES_FOLDER),
    };
    // MailCraft's MCP server (issue #255): the open window's, else this data folder read here;
    // the data files open only when it reads them itself.
    if args.positional(0).as_deref() == Some("mcp") {
        return mcp::serve(root, files);
    }
    let store = open_store(&root, &files)?;
    tell_checks(&store);
    // Last out, however the command ends: the sync threads that hold the store are let go.
    let _sealed = SealOnExit(store.clone());
    let cmd = args.positional(0).unwrap_or_else(|| "help".into());
    if cmd == "sample" {
        let c = clock();
        let made = mailcraft_engine::sample::seed_if_empty_at(&store, c.now, i64::from(c.offset)).map_err(|e| e.to_string())?;
        outln!("{}", if made { format!("sample mailbox created in {}", root.display()) } else { "the data folder already has accounts".into() });
        return Ok(());
    }
    // The organisation's profile (issue #245): its rules for accounts hold here too.
    let mut s = session(&store, &root, organisation());
    // An account's data file the app has open can't be read here: say so, where its folders came
    // out empty (found testing issue #20).
    for a in &s.accounts {
        if let Err(e) = store.load_folders(&a.config.id)
            && e.is_open_elsewhere()
        {
            // The data file's own words, without the file inside it that was asked for.
            let e = e.to_string();
            return Err(format!("{}: close MailCraft first", e.split_once(": ").map_or(e.as_str(), |(_, rest)| rest)));
        }
    }
    match cmd.as_str() {
        "accounts" => print(&call(&mut s, "account.list", &json!({}))?),
        "commands" => print(&s.registry().describe()),
        "add" => commands::add(&mut s, &args)?,
        "test" | "sync" => commands::sync(&mut s, &store, &args, cmd == "test")?,
        "list" => commands::list(&mut s, &args)?,
        "read" => commands::read(&mut s, &store, &args)?,
        "source" => commands::source(&mut s, &store, &args)?,
        "search" => commands::search(&mut s, &args)?,
        "send" => commands::send(&mut s, &store, &args)?,
        "run" => commands::run_command(&mut s, &store, &args)?,
        _ => {
            outln!("{}", include_str!("help.txt"));
        }
    }
    Ok(())
}

/// An account's data file measured or compacted (`dataFile.health`, `dataFile.compact`) as the app
/// does it, here, with how it goes on stderr; then what came of it. The other jobs are given back.
fn data_file_jobs(s: &mut Session, store: &Store, jobs: Vec<Job>) -> Vec<Job> {
    let (mine, other): (Vec<Job>, Vec<Job>) = jobs.into_iter().partition(|j| matches!(j, Job::DataFileHealth { .. } | Job::CompactDataFile { .. }));
    let Some(account) = mine.first().map(|j| j.account().to_string()) else { return other };
    let compacting = mine.iter().any(|j| matches!(j, Job::CompactDataFile { .. }));
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    for j in mine {
        pool.submit(j);
    }
    // A compaction takes as long as it takes: minutes for a big file.
    loop {
        let Some(e) = pool.wait(Duration::from_millis(250)) else { continue };
        let ended = match &e {
            Event::Compacting { phase, work, exclusive_s, .. } => {
                let pct = mailcraft_engine::model::job::progress::permille(work.bytes_done, work.bytes_total).map(|p| p / 10);
                match (pct, exclusive_s) {
                    (Some(p), _) => errln!("{phase:?}: {p}%"),
                    (None, Some(secs)) => errln!("{phase:?}: about {secs} s"),
                    (None, None) => errln!("{phase:?}…"),
                }
                false
            }
            Event::Compacted { .. } => true,
            Event::DataFileHealth { .. } => !compacting,
            _ => false,
        };
        s.apply(e);
        if ended {
            break;
        }
    }
    // The health measured again after a compaction is the app's to ask: what's known is printed.
    print(&s.compaction_json(&account));
    other.into_iter().chain(s.take_jobs().into_iter().filter(|j| !matches!(j, Job::DataFileHealth { .. }))).collect()
}

/// Changes to mail (moves, flags, deletions, folders) kept as the app keeps them: made in the
/// cache and queued for the server, which the next `sync` sends (they were dropped before).
/// How many were kept, and how many other jobs (sending, fetching) were left to the app.
fn keep_changes(store: &Store, jobs: Vec<Job>) -> Result<(usize, usize), String> {
    let (mut queued, mut other) = (0, 0);
    for job in jobs {
        match job {
            Job::Apply { account, op } => {
                store.apply_op(&account, &op).map_err(|e| e.to_string())?;
                store.add_op(&account, op).map_err(|e| e.to_string())?;
                queued += 1;
            }
            _ => other += 1,
        }
    }
    Ok((queued, other))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            errln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The data files at `files` for the data folder `root`. Folders from before that the app has
/// open on the folder layout (`--sample`, or its data files failing to open) aren't brought in:
/// it's closed first, as for a data file it has open.
fn open_store(root: &std::path::Path, files: &std::path::Path) -> Result<Store, String> {
    Store::open_packed(root, files).map_err(|e| if e.is_open_elsewhere() { format!("{e}: close MailCraft first") } else { e.to_string() })
}

/// A sender warning (`message.read`'s `warning`) said in a line.
fn sender_warning_text(w: &serde_json::Value) -> String {
    let f = |k: &str| w[k].as_str().unwrap_or("").to_string();
    match w["kind"].as_str().unwrap_or("") {
        "lookalike" => format!("this comes from {}, which looks like {} but isn't it.", f("domain"), f("like")),
        "nameShowsOther" => format!("the sender's name shows {}, but this comes from {}.", f("shown"), f("real")),
        "nameOfKnownPerson" => format!("you know {} as {}, but this comes from {}.", f("name"), f("known"), f("real")),
        other => format!("the sender doesn't add up ({other})."),
    }
}

#[cfg(test)]
mod sign_in_tests;

#[cfg(test)]
mod real_meetings;

#[cfg(test)]
mod real_names;

#[cfg(test)]
mod real_photos;

#[cfg(test)]
mod real_sent_rules;

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #444: the CLI's weeks start on the day the app keeps (`received:thisweek` reads as
    /// there), Monday without one.
    #[test]
    fn weeks_start_on_the_apps_first_day() {
        let root = std::env::temp_dir().join(format!("mailcraft-cli-first-day-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        assert_eq!(saved_first_day(&root), 0, "none kept");
        std::fs::write(root.join("ui.json"), r#"{"prefs": {"firstDay": 6}}"#).unwrap();
        assert_eq!(saved_first_day(&root), 6);
        // The session the commands run in has them so.
        let store = open_store(&root, &root.join("files")).unwrap();
        let s = session(&store, &root, Default::default());
        assert_eq!((s.clock.first_day, s.prefs.first_day), (6, 6));
        drop((s, store));
        std::fs::write(root.join("ui.json"), r#"{"prefs": {"firstDay": 9}}"#).unwrap();
        assert_eq!(saved_first_day(&root), 0, "not a weekday");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An organisation's own Microsoft registration (issue #245) is a way to sign in, so `add
    /// --oauth microsoft` is offered where the organisation's profile gives the only one.
    #[test]
    fn an_organisations_microsoft_registration_is_offered() {
        let root = std::env::temp_dir().join(format!("mailcraft-cli-org-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let profile = json!({"accounts": {"domains": ["contoso.example"], "microsoft": {"clientId": "0f1e"}}});
        let org = mailcraft_engine::policy::Organisation::from_sources(vec![("test".into(), profile, true)]);
        let store = open_store(&root, &root.join("files")).unwrap();
        let s = session(&store, &root, org);
        assert!(s.oauth_available.iter().any(|p| p == "microsoft"), "{:?}", s.oauth_available);
        drop((s, store));
        let _ = std::fs::remove_dir_all(&root);
    }
    use mailcraft_engine::model::job::Op;
    use mailcraft_engine::model::{Flag, MessageKey};

    fn args(a: &[&str]) -> Args {
        Args { rest: a.iter().map(|s| s.to_string()).collect() }
    }

    /// What's printed can't drive the terminal: an escape (colours, the window's title, clearing
    /// the screen), a bell, a lone carriage return (which rewrote the start of a From line) and
    /// C1's one-byte escape are shown as escapes; text, line ends (CRLF too) and tabs as they are.
    #[test]
    fn printed_text_cant_drive_the_terminal() {
        assert_eq!(printable("Re: Quarterly figures, 2026 \u{2014} Zoë"), "Re: Quarterly figures, 2026 \u{2014} Zoë");
        assert_eq!(printable("one\ntwo\r\nthree\tfour"), "one\ntwo\r\nthree\tfour");
        assert_eq!(printable("\u{1b}]0;pwned\u{7}\u{1b}[31mred"), "\\u{1b}]0;pwned\\u{7}\\u{1b}[31mred");
        assert_eq!(printable("Riley\rSpoofed"), "Riley\\rSpoofed");
        assert_eq!(printable("a\u{9b}2Jb\u{7f}c\0d"), "a\\u{9b}2Jb\\u{7f}c\\u{0}d");
        assert_eq!(printable("ends with\r"), "ends with\\r");
    }

    /// Every option the CLI reads is in the help it prints (`--jmap`, `--cc` and `--timeout`
    /// weren't).
    #[test]
    fn the_help_names_every_option() {
        let help = include_str!("help.txt");
        for name in OPTIONS.iter().chain(&SWITCHES) {
            assert!(name.len() <= 2 || help.contains(name), "{name} isn't in help.txt");
        }
    }

    /// A switch anywhere takes no value; an option given none is said; a number that isn't one
    /// is an error rather than the default.
    #[test]
    fn options_and_switches_are_told_apart() {
        let a = args(&["source", "--headers", "a1:1:7:INBOX"]);
        assert_eq!((a.positional(0).as_deref(), a.positional(1).as_deref(), a.flag("--headers")), (Some("source"), Some("a1:1:7:INBOX"), true));
        let a = args(&["send", "--checked", "--to", "zoe@studio.example", "--body", "-- Riley"]);
        assert!(a.check().is_ok());
        assert_eq!((a.opt("--to").as_deref(), a.opt("--body").as_deref(), a.flag("--checked")), (Some("zoe@studio.example"), Some("-- Riley"), true));
        assert_eq!(args(&["send", "--to", "--subject", "x"]).check(), Err("--to needs a value".into()));
        assert_eq!(args(&["list", "--limit"]).check(), Err("--limit needs a value".into()));
        assert_eq!(args(&["send", "--to", "--checked"]).check(), Err("--to needs a value".into()));
        assert_eq!(args(&["list", "--limit", "5"]).number("--limit", 30), Ok(5));
        assert_eq!(args(&["list"]).number("--limit", 30), Ok(30));
        assert!(args(&["list", "--limit", "two"]).number("--limit", 30).is_err());
    }

    /// A value is the word after its option, whatever it starts with: one that began with two
    /// dashes and a letter was refused as an option without a value. The switches for the help
    /// take none, and an option the CLI doesn't have is said.
    #[test]
    fn a_value_may_start_with_dashes() {
        let a = args(&["send", "--to", "zoe@studio.example", "--subject", "--force is deprecated", "--body", "--Riley"]);
        assert_eq!(a.check(), Ok(()));
        assert_eq!((a.opt("--subject").as_deref(), a.opt("--body").as_deref()), (Some("--force is deprecated"), Some("--Riley")));
        assert_eq!((a.positional(0).as_deref(), a.positional(1)), (Some("send"), None));
        let a = args(&["search", "--data", "--mine", "from:zoe"]);
        assert_eq!((a.check(), a.opt("--data").as_deref(), a.positional(1).as_deref()), (Ok(()), Some("--mine"), Some("from:zoe")));
        for help in ["--help", "-h"] {
            let a = args(&[help]);
            assert_eq!((a.check(), a.flag(help), a.positional(0)), (Ok(()), true, None));
        }
        assert_eq!(args(&["list", "--limt", "5"]).check(), Err("no option --limt (see --help)".into()));
    }

    /// Every option the CLI reads is one `check` knows, with or without a value.
    #[test]
    fn every_option_read_is_known() {
        for src in [include_str!("main.rs"), include_str!("commands.rs"), include_str!("commands/send.rs")] {
            for (i, _) in src.match_indices("opt(\"--").chain(src.match_indices("number(\"--")).chain(src.match_indices("flag(\"--")) {
                let name: String = src[i..].chars().skip_while(|c| *c != '-').take_while(|c| *c == '-' || c.is_ascii_alphanumeric()).collect();
                assert!(is_known(&name), "{name} isn't in OPTIONS or SWITCHES");
                assert_eq!(src[i..].starts_with("flag("), SWITCHES.contains(&name.as_str()), "{name}");
            }
        }
    }

    /// A change made with `run` waits for `sync` instead of being dropped.
    #[test]
    fn changes_made_with_run_are_kept_for_sync() {
        let dir = std::env::temp_dir().join(format!("mailcraft-cli-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::open(&dir).unwrap();
        let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 7 };
        let op = Op::SetFlag { keys: vec![key], flag: Flag::Flagged, on: true };
        let jobs = vec![Job::Apply { account: "a1".into(), op: op.clone() }, Job::SyncAll { account: "a1".into() }];
        assert_eq!(keep_changes(&store, jobs).unwrap(), (1, 1));
        assert_eq!(store.load_ops("a1").unwrap(), vec![op]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app on the folder layout of the data folder: the CLI brings none of its folders into
    /// data files, and says to close MailCraft.
    #[test]
    fn folders_the_app_has_open_say_to_close_it() {
        use mailcraft_engine::model::AccountConfig;
        let dir = std::env::temp_dir().join(format!("mailcraft-cli-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = Store::open_alone(&dir).unwrap();
        app.save_accounts(&[AccountConfig { id: "a1".into(), email: "zoe@studio.example".into(), ..Default::default() }]).unwrap();
        let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 1, uid: 1 };
        app.write_body(&key, b"Subject: one\r\n\r\nbody").unwrap();
        let e = open_store(&dir, &dir.join("Files")).unwrap_err();
        assert!(e.ends_with("open in another copy of MailCraft: close MailCraft first"), "{e}");
        assert!(dir.join("a1").is_dir(), "the app's folder stays");
        drop(app);
        let s = open_store(&dir, &dir.join("Files")).unwrap();
        assert_eq!(s.read_body(&key).unwrap(), b"Subject: one\r\n\r\nbody");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
