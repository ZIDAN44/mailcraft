//! Who is signed in to this computer, for a profile that presets their account from it (issue
//! #478): the login name and, where the system has one, the full name. Asked only when a profile
//! names them, or (Linux) has a folder of people's own files. From the system, never from
//! `$USER`, which whoever starts MailCraft may set.

/// The login name.
#[cfg(windows)]
pub(super) fn login() -> Option<String> {
    // Windows' own answer for this process: `Volatile Environment` in the registry is theirs to
    // change, as `%USERNAME%` is.
    clean(&winsafe::GetUserName().ok()?)
}

/// The full name of `login`: the one Windows shows as they sign in, while it's theirs.
#[cfg(windows)]
pub(super) fn full_name(login: &str) -> Option<String> {
    let k = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\LogonUI").ok()?;
    let who = k.get_string("LastLoggedOnSAMUser").ok()?;
    let theirs = who.rsplit('\\').next().is_some_and(|u| u.eq_ignore_ascii_case(login));
    clean(&k.get_string("LastLoggedOnDisplayName").ok().filter(|_| theirs)?)
}

#[cfg(unix)]
pub(super) fn login() -> Option<String> {
    clean(&run("id", &["-un"])?)
}

/// The full name of `login`, from the system's list of users (a directory's among them).
#[cfg(unix)]
pub(super) fn full_name(login: &str) -> Option<String> {
    if cfg!(target_os = "macos") {
        return clean(&run("id", &["-F"])?);
    }
    in_passwd(&run("getent", &["passwd", login])?)
}

#[cfg(not(any(unix, windows)))]
pub(super) fn login() -> Option<String> {
    None
}

#[cfg(not(any(unix, windows)))]
pub(super) fn full_name(_: &str) -> Option<String> {
    None
}

/// What the system's own `program` answers: from the folders only an administrator writes to.
#[cfg(unix)]
fn run(program: &str, args: &[&str]) -> Option<String> {
    let path = ["/usr/bin", "/bin", "/run/current-system/sw/bin"].iter().map(|d| std::path::Path::new(d).join(program)).find(|p| p.exists())?;
    let out = std::process::Command::new(path).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The name in a `passwd` line: its fifth field, up to the comma an office and phones follow.
#[cfg(any(unix, test))]
fn in_passwd(line: &str) -> Option<String> {
    clean(line.lines().next()?.split(':').nth(4)?.split(',').next()?)
}

/// A name on one line, `None` for none.
#[cfg(any(unix, windows, test))]
fn clean(s: &str) -> Option<String> {
    let s: String = s.trim().chars().filter(|c| !c.is_control()).take(200).collect();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_name_is_the_passwd_lines() {
        assert_eq!(in_passwd("zoe:x:1001:1001:Zoe Park,Room 4,555:/home/zoe:/bin/sh\n").as_deref(), Some("Zoe Park"));
        assert_eq!(in_passwd("zoe:x:1001:1001::/home/zoe:/bin/sh"), None);
        assert_eq!(in_passwd(""), None);
    }

    /// Whoever runs the tests has a login name on every system MailCraft runs on.
    #[test]
    fn whoever_is_signed_in_has_a_login_name() {
        let login = login();
        assert!(login.as_deref().is_some_and(|l| !l.contains(['\\', '/'])), "{login:?}");
    }
}
