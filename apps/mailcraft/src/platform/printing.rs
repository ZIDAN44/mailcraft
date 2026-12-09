//! A PDF MailCraft made, handed to the system's printing (issue #329), where the system has a
//! way there that needs no code of MailCraft's own outside Rust's safety:
//!
//! - Linux and the BSDs: Print opens the desktop's print dialog through the print portal
//!   (`org.freedesktop.portal.Print`: GNOME's, KDE's, and a Flatpak's only way to a printer).
//!   Quick print goes to the default printer with CUPS' `lp`; where there's none (a Flatpak), the
//!   portal, which asks.
//! - macOS: Quick print goes to the default printer with `lp` (CUPS is part of macOS). Print
//!   opens the PDF in Preview, whose Print is the system's panel: the panel from MailCraft itself
//!   is AppKit's print operation, which its Rust bindings reach only through `unsafe`.
//! - Windows: Quick print runs the print command the PDF's app registers with Windows (its
//!   `shell\print\command`), as Explorer's Print does. Edge, Windows' own PDF viewer, registers
//!   none: then, as for Print, the PDF opens in the viewer. Windows' print dialog and its printing
//!   (GDI, XPS) are calls the `windows` crate leaves `unsafe`.

use std::path::Path;

use mailcraft_ui_egui::Printed;

/// Opens a file in the system's app for it (the PDF viewer, when the print portal fails later).
pub(crate) type Viewer = fn(&std::ffi::OsStr) -> Result<(), String>;

/// Print `path` (`title` its name for the printer): at once on the default printer (`quick`),
/// else through the system's dialog.
pub(crate) fn print_pdf(path: &Path, title: &str, quick: bool, viewer: Viewer) -> Result<Printed, String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if quick {
            match lp(path) {
                Err(LpError::Missing) => {}
                done => return done.map(|()| Printed::Sent).map_err(|e| e.to_string()),
            }
        }
        Ok(portal::print(path, title, !quick, viewer))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (title, viewer);
        if !quick {
            return Ok(Printed::NotHere);
        }
        lp(path).map(|()| Printed::Sent).map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    {
        let _ = (title, viewer);
        if !quick {
            return Ok(Printed::NotHere);
        }
        windows_verb::print(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, title, quick, viewer);
        Ok(Printed::NotHere)
    }
}

/// Why `lp` didn't take a file.
#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
enum LpError {
    /// There's no `lp` (no CUPS, or a sandbox without it).
    Missing,
    /// It didn't answer in time.
    Slow,
    /// It refused, saying this (`lp: Error - No default destination.`).
    Refused(String),
}

#[cfg(unix)]
impl std::fmt::Display for LpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LpError::Missing => f.write_str("there's no lp"),
            LpError::Slow => f.write_str("the printing system didn't answer"),
            LpError::Refused(e) => f.write_str(e),
        }
    }
}

/// How long `lp` has to take a file: it hands it to the printing system and returns.
#[cfg(unix)]
const LP_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// `path` to the default printer with CUPS' `lp` (`lp -- file`).
#[cfg(unix)]
fn lp(path: &Path) -> Result<(), LpError> {
    lp_with("lp", path)
}

/// [`lp`] with the program `program`.
#[cfg(unix)]
fn lp_with(program: &str, path: &Path) -> Result<(), LpError> {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    let mut child = match Command::new(program).arg("--").arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(LpError::Missing),
        Err(e) => return Err(LpError::Refused(e.to_string())),
    };
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < LP_WAIT => std::thread::sleep(std::time::Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(LpError::Slow);
            }
            Err(e) => return Err(LpError::Refused(e.to_string())),
        }
    };
    if status.success() {
        return Ok(());
    }
    // What it said, a line or two of it.
    let mut said = String::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = (&mut err).take(2048).read_to_string(&mut said);
    }
    let said = said.lines().map(str::trim).filter(|l| !l.is_empty()).take(2).collect::<Vec<_>>().join(" ");
    Err(LpError::Refused(if said.is_empty() { status.to_string() } else { said }))
}

/// The desktop's print dialog, through the print portal.
#[cfg(all(unix, not(target_os = "macos")))]
mod portal {
    use std::collections::HashMap;
    use std::path::Path;

    use futures_lite::StreamExt as _;
    use mailcraft_ui_egui::Printed;
    use zbus::{OwnedVariant, Variant};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const DESKTOP: &str = "/org/freedesktop/portal/desktop";
    const PRINT: &str = "org.freedesktop.portal.Print";

    /// `path` handed to the print portal, its dialog first (`ask`; without, the portal asks
    /// anyway, as it decides): on a thread of its own, as the dialog waits for the user. Where
    /// there's no session bus or no print portal, [`Printed::NotHere`].
    ///
    /// The thread makes the connection and asks for the portal while this one waits for the
    /// answer: zbus 6 drives a connection inside `block_on`, so it's made, used and dropped in
    /// the one `block_on` of the thread that prints.
    pub(super) fn print(path: &Path, title: &str, ask: bool, viewer: super::Viewer) -> Printed {
        let (title, path) = (title.to_string(), path.to_path_buf());
        let (found, here) = std::sync::mpsc::channel();
        let job = move || {
            let printed = zbus::block_on(async {
                let Some(conn) = portal().await else { return Ok(()) };
                let Ok(file) = std::fs::File::open(&path) else { return Ok(()) };
                let _ = found.send(());
                run(&conn, &file, &title, ask).await
            });
            if let Err(e) = printed {
                log::warn!("printing: the print portal failed ({e}); the PDF is opened to print from the viewer");
                let _ = viewer(path.as_os_str());
            }
        };
        match std::thread::Builder::new().name("mailcraft-print".into()).spawn(job) {
            // Nothing sent (no portal, no file): the sender is dropped, and it's not here.
            Ok(_) if here.recv().is_ok() => Printed::Asked,
            _ => Printed::NotHere,
        }
    }

    /// The session bus, where it has a print portal (its version says so).
    async fn portal() -> Option<zbus::Connection> {
        let Ok(conn) = zbus::connection::Builder::session().method_timeout(std::time::Duration::from_secs(5)).build().await else {
            log::info!("printing: no session bus, so no print portal");
            return None;
        };
        let version = conn.call_method(Some(PORTAL), DESKTOP, Some("org.freedesktop.DBus.Properties"), "Get", &(PRINT, "version")).await;
        if let Err(e) = version {
            log::info!("printing: no print portal ({e})");
            return None;
        }
        Some(conn)
    }

    /// The dialog (`ask`), then the file to the printer with what was chosen in it.
    async fn run(conn: &zbus::Connection, file: &std::fs::File, title: &str, ask: bool) -> zbus::Result<()> {
        let empty: HashMap<&str, Variant<'_>> = HashMap::new();
        let mut token = None;
        if ask {
            let (handle, answers) = listen(conn).await?;
            let options = HashMap::from([("handle_token", Variant::from(handle))]);
            conn.call_method(Some(PORTAL), DESKTOP, Some(PRINT), "PreparePrint", &("", title, &empty, &empty, options)).await?;
            let (answer, results) = answer(answers).await?;
            // 1: cancelled, 2: ended otherwise; nothing to print.
            if answer != 0 {
                return Ok(());
            }
            token = results.get("token").and_then(|t| t.downcast_ref::<u32>().ok());
        }
        let (handle, answers) = listen(conn).await?;
        let mut options = HashMap::from([("handle_token", Variant::from(handle))]);
        if let Some(t) = token {
            options.insert("token", Variant::U32(t));
        }
        let fd = zbus::Fd::from(file);
        conn.call_method(Some(PORTAL), DESKTOP, Some(PRINT), "Print", &("", title, fd, options)).await?;
        let (answer, _) = answer(answers).await?;
        log::info!("printing: the print portal answered {answer}");
        Ok(())
    }

    /// A request's token, and its answer listened for: before the call, so it can't be missed
    /// (the portal's Request object, at a path made of the caller's name and the token).
    async fn listen(conn: &zbus::Connection) -> zbus::Result<(String, zbus::MessageStream)> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let token = format!("mailcraft{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.portal.Request")
            .member("Response")
            .path(request_path(conn, &token))
            .build()?;
        Ok((token, zbus::MessageStream::for_match_rule(rule, conn, std::num::NonZeroUsize::new(4)).await?))
    }

    /// Where the portal puts the Request object of the call with `token`.
    fn request_path(conn: &zbus::Connection, token: &str) -> String {
        let sender = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
        format!("{DESKTOP}/request/{sender}/{token}")
    }

    /// Hand-run on a desktop with a print portal: its dialog opens for a moment (it's closed
    /// again), and the Request object it answers on is where MailCraft listens (`cargo test -p
    /// mailcraft --bin mailcraft the_print_portal -- --ignored`).
    #[test]
    #[ignore = "opens the desktop's print dialog"]
    fn the_print_portal_answers_where_mailcraft_listens() {
        zbus::block_on(async {
            let conn = zbus::Connection::session().await.expect("a session bus");
            let (token, _answers) = listen(&conn).await.unwrap();
            let empty: HashMap<&str, Variant<'_>> = HashMap::new();
            let options = HashMap::from([("handle_token", Variant::from(token.clone()))]);
            let reply =
                conn.call_method(Some(PORTAL), DESKTOP, Some(PRINT), "PreparePrint", &("", "MailCraft", &empty, &empty, options)).await.unwrap();
            let handle: zbus::OwnedObjectPath = reply.body().deserialize().unwrap();
            assert_eq!(handle.as_str(), request_path(&conn, &token));
            std::thread::sleep(std::time::Duration::from_secs(3));
            conn.call_method(Some(PORTAL), handle.as_str(), Some("org.freedesktop.portal.Request"), "Close", &()).await.unwrap();
        });
    }

    /// The answer a request sends: 0 done, 1 cancelled, 2 otherwise; and what it says.
    async fn answer(mut answers: zbus::MessageStream) -> zbus::Result<(u32, HashMap<String, OwnedVariant>)> {
        if let Some(msg) = answers.next().await {
            return msg?.body().deserialize::<(u32, HashMap<String, OwnedVariant>)>();
        }
        Err(zbus::Error::Failure("the print portal didn't answer".into()))
    }
}

/// The print command the PDF's app gives Windows, run as Explorer's Print runs it.
#[cfg(windows)]
mod windows_verb {
    use std::path::Path;

    use mailcraft_ui_egui::Printed;
    use winsafe::{HKEY, RegistryValue, co};

    /// `path` printed with its app's print command: [`Printed::NotHere`] where it has none.
    pub(super) fn print(path: &Path) -> Result<Printed, String> {
        let ext = path.extension().and_then(|e| e.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
        let Some(command) = print_command(&ext) else { return Ok(Printed::NotHere) };
        let Some((program, args)) = split(&command, &path.to_string_lossy()) else { return Ok(Printed::NotHere) };
        use std::os::windows::process::CommandExt as _;
        std::process::Command::new(program).raw_arg(args).spawn().map(|_| Printed::Sent).map_err(|e| e.to_string())
    }

    fn text(v: winsafe::SysResult<RegistryValue>) -> Option<String> {
        match v.ok()? {
            RegistryValue::Sz(s) => Some(s),
            RegistryValue::ExpandSz(s) => winsafe::ExpandEnvironmentStrings(&s).ok(),
            _ => None,
        }
    }

    /// The print command of the app files ending `ext` open in: the one the user chose, else
    /// (none chosen) the one registered for them. Another app's is never run in its place, as
    /// Explorer offers no Print then.
    fn print_command(ext: &str) -> Option<String> {
        let chosen = text(HKEY::CURRENT_USER.RegGetValue(
            Some(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice")),
            Some("ProgId"),
            co::RRF::RT_ANY,
        ));
        let app = chosen.or_else(|| text(HKEY::CLASSES_ROOT.RegGetValue(Some(ext), None, co::RRF::RT_ANY)))?;
        if app.trim().is_empty() || app.contains(['\\', '/']) {
            return None;
        }
        text(HKEY::CLASSES_ROOT.RegGetValue(Some(&format!(r"{app}\shell\print\command")), None, co::RRF::RT_ANY))
    }

    /// A command line from the registry (`"C:\…\App.exe" /p /h "%1"`) as its program and its
    /// arguments, the file in place of `%1` or `%L` (after them when the line names neither).
    pub(super) fn split(command: &str, file: &str) -> Option<(String, String)> {
        let command = command.trim();
        let (program, rest) = match command.strip_prefix('"') {
            Some(quoted) => {
                let end = quoted.find('"')?;
                (quoted.get(..end)?, quoted.get(end + 1..)?)
            }
            None => command.split_once(char::is_whitespace).unwrap_or((command, "")),
        };
        if program.trim().is_empty() {
            return None;
        }
        // In one pass: a `%1` in the file's own name (`50%1 off.pdf`) stays as it is. What else
        // a verb's line may name (`%*`, the other files) is none here.
        let (mut args, mut named) = (String::new(), false);
        let mut chars = rest.trim().chars().peekable();
        while let Some(c) = chars.next() {
            match (c, chars.peek()) {
                ('%', Some('1' | 'L' | 'l')) => {
                    chars.next();
                    args.push_str(file);
                    named = true;
                }
                ('%', Some('*')) => {
                    chars.next();
                }
                _ => args.push(c),
            }
        }
        if !named {
            args = format!("{args} \"{file}\"");
        }
        Some((program.to_string(), args.trim().to_string()))
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn a_print_command_reads_as_its_program_and_arguments() {
        use super::windows_verb::split;
        let file = r"C:\Temp\print\Summit.pdf";
        assert_eq!(
            split(r#""C:\Program Files\PDF Reader\Reader.exe" /p /h "%1""#, file),
            Some((r"C:\Program Files\PDF Reader\Reader.exe".into(), format!(r#"/p /h "{file}""#)))
        );
        assert_eq!(
            split(r#"C:\Tools\reader.exe -print-to-default "%1" %*"#, file),
            Some((r"C:\Tools\reader.exe".into(), format!(r#"-print-to-default "{file}""#)))
        );
        assert_eq!(split(r"C:\Tools\viewer.exe", file), Some((r"C:\Tools\viewer.exe".into(), format!(r#""{file}""#))));
        // A name with what the line's own words look like is the name.
        let odd = r"C:\Temp\print\50%1 off %L.pdf";
        assert_eq!(split(r#""C:\A.exe" /p "%1""#, odd), Some((r"C:\A.exe".into(), format!(r#"/p "{odd}""#))));
        assert_eq!(split(r#""C:\unterminated"#, file), None);
        assert_eq!(split("  ", file), None);
    }

    /// A file with no app to print it: nothing run, and the viewer to fall back on.
    #[cfg(windows)]
    #[test]
    fn a_file_no_app_prints_is_not_printed_here() {
        let dir = std::env::temp_dir().join(format!("mailcraft-print-verb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.mailcraft-no-such-kind");
        std::fs::write(&path, b"%PDF-1.7").unwrap();
        let viewer: super::Viewer = |_| Err("not here".into());
        assert_eq!(super::print_pdf(&path, "x", true, viewer), Ok(mailcraft_ui_egui::Printed::NotHere));
        assert_eq!(super::print_pdf(&path, "x", false, viewer), Ok(mailcraft_ui_egui::Printed::NotHere));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `lp`'s answers as Quick print takes them: none there, a refusal with its words, a print.
    #[cfg(unix)]
    #[test]
    fn lp_answers() {
        use super::{LpError, lp_with};
        let file = std::path::Path::new("/dev/null");
        assert_eq!(lp_with("mailcraft-no-such-lp", file), Err(LpError::Missing));
        assert_eq!(lp_with("true", file), Ok(()));
        assert!(matches!(lp_with("false", file), Err(LpError::Refused(_))));
        // A refusal says what it said.
        let dir = std::env::temp_dir().join(format!("mailcraft-lp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("lp");
        std::fs::write(&fake, "#!/bin/sh\necho 'lp: Error - No default destination.' >&2\nexit 1\n").unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(lp_with(&fake.to_string_lossy(), file), Err(LpError::Refused("lp: Error - No default destination.".into())));
        let _ = std::fs::remove_dir_all(dir);
    }
}
