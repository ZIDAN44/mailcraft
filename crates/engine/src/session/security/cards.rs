//! Keys held where MailCraft can't read them: a smart card's (through its PKCS #11 module), or
//! the macOS Keychain's. The network layer looks for them ([`Job::FindHeldKeys`]); one chosen
//! becomes the account's certificate ([`Job::UseHeldKey`]), its key staying where it is.

use mailcraft_model::HeldKey;

use super::*;

/// The last look for held keys, and the modules this computer has (from the app).
#[derive(Clone, Debug, Default)]
pub struct CardSearch {
    /// The usual PKCS #11 modules installed here, the likeliest first.
    pub modules: Vec<String>,
    pub searching: bool,
    pub keys: Vec<HeldKey>,
    /// Those looked for sign in to a server: none of them is taken for mail.
    pub sign_in: bool,
    /// What each of `keys`' certificates says (`None`: it can't be read), read once as they
    /// came, not each time they're shown.
    infos: Vec<Option<smime::cert::CertInfo>>,
    pub error: Option<String>,
    /// The PIN the search logged in with, for the key chosen from it (memory only; its `Debug`
    /// form, as the rest's, never shows it).
    pin: Option<mailcraft_model::Secret>,
}

impl Session {
    /// The PKCS #11 modules installed on this computer (the app finds them).
    pub fn set_card_modules(&mut self, modules: Vec<String>) {
        self.cards.modules = modules;
    }

    pub fn card_search(&self) -> &CardSearch {
        &self.cards
    }
}

impl CardSearch {
    /// The search logged in to a card with a PIN.
    pub fn pin_given(&self) -> bool {
        self.pin.is_some()
    }

    /// The key found at `index`, with the PIN the search logged in with.
    pub(in crate::session) fn found(&self, index: usize) -> Option<(&HeldKey, Option<mailcraft_model::Secret>)> {
        self.keys.get(index).map(|k| (k, self.pin.clone()))
    }

    /// What the certificate of the key found at `index` says, when it can be read.
    pub fn info(&self, index: usize) -> Option<&smime::cert::CertInfo> {
        self.infos.get(index).and_then(Option::as_ref)
    }
}

/// What a look for certificates with their keys that found none says (the window says it in its
/// own words, as nothing found, not as a failure).
pub const NO_HELD_KEYS: &str = "no certificate with its key was found";

impl Session {
    /// Look for certificates with their keys: on the cards `module` sees (`pin` logs in), or
    /// with none, in the system's keychain. `sign_in`: those that sign in to a server, not
    /// those for mail.
    pub fn find_held_keys(&mut self, module: Option<String>, pin: Option<String>, sign_in: bool) -> CmdResult {
        let module = module.map(|m| m.trim().to_string());
        if module.as_deref() == Some("") {
            return Err(CmdError::Params("which module? (the .dll, .so or .dylib the card came with)".into()));
        }
        let pin = pin.filter(|p| !p.is_empty()).map(mailcraft_model::Secret);
        self.cards =
            CardSearch { modules: std::mem::take(&mut self.cards.modules), searching: true, sign_in, pin: pin.clone(), ..Default::default() };
        self.jobs.push(Job::FindHeldKeys { module, pin, sign_in });
        Ok(serde_json::json!({ "searching": true }))
    }

    /// Use the key found at `index` for `account`'s mail.
    pub fn use_held_key(&mut self, account: &str, index: usize) -> CmdResult {
        let config = self.config_of(account)?;
        let key = self
            .cards
            .keys
            .get(index)
            .filter(|_| !self.cards.sign_in)
            .cloned()
            .ok_or_else(|| CmdError::Params(format!("no certificate {index} was found")))?;
        let pin = self.cards.pin.clone();
        self.jobs.push(Job::UseHeldKey { account: config, at: key.at, cert: key.cert, pin });
        self.keys_coming.insert(account.to_string());
        Ok(serde_json::json!({ "using": key.label }))
    }

    pub(super) fn heard_held_keys(&mut self, keys: Vec<HeldKey>, error: Option<String>) {
        self.cards.searching = false;
        self.cards.error = error.or_else(|| keys.is_empty().then(|| NO_HELD_KEYS.to_string()));
        self.cards.infos = keys.iter().map(|k| smime::cert::info(&k.cert).ok()).collect();
        self.cards.keys = keys;
    }
}
