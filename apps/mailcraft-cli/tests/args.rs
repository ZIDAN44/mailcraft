//! The CLI's arguments as the system hands them over, and the app's settings it starts with.

#[path = "args/first_day.rs"]
mod first_day;

/// An argument that isn't Unicode (a file name in another encoding) panicked `std::env::args()`
/// before anything ran (WordCraft found); it's read lossily now.
#[test]
fn an_argument_that_isnt_unicode_doesnt_crash() {
    #[cfg(windows)]
    let odd = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[0x66, 0xD800, 0x67])
    };
    #[cfg(unix)]
    let odd = {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(vec![b'f', 0xff, b'g'])
    };
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).arg("--version").arg(odd).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("mailcraft"));
}

/// Output into a pipe closed early (`mailcraft-cli … | head`) is passed over: `println!` panicked
/// there.
#[test]
fn a_closed_pipe_doesnt_crash() {
    use std::process::{Command, Stdio};
    for _ in 0..5 {
        let mut child =
            Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).arg("--help").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        drop(child.stdout.take());
        let out = child.wait_with_output().unwrap();
        assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"), "{}", String::from_utf8_lossy(&out.stderr));
        // The help was on its way into the pipe, not an error about the arguments.
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
}

/// `--help` and `-h` print the help and succeed, without a data folder: they were refused as
/// options given no value.
#[test]
fn help_is_printed_when_asked_for() {
    for help in ["--help", "-h"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).arg(help).output().unwrap();
        assert!(out.status.success(), "{help}: {}", String::from_utf8_lossy(&out.stderr));
        assert!(String::from_utf8_lossy(&out.stdout).contains("mailcraft-cli [--data DIR] <command>"), "{help}");
        assert!(out.stderr.is_empty(), "{help}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

/// What the CLI prints can't drive the terminal (as figcraft's CLI found): an error that repeats
/// what it was given shows an escape in it as `\u{1b}`, never the byte itself. Mail it lists and
/// reads, folders' names and servers' errors go through the same printing.
#[test]
fn what_is_printed_cant_drive_the_terminal() {
    let data = std::env::temp_dir().join(format!("mailcraft-cli-printable-{}", std::process::id()));
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mailcraft-cli"))
        .arg("--data")
        .arg(&data)
        .args(["run", "mail.\u{1b}]0;pwned\u{7}\u{1b}[31mred", "{}"])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&data);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains('\u{1b}') && !err.contains('\u{7}'), "{err:?}");
    assert!(err.contains("\\u{1b}]0;pwned\\u{7}\\u{1b}[31mred"), "{err:?}");
}

/// Exchange Online through EWS, signing in with Microsoft through a client whose redirect isn't
/// this computer: `add` takes `--ews` and `--oauth`, and `test` shows the sign-in page to copy,
/// then asks for the address it ends on (again while what's pasted isn't one).
#[test]
fn an_ews_account_signs_in_with_a_pasted_address() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let data = std::env::temp_dir().join(format!("mailcraft-cli-ews-oauth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let cli = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_mailcraft-cli"));
        c.arg("--data").arg(&data);
        c.env("MAILCRAFT_MICROSOFT_CLIENT_ID", "00000000-1111-2222-3333-444444444444");
        c.env("MAILCRAFT_MICROSOFT_REDIRECT_URI", "https://login.example/nativeclient");
        c
    };
    let out = cli().args(["add", "--email", "riley@contoso.example", "--ews", "outlook.office365.com", "--oauth", "microsoft"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let added = String::from_utf8_lossy(&out.stdout);
    assert!(added.contains("https://outlook.office365.com/EWS/Exchange.asmx"), "{added}");
    let mut child = cli().args(["test", "--timeout", "30"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"not an address\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("redirect_uri=https%3A%2F%2Flogin.example%2Fnativeclient") && said.contains("EWS.AccessAsUser.All"), "{said}");
    assert!(said.matches("Paste that address here").count() == 2 && said.contains("no sign-in code") && said.contains("no address given"), "{said}");
    let _ = std::fs::remove_dir_all(&data);
}
