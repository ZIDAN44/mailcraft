//! MailCraft as the mail app Word, Excel and other Windows programs send files with (issue #409).
//!
//! The installer registers MailCraft among the computer's mail apps, with the DLL those programs
//! load (`crates/mapi`), and makes it no one's choice. Which one is used is the user's, under
//! `HKCU\Software\Clients\Mail`, and the computer's where the user has none there (or one that's
//! gone: MailCraft uninstalled leaves nothing to put right). File › Options › General sets it, no
//! administrator needed. Links and files are another choice, Windows' own (Settings › Default
//! apps).

#[cfg(windows)]
pub(crate) use system::{offered, on, set};

/// Only Windows has it.
#[cfg(not(windows))]
pub(crate) fn offered(_portable: bool) -> bool {
    false
}

#[cfg(not(windows))]
pub(crate) fn on() -> bool {
    false
}

#[cfg(not(windows))]
pub(crate) fn set(_on: bool) -> Result<(), String> {
    Err("only Windows has this".into())
}

#[cfg(windows)]
mod system {
    use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

    /// The mail apps; the key's own value names the one used.
    const CLIENTS: &str = r"Software\Clients\Mail";
    /// MailCraft's key there, as the installer and `crates/mapi` name it.
    const NAME: &str = "MailCraft";
    /// The value in `HKCU\Software\MailCraft` with the user's choice before MailCraft.
    const BEFORE: &str = "MailAppBefore";
    const OWN: &str = r"Software\MailCraft";

    /// Whether this is the MailCraft those programs would start: the installed one, its DLL
    /// registered.
    pub(crate) fn offered(portable: bool) -> bool {
        let client = format!(r"{CLIENTS}\{NAME}");
        let registered = [CURRENT_USER, LOCAL_MACHINE].into_iter().find_map(|root| root.open(&client).and_then(|k| k.get_string("Program")).ok());
        let same = |program: String| {
            let (a, b) = (std::fs::canonicalize(program).ok()?, std::env::current_exe().and_then(std::fs::canonicalize).ok()?);
            Some(a == b)
        };
        !portable && registered.and_then(same) == Some(true)
    }

    /// Whether the user's programs send with MailCraft: the user's choice, else the computer's.
    pub(crate) fn on() -> bool {
        let chosen = |root: &Key| root.open(CLIENTS).and_then(|k| k.get_string("")).ok().filter(|c| !c.is_empty());
        chosen(CURRENT_USER).or_else(|| chosen(LOCAL_MACHINE)).is_some_and(|c| c.eq_ignore_ascii_case(NAME))
    }

    /// The user's programs made to send with MailCraft, or as they did before.
    pub(crate) fn set(on: bool) -> Result<(), String> {
        set_in(CURRENT_USER, on).map_err(|e| e.to_string())
    }

    /// [`set`], in the user's settings `user`. Turned off, the choice before MailCraft is put back,
    /// or none (the computer's then); a choice made elsewhere since is left as it is.
    pub(super) fn set_in(user: &Key, on: bool) -> windows_registry::Result<()> {
        let clients = user.create(CLIENTS)?;
        let own = user.create(OWN)?;
        let chosen = clients.get_string("").ok().filter(|c| !c.is_empty());
        let ours = chosen.as_ref().is_some_and(|c| c.eq_ignore_ascii_case(NAME));
        match (on, ours) {
            (true, false) => {
                match chosen {
                    Some(before) => own.set_string(BEFORE, before)?,
                    None => forget(&own, BEFORE)?,
                }
                clients.set_string("", NAME)
            }
            (false, true) => {
                match own.get_string(BEFORE) {
                    Ok(before) => clients.set_string("", before)?,
                    Err(_) => forget(&clients, "")?,
                }
                forget(&own, BEFORE)
            }
            _ => Ok(()),
        }
    }

    /// A value taken away: none there is fine.
    fn forget(key: &Key, name: &str) -> windows_registry::Result<()> {
        match key.remove_value(name) {
            Err(_) if key.get_value(name).is_err() => Ok(()),
            r => r,
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::system::set_in;

    /// The user's choice becomes MailCraft and goes back to what it was; one made elsewhere
    /// meanwhile stays. In a key of the test's own.
    #[test]
    fn the_choice_before_mailcraft_comes_back() {
        let path = format!(r"Software\MailCraft-test-{}", std::process::id());
        let user = windows_registry::CURRENT_USER.create(&path).unwrap();
        let clients = user.create(r"Software\Clients\Mail").unwrap();
        let chosen = || clients.get_string("").ok();
        set_in(&user, false).unwrap();
        assert_eq!(chosen(), None, "off already");
        set_in(&user, true).unwrap();
        set_in(&user, true).unwrap();
        assert_eq!(chosen().as_deref(), Some("MailCraft"));
        set_in(&user, false).unwrap();
        assert_eq!(chosen(), None, "none before: the computer's again");
        clients.set_string("", "Other Mail").unwrap();
        set_in(&user, true).unwrap();
        set_in(&user, true).unwrap();
        set_in(&user, false).unwrap();
        assert_eq!(chosen().as_deref(), Some("Other Mail"));
        set_in(&user, true).unwrap();
        clients.set_string("", "Newer Mail").unwrap();
        set_in(&user, false).unwrap();
        assert_eq!(chosen().as_deref(), Some("Newer Mail"), "chosen since");
        windows_registry::CURRENT_USER.remove_tree(&path).unwrap();
    }
}
