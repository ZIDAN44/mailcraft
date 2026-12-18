//! What an agent's question says of a setting: how it is and how it would be, and what a change
//! that sends, loads or stops warning of more means.

use serde_json::Value;

use super::shown::whole;
use crate::*;

impl MailApp {
    /// Whether what `command` turns on or off is on, and would be: a setting of one switch, or
    /// an account's. `None` for any other.
    fn turned(&self, command: &str, params: &Value) -> Option<(bool, bool)> {
        let s = self.session.as_agent();
        let account = || params.get("account").and_then(Value::as_str).and_then(|id| s.account(id));
        let was = match command {
            "account.readReceipt" => account()?.config.read_receipt,
            "account.onlineOnly" => account()?.config.online_only,
            "mail.workOffline" => s.prefs.work_offline,
            _ => {
                let registry = s.registry();
                let one = |c: &&mailcraft_engine::CommandSpec| !c.setting.is_empty() && !c.setting.contains(',') && c.params.contains("\"on\"");
                let spec = registry.get(command).filter(one)?;
                // Left out of the settings, it's off.
                setting_value(&s, spec.setting).map_or(Some(false), |v| v.as_bool())?
            }
        };
        Some((was, params.get("on").and_then(Value::as_bool).unwrap_or(!was)))
    }

    /// Whether `command` turns something other than one setting on or off (a folder's mark, each
    /// message's): the other way, with no `on`.
    fn switches(command: &str, params: &Value) -> bool {
        match command {
            "folder.favorite" | "folder.markReadWhenShown" | "mail.pin" | "mail.categorize" => true,
            "mail.flag" => followed_up(params).is_empty(),
            _ => false,
        }
    }

    /// Whether [`MailApp::described_as_it_is`] says which way `on` turns it, given or not.
    pub(super) fn says_on(&self, command: &str, params: &Value) -> bool {
        Self::switches(command, params) || self.turned(command, params).is_some()
    }

    /// How the setting `command` changes is, and (one on or off) would be; what any other would
    /// be is among its params, each said.
    pub(super) fn described_as_it_is(&self, command: &str, params: &Value) -> Vec<String> {
        if let Some((was, now)) = self.turned(command, params) {
            return vec![tf!("Was: {text}", text = on_off(was)), tf!("Now: {text}", text = on_off(now))];
        }
        if Self::switches(command, params) {
            return vec![match params.get("on").and_then(Value::as_bool) {
                Some(on) => tf!("Now: {text}", text = on_off(on)),
                None => tl!("On or off, the other way from how it is now").to_string(),
            }];
        }
        let s = self.session.as_agent();
        match command {
            // As its command names them, and the hours as a clock has them.
            "view.webPictures" => {
                let load = if s.prefs.all_pictures {
                    "always"
                } else if s.prefs.auto_pictures {
                    "safe"
                } else {
                    "ask"
                };
                return vec![tf!("Was: {text}", text = load)];
            }
            "calendar.workTime" => {
                let clock = |minutes: u32| format!("{:02}:{:02}", minutes / 60, minutes % 60);
                let hours = s.prefs.work_time;
                return vec![tf!("Was: {text}", text = format!("{} – {}", clock(hours.start.into()), clock(hours.end.into())))];
            }
            _ => {}
        }
        let registry = s.registry();
        let Some(spec) = registry.get(command).filter(|c| !c.setting.is_empty()) else { return Vec::new() };
        let names: Vec<&str> = spec.setting.split(',').collect();
        let line = |name: &&str| {
            let value = match setting_value(&s, name) {
                Some(v) => plain(&v),
                // Left out while it's as MailCraft has it: off, or (the columns) nothing of
                // the user's to say.
                None if matches!(*name, "external_tag" | "auto_pictures") => on_off(false).to_string(),
                None if *name == "list_columns" => return None,
                None => tl!("None").to_string(),
            };
            let value = if names.len() > 1 { tf!("{name}: {value}", name = mailcraft_engine::setting_key(name), value = value) } else { value };
            Some(tf!("Was: {text}", text = value))
        };
        names.iter().filter_map(line).collect()
    }

    /// What a setting an agent turns changes in what MailCraft sends or loads from then on, whole
    /// (found in the seventeenth review: each changed unasked): read receipts asked for, photos
    /// sent with where they were taken, links opened with their tracking, a signature's web
    /// pictures loaded, an account's servers changed, a signature put on every message.
    pub(super) fn described_setting(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let account = text("account").and_then(|id| s.account(id));
        // Said only of what it would do: turned the other way, nothing is weakened.
        let now = self.turned(command, params).map(|(_, now)| now);
        match command {
            "account.readReceipt" if now == Some(true) => account
                .map(|a| tf!("New messages, replies and forwards from {account} ask for a read receipt", account = whole(&a.config.email)))
                .into_iter()
                .collect(),
            "view.photoLocation" if now == Some(true) => vec![tl!("Photos you attach are sent with where they were taken").to_string()],
            // What's lost as MailCraft closes (found in the twenty-second review: unasked).
            "account.onlineOnly" if now == Some(true) => vec![crate::dialogs::online_only_about().to_string()],
            // Found in the twenty-fourth review: each unasked.
            "account.addSharedMailbox" => {
                let mut out = vec![tf!("Shared mailbox: {address}", address = whole(text("address").unwrap_or_default()))];
                if text("account").is_some_and(|a| s.shared_mailbox_widens(a)) {
                    out.push(tl!("Microsoft's sign-in is asked for permission to read and send other people's mail").to_string());
                }
                out
            }
            "view.confirmDelete" if now == Some(false) => vec![tl!("Mail is deleted for good with nothing asked first").to_string()],
            "view.cleanLinks" if now == Some(false) => vec![tl!("Links you open reach their tracking first").to_string()],
            // What a Safety setting stops pointing out (found in the nineteenth review: each
            // weakened unasked).
            "view.messageNotes" if now == Some(false) => {
                vec![tl!("Tracking pictures, links that report clicks and hidden text are no longer pointed out").to_string()]
            }
            "view.senderAddresses" if text("show") == Some("never") => {
                vec![tl!("Sender addresses are never shown in the message list, not even a stranger's").to_string()]
            }
            "view.externalTag" => {
                let mut out = Vec::new();
                if params.get("on").and_then(Value::as_bool) == Some(false) && s.prefs.external_tag {
                    out.push(tl!("Mail from outside the organisation is no longer tagged").to_string());
                }
                let added: Vec<String> = s.org_domains_added(params).iter().map(|d| whole(d)).collect();
                if !added.is_empty() {
                    out.push(tf!("Mail from {domains} is no longer tagged as from outside the organisation", domains = added.join(", ")));
                }
                out
            }
            "compose.signaturePictures" => {
                s.signature_web_pictures().unwrap_or_default().iter().map(|u| tf!("Loads a picture from the web: {link}", link = whole(u))).collect()
            }
            "account.useProviderServers" => match (text("account"), text("host")) {
                (Some(id), Some(host)) => {
                    s.provider_servers_applied(id, host).map_or_else(Vec::new, |c| self.described_config(Some(c), params, false))
                }
                _ => Vec::new(),
            },
            "account.signatureDefaults" => {
                let Some(a) = account else { return Vec::new() };
                let mut out = Vec::new();
                for key in ["new", "reply"] {
                    let Some(given) = params.get(key) else { continue };
                    let named = given.as_str().map(str::trim).filter(|n| !n.is_empty());
                    let sig = named.and_then(|n| a.config.signatures.iter().find(|x| x.name.eq_ignore_ascii_case(n)));
                    let name = named.map_or_else(|| tl!("None").to_string(), whole);
                    out.push(if key == "new" {
                        tf!("Signature on new messages: {name}", name = name)
                    } else {
                        tf!("Signature on replies and forwards: {name}", name = name)
                    });
                    if let Some(sig) = sig {
                        out.extend(Self::described_signature(&serde_json::json!({"signature": sig.text, "html": sig.html, "code": sig.code})));
                    }
                }
                out
            }
            _ => Vec::new(),
        }
    }
}

/// What a follow-up's command gives its message but a flag: its day, its reminder or done,
/// each on a line.
pub(super) fn followed_up(params: &Value) -> Vec<String> {
    let given = |k: &&str| params.get(*k).filter(|v| !v.is_null()).map(|v| tf!("{name}: {value}", name = *k, value = plain(v)));
    ["due", "reminder", "complete"].iter().filter_map(given).collect()
}

/// On or off, in words.
fn on_off(on: bool) -> &'static str {
    if on { tl!("On") } else { tl!("Off") }
}

/// A setting's value as words: what it holds, a name before each where they have one.
fn plain(value: &Value) -> String {
    match value {
        Value::Null => tl!("None").to_string(),
        Value::Bool(on) => on_off(*on).to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(text) if text.is_empty() => tl!("None").to_string(),
        Value::String(text) => whole(text),
        Value::Array(items) if items.is_empty() => tl!("None").to_string(),
        Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(fields) => {
            let one = |(name, value): (&String, &Value)| tf!("{name}: {value}", name = whole(name), value = plain(value));
            fields.iter().map(one).collect::<Vec<_>>().join(", ")
        }
    }
}

/// A setting as it is, by the name its command gives it.
fn setting_value(s: &Session, name: &str) -> Option<Value> {
    serde_json::to_value(&s.prefs).ok()?.get(mailcraft_engine::setting_key(name)).cloned()
}
