//! A portable copy's sign-ins (issue #260). A copy carried from computer to computer holds
//! passwords in memory, so a copied folder carries none and a borrowed computer keeps none (issue
//! #4), and each start asks. Asked, the user can have one kept on this computer: that account's
//! sign-in then goes to this computer's keychain too, under the portable copy's own service
//! ([`super::Keychain::PORTABLE`]), and the next start here finds it there. Another computer's
//! keychain hasn't it, so there it's asked for again. Nothing of it is written in the portable
//! folder, not even that it's kept: the keychain says.
//!
//! What's chosen is the account's sign-in (its password, or a browser sign-in's token). Its other
//! secrets (an outgoing or calendar server's own password, its certificates' keys) stay in
//! memory, as before. An LDAP directory's sign-in is a secret under the directory's own id
//! (issue #536), and the same choice is made for it.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mailcraft_engine::model::AccountConfig;
use mailcraft_net::worker::{Credentials, MemoryCredentials};

/// Sign-ins in memory, and in `kept` (this computer's keychain) for the accounts asked for.
pub struct Remembering {
    memory: MemoryCredentials,
    kept: Arc<dyn Credentials>,
    /// The accounts whose sign-in is kept in `kept`: chosen, or found there.
    remembered: Mutex<HashSet<String>>,
}

impl Remembering {
    pub fn new(kept: Arc<dyn Credentials>) -> Remembering {
        Remembering { memory: MemoryCredentials::default(), kept, remembered: Mutex::default() }
    }

    /// The accounts kept, held while the keychain is asked or changed: the account's thread
    /// keeping a password and the pool's turning keeping off can't cross (an entry written just
    /// after it was forgotten would stay with nothing knowing of it). The keychain takes one call
    /// at a time anyway (`secrets.rs`).
    fn ids(&self) -> MutexGuard<'_, HashSet<String>> {
        self.remembered.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether the secret `what` is a directory's sign-in ([`LdapDirectory::secret_name`]).
///
/// [`LdapDirectory::secret_name`]: mailcraft_engine::model::LdapDirectory::secret_name
fn sign_in(what: &str) -> bool {
    what.starts_with("ldap|")
}

impl Credentials for Remembering {
    fn get(&self, account: &AccountConfig) -> Option<String> {
        if let Some(p) = self.memory.get(account) {
            return Some(p);
        }
        // Not given since this copy started: kept on this computer, when that was asked.
        let mut ids = self.ids();
        let p = self.kept.get(account)?;
        ids.insert(account.id.clone());
        let _ = self.memory.set(account, &p);
        Some(p)
    }
    fn set(&self, account: &AccountConfig, password: &str) -> Result<(), String> {
        self.memory.set(account, password)?;
        let ids = self.ids();
        if ids.contains(&account.id) { self.kept.set(account, password) } else { Ok(()) }
    }
    fn delete(&self, account: &AccountConfig) {
        self.memory.delete(account);
        // Kept or not as far as this run knows: nothing of a removed account stays behind.
        let mut ids = self.ids();
        ids.remove(&account.id);
        self.kept.delete(account);
    }
    fn get_smtp(&self, account: &AccountConfig) -> Option<String> {
        self.memory.get_smtp(account)
    }
    fn set_smtp(&self, account: &AccountConfig, password: &str) -> Result<(), String> {
        self.memory.set_smtp(account, password)
    }
    fn delete_smtp(&self, account: &AccountConfig) {
        self.memory.delete_smtp(account);
    }
    fn get_secret(&self, account: &AccountConfig, what: &str) -> Option<String> {
        if let Some(s) = self.memory.get_secret(account, what) {
            return Some(s);
        }
        if !sign_in(what) {
            return None;
        }
        let mut ids = self.ids();
        let s = self.kept.get_secret(account, what)?;
        ids.insert(account.id.clone());
        let _ = self.memory.set_secret(account, what, &s);
        Some(s)
    }
    fn set_secret(&self, account: &AccountConfig, what: &str, secret: &str) -> Result<(), String> {
        self.memory.set_secret(account, what, secret)?;
        if !sign_in(what) {
            return Ok(());
        }
        let ids = self.ids();
        if ids.contains(&account.id) {
            return self.kept.set_secret(account, what, secret);
        }
        // Not to be kept, or no longer.
        self.kept.delete_secret(account, what);
        Ok(())
    }
    fn delete_secret(&self, account: &AccountConfig, what: &str) {
        self.memory.delete_secret(account, what);
        if sign_in(what) {
            let _ids = self.ids();
            self.kept.delete_secret(account, what);
        }
    }
    fn remember(&self, account: &AccountConfig, on: bool) {
        let mut ids = self.ids();
        if on {
            // The password given next goes there too.
            ids.insert(account.id.clone());
        } else {
            ids.remove(&account.id);
            self.kept.delete(account);
        }
    }
    fn remembered(&self, account: &AccountConfig) -> Option<bool> {
        Some(self.ids().contains(&account.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str) -> AccountConfig {
        AccountConfig { id: id.into(), username: format!("{id}@example.org"), ..AccountConfig::default() }
    }

    /// Issue #260, where a portable copy's secrets go: memory alone unless the account is to be
    /// kept on this computer, then the keychain too, found there at the next start; asked again
    /// and not kept, forgotten there; removed, gone. An outgoing server's password and other
    /// secrets stay in memory whatever is chosen.
    #[test]
    fn a_sign_in_goes_to_the_keychain_only_when_asked() {
        let keychain = Arc::new(MemoryCredentials::default());
        let a = account("a1");
        // As before: memory only, and the next start has nothing.
        let run = Remembering::new(keychain.clone());
        run.set(&a, "pw").unwrap();
        assert_eq!(run.get(&a).as_deref(), Some("pw"));
        assert_eq!(keychain.get(&a), None, "not in the keychain unless asked");
        assert_eq!(run.remembered(&a), Some(false));
        let run = Remembering::new(keychain.clone());
        assert_eq!(run.get(&a), None, "asked for at the next start");
        // Kept on this computer: the next start finds it, and says so.
        run.remember(&a, true);
        run.set(&a, "pw").unwrap();
        assert_eq!(keychain.get(&a).as_deref(), Some("pw"));
        let run = Remembering::new(keychain.clone());
        assert_eq!(run.remembered(&a), Some(false), "not known before it's looked for");
        assert_eq!(run.get(&a).as_deref(), Some("pw"));
        assert_eq!(run.remembered(&a), Some(true));
        // The server turned it down; given again and kept: replaced there.
        run.remember(&a, true);
        run.set(&a, "pw2").unwrap();
        assert_eq!(keychain.get(&a).as_deref(), Some("pw2"));
        // Given again and not kept: memory only, and the keychain's copy forgotten.
        run.remember(&a, false);
        run.set(&a, "pw3").unwrap();
        assert_eq!(keychain.get(&a), None);
        assert_eq!(run.get(&a).as_deref(), Some("pw3"));
        assert_eq!(Remembering::new(keychain.clone()).get(&a), None);
        // Another account's choice is its own; its other secrets stay in memory.
        let b = account("a2");
        run.remember(&b, true);
        run.set(&b, "b-pw").unwrap();
        run.set_smtp(&b, "smtp-pw").unwrap();
        run.set_secret(&b, "dav", "dav-pw").unwrap();
        assert_eq!(keychain.get(&b).as_deref(), Some("b-pw"));
        assert_eq!((keychain.get_smtp(&b), keychain.get_secret(&b, "dav")), (None, None));
        assert_eq!((run.get_smtp(&b).as_deref(), run.get_secret(&b, "dav").as_deref()), (Some("smtp-pw"), Some("dav-pw")));
        assert_eq!(run.remembered(&a), Some(false));
        // Removed: gone from both, and found nowhere at the next start.
        run.delete(&b);
        assert_eq!((run.get(&b), keychain.get(&b)), (None, None));
        assert_eq!(Remembering::new(keychain.clone()).get(&b), None);
        // Kept by an earlier run, removed before this one looked: gone too.
        keychain.set(&b, "old").unwrap();
        Remembering::new(keychain.clone()).delete(&b);
        assert_eq!(keychain.get(&b), None);
    }

    /// Issue #536: a directory's sign-in, the same choice as an account's; with the choice
    /// unmade, memory only.
    #[test]
    fn a_directorys_sign_in_goes_to_the_keychain_only_when_asked() {
        let keychain = Arc::new(MemoryCredentials::default());
        let (d, what) = (account("ldap-1"), "ldap|tls|ldap.studio.example|riley");
        let run = Remembering::new(keychain.clone());
        run.set_secret(&d, what, "pw").unwrap();
        assert_eq!((run.get_secret(&d, what).as_deref(), keychain.get_secret(&d, what)), (Some("pw"), None));
        run.remember(&d, true);
        run.set_secret(&d, what, "pw").unwrap();
        let run = Remembering::new(keychain.clone());
        assert_eq!(run.get_secret(&d, what).as_deref(), Some("pw"), "found at the next start");
        assert_eq!(run.remembered(&d), Some(true));
        // No longer kept: memory only, and the keychain's copy forgotten.
        run.remember(&d, false);
        run.set_secret(&d, what, "pw").unwrap();
        assert_eq!((run.get_secret(&d, what).as_deref(), keychain.get_secret(&d, what)), (Some("pw"), None));
        // Removed, though this run never looked: gone.
        keychain.set_secret(&d, what, "old").unwrap();
        Remembering::new(keychain.clone()).delete_secret(&d, what);
        assert_eq!(keychain.get_secret(&d, what), None);
    }

    /// Issue #260, on the real keychain: a portable copy's entry and an installed copy's for the
    /// same account (both number theirs `a1`, `a2`...) are apart; neither reads, overwrites nor
    /// removes the other's.
    #[cfg(windows)]
    #[test]
    fn a_portable_copys_entries_are_apart_from_an_installed_copys() {
        use super::super::Keychain;
        super::super::tests::remove_stopped_runs_entries();
        // Not the other keychain tests' account: they run at once in this process.
        let mut a = AccountConfig::guess("portable-test@contoso.example");
        a.id = format!("test-{}", std::process::id());
        let _cleanup = Cleanup(|| {
            Keychain::INSTALLED.delete(&a);
            Keychain::PORTABLE.delete(&a);
        });
        Keychain::INSTALLED.set(&a, "installed").unwrap();
        Keychain::PORTABLE.set(&a, "portable").unwrap();
        assert_eq!(Keychain::INSTALLED.get(&a).as_deref(), Some("installed"));
        assert_eq!(Keychain::PORTABLE.get(&a).as_deref(), Some("portable"));
        let portable = Remembering::new(Arc::new(Keychain::PORTABLE));
        portable.remember(&a, false);
        assert_eq!(Keychain::PORTABLE.get(&a), None);
        assert_eq!(Keychain::INSTALLED.get(&a).as_deref(), Some("installed"), "the installed copy's untouched");
        Keychain::PORTABLE.set(&a, "portable").unwrap();
        portable.delete(&a);
        assert_eq!((Keychain::PORTABLE.get(&a), Keychain::INSTALLED.get(&a).as_deref()), (None, Some("installed")));
    }

    /// Removes a keychain test's entries when it ends, failed or not.
    #[cfg(windows)]
    struct Cleanup<F: FnMut()>(F);

    #[cfg(windows)]
    impl<F: FnMut()> Drop for Cleanup<F> {
        fn drop(&mut self) {
            (self.0)()
        }
    }
}
