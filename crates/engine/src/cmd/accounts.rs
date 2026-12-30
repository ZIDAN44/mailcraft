//! Commands: accounts, mailbox settings.

use super::*;

mod checking;
mod feeds;
mod help;

impl Session {
    /// The address and domain `account.discover` with `params` would ask the web and that
    /// domain's servers about, sending the address: `None` when it asks nothing (an answer
    /// found already, one being found, or the organisation's).
    pub fn discovery_reaches_out(&self, params: &Value) -> Option<(String, String)> {
        let email = p::str(params, "email")?.trim().to_ascii_lowercase();
        if !mailcraft_model::addr::is_valid_email(&email) || self.org_account_config(&email).is_some() || self.discovered.contains_key(&email) {
            return None;
        }
        let domain = email.rsplit_once('@')?.1.to_string();
        Some((email, domain))
    }
}

pub(super) fn commands() -> Vec<CommandSpec> {
    let mut all = checking::commands();
    all.extend(feeds::commands());
    all.extend(vec![
        CommandSpec::new("folder.empty", "Empty folder", "Folder › Empty", |s, v| {
            let account = shown_param(s, v)?;
            let folder = match (p::str(v, "folder"), p::str(v, "role")) {
                (Some(f), _) => f.to_string(),
                (None, Some(r)) => {
                    let role = FolderRole::from_code(r).ok_or_else(|| CmdError::Params(format!("unknown folder role `{r}`")))?;
                    s.account(&account).and_then(|a| a.folder(role)).map(|f| f.path.clone()).ok_or_else(|| CmdError::Params(format!("the account has no {r} folder")))?
                }
                (None, None) => return Err(CmdError::Params("`folder` or `role` is required".into())),
            };
            s.empty_folder(&account, &folder)
        }).on_shown_account()
        .params(r#"{"account"?: string, "folder"?: string (Deleted Items and Junk are emptied for good; any other folder's mail goes to Deleted Items), "role"?: "trash"|"junk"}"#)
        .asks(),
        CommandSpec::new("account.add", "Add account", "File › Accounts", add_account)
            .params(r#"{"email": string, "password"?: string, "oauth"?: "google"|"microsoft", "deferSignIn"?: bool, "local"?: bool, "name"?: string, "username"?: string, "imapHost"?: string, "imapPort"?: number, "imapSecurity"?: "tls"|"starttls"|"none", "smtpHost"?: string, "smtpPort"?: number, "smtpSecurity"?: …, "smtpUsername"?: string and "smtpPassword"?: string (the outgoing server's own sign-in, when it isn't the incoming server's), "signIn"?: "automatic"|"password"|"ntlm" (how the incoming server is signed in to), "smtpSignIn"?: "automatic"|"password"|"ntlm"|"none" (the outgoing server's; "none": it takes mail without a sign-in), "jmap"?: string (a JMAP session URL, instead of IMAP and SMTP), "pop"?: true (POP3 instead of IMAP: "popHost"?: string, "popPort"?: number, "popSecurity"?: …, "popDelete"?: bool to remove mail from the server once downloaded, else a copy stays: "popKeepDays"?: number (removed that many days after downloading; 14 when not given, 0 for never), "popDeleteWithTrash"?: bool (removed once deleted here for good)), "pst"?: string (an existing Outlook data file whose mail comes in first), "ews"?: string|true (on-premises Exchange: its EWS address or server name, or true to find it with Autodiscover; username DOMAIN\\user or an address), "graph"?: true|string (Exchange Online through Microsoft Graph; signs in with Microsoft), "dav"?: string (calendars and contacts only, with no mail server: its CalDAV and CardDAV server's address; signs in as username, or the address, with password), "caldav"?: string and "carddav"?: string (a mail account's calendar and contacts servers, as its provider's settings name them; else found from the address), "userAgent"?: string (with ews: the User-Agent its requests name instead of MailCraft's, for a server that lets in only clients it knows), "onlineOnly"?: bool (keep none of its mail on this computer; not for POP), "rootFolder"?: string (IMAP: the folder the server keeps the others in, such as INBOX), "trustedCertificates"?: [string] (fingerprints of servers' own certificates the user trusted as the settings were checked)}"#)
            .asks(),
        CommandSpec::new("account.exportPst", "Export to Outlook data file", "File › Open & Export", |s, v| {
            let path = p::req_str(v, "path")?.to_string();
            let account = shown_param(s, v)?;
            s.export_pst(&account, &path)
        }).on_shown_account()
        .params(r#"{"path": string (the .pst file to write; one already there in Outlook's Unicode format or Outlook 97–2002's ANSI one, encoded or not, is added to, its messages not written twice), "account"?: string (default: the current one)}"#)
        .asks(),
        CommandSpec::new("account.discover", "Find server settings", "File › Accounts", |s, v| {
            let email = p::req_str(v, "email")?.trim().to_ascii_lowercase();
            if !mailcraft_model::addr::is_valid_email(&email) {
                return Err(CmdError::Params(format!("`{email}` is not an email address")));
            }
            // The organisation names the servers of its own domains (issue #245).
            if let Some(c) = s.org_account_config(&email) {
                s.discovered.insert(email.clone(), Some((Some(c), "your organisation".into())));
            }
            match s.discovered.get(&email) {
                Some(Some((Some(c), source))) => {
                    Ok(json!({"found": true, "source": source, "imap": c.imap, "smtp": c.smtp, "pop": c.pop, "username": c.username}))
                }
                Some(Some((None, _))) => Ok(json!({"found": false})),
                Some(None) => Ok(json!({"pending": true})),
                None => {
                    s.discovered.insert(email.clone(), None);
                    let rules = s.discover_rules();
                    s.push_job(mailcraft_model::Job::Discover { email, rules });
                    Ok(json!({"pending": true}))
                }
            }
        })
        .params(r#"{"email": string} (asks once; call again for the answer)"#)
        // Its domain's servers, and the web's, are asked about the address (found in the
        // eighteenth review: an agent's reached any domain it named, unasked); the answer
        // already found, or the organisation's, asks nothing of them.
        .asks(),
        CommandSpec::new("account.move", "Move account", "Folder pane › account menu", |s, v| {
            let id = p::req_str(v, "account")?.to_string();
            let by = p::i64(v, "by").ok_or_else(|| CmdError::Params("`by` is required: -1 (up) or 1 (down)".into()))?;
            s.move_account(&id, by.clamp(-1000, 1000))
        })
        .params(r#"{"account": string, "by": number (-1 moves it up, 1 down)}"#),
        // Asked about, for an agent: a name is what tells accounts apart (issue #450).
        CommandSpec::new("account.rename", "Rename account", "Folder pane › account menu", |s, v| {
            let id = p::req_str(v, "account")?.to_string();
            s.rename_account(&id, p::str(v, "name").unwrap_or_default())
        })
        .params(r#"{"account": string, "name"?: string (what the folder pane shows it by; empty or missing: its address)}"#),
        CommandSpec::new("folderPane.move", "Move mailbox", "Folder pane › mailbox menu", |s, v| {
            let key = p::req_str(v, "key")?.to_string();
            let by = p::i64(v, "by").ok_or_else(|| CmdError::Params("`by` is required: -1 (up) or 1 (down)".into()))?;
            let to = s.move_pane_section(&key, by.clamp(-1000, 1000))?;
            Ok(json!({"key": key, "position": to}))
        })
        .params(r#"{"key": string (an account id, or <account>|<address> for a shared mailbox), "by": number (-1 moves it up, 1 down)}"#),
        CommandSpec::new("account.remove", "Remove account", "File › Accounts", |s, v| {
            let id = p::req_str(v, "account")?.to_string();
            s.remove_account(&id)
        })
        .params(r#"{"account": string}"#)
        .asks(),
        CommandSpec::new("account.signIn", "Sign in with the browser", "File › Accounts", |s, v| {
            let id = p::req_str(v, "account")?;
            let config = s.config_of(id)?;
            let before = s.jobs.len();
            if config.oauth.is_none() {
                // A Microsoft account signing in with a password (refused there) switches over.
                if mailcraft_model::microsoft_password_account(&config) {
                    if !s.oauth_available.iter().any(|p| p == "microsoft") {
                        return Err(CmdError::Params("signing in with Microsoft isn't set up in this copy of MailCraft".into()));
                    }
                    let done = s.use_microsoft_sign_in(id)?;
                    let config = s.config_of(id)?;
                    remember(s, v, config, before);
                    return Ok(done);
                }
                return Err(CmdError::Params("this account signs in with a password".into()));
            }
            s.push_job(mailcraft_model::Job::SignIn { account: config.clone() });
            remember(s, v, config, before);
            Ok(json!({"signingIn": id}))
        })
        .params(r#"{"account": string, "remember"?: bool (a portable copy's, as account.setPassword's)} (a Microsoft account that signs in with a password switches to Sign in with Microsoft, keeping its mail)"#)
        .asks(),
        CommandSpec::new("account.useGraph", "Connect through Microsoft Graph", "File › Accounts", |s, v| {
            let id = p::req_str(v, "account")?.to_string();
            s.use_graph(&id)
        })
        .params(r#"{"account": string} (a Microsoft account over IMAP starts again through Microsoft Graph, for a mailbox Microsoft won't open over IMAP or send from over SMTP; its Outbox goes with it)"#)
        .asks(),
        CommandSpec::new("account.setPassword", "Sign in again", "File › Accounts", set_password)
            .params(r#"{"account": string, "password": string, "remember"?: bool (a portable copy's: true keeps it in this computer's keychain, so the next start here doesn't ask; false holds it in memory only and forgets what this computer kept; left out, as before)}"#)
            .asks(),
        CommandSpec::new("account.trustCertificate", "Trust this certificate", "Account status", |s, v| {
            s.trust_certificate(p::req_str(v, "account")?, p::req_str(v, "fingerprint")?)
        })
        .params(
            r#"{"account": string, "fingerprint": string (the SHA-256, in hex, of the certificate a mail server showed that no authority vouches for: it's trusted for that account's IMAP, POP, SMTP and Sieve servers, elsewhere than this computer only while it's in date)}"#,
        )
        .asks(),
        CommandSpec::new("account.useProviderServers", "Use the mail service's servers", "Account status", |s, v| {
            s.use_provider_servers(p::req_str(v, "account")?, p::req_str(v, "host")?)
        })
        .params(
            r#"{"account": string, "host": string (an account's server whose certificate is made out to other names: each of its servers of that name is changed to the one its mail service gives, which the certificate is for, found when the certificate was shown)}"#,
        )
        // The account's password goes to the servers it changes to (found in the seventeenth
        // review: changed unasked).
        .asks(),
        CommandSpec::new("account.trustCertificateFile", "Trust a certificate file", "File › Accounts › Server settings", |s, v| {
            let account = p::req_str(v, "account")?.to_string();
            let data = match p::bytes(v, "data", 64 << 10)? {
                Some(data) => data,
                None => read_capped(p::req_str(v, "path")?.trim(), 64 << 10)?,
            };
            s.trust_certificate_file(&account, &data)
        })
        .params(
            r#"{"account": string, "path": string (a certificate file, PEM or DER: an authority that issues the account's servers' certificates, or a server's own), "data"?: [bytes]}"#,
        )
        .asks(),
        CommandSpec::new("account.forgetCertificate", "Stop trusting this certificate", "File › Accounts › Server settings", |s, v| {
            s.forget_certificate(p::req_str(v, "account")?, p::req_str(v, "fingerprint")?)
        })
        .params(r#"{"account": string, "fingerprint": string (a certificate it trusts, when asked or from a file)}"#)
        // What the user set up, gone with no Undo (found in the twenty-third review: unasked).
        .asks(),
        CommandSpec::new("account.dav", "Calendars and contacts", "File › Info › Account settings", set_dav).params(
            r#"{"account": string, "caldav"?: string (the calendar server's address: its own, the home, or one calendar; empty: found from the account's address), "carddav"?: string (the same for contacts), "username"?: string|null (its own sign-in; null: as the mail server), "password"?: string}"#,
        )
        .asks(),
        CommandSpec::new("account.list", "Accounts", "File › Accounts", list_accounts),
        // Asks where MailCraft is published; File › About shows the answer (`Session::update`).
        CommandSpec::new("options.updates", "Update MailCraft by itself", "File › Options › General", |s, v| {
            let value = p::req_str(v, "value")?;
            s.prefs.updates = crate::policy::Updates::parse(value).ok_or_else(|| CmdError::Params(format!("`value` is on, stable or off, not `{value}`")))?;
            Ok(json!({"value": s.prefs.updates}))
        })
        .setting("updates")
        .params(r#"{"value": "on"|"stable"|"off" (as the copy was installed, releases only, or never)}"#)
        .asks(),
        CommandSpec::new("app.checkUpdates", "Check for updates", "File › About", |s, _| {
            // Updates turned off by the organisation: it updates MailCraft itself.
            if s.prefs.updates == crate::policy::Updates::Off && s.setting_locked("updates") {
                return Err(CmdError::Disabled(crate::session::BY_ORGANISATION.into()));
            }
            if s.jmap_only {
                return Err(CmdError::Failed("the browser version is always the newest".into()));
            }
            s.check_updates();
            Ok(json!({"checking": true}))
        }),
        CommandSpec::new("account.addSharedMailbox", "Add a shared mailbox", "File › Info › Account settings", |s, v| {
            shared_mailbox(s, v, true)
        })
        .params(r#"{"account": string, "address": string (a mailbox the account has access to on the Exchange server, its mail there read and sent from)}"#)
        // Someone else's mail into the account, and Microsoft's sign-in asked for more (found in
        // the twenty-fourth review: unasked).
        .asks(),
        CommandSpec::new("account.removeSharedMailbox", "Remove a shared mailbox", "File › Info › Account settings", |s, v| {
            shared_mailbox(s, v, false)
        })
        .params(r#"{"account": string, "address": string}"#)
        // What the user set up, gone with no Undo (found in the twenty-third review: unasked).
        .asks(),
        CommandSpec::new("account.setAddress", "Add or change an address", "File › Info › Account settings", set_address).params(
            r#"{"account": string, "address": string (another address of the same mailbox, to send from), "name"?: string (shown on mail from it; else the account's), "replyTo"?: string (where replies to it go), "signature"?: string|null (one of the account's, for mail from it; null: the account's own), "newMail"?: bool (new mail is written from it, not from the account's own address: one address at most)}"#,
        )
        .asks(),
        CommandSpec::new("account.findAddresses", "Find addresses on the server", "File › Info › Account settings", |s, v| {
            let id = shown_param(s, v)?;
            if s.account(&id).is_none_or(|a| a.config.jmap.is_none()) {
                return Err(CmdError::Params("only a JMAP server says which addresses it sends from: add the others by hand".into()));
            }
            s.jobs.push(mailcraft_model::Job::FindIdentities { account: id.clone() });
            Ok(json!({"account": id, "asked": true}))
        }).on_shown_account()
        .params(r#"{"account"?: string (a JMAP account: its server's identities become its other addresses)}"#),
        CommandSpec::new("account.removeAddress", "Remove an address", "File › Info › Account settings", remove_address)
            .params(r#"{"account": string, "address": string}"#)
            // Its name and where replies go, gone with no Undo, and a message being written
            // from it goes from the account's own (found in the twenty-third review: unasked).
            .asks(),
        CommandSpec::new("account.update", "Account settings", "File › Info › Account settings", update_account).params(
            r#"{"account": string, "name"?: string, "email"?: string (the address its mail goes from; IMAP and POP accounts), "username"?: string, "imapHost"?: string, "imapPort"?: number, "imapSecurity"?: …, "smtpHost"?: string, "smtpPort"?: number, "smtpSecurity"?: …, "smtpUsername"?: string|null (the outgoing server's own sign-in; null: the incoming server's), "smtpPassword"?: string, "signIn"?: "automatic"|"password"|"ntlm", "smtpSignIn"?: "automatic"|"password"|"ntlm"|"none", "jmap"?: string|null, "popHost"?: string, "popPort"?: number, "popSecurity"?: …, "popDelete"?: bool, "popKeepDays"?: number, "popDeleteWithTrash"?: bool, "onlineOnly"?: bool, "ews"?: string, "userAgent"?: string (Exchange: the User-Agent its requests name; "" for MailCraft's), "rootFolder"?: string|null (IMAP: the folder the server keeps the others in, such as INBOX; its folders are shown at the top and new ones go in it; ""/null: INBOX when every folder is under it), "trustedCertificates"?: [string] (fingerprints of servers' own certificates the user trusted as the changed settings were checked; added to those trusted)}"#,
        )
        .asks(),
        CommandSpec::new("account.mailbox", "Mailbox settings", "File › Info › Mailbox settings", |s, v| {
            let id = shown_param(s, v)?;
            let a = s.account(&id).ok_or_else(|| CmdError::Params(format!("no account `{id}`")))?;
            let quota = a.quota.map(|(used, limit)| json!({"used": used, "limit": limit}));
            Ok(json!({"account": id, "quota": quota, "cached": s.cache_size(&id)}))
        }).agents_free(READS).on_shown_account()
        .params(r#"{"account"?: string}"#),
        CommandSpec::new("account.vacation", "Automatic replies", "File › Info › Automatic replies", |s, v| {
            let id = shown_param(s, v)?;
            if p::bool(v, "refresh").unwrap_or(true) {
                s.load_vacation(&id)
            } else {
                Ok(s.vacation_json(&id))
            }
        }).on_shown_account()
        .params(r#"{"account"?: string, "refresh"?: bool} (asks the server; call with refresh=false for the answer)"#),
        CommandSpec::new("account.setVacation", "Turn automatic replies on or off", "File › Info › Automatic replies", |s, v| {
            let id = shown_param(s, v)?;
            let day = |k: &str| p::str(v, k).map(str::trim).filter(|d| !d.is_empty()).map(str::to_string);
            // A time of day on the first or last day (issue #330): empty for the whole day.
            let time = |k: &str| match v.get(k).filter(|t| !t.is_null()) {
                None => Ok(crate::session::ReplyTime::Kept),
                Some(t) => match t.as_str().map(str::trim) {
                    Some("") => Ok(crate::session::ReplyTime::WholeDay),
                    Some(t) => mailcraft_model::dates::read_time(t, &Default::default())
                        .map(|(h, m)| crate::session::ReplyTime::At(h, m))
                        .ok_or_else(|| CmdError::Params(format!("`{t}` is not a time (HH:MM)"))),
                    None => Err(CmdError::Params(format!("`{k}` is a time (HH:MM)"))),
                },
            };
            let times = [time("fromTime")?, time("untilTime")?];
            let vacation = mailcraft_model::job::Vacation {
                enabled: p::bool(v, "enabled").unwrap_or(true),
                subject: p::str(v, "subject").unwrap_or_default().chars().take(200).collect(),
                text: p::str(v, "text").unwrap_or_default().chars().take(20_000).collect(),
                from: day("from"),
                until: day("until"),
                starts: day("starts"),
                ends: day("ends"),
                external: p::str(v, "external").map(|t| t.chars().take(20_000).collect::<String>()).filter(|t| !t.trim().is_empty()),
                outside: match p::str(v, "outside").map(str::trim) {
                    None | Some("" | "all") => String::new(),
                    Some(o @ ("known" | "none")) => o.to_string(),
                    Some(other) => return Err(CmdError::Params(format!("`outside` is all, known or none, not `{other}`"))),
                },
                // What the server says of another program's replies, never set from here.
                ..Default::default()
            };
            s.set_vacation(&id, vacation, times)
        }).on_shown_account()
        .params(r#"{"account"?: string, "enabled": bool, "subject"?: string, "text": string, "from"?: "YYYY-MM-DD", "until"?: "YYYY-MM-DD", "fromTime"?: "HH:MM" and "untilTime"?: "HH:MM" (local; "" for the whole day; left out, the time the server has on that day stays), "starts"?: and "ends"?: "YYYY-MM-DDTHH:MM:SSZ" (the moments, in place of the days),"external"?: string (Exchange: another reply for people outside the organisation), "outside"?: "all"|"known"|"none" (Exchange: who outside gets one)}"#)
        .asks(),
    ]);
    all
}

pub(super) fn server(v: &Value, prefix: &str, guess: &ServerConfig) -> Result<ServerConfig, CmdError> {
    let host = p::str(v, &format!("{prefix}Host")).map(|h| h.trim().to_string()).unwrap_or_else(|| guess.host.clone());
    let port = match p::u64(v, &format!("{prefix}Port")) {
        Some(n) => u16::try_from(n).map_err(|_| CmdError::Params(format!("{prefix}Port: {n} is not a port")))?,
        None => guess.port,
    };
    let security = match p::str(v, &format!("{prefix}Security")) {
        Some(x) => Security::from_code(x).ok_or_else(|| CmdError::Params(format!("{prefix}Security: unknown `{x}`")))?,
        None => guess.security,
    };
    if host.contains(char::is_whitespace) || host.contains('/') {
        return Err(CmdError::Params(format!("{prefix}Host: `{host}` is not a server name")));
    }
    Ok(ServerConfig { host, port, security })
}

pub(super) fn add_account(s: &mut Session, v: &Value) -> CmdResult {
    // The organisation's servers for the address, where none are named (issue #245).
    let with_org = s.with_org_servers(v);
    let v = &with_org;
    if p::bool(v, "googlePimOnly").unwrap_or(false) {
        return add_google_pim(s, v);
    }
    if let Some(server) = p::str(v, "dav") {
        return add_calendar_only(s, v, server);
    }
    let NewAccount { config, password, smtp_password, pst } = new_account(s, v)?;
    let dav_creds =
        p::str(v, "davUsername").map(str::trim).filter(|u| !u.is_empty()).map(|u| (u.to_string(), p::str(v, "davPassword").map(str::to_string)));
    let dav_cal = config.dav.as_ref().map(|d| d.caldav.clone()).unwrap_or_default();
    let dav_card = config.dav.as_ref().map(|d| d.carddav.clone()).unwrap_or_default();
    let id = s.add_account(config, password)?;
    if let Some((du, dp)) = dav_creds {
        let _ = s.set_dav(&id, &dav_cal, &dav_card, Some(&du), dp.as_deref());
    }
    if let Some(pw) = smtp_password {
        s.keep_smtp_password(&id, pw);
    }
    if let Some(path) = pst {
        s.attach_data_file(&id, &path)?;
    }
    Ok(json!({"account": id}))
}

/// The account `account.add` makes from its params (the organisation's servers already in), and
/// what goes with it: what `account.check` checks before it's added.
pub(super) struct NewAccount {
    pub(super) config: AccountConfig,
    pub(super) password: Option<String>,
    /// The outgoing server's own password.
    pub(super) smtp_password: Option<String>,
    /// A data file whose mail comes in first.
    pub(super) pst: Option<String>,
}

pub(super) fn new_account(s: &Session, v: &Value) -> Result<NewAccount, CmdError> {
    let email = p::req_str(v, "email")?;
    let guess = AccountConfig::guess(email);
    let local = p::bool(v, "local").unwrap_or(false);
    let jmap = p::str(v, "jmap").map(str::trim).filter(|u| !u.is_empty()).map(str::to_string);
    // `graph`: true for Exchange Online through Microsoft Graph (or the API's address).
    let graph = match v.get("graph") {
        Some(Value::Bool(true)) => Some(mailcraft_model::GRAPH_URL.to_string()),
        Some(Value::String(u)) if !u.trim().is_empty() => Some(u.trim().to_string()),
        _ => None,
    };
    // `ews`: on-premises Exchange through Exchange Web Services, at this address (a server name
    // alone means its usual `/EWS/Exchange.asmx`).
    // `true`: found with Autodiscover when the account connects.
    let ews = match v.get("ews") {
        Some(Value::Bool(true)) => Some(mailcraft_model::EWS_AUTODISCOVER.to_string()),
        Some(Value::String(u)) if !u.trim().is_empty() => Some(ews_url(u)),
        _ => None,
    };
    if s.jmap_only && jmap.is_none() {
        return Err(CmdError::Params("in the browser, MailCraft works with JMAP accounts only".into()));
    }
    // `pop`: true to download mail over POP3 (popHost, popPort, popSecurity) and send over SMTP.
    let pop = if p::bool(v, "pop").unwrap_or(false) {
        let host = match guess.imap.host.strip_prefix("imap.") {
            Some(rest) => format!("pop.{rest}"),
            None => guess.imap.host.clone(),
        };
        Some(server(v, "pop", &ServerConfig { host, port: 995, security: Security::Tls })?)
    } else {
        None
    };
    let plain = local || jmap.is_some() || graph.is_some() || ews.is_some();
    let user_agent = if ews.is_some() { user_agent_param(v)?.flatten() } else { None };
    let root_folder = if plain || pop.is_some() { None } else { root_folder_param(v)?.flatten() };
    let password = p::str(v, "password").map(str::to_string);
    // Graph signs in with Microsoft, unless given a token to use as it is.
    let oauth = p::str(v, "oauth")
        .map(str::to_string)
        .or_else(|| (graph.is_some() && password.as_deref().is_none_or(str::is_empty)).then(|| "microsoft".to_string()));
    let config = AccountConfig {
        id: String::new(),
        name: p::str(v, "name").map(str::to_string).unwrap_or(guess.name.clone()),
        account_name: String::new(),
        provider_help: Vec::new(),
        email: email.to_string(),
        username: p::str(v, "username").map(str::to_string).unwrap_or(guess.username.clone()),
        imap: if plain || pop.is_some() { ServerConfig::default() } else { server(v, "imap", &guess.imap)? },
        smtp: if plain { ServerConfig::default() } else { server(v, "smtp", &guess.smtp)? },
        smtp_username: None,
        sign_in: mailcraft_model::SignInMethod::default(),
        smtp_sign_in: mailcraft_model::SignInMethod::default(),
        signature: p::str(v, "signature").unwrap_or_default().to_string(),
        signature_html: String::new(),
        signature_code: String::new(),
        signatures: Vec::new(),
        signature_new: None,
        signature_reply: None,
        color: 0,
        oauth,
        jmap,
        graph,
        ews,
        pop,
        pop_delete: p::bool(v, "popDelete").unwrap_or(false),
        // A copy stays on the server for 14 days unless asked otherwise (0: for good).
        pop_keep_days: match v.get("popKeepDays").and_then(serde_json::Value::as_u64) {
            None => Some(14),
            Some(0) => None,
            Some(n) => Some(u32::try_from(n).unwrap_or(u32::MAX)),
        },
        pop_delete_with_trash: p::bool(v, "popDeleteWithTrash").unwrap_or(false),
        oauth_user: None,
        oauth_client_id: None,
        identities: Vec::new(),
        shared_mailboxes: Vec::new(),
        online_only: p::bool(v, "onlineOnly").unwrap_or(false),
        check_every: None,
        check_by_hand: false,
        feeds: false,
        read_receipt: false,
        // Its calendar and contacts servers, when the provider's settings named them (issue
        // #176); otherwise found from the address as the account connects.
        dav: {
            let caldav = crate::session::dav_address(p::str(v, "caldav").unwrap_or_default())?;
            let carddav = crate::session::dav_address(p::str(v, "carddav").unwrap_or_default())?;
            (!caldav.is_empty() || !carddav.is_empty()).then_some(mailcraft_model::DavSettings { caldav, carddav, username: None })
        },
        user_agent,
        root_folder,
        trusted_certificates: Vec::new(),
        trusted_authorities: Vec::new(),
        details: Default::default(),
        org_signature: String::new(),
    };
    // A line break or tab pasted in with the user name: no server would ever take it (in an
    // Exchange `DOMAIN\user`, a `\r` read from JSON became part of it, and sign-in failed).
    if config.username.chars().any(char::is_control) {
        return Err(CmdError::Params("the user name has a line break or another invisible character in it".into()));
    }
    if let Some(o) = &config.oauth
        && !s.oauth_available.contains(o)
    {
        return Err(CmdError::Params(format!("signing in with {o} isn't set up in this copy of MailCraft")));
    }
    // `deferSignIn`: add now, ask for the password when the account first connects.
    let defer = p::bool(v, "deferSignIn").unwrap_or(false);
    if !local && !defer && config.oauth.is_none() && password.as_deref().is_none_or(str::is_empty) {
        return Err(CmdError::Params("`password` is required".into()));
    }
    // The outgoing server's own sign-in (IMAP or POP with SMTP).
    let mut config = config;
    sign_in_methods(v, &mut config)?;
    let smtp_password = smtp_sign_in(v, &mut config, true)?;
    // `pst`: an existing data file whose mail comes into the account first. Checked before the
    // account is made: refused after, the account was there although the command failed.
    let pst = match p::str(v, "pst").map(str::trim).filter(|p| !p.is_empty()) {
        Some(path) => Some(crate::session::data_file_path(path)?.to_string()),
        None => None,
    };
    config.trusted_certificates = trusted_certificates(s, v)?;
    // The pages of help found with its settings (issue #486).
    config.provider_help = help::found_help(s, &config);
    Ok(NewAccount { config, password, smtp_password, pst })
}

/// `trustedCertificates`: the fingerprints of certificates the user trusted as the account's
/// settings were checked, before it was added (a server's own, asked about in its window).
fn trusted_certificates(s: &Session, v: &Value) -> Result<Vec<String>, CmdError> {
    let Some(given) = v.get("trustedCertificates").and_then(Value::as_array).filter(|a| !a.is_empty()) else { return Ok(Vec::new()) };
    if s.org.no_certificate_exceptions {
        return Err(CmdError::Disabled(crate::session::NO_EXCEPTIONS.into()));
    }
    let mut kept: Vec<String> = Vec::new();
    for f in given.iter().take(mailcraft_model::MAX_TRUSTED_CERTIFICATES) {
        let f = f.as_str().unwrap_or_default().trim().to_ascii_lowercase();
        if !mailcraft_model::is_certificate_fingerprint(&f) {
            return Err(CmdError::Params("`trustedCertificates`: each a certificate's SHA-256 in hex, 64 characters".into()));
        }
        if !kept.contains(&f) {
            kept.push(f);
        }
    }
    Ok(kept)
}

/// `account.add` with `googlePimOnly: true`: Google Calendar & Contacts only (no Gmail).
fn add_google_pim(s: &mut Session, v: &Value) -> CmdResult {
    if s.jmap_only {
        return Err(CmdError::Params("in the browser, MailCraft works with JMAP accounts only".into()));
    }
    let email = p::req_str(v, "email")?.trim();
    let name = p::str(v, "name").map(str::to_string).unwrap_or_else(|| AccountConfig::guess(email).name);
    let client_id = p::str(v, "clientId").map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
    let id = s.add_google_pim_account(email, &name, client_id)?;
    Ok(json!({"account": id}))
}

/// `account.add` with `dav`: calendars and contacts only (issue #61), with no mail server.
fn add_calendar_only(s: &mut Session, v: &Value, server: &str) -> CmdResult {
    if s.jmap_only {
        return Err(CmdError::Params("in the browser, MailCraft works with JMAP accounts only".into()));
    }
    let email = p::req_str(v, "email")?.trim();
    let username = p::str(v, "username").map(str::trim).filter(|u| !u.is_empty()).unwrap_or(email);
    if username.chars().any(char::is_control) {
        return Err(CmdError::Params("the user name has a line break or another invisible character in it".into()));
    }
    let password = p::str(v, "password").filter(|p| !p.is_empty()).map(str::to_string);
    if password.is_none() && !p::bool(v, "deferSignIn").unwrap_or(false) {
        return Err(CmdError::Params("`password` is required".into()));
    }
    let name = p::str(v, "name").map(str::to_string).unwrap_or_else(|| AccountConfig::guess(email).name);
    let id = s.add_calendar_account(email, &name, username, server, password)?;
    Ok(json!({"account": id}))
}

/// An Exchange Web Services address from what the user typed: a server name gets `https://` and
/// `/EWS/Exchange.asmx`.
pub(super) fn ews_url(typed: &str) -> String {
    let t = typed.trim().trim_end_matches('/');
    let with_scheme = if t.contains("://") { t.to_string() } else { format!("https://{t}") };
    let after_host = with_scheme.split_once("://").map_or("", |(_, rest)| rest);
    if after_host.contains('/') { with_scheme } else { format!("{with_scheme}/EWS/Exchange.asmx") }
}

/// `userAgent` (issue #9): `None` when it isn't given, `Some(None)` when it's empty (MailCraft's
/// own), else the one to name; refused when it can't go in a header.
/// `rootFolder` (issue #353, Outlook's Root folder path): the folder an IMAP server keeps the
/// others in, as typed (`INBOX` or `INBOX.`); `Some(None)` for none ("" or null), `None` when
/// not given.
fn root_folder_param(v: &Value) -> Result<Option<Option<String>>, CmdError> {
    match v.get("rootFolder") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => {
            let root = s.trim();
            if root.chars().count() > 200 || root.chars().any(|c| c.is_control() || c == '*' || c == '%') {
                return Err(CmdError::Params(format!("`{root}` can't be a folder's name")));
            }
            Ok(Some((!root.is_empty()).then(|| root.to_string())))
        }
        Some(_) => Err(CmdError::Params("`rootFolder` is a folder's name, or null".into())),
    }
}

fn user_agent_param(v: &Value) -> Result<Option<Option<String>>, CmdError> {
    match v.get("userAgent") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(Some(None)),
        Some(Value::String(s)) => mailcraft_model::user_agent(s).map(|a| Some(Some(a))).ok_or_else(|| {
            CmdError::Params(format!(
                "a User-Agent is up to {} letters, digits, spaces and punctuation (no other characters)",
                mailcraft_model::MAX_USER_AGENT
            ))
        }),
        Some(_) => Err(CmdError::Params("`userAgent` is text".into())),
    }
}

pub(super) fn set_password(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "account")?;
    let pw = p::req_str(v, "password")?;
    if pw.is_empty() {
        return Err(CmdError::Params("`password` is empty".into()));
    }
    let config = s.config_of(id)?;
    let before = s.jobs.len();
    let done = s.update_account(config.clone(), Some(pw.to_string()))?;
    remember(s, v, config, before);
    Ok(done)
}

/// A portable copy keeps sign-ins in memory unless asked to keep one on this computer (issue
/// #260; a browser's too, #549); an installed copy keeps every one in the keychain, with nothing
/// to choose. Asked ahead of the jobs queued from `before` on, which bring the sign-in: it's kept
/// where this says.
fn remember(s: &mut Session, v: &Value, config: mailcraft_model::AccountConfig, before: usize) {
    if let Some(on) = p::bool(v, "remember")
        && s.portable
    {
        if on {
            s.remembered.insert(config.id.clone());
        } else {
            s.remembered.remove(&config.id);
        }
        s.jobs.insert(before.min(s.jobs.len()), mailcraft_model::Job::Remember { account: config, on });
    }
}

pub(super) fn update_account(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "account")?;
    let (c, smtp_password) = updated_account(s, v)?;
    let done = s.update_account(c, None)?;
    if let Some(pw) = smtp_password {
        s.keep_smtp_password(id, pw);
    }
    Ok(done)
}

/// The account as `account.update`'s params change it, and the outgoing server's own password
/// given with them: what `account.check` checks before it's saved.
pub(super) fn updated_account(s: &Session, v: &Value) -> Result<(AccountConfig, Option<String>), CmdError> {
    let id = p::req_str(v, "account")?;
    let mut c = s.config_of(id)?;
    if c.is_local() && !c.is_calendar_only() {
        return Err(CmdError::Params("the sample mailbox has no server settings".into()));
    }
    if let Some(n) = p::str(v, "name") {
        c.name = n.trim().chars().take(200).collect();
    }
    if let Some(u) = p::str(v, "username").map(str::trim).filter(|u| !u.is_empty()) {
        if u.chars().any(char::is_control) {
            return Err(CmdError::Params("the user name has a line break or another invisible character in it".into()));
        }
        c.username = u.to_string();
    }
    // `email`: the address its mail goes from, corrected (Outlook's Email Address, in an account's
    // settings). Mistyped as the account was added, the server turned every message away ("550
    // Invalid Sender") and only removing the account changed it. An IMAP or POP account's alone:
    // the others' is the one they sign in as.
    if let Some(e) = p::str(v, "email").map(str::trim).filter(|e| !e.eq_ignore_ascii_case(&c.email)) {
        if c.oauth.is_some() || c.is_api() || c.is_calendar_only() {
            return Err(CmdError::Params("this account's address is the one it signs in as: it can't be changed".into()));
        }
        if !mailcraft_model::addr::is_valid_email(e) {
            return Err(CmdError::Params(format!("`{e}` is not an email address")));
        }
        let moved = AccountConfig { email: e.to_string(), ..c.clone() };
        if s.accounts.iter().any(|a| a.config.id != c.id && a.config.is_same_account(&moved)) {
            return Err(CmdError::Params(format!("{e} is already added")));
        }
        c.email = e.to_string();
    }
    // A JMAP address for an IMAP or JMAP account alone (IMAP's replaced by it, and back), an
    // Exchange one for an Exchange account: on one of another kind it was kept beside the server
    // it connects to (found in the thirteenth review: an agent's question named it, and a check
    // signed in to another POP server with the password kept).
    let other_kind = c.pop.is_some() || c.ews.is_some() || c.graph.is_some() || c.is_calendar_only();
    match v.get("jmap") {
        Some(Value::String(u)) if !u.trim().is_empty() && other_kind => {
            return Err(CmdError::Params("only an IMAP or JMAP account has a JMAP address".into()));
        }
        Some(Value::String(u)) if !u.trim().is_empty() => c.jmap = Some(u.trim().to_string()),
        Some(Value::String(_) | Value::Null) => c.jmap = None,
        _ => {}
    }
    if let Some(u) = p::str(v, "ews").map(str::trim).filter(|u| !u.is_empty()) {
        if c.ews.is_none() {
            return Err(CmdError::Params("only an Exchange account has an Exchange address".into()));
        }
        c.ews = Some(ews_url(u));
    }
    if let Some(agent) = user_agent_param(v)?
        && c.ews.is_some()
    {
        c.user_agent = agent;
    }
    if let Some(pop) = c.pop.clone() {
        c.pop = Some(server(v, "pop", &pop)?);
        c.smtp = server(v, "smtp", &c.smtp)?;
        if let Some(d) = p::bool(v, "popDelete") {
            c.pop_delete = d;
        }
        if let Some(n) = v.get("popKeepDays").and_then(serde_json::Value::as_u64) {
            c.pop_keep_days = (n > 0).then(|| u32::try_from(n).unwrap_or(u32::MAX));
        }
        if let Some(d) = p::bool(v, "popDeleteWithTrash") {
            c.pop_delete_with_trash = d;
        }
    } else if !c.is_api() && !c.is_calendar_only() {
        c.imap = server(v, "imap", &c.imap)?;
        c.smtp = server(v, "smtp", &c.smtp)?;
        if c.imap.host.is_empty() || c.imap.port == 0 || c.smtp.host.is_empty() || c.smtp.port == 0 {
            return Err(CmdError::Params("incoming and outgoing server names and ports are required".into()));
        }
        if let Some(root) = root_folder_param(v)? {
            c.root_folder = root;
        }
    }
    if let Some(on) = p::bool(v, "onlineOnly") {
        c.online_only = on;
    }
    sign_in_methods(v, &mut c)?;
    let smtp_password = smtp_sign_in(v, &mut c, false)?;
    // A server's own certificate trusted as the changed settings were checked: added to those
    // trusted already, the newest kept.
    for f in trusted_certificates(s, v)? {
        c.trusted_certificates.retain(|t| !t.eq_ignore_ascii_case(&f));
        c.trusted_certificates.push(f);
    }
    let over = c.trusted_certificates.len().saturating_sub(mailcraft_model::MAX_TRUSTED_CERTIFICATES);
    c.trusted_certificates.drain(..over);
    Ok((c, smtp_password))
}

/// The outgoing server's own sign-in, as Outlook's "Log on using" for SMTP (issue #3: its user
/// name and password aren't the incoming server's): `smtpUsername` (null or empty: signs in as
/// the incoming server does) and `smtpPassword`, which is returned to be kept. A new one needs
/// its password; one already kept keeps it when none is given.
pub(super) fn smtp_sign_in(v: &Value, c: &mut AccountConfig, adding: bool) -> Result<Option<String>, CmdError> {
    let password = p::str(v, "smtpPassword").filter(|p| !p.is_empty()).map(str::to_string);
    let user = match v.get("smtpUsername") {
        None => return Ok(password.filter(|_| c.smtp_username.is_some())),
        Some(Value::Null) => None,
        Some(u) => u.as_str().map(str::trim).filter(|u| !u.is_empty()).map(|u| u.chars().take(320).collect::<String>()),
    };
    let Some(user) = user else {
        c.smtp_username = None;
        return Ok(None);
    };
    if c.is_local() || c.is_api() {
        return Err(CmdError::Params("only accounts that send over SMTP have an outgoing server's sign-in".into()));
    }
    if password.is_none() && (adding || c.smtp_username.is_none()) && !p::bool(v, "deferSignIn").unwrap_or(false) {
        return Err(CmdError::Params("the outgoing server's password is required".into()));
    }
    c.smtp_username = Some(user);
    Ok(password)
}

/// How the servers are signed in to with the password (issue #123): `signIn` for the incoming
/// server, `smtpSignIn` for the outgoing one ("automatic", "password", "ntlm", and "none" for the
/// outgoing server alone). Only accounts that sign in to IMAP, POP or SMTP with a password have
/// them to choose.
pub(super) fn sign_in_methods(v: &Value, c: &mut AccountConfig) -> Result<(), CmdError> {
    use mailcraft_model::SignInMethod;
    let read = |key: &str| -> Result<Option<SignInMethod>, CmdError> {
        match p::str(v, key) {
            None => Ok(None),
            Some(x) => SignInMethod::from_code(x).map(Some).ok_or_else(|| CmdError::Params(format!("{key}: unknown `{x}`"))),
        }
    };
    let (incoming, outgoing) = (read("signIn")?, read("smtpSignIn")?);
    let chosen = [incoming, outgoing].iter().flatten().any(|m| !m.is_automatic());
    if chosen && (c.is_local() || c.is_api() || c.is_calendar_only() || c.oauth.is_some()) {
        return Err(CmdError::Params("only accounts that sign in to IMAP, POP or SMTP with a password choose how".into()));
    }
    if incoming == Some(SignInMethod::None) {
        return Err(CmdError::Params("signIn: the incoming server always needs a sign-in".into()));
    }
    if let Some(m) = incoming {
        c.sign_in = m;
    }
    if let Some(m) = outgoing {
        c.smtp_sign_in = m;
    }
    Ok(())
}

/// `account.dav`: where the account's calendars and contacts are, given by hand.
pub(super) fn set_dav(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "account")?;
    let current = s.account(id).and_then(|a| a.config.dav.clone()).unwrap_or_default();
    let caldav = p::str(v, "caldav").map_or(current.caldav.clone(), str::to_string);
    let carddav = p::str(v, "carddav").map_or(current.carddav.clone(), str::to_string);
    let username = match v.get("username") {
        None => current.username.clone(),
        Some(Value::Null) => None,
        Some(u) => u.as_str().map(str::to_string),
    };
    s.set_dav(id, &caldav, &carddav, username.as_deref(), p::str(v, "password"))
}

pub(super) fn list_accounts(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!(s
        .accounts
        .iter()
        .map(|a| json!({
            "account": a.config.id,
            "email": a.config.email,
            "name": a.config.name,
            "accountName": a.config.account_name,
            "addresses": a.config.identities.iter().map(|i| json!({"address": i.email, "name": i.name, "replyTo": i.reply_to, "signature": i.signature})).collect::<Vec<_>>(),
            "graph": a.config.graph,
            "pop": a.config.pop.as_ref().map(|p| format!("{}:{} ({})", p.host, p.port, p.security.code())),
            "ews": a.config.ews,
            "userAgent": a.config.user_agent,
            "rootFolder": a.config.root_folder,
            "imap": format!("{}:{} ({})", a.config.imap.host, a.config.imap.port, a.config.imap.security.code()),
            "smtp": format!("{}:{} ({})", a.config.smtp.host, a.config.smtp.port, a.config.smtp.security.code()),
            "status": a.status,
            "folders": a.folders.iter().map(|f| json!({"path": f.path, "name": f.display_name(), "role": f.role.code(), "unread": f.unread, "total": f.total})).collect::<Vec<_>>(),
        }))
        .collect::<Vec<_>>()))
}

/// Add another address the account's mail is sent from (issue #81), or change the one of that
/// address: what isn't given stays as it was. The account doesn't connect again: it's the same
/// mailbox.
pub(super) fn set_address(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "account")?;
    if s.account(id).is_some_and(|a| a.is_data_file()) {
        return Err(CmdError::Params("mail isn't sent from a data file".into()));
    }
    let mut c = s.config_of(id)?;
    let address = p::req_str(v, "address")?;
    let mut identity =
        c.identity(address).cloned().unwrap_or_else(|| mailcraft_model::Identity { email: address.trim().to_string(), ..Default::default() });
    if let Some(name) = p::str(v, "name") {
        identity.name = name.to_string();
    }
    if let Some(to) = p::str(v, "replyTo") {
        identity.reply_to = to.to_string();
    }
    match v.get("signature") {
        Some(Value::Null) => identity.signature = None,
        Some(Value::String(name)) => identity.signature = Some(name.clone()),
        _ => {}
    }
    if let Some(new_mail) = p::bool(v, "newMail") {
        identity.new_mail = new_mail;
    }
    // An address another account is, or has, would make two accounts answer for it.
    let taken = s.accounts.iter().any(|a| a.config.id != c.id && a.config.has_address(&identity.email));
    if taken {
        return Err(CmdError::Params(format!("{} is another account's address", identity.email.trim())));
    }
    // One of its shared mailboxes: From would list it twice (its mail is sent from that mailbox).
    if c.shared_mailboxes.iter().any(|m| m.eq_ignore_ascii_case(identity.email.trim())) {
        return Err(CmdError::Params(format!("{} is one of this account's shared mailboxes", identity.email.trim())));
    }
    let added = c.identity(&identity.email).is_none();
    c.set_identity(identity.clone()).map_err(CmdError::Params)?;
    let email = c.identity(&identity.email).map(|i| i.email.clone()).unwrap_or_default();
    s.update_account(c, None)?;
    Ok(json!({ "account": id, "address": email, "added": added, "newMail": identity.new_mail }))
}

/// Take an address out of those the account's mail is sent from. A message being written from
/// it goes from the account's own.
pub(super) fn remove_address(s: &mut Session, v: &Value) -> CmdResult {
    let id = p::req_str(v, "account")?;
    let mut c = s.config_of(id)?;
    let address = p::req_str(v, "address")?.trim().to_string();
    if !c.remove_identity(&address) {
        return Err(CmdError::Params(format!("{address} isn't one of this account's other addresses")));
    }
    s.update_account(c, None)?;
    s.address_removed(id, &address);
    Ok(json!({ "account": id, "address": address, "removed": true }))
}

/// Add a shared mailbox to an Exchange (EWS or Microsoft 365) account by its address (Outlook's
/// "Open these additional mailboxes"), or remove one; the account connects again to list its
/// folders.
/// Whether a first shared mailbox added to account `c` (with none yet) asks Microsoft's sign-in
/// for permission to read and send other people's mail: a Microsoft 365 account signed in so.
fn widens_sign_in(c: &mailcraft_model::AccountConfig) -> bool {
    c.graph.is_some() && c.oauth.is_some()
}

impl Session {
    /// Whether a shared mailbox added to `account` now asks Microsoft's sign-in for permission to
    /// read and send other people's mail (its first, on Microsoft 365): for an AI agent's
    /// question to say so.
    pub fn shared_mailbox_widens(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| widens_sign_in(&a.config) && a.config.shared_mailboxes.is_empty())
    }
}

pub(super) fn shared_mailbox(s: &mut Session, v: &Value, add: bool) -> CmdResult {
    let id = p::req_str(v, "account")?;
    let mut c = s.config_of(id)?;
    if c.ews.is_none() && c.graph.is_none() {
        return Err(CmdError::Params("shared mailboxes are opened on Exchange accounts (EWS, Microsoft 365)".into()));
    }
    let address = p::req_str(v, "address")?.trim().to_string();
    let parsed = mailcraft_model::addr::parse_list(&address).map_err(|bad| CmdError::Params(format!("not an email address: {bad}")))?;
    let [one] = parsed.as_slice() else { return Err(CmdError::Params("one address at a time".into())) };
    let email = one.email.trim().to_string();
    let known = c.shared_mailboxes.iter().position(|a| a.eq_ignore_ascii_case(&email));
    if add {
        if email.eq_ignore_ascii_case(&c.email) {
            return Err(CmdError::Params("that's this account's own mailbox".into()));
        }
        if known.is_some() {
            return Err(CmdError::Params(format!("{email} is already open in this account")));
        }
        // One of its other addresses: From would list it twice, the mail going from that address.
        if c.identity(&email).is_some() {
            return Err(CmdError::Params(format!("{email} is one of this account's other addresses")));
        }
        if c.shared_mailboxes.len() >= 20 {
            return Err(CmdError::Params("at most 20 shared mailboxes".into()));
        }
        c.shared_mailboxes.push(email.clone());
    } else {
        let at = known.ok_or_else(|| CmdError::Params(format!("{email} isn't open in this account")))?;
        c.shared_mailboxes.remove(at);
    }
    // The first on Microsoft 365 with Microsoft's sign-in: its permissions for other people's
    // mail are asked for from the next sign-in on (a refreshed token keeps those granted), so
    // the UI signs in now, or the mailbox stays refused.
    let sign_in = add && widens_sign_in(&c) && c.shared_mailboxes.len() == 1;
    s.update_account(c, None)?;
    Ok(json!({ "account": id, "address": email, "added": add, "signIn": sign_in }))
}
