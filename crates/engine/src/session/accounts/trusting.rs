//! What an account trusts besides the authorities everyone does, as other mail apps let you
//! (issues #77 and #105): a mail server's certificate no authority vouches for, asked about once
//! and trusted by its fingerprint, and certificates imported from files (an authority a company
//! runs, or a server's own). For the account's mail servers only; the network layer says how far
//! (`net/src/stream/trust/own.rs`). A certificate made out to other names than the server's
//! (a domain's own name for its mail service's server, issue #402) has the servers the mail
//! service gives looked for, to change to where the certificate is for them: the connection is
//! then checked in full, and nothing needs trusting.

use super::*;
use mailcraft_model::ServerConfig;

fn dav_url_has_host(url: &str, host: &str) -> bool {
    let Some(origin) = mailcraft_model::site::origin_of(url) else { return false };
    let Some((_, authority)) = origin.split_once("://") else { return false };
    let authority_host = if authority.starts_with('[') {
        authority.strip_prefix('[').and_then(|value| value.split_once(']')).map_or(authority, |(host, _)| host)
    } else {
        authority.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(authority, |(host, _)| host)
    };
    let host = host.trim().trim_end_matches('.').trim_start_matches('[').trim_end_matches(']');
    authority_host.trim_end_matches('.').eq_ignore_ascii_case(host)
}

/// A certificate an account trusts, for showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedCertificate {
    /// Its SHA-256, in lower-case hex: what forgetting it names.
    pub fingerprint: String,
    /// Whom it's for, and who issued it, when it came from a file (one trusted when asked is
    /// known by its fingerprint alone).
    pub name: Option<(String, String)>,
    pub dav_host: Option<String>,
}

/// The servers an account's mail service gives, each where the certificate its server showed is
/// for it (issue #402).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderServers {
    pub imap: Option<ServerConfig>,
    pub pop: Option<ServerConfig>,
    pub smtp: Option<ServerConfig>,
}

impl ProviderServers {
    /// The account as it is with each of its servers named `host` changed to the mail
    /// service's own of that kind, or `None` when there's none to change to.
    pub fn applied(&self, config: &AccountConfig, host: &str) -> Option<AccountConfig> {
        let named = |s: &ServerConfig| s.host.trim().trim_end_matches('.').eq_ignore_ascii_case(host.trim().trim_end_matches('.'));
        let mut changed = config.clone();
        let mut any = false;
        if let Some(to) = self.imap.as_ref().filter(|_| named(&config.imap)) {
            changed.imap = to.clone();
            any = true;
        }
        if let (Some(to), Some(pop)) = (self.pop.as_ref(), changed.pop.as_mut())
            && named(pop)
        {
            *pop = to.clone();
            any = true;
        }
        if let Some(to) = self.smtp.as_ref().filter(|_| named(&config.smtp)) {
            changed.smtp = to.clone();
            any = true;
        }
        any.then_some(changed)
    }
}

impl Session {
    /// A connection was refused, of a `kind` that says a mail server showed a certificate no
    /// authority vouches for: the window is to ask about it, once for each certificate.
    pub(crate) fn note_untrusted_certificate(&mut self, account: &str, kind: &FailureKind) {
        let FailureKind::UntrustedCertificate(shown) = kind else { return };
        // Only a server's certificate, by its SHA-256, is asked about (and trusted).
        if shown.host.trim().is_empty() || !mailcraft_model::is_certificate_fingerprint(&shown.fingerprint) {
            return;
        }
        let mut shown = (**shown).clone();
        shown.host = shown.host.trim().trim_end_matches('.').to_ascii_lowercase();
        shown.fingerprint = shown.fingerprint.to_ascii_lowercase();
        // Made out to other names: the mail service's own servers are looked for, once.
        if !shown.dav && shown.other_names && shown.remote {
            self.find_provider_servers(account, &shown);
        }
        let key = (account.to_string(), shown.fingerprint.clone(), shown.dav.then(|| shown.host.clone()), shown.dav);
        if self.asked_certificate.len() < 64 && self.asked_certificate.insert(key) {
            self.ask_certificate.push((account.to_string(), shown));
        }
    }

    /// Look for the servers the account's mail service gives, for its server `shown.host`, whose
    /// certificate is made out to `shown.names`; once each while MailCraft runs.
    fn find_provider_servers(&mut self, account: &str, shown: &mailcraft_model::UntrustedCertificate) {
        let Ok(config) = self.mail_servers_of(account) else { return };
        self.look_for_provider_servers(account.to_string(), config.email, shown);
    }

    /// Look for the servers `email`'s mail service gives, for its server `shown.host`, kept under
    /// `key` (an account's id, or a check's); once each while MailCraft runs.
    pub(super) fn look_for_provider_servers(&mut self, key: String, email: String, shown: &mailcraft_model::UntrustedCertificate) {
        let slot = (key, shown.host.trim().to_ascii_lowercase());
        if self.provider_servers.contains_key(&slot) || self.provider_servers.len() >= 64 {
            return;
        }
        let account = slot.0.clone();
        self.provider_servers.insert(slot, None);
        let rules = self.discover_rules();
        let names = shown.names.iter().take(64).cloned().collect();
        self.push_job(mailcraft_model::Job::FindProviderServers { account, email, host: shown.host.clone(), names, rules });
    }

    /// The mail service's servers were looked for (issue #402).
    pub(crate) fn found_provider_servers(
        &mut self,
        account: String,
        host: String,
        imap: Option<ServerConfig>,
        pop: Option<ServerConfig>,
        smtp: Option<ServerConfig>,
    ) {
        let key = (account, host.trim().to_ascii_lowercase());
        // Only what was asked for.
        if let Some(slot) = self.provider_servers.get_mut(&key) {
            *slot = Some(ProviderServers { imap, pop, smtp });
        }
    }

    /// The servers an account's mail service gives for its server `host`, whose certificate is
    /// made out to other names: `None` while they're looked for, or when they aren't; empty when
    /// none was found.
    pub fn provider_servers(&self, account: &str, host: &str) -> Option<&ProviderServers> {
        self.provider_servers.get(&(account.to_string(), host.trim().to_ascii_lowercase())).and_then(Option::as_ref)
    }

    /// Whether the servers an account's mail service gives for its server `host` are being looked
    /// for.
    pub fn looking_for_provider_servers(&self, account: &str, host: &str) -> bool {
        matches!(self.provider_servers.get(&(account.to_string(), host.trim().to_ascii_lowercase())), Some(None))
    }

    /// Change an account's servers named `host`, whose certificate is made out to other names, to
    /// those its mail service gives, which that certificate is for (issue #402), and connect
    /// again: checked in full, nothing trusted by hand.
    pub fn use_provider_servers(&mut self, account: &str, host: &str) -> CmdResult {
        self.mail_servers_of(account)?;
        let changed = self
            .provider_servers_applied(account, host)
            .ok_or_else(|| CmdError::Params("the mail service gives no server for that one that its certificate is for".into()))?;
        let servers = serde_json::json!({ "imap": changed.imap, "pop": changed.pop, "smtp": changed.smtp });
        self.update_account(changed, None)?;
        Ok(serde_json::json!({ "account": account, "servers": servers }))
    }

    /// The account's settings as [`Session::use_provider_servers`] would leave them: what an AI
    /// agent's is asked about with (found in the seventeenth review: its servers, and where its
    /// password goes, changed unasked).
    pub fn provider_servers_applied(&self, account: &str, host: &str) -> Option<AccountConfig> {
        let config = self.mail_servers_of(account).ok()?;
        self.provider_servers(account, host).and_then(|found| found.applied(&config, host))
    }

    /// The account, if it connects to mail servers of its own (IMAP or POP, and SMTP): what it
    /// trusts is for those alone, never a web address (JMAP, Exchange, calendars).
    fn mail_servers_of(&self, account: &str) -> Result<AccountConfig, CmdError> {
        let config = self.config_of(account)?;
        let web = config.jmap.is_some() || config.graph.is_some() || config.ews.is_some() || config.is_calendar_only();
        if !config.has_server() || web {
            return Err(CmdError::Params("only an account's IMAP, POP and SMTP servers can be trusted this way".into()));
        }
        Ok(config)
    }

    /// Trust the certificate with this fingerprint for an account's mail servers, and connect
    /// again. The newest [`mailcraft_model::MAX_TRUSTED_CERTIFICATES`] are kept.
    pub fn trust_certificate(&mut self, account: &str, fingerprint: &str, dav: bool, host: &str) -> CmdResult {
        if self.org.no_certificate_exceptions {
            return Err(CmdError::Disabled(super::super::organisation::NO_EXCEPTIONS.into()));
        }
        let fingerprint = fingerprint.trim().to_ascii_lowercase();
        if !mailcraft_model::is_certificate_fingerprint(&fingerprint) {
            return Err(CmdError::Params("`fingerprint` is a certificate's SHA-256 in hex: 64 characters".into()));
        }
        let mut config = self.config_of(account)?;
        let dav_addresses =
            config.dav.as_ref().map_or_else(|| (String::new(), String::new()), |settings| (settings.caldav.clone(), settings.carddav.clone()));
        let mut dav_host = None;
        if dav {
            let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
            if host.is_empty() || host.len() > 253 || host.contains('/') || host.contains('@') || host.chars().any(char::is_control) {
                return Err(CmdError::Params("`host` must be the calendar server's host name".into()));
            }
            dav_host = Some(host.clone());
            let pin = mailcraft_model::TrustedDavCertificate { host: host.clone(), fingerprint: fingerprint.clone() };
            config
                .trusted_dav_certificates
                .retain(|known| !(known.host.eq_ignore_ascii_case(&host) && known.fingerprint.eq_ignore_ascii_case(&fingerprint)));
            config.trusted_dav_certificates.push(pin);
            let over = config.trusted_dav_certificates.len().saturating_sub(mailcraft_model::MAX_TRUSTED_DAV_CERTIFICATES);
            config.trusted_dav_certificates.drain(..over);
        } else {
            config = self.mail_servers_of(account)?;
            config.trusted_certificates.retain(|t| !t.eq_ignore_ascii_case(&fingerprint));
            config.trusted_certificates.push(fingerprint.clone());
            let over = config.trusted_certificates.len().saturating_sub(mailcraft_model::MAX_TRUSTED_CERTIFICATES);
            config.trusted_certificates.drain(..over);
        }
        self.update_account(config, None)?;
        if let Some(host) = dav_host {
            let pim = self.pim_mut(account);
            let caldav_refused = [pim.caldav_home.as_deref(), pim.caldav_found_at.as_deref(), Some(dav_addresses.0.as_str())]
                .into_iter()
                .flatten()
                .any(|url| dav_url_has_host(url, &host));
            let carddav_refused = [pim.carddav_home.as_deref(), pim.carddav_found_at.as_deref(), Some(dav_addresses.1.as_str())]
                .into_iter()
                .flatten()
                .any(|url| dav_url_has_host(url, &host));
            if caldav_refused {
                pim.caldav_home = None;
                pim.caldav_found_at = None;
            }
            if carddav_refused {
                pim.carddav_home = None;
                pim.carddav_found_at = None;
            }
            pim.dav_checked = None;
            self.save_pim(account);
        }
        Ok(serde_json::json!({ "account": account, "trusted": fingerprint, "dav": dav }))
    }

    /// Trust the certificates in a file (`data`: PEM, one or several, or DER) for an account's
    /// mail servers, and connect again (issue #105). The newest
    /// [`mailcraft_model::MAX_TRUSTED_AUTHORITIES`] are kept.
    pub fn trust_certificate_file(&mut self, account: &str, data: &[u8]) -> CmdResult {
        if self.org.no_certificate_exceptions {
            return Err(CmdError::Disabled(super::super::organisation::NO_EXCEPTIONS.into()));
        }
        let found = certificates_in(data);
        if found.is_empty() {
            return Err(CmdError::Params("there's no certificate in that file: a .pem, .crt or .cer file has one".into()));
        }
        let mut config = self.mail_servers_of(account)?;
        let mut names = Vec::new();
        for (der, info) in found {
            let print = fingerprint_of(&info);
            config.trusted_authorities.retain(|b| file_fingerprint(b).as_deref() != Some(print.as_str()));
            config.trusted_authorities.push(mailcraft_model::base64::encode(&der));
            names.push(serde_json::json!({ "name": info.name, "issuer": info.issuer, "fingerprint": print }));
        }
        let over = config.trusted_authorities.len().saturating_sub(mailcraft_model::MAX_TRUSTED_AUTHORITIES);
        config.trusted_authorities.drain(..over);
        self.update_account(config, None)?;
        Ok(serde_json::json!({ "account": account, "trusted": names }))
    }

    /// Stop trusting a certificate for an account, trusted when asked or from a file, by its
    /// fingerprint; it connects again.
    pub fn forget_certificate(&mut self, account: &str, fingerprint: &str, dav: bool, host: &str) -> CmdResult {
        let fingerprint = fingerprint.trim().to_ascii_lowercase();
        let mut config = self.config_of(account)?;
        let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
        let before = config.trusted_certificates.len() + config.trusted_authorities.len() + config.trusted_dav_certificates.len();
        config.trusted_certificates.retain(|t| dav || !t.eq_ignore_ascii_case(&fingerprint));
        config.trusted_authorities.retain(|b| dav || file_fingerprint(b).as_deref() != Some(fingerprint.as_str()));
        config
            .trusted_dav_certificates
            .retain(|pin| !dav || !pin.host.eq_ignore_ascii_case(&host) || !pin.fingerprint.eq_ignore_ascii_case(&fingerprint));
        if config.trusted_certificates.len() + config.trusted_authorities.len() + config.trusted_dav_certificates.len() == before {
            return Err(CmdError::Params("that account doesn't trust that certificate".into()));
        }
        // It may be the one an existing connection rests on: asked about again if it's shown.
        self.asked_certificate.retain(|(a, f, h, d)| {
            !(a == account && *f == fingerprint && *d == dav && (!dav || h.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(&host))))
        });
        self.ask_certificate.retain(|(a, shown)| {
            !(a == account
                && shown.fingerprint.eq_ignore_ascii_case(&fingerprint)
                && shown.dav == dav
                && (!dav || shown.host.trim().trim_end_matches('.').eq_ignore_ascii_case(&host)))
        });
        self.update_account(config, None)?;
        Ok(serde_json::json!({ "account": account, "forgotten": fingerprint, "dav": dav }))
    }

    /// The certificates an account trusts besides the usual authorities: from files, then those
    /// trusted when asked.
    pub fn trusted_certificates(&self, account: &str) -> Vec<TrustedCertificate> {
        let Some(a) = self.account(account) else { return Vec::new() };
        let files = a.config.trusted_authorities.iter().filter_map(|b| {
            let der = mailcraft_mime::decode_base64(b)?;
            let info = mailcraft_smime::cert::info(&der).ok()?;
            Some(TrustedCertificate { fingerprint: fingerprint_of(&info), name: Some((info.name, info.issuer)), dav_host: None })
        });
        let asked =
            a.config.trusted_certificates.iter().map(|f| TrustedCertificate { fingerprint: f.to_ascii_lowercase(), name: None, dav_host: None });
        let dav = a.config.trusted_dav_certificates.iter().map(|pin| TrustedCertificate {
            fingerprint: pin.fingerprint.to_ascii_lowercase(),
            name: None,
            dav_host: Some(pin.host.clone()),
        });
        files.chain(asked).chain(dav).collect()
    }
}

/// A certificate's SHA-256 in lower-case hex, from what it says.
fn fingerprint_of(info: &mailcraft_smime::CertInfo) -> String {
    info.fingerprint.replace(':', "").to_ascii_lowercase()
}

/// The fingerprint of a certificate kept from a file (base64): of its bytes, so that one this
/// can't read is still taken back by it.
fn file_fingerprint(kept: &str) -> Option<String> {
    mailcraft_mime::decode_base64(kept).map(|der| mailcraft_smime::cert::fingerprint(&der))
}

/// The certificates in a file, as each can be read: PEM's `CERTIFICATE` blocks (the first
/// [`mailcraft_model::MAX_TRUSTED_AUTHORITIES`]), or the file itself as DER.
fn certificates_in(data: &[u8]) -> Vec<(Vec<u8>, mailcraft_smime::CertInfo)> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let read = |der: Vec<u8>| {
        let ok = !der.is_empty() && der.len() <= mailcraft_model::MAX_AUTHORITY_BYTES;
        ok.then(|| mailcraft_smime::cert::info(&der).ok().map(|info| (der, info))).flatten()
    };
    let text = String::from_utf8_lossy(data);
    if !text.contains(BEGIN) {
        return read(data.to_vec()).into_iter().collect();
    }
    let mut found = Vec::new();
    let mut rest = text.as_ref();
    while let Some(start) = rest.find(BEGIN) {
        let body = &rest[start + BEGIN.len()..];
        let Some(end) = body.find(END) else { break };
        if let Some(cert) = mailcraft_mime::decode_base64(&body[..end]).and_then(read) {
            found.push(cert);
        }
        if found.len() >= mailcraft_model::MAX_TRUSTED_AUTHORITIES {
            break;
        }
        rest = &body[end + END.len()..];
    }
    found
}
