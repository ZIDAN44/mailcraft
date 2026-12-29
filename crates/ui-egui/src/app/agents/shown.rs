//! What an agent's question says it does (GHSA-j6hp-9m89-5m2c): the message a Send sends, whom
//! a Quick Step forwards to, what a check of an account's settings changes and whether its
//! password goes with it. Each line as it is, its hidden characters shown and cut short where
//! it's long; and what Send sends tied to what was asked about.

use super::addresses;
use serde_json::Value;

use crate::*;

/// The most characters of a line the question shows; past that, it says how many more.
const LINE_SHOWN: usize = 200;
/// The most characters of a person's name the question shows: their address, after it, is shown
/// whole (found in review: a long name cut it off).
const NAME_SHOWN: usize = 60;

/// Whether `c` is drawn as nothing, or changes how what's around it is drawn: a control (a new
/// line drew what looked like a line of the question's own), a format character (a direction
/// mark turned what followed round), one Unicode says to ignore where it can't be shown (it hid
/// a difference: the Hangul fillers, variation selectors and tag characters among them), a
/// space other than the plain one, or the Braille blank, drawn as a space.
fn hidden(c: char) -> bool {
    use unicode_general_category::{GeneralCategory, get_general_category};
    c.is_control()
        || c == '\u{2800}'
        || default_ignorable(c)
        || match get_general_category(c) {
            GeneralCategory::Format | GeneralCategory::LineSeparator | GeneralCategory::ParagraphSeparator => true,
            GeneralCategory::SpaceSeparator => c != ' ',
            _ => false,
        }
}

/// Unicode's Default_Ignorable_Code_Point (DerivedCoreProperties): characters drawn as nothing
/// where they aren't supported.
fn default_ignorable(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFF8}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

/// Text from a message or an agent as the question shows it: each hidden character as a mark
/// of its own (`[U+202E]`), and cut short past [`LINE_SHOWN`] characters, saying how many more.
pub(super) fn shown(text: &str) -> String {
    cut(text, LINE_SHOWN)
}

/// What closes a quotation in some language, or looks like it (primes, their full-width and
/// ornamental forms).
fn is_quote(c: char) -> bool {
    matches!(
        c,
        '"' | '«' | '»'
            | '`'
            | '´'
            | '\u{02B9}'..='\u{02BF}'
            | '\u{02DD}'
            | '\u{02EE}'
            | '\u{05F3}'..='\u{05F4}'
            | '\u{2018}'..='\u{201F}'
            | '\u{2032}'..='\u{2037}'
            | '\u{2039}'..='\u{203A}'
            | '\u{2057}'
            | '\u{275B}'..='\u{2760}'
            | '\u{276E}'..='\u{276F}'
            | '\u{2E00}'..='\u{2E0D}'
            | '\u{2E1C}'..='\u{2E1D}'
            | '\u{2E20}'..='\u{2E21}'
            | '\u{2E42}'
            | '\u{300A}'..='\u{300F}'
            | '\u{301D}'..='\u{301F}'
            | '\u{FF02}'
            | '\u{FF07}'
            | '\u{FF40}'
            | '\u{FF62}'..='\u{FF63}'
            | '\u{1F676}'..='\u{1F678}'
    )
}

/// An agent's own name as the question has it, without the quotes of any language it's put in.
pub(super) fn shown_name(name: &str) -> String {
    let name: String = name.trim().chars().filter(|c| !is_quote(*c)).collect();
    cut(&name, 40)
}

/// [`shown`], with more of it: a command's params where agents' actions are listed.
pub(super) fn shown_most(text: &str) -> String {
    cut(text, 900)
}

/// "… and 12 more characters": how much of a text cut short isn't shown.
pub(super) fn more_characters(n: usize) -> String {
    if n == 1 { tl!("… and 1 more character").to_string() } else { tf!("… and {n} more characters", n = n) }
}

/// [`shown`], cut past `most` characters.
fn cut(text: &str, most: usize) -> String {
    let total = text.chars().count();
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i == most {
            out.push(' ');
            out.push_str(&more_characters(total - most));
            break;
        }
        if hidden(c) {
            out.push_str(&format!("[U+{:04X}]", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// A file or folder on this computer, or what a rule or a Quick Step does, as the question shows
/// it: whole, its hidden characters marked (found in the ninth review: cut short, where it went
/// could be hidden past the cut; in the eleventh, a long condition hid a rule's delete).
pub(super) fn whole(text: &str) -> String {
    cut(text, usize::MAX)
}

/// A server, whole as a URL is (found in the thirteenth review: a server's name, cut at 200
/// characters, hid where the password went past what was shown), and how it's encrypted.
pub(super) fn server_whole(srv: &mailcraft_engine::model::ServerConfig) -> String {
    use mailcraft_engine::model::Security;
    let server = format!("{}:{}", whole(&addresses::shown(srv.host.trim())), srv.port);
    match srv.security {
        Security::None => tf!("{server}, not encrypted", server = server),
        Security::Tls => format!("{server}, SSL/TLS"),
        Security::StartTls => format!("{server}, STARTTLS"),
    }
}

/// A person as the question shows them: their address whole, its hidden characters marked, after
/// their name cut short past [`NAME_SHOWN`] characters; what isn't an address, as [`shown`].
pub(super) fn person(text: &str) -> String {
    match mailcraft_engine::model::addr::parse_list(text).ok().as_deref() {
        Some([a]) if a.name.trim().is_empty() => cut(a.email.trim(), usize::MAX),
        Some([a]) => format!("{} <{}>", cut(a.name.trim(), NAME_SHOWN), cut(a.email.trim(), usize::MAX)),
        _ => shown(text),
    }
}

/// The people a To, Cc or Bcc names, as the question shows them: every one, each as [`person`]
/// (found in review: past 200 characters, "and 1 more" hid an address added among many).
pub(super) fn people(list: &str) -> String {
    let all = mailcraft_engine::model::addr::split_outside_quotes(list).into_iter().map(str::trim).filter(|p| !p.is_empty());
    all.map(person).collect::<Vec<_>>().join("; ")
}

impl MailApp {
    /// The message being written, as Send would send it: who from and to, where replies go, when
    /// it goes, its subject and files.
    pub(super) fn described_send(&self) -> Vec<String> {
        let s = &self.session;
        let Some(c) = s.compose.as_ref() else { return Vec::new() };
        let from = if c.from.trim().is_empty() { s.account(&c.account).map(|a| a.config.email.clone()).unwrap_or_default() } else { c.from.clone() };
        let mut out = vec![tf!("From: {who}", who = person(&from))];
        if !c.to.trim().is_empty() {
            out.push(tf!("To: {who}", who = people(&c.to)));
        }
        if !c.cc.trim().is_empty() {
            out.push(tf!("Cc: {names}", names = people(&c.cc)));
        }
        if !c.bcc.trim().is_empty() {
            out.push(tf!("Bcc: {names}", names = people(&c.bcc)));
        }
        if !c.reply_to.trim().is_empty() {
            out.push(tf!("Replies go to: {who}", who = people(&c.reply_to)));
        }
        if let Some(at) = c.send_after.filter(|at| *at > s.clock.now) {
            let when = crate::i18n::date(&mailcraft_engine::model::dates::full_time(at, &s.clock));
            out.push(tf!("Sent no sooner than {when}", when = when));
        }
        out.push(tf!("Subject: “{subject}”", subject = shown(&c.subject)));
        // Every file, each name whole (found in review: cut short with the rest of the list).
        if !c.attachments.is_empty() {
            let names: Vec<String> = c.attachments.iter().map(|f| cut(&f.name, usize::MAX)).collect();
            out.push(tf!("Files: {names}", names = names.join(", ")));
        }
        // How it goes (found in review: not said).
        out.push(protection(c.encrypt, c.sign));
        out
    }

    /// What turning a message's signing or encryption on or off leaves it as: the message being
    /// written, as it would go.
    pub(super) fn described_security(&self, params: &Value) -> Vec<String> {
        let Some(c) = self.session.compose.as_ref() else { return Vec::new() };
        let encrypt = params.get("encrypt").and_then(Value::as_bool).unwrap_or(c.encrypt);
        let sign = params.get("sign").and_then(Value::as_bool).unwrap_or(c.sign);
        let mut out = vec![tf!("Subject: “{subject}”", subject = shown(&c.subject)), protection(encrypt, sign)];
        if c.encrypt_auto && params.get("encrypt").and_then(Value::as_bool).is_some() {
            out.push(tl!("Encryption no longer follows who can receive it").to_string());
        }
        out
    }

    /// What the Quick Step `params` name does: whom it forwards each message to, then each of its
    /// actions (found in the ninth review: a step that moved mail was asked about by its forward
    /// alone); the one run, or as created or edited.
    pub(super) fn described_quick_step(&self, command: &str, params: &Value) -> Vec<String> {
        use mailcraft_engine::model::organize::RuleAction;
        let s = &self.session;
        let index = |v: &Value| v.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
        let numbered = || command.strip_prefix("quickStep.").and_then(|n| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(1));
        let name = params.get("name").and_then(Value::as_str);
        let forward = |k: &str| params.get("forward").and_then(|f| f.get(k)).and_then(Value::as_str).map(str::to_string);
        let (to, added, actions) = match command {
            "quickStep.run" => (
                s.quick_step_forward_to(name, index(params)),
                s.quick_step_subject_added(name, index(params)),
                s.quick_step_actions(name, index(params)),
            ),
            "quickStep.create" | "quickStep.edit" => (
                forward("to"),
                forward("addToSubject"),
                params.get("actions").cloned().and_then(|a| serde_json::from_value::<Vec<RuleAction>>(a).ok()).unwrap_or_default(),
            ),
            _ => match numbered() {
                Some(i) => (s.quick_step_forward_to(None, Some(i)), s.quick_step_subject_added(None, Some(i)), s.quick_step_actions(None, Some(i))),
                None => (None, None, Vec::new()),
            },
        };
        let mut out: Vec<String> =
            to.filter(|t| !t.trim().is_empty()).map(|t| tf!("Forwards each message to: {who}", who = people(&t))).into_iter().collect();
        // What each forward's subject has added (found in the sixteenth review: unsaid).
        if let Some(a) = added.filter(|a| !a.trim().is_empty()) {
            out.push(tf!("Added to each forward's subject: {words}", words = whole(&a)));
        }
        if !actions.is_empty() {
            out.push(tf!("Actions: {actions}", actions = whole(&crate::dialogs::describe_actions(s, &actions))));
        }
        out
    }

    /// What a check of an account's settings (`account.check`), or a change of them
    /// (`account.update`, `check` false), signs in with: for an account's own, what differs from
    /// how it's kept (a server, a certificate trusted, whom it signs in as and how), and whether
    /// the password kept for it goes with it; for a new one, its servers and user name. A change
    /// reconnects at once with the password it has (found in the fourteenth review: asked about
    /// by the account's address alone, its servers changed went unsaid).
    pub(super) fn described_check(&self, params: &Value, check: bool) -> Vec<String> {
        self.described_config(None, params, check)
    }

    /// As [`MailApp::described_check`], of `config` where it's given in place of what the params
    /// make (`account.useProviderServers`'s servers).
    pub(super) fn described_config(&self, config: Option<mailcraft_engine::model::AccountConfig>, params: &Value, check: bool) -> Vec<String> {
        use mailcraft_engine::model::IncomingServer;
        let s = &self.session;
        let Some(c) = config.or_else(|| s.account_to_check(params)) else { return Vec::new() };
        let kept = params.get("account").and_then(Value::as_str).and_then(|id| s.account(id)).map(|a| a.config.clone());
        // Each how it's encrypted (found in review: a change of it alone said nothing).
        let at = server_whole;
        // The one the check signs in to, as it chooses it (found in the thirteenth review: this
        // chose JMAP first and the check POP, on a POP account given a JMAP address).
        let incoming = |a: &mailcraft_engine::model::AccountConfig| match a.incoming_server() {
            // Looked for where the address's domain says it is.
            IncomingServer::Ews(mailcraft_engine::model::EWS_AUTODISCOVER) => {
                Some(format!("{} (Autodiscover)", whole(a.email.rsplit('@').next().unwrap_or_default())))
            }
            IncomingServer::Graph(u) | IncomingServer::Ews(u) | IncomingServer::Jmap(u) => Some(whole(&addresses::shown(u))),
            IncomingServer::Pop(srv) => Some(at(srv)),
            IncomingServer::Imap(srv) => (!srv.host.trim().is_empty()).then(|| at(srv)),
        };
        let outgoing = |a: &mailcraft_engine::model::AccountConfig| (!a.is_api() && !a.smtp.host.trim().is_empty()).then(|| at(&a.smtp));
        let mut out = Vec::new();
        let differs = |now: &dyn Fn(&mailcraft_engine::model::AccountConfig) -> bool| kept.as_ref().is_none_or(now);
        if let Some(i) = incoming(&c).filter(|i| differs(&|k| incoming(k).as_ref() != Some(i))) {
            out.push(tf!("Incoming server: {server}", server = i));
        }
        if let Some(o) = outgoing(&c).filter(|o| differs(&|k| outgoing(k).as_ref() != Some(o))) {
            out.push(tf!("Outgoing server: {server}", server = o));
        }
        if kept.as_ref().is_some_and(|k| !k.email.eq_ignore_ascii_case(&c.email)) {
            out.push(tf!("Account's address: {email}", email = whole(&c.email)));
        }
        if differs(&|k| k.login_name() != c.login_name()) {
            out.push(tf!("Signs in as: {user}", user = whole(c.login_name())));
        }
        if let Some(user) = c.smtp_username.as_deref().filter(|u| differs(&|k| k.smtp_username.as_deref() != Some(*u))) {
            out.push(tf!("Outgoing server signs in as: {user}", user = whole(user)));
        }
        // Its own outgoing sign-in taken away: as the account signs in.
        if c.smtp_username.is_none() && kept.as_ref().is_some_and(|k| k.smtp_username.is_some()) {
            out.push(tf!("Outgoing server signs in as: {user}", user = whole(c.login_name())));
        }
        // Whether mail stays on a POP server (found in the fifteenth review: a change to delete
        // it there was unsaid).
        let pop = |a: &mailcraft_engine::model::AccountConfig| {
            matches!(a.incoming_server(), IncomingServer::Pop(_)).then_some((a.pop_delete, a.pop_keep_days, a.pop_delete_with_trash))
        };
        if let Some((delete, keep_days, with_trash)) = pop(&c).filter(|p| differs(&|k| pop(k).as_ref() != Some(p))) {
            out.push(match (delete, keep_days) {
                (true, _) => tl!("Mail is deleted from the POP server once it's downloaded").to_string(),
                (false, Some(1)) => tl!("Mail is deleted from the POP server 1 day after it's downloaded").to_string(),
                (false, Some(days)) => tf!("Mail is deleted from the POP server {days} days after it's downloaded", days = days),
                (false, None) => tl!("A copy of mail stays on the POP server").to_string(),
            });
            if with_trash && !delete {
                out.push(tl!("Mail deleted here for good is deleted from the POP server").to_string());
            }
        }
        // One given, and the servers it's sent to (never the password itself): the words named
        // the servers alone, and said nothing of it. Sent to none (the sign-in is in the browser,
        // or the outgoing server takes none), it's only said to be given.
        let given = |key: &str| params.get(key).and_then(Value::as_str).is_some_and(|p| !p.is_empty());
        let own = c.smtp_username.is_some();
        let sends = outgoing(&c).filter(|_| c.smtp_sign_in != mailcraft_engine::model::SignInMethod::None);
        // One that signs in in the browser has no password to send, and calendars alone aren't
        // checked before they're added.
        let by_password = c.oauth.is_none() && c.graph.is_none();
        let sent = by_password && !(check && params.get("dav").is_some_and(Value::is_string));
        let mut goes = Vec::new();
        for (key, servers) in [("password", [incoming(&c), sends.clone().filter(|_| !own)]), ("smtpPassword", [None, sends.clone().filter(|_| own)])]
        {
            if !given(key) {
                continue;
            }
            let to: Vec<String> = servers.into_iter().flatten().filter(|_| sent).collect();
            if to.is_empty() {
                goes.push(super::unsaid::is_given(key));
            }
            goes.extend(to.into_iter().map(|server| tf!("A new password goes to {server}", server = server)));
        }
        if let Some(k) = &kept {
            if k.sign_in != c.sign_in {
                out.push(tf!("Sign-in: {method}", method = crate::dialogs::sign_in_method_name(c.sign_in)));
            }
            if k.smtp_sign_in != c.smtp_sign_in {
                out.push(tf!("Outgoing server's sign-in: {method}", method = crate::dialogs::sign_in_method_name(c.smtp_sign_in)));
            }
            // Whole (found in the sixteenth review: cut to 16 characters, one that began the same
            // passed for another).
            for fp in c.trusted_certificates.iter().filter(|f| !k.trusted_certificates.iter().any(|t| t.eq_ignore_ascii_case(f))) {
                out.push(tf!("Trusts certificate {fingerprint}", fingerprint = whole(fp)));
            }
            if k.root_folder != c.root_folder {
                let folder = c.root_folder.as_deref().map_or_else(|| tl!("None").to_string(), whole);
                out.push(tf!("Root folder: {folder}", folder = folder));
            }
            if k.online_only != c.online_only {
                out.push(
                    if c.online_only { tl!("Keeps none of its mail on this computer") } else { tl!("Keeps its mail on this computer") }.to_string(),
                );
            }
            // Each password kept, where none is given, and the server it goes to: a check's,
            // whatever made it ask; a change's, where it signs in elsewhere or otherwise (found in
            // the fifteenth review: the outgoing server's own went to a new outgoing server, said
            // of neither, when the incoming one's alone was given).
            // A sign-in in the browser goes where a change of its servers says; its check sends none.
            if !by_password {
                if !check && !out.is_empty() {
                    let servers = [incoming(&c), sends].into_iter().flatten();
                    let said: Vec<String> = servers.map(|server| tf!("Its sign-in from the browser goes to {server}", server = server)).collect();
                    out.extend(said);
                }
            } else if check || !out.is_empty() {
                if let Some(i) = incoming(&c).filter(|_| !given("password")) {
                    out.push(tf!("The password it has goes to {server}", server = i));
                }
                match (sends, own) {
                    (Some(o), true) if !given("smtpPassword") => {
                        out.push(tf!("The outgoing server's password it has goes to {server}", server = o));
                    }
                    (Some(o), false) if !given("password") => out.push(tf!("The password it has goes to {server}", server = o)),
                    _ => {}
                }
            }
            if !check && k.name != c.name {
                out.push(tf!("Name: {name}", name = whole(&c.name)));
            }
        }
        out.extend(goes);
        out
    }

    /// Where an account's calendars and contacts (`account.dav`) are to come from, whole, whom
    /// they sign in as, and whether the account's mail password goes to them (found in the
    /// fourteenth review: asked about by the account's address alone, a calendar server
    /// elsewhere was sent the mail password).
    pub(super) fn described_dav(&self, params: &Value) -> Vec<String> {
        let s = &self.session;
        let Some(a) = params.get("account").and_then(Value::as_str).and_then(|id| s.account(id)) else { return Vec::new() };
        // As the run takes them (`set_dav`): what isn't given stays as it is.
        let kept = a.config.dav.clone().unwrap_or_default();
        let given = |k: &str, was: &str| params.get(k).and_then(Value::as_str).map_or(was.to_string(), str::to_string);
        let (caldav, carddav) = (given("caldav", &kept.caldav), given("carddav", &kept.carddav));
        let user = match params.get("username") {
            None => kept.username.clone(),
            Some(u) => u.as_str().map(str::to_string),
        };
        let user = user.map(|u| u.trim().to_string()).filter(|u| !u.is_empty());
        let mut out = Vec::new();
        if !caldav.trim().is_empty() {
            out.push(tf!("Calendar server: {url}", url = whole(&addresses::shown(caldav.trim()))));
        }
        if !carddav.trim().is_empty() {
            out.push(tf!("Contacts server: {url}", url = whole(&addresses::shown(carddav.trim()))));
        }
        out.push(tf!("Signs in as: {user}", user = whole(user.as_deref().unwrap_or(a.config.login_name()))));
        if user.is_none() {
            out.push(tl!("The account's mail password goes to them").to_string());
        }
        out
    }

    /// An address the account's mail is to be sent from (`account.setAddress`), whole: the
    /// address, the name shown with it, where replies go and its signature.
    pub(super) fn described_address(params: &Value) -> Vec<String> {
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let mut out = Vec::new();
        if let Some(a) = text("address") {
            out.push(tf!("Address: {address}", address = whole(a.trim())));
        }
        if let Some(n) = text("name") {
            out.push(tf!("Name: {name}", name = whole(n)));
        }
        if let Some(r) = text("replyTo") {
            out.push(tf!("Replies go to: {who}", who = whole(r)));
        }
        if let Some(n) = text("signature") {
            out.push(tf!("Signature: {name}", name = whole(n)));
        }
        if params.get("newMail").and_then(Value::as_bool) == Some(true) {
            out.push(tl!("New mail is written from it").to_string());
        }
        out
    }

    /// The details `account.details` puts in the organisation's signature on every message from
    /// the account, each by its name in the form and whole (found in the sixteenth review: never
    /// asked about).
    pub(super) fn described_details(params: &Value) -> Vec<String> {
        let fields = [
            ("name", tl!("Name")),
            ("title", tl!("Job title")),
            ("department", tl!("Department")),
            ("phone", tl!("Phone")),
            ("mobile", tl!("Mobile")),
            ("office", tl!("Office")),
            ("company", tl!("Company")),
        ];
        let given = fields.into_iter().filter_map(|(k, name)| Some((name, params.get(k)?.as_str()?)));
        given
            .map(|(name, v)| tf!("{name}: {value}", name = name, value = if v.trim().is_empty() { tl!("None").to_string() } else { whole(v) }))
            .collect()
    }

    /// Each entry a command puts on the safe senders list, whole, and what that does (found in
    /// the seventeenth review: never asked about, and a safe sender's web pictures load).
    /// And (found in the twenty-fifth review) each it blocks: their mail goes to Junk in every
    /// account.
    pub(super) fn described_safe(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let safe = s
            .safe_entries_added(command, params)
            .into_iter()
            .map(|e| tf!("Makes {sender} a safe sender: web pictures in their mail load, and their mail stays out of Junk", sender = whole(&e)));
        let blocked = s
            .blocked_entries_added(command, params)
            .into_iter()
            .map(|e| tf!("Blocks {sender}: mail from it goes to Junk in every account", sender = whole(&e)));
        safe.chain(blocked).collect()
    }

    /// The meeting link a command puts in invitations, whole: a room added or made the default,
    /// the default room turned on for every meeting with guests, or the one an event's
    /// invitations will carry (found in the seventeenth review: an agent's room went into every
    /// new meeting's invitations, never asked about).
    pub(super) fn described_meetings(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let line = match command {
            "meetings.addRoom" => text("url").map(|u| tf!("Meeting room link: {link}", link = whole(u))),
            // Found in the twenty-second review: its links shown as ways to join, unasked.
            "meetings.addHost" => text("host").map(|h| tf!("Links to {host} in invitations are shown as ways to join the meeting", host = whole(h))),
            "meetings.defaultRoom" => text("room")
                .and_then(|r| s.meeting_room_link(r))
                .map(|u| tf!("Default meeting room link: {link}", link = whole(&addresses::shown(&u)))),
            "meetings.forAll" => {
                let on = params.get("on").and_then(Value::as_bool).unwrap_or(!s.prefs.meeting_for_all);
                let link = s.meeting_room_link("").map_or_else(|| tl!("None").to_string(), |u| whole(&u));
                on.then(|| tf!("Every new meeting with guests gets the default room's link: {link}", link = link))
            }
            _ => s.meeting_added(command, params).map(|(name, url)| {
                if name.trim().is_empty() {
                    tf!("Online meeting in the invitations: {link}", link = whole(&url))
                } else {
                    tf!("Online meeting in the invitations: {room}, {link}", room = whole(&name), link = whole(&url))
                }
            }),
        };
        line.into_iter().collect()
    }

    /// What a contact's command adds, an address at a time, whole: each is then taken as someone
    /// the user writes to, its lookalikes' checks quiet for it (found in the eighteenth review:
    /// an agent's card for a lookalike domain, unasked, silenced them).
    pub(super) fn described_contact(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let Some((name, added)) = s.contact_addresses_added(command, params) else { return Vec::new() };
        added
            .iter()
            .map(|e| tf!("Saves {email} on the contact “{name}”: it's then treated as someone you write to", email = whole(e), name = whole(&name)))
            .collect()
    }

    /// Where `account.discover` asks for an address's settings, sending it (found in the
    /// eighteenth review: an agent's reached any domain, unasked).
    pub(super) fn described_discovery(&self, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        s.discovery_reaches_out(params)
            .map(|(email, domain)| {
                tf!("Asks {domain} and the web for its mail server settings, sending {email}", domain = whole(&domain), email = whole(&email))
            })
            .into_iter()
            .collect()
    }

    /// A template saved in another's place: which, and its text before and after, whole (found
    /// in the eighteenth review: one replaced unasked, with no Undo).
    pub(super) fn described_template(&self, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let Some((before, after)) = s.template_replaced(params) else { return Vec::new() };
        vec![
            tf!("Replaces the template “{title}”", title = whole(&before.title)),
            tf!("Before: {text}", text = whole(&before.text)),
            tf!("After: {text}", text = whole(&after.text)),
        ]
    }

    /// What a deletion with no Undo takes, whole, and that it's for good (found in the
    /// eighteenth review: a contact, note, task, template or signature deleted unasked; in the
    /// twenty-third, an event, a Quick Step, a Search Folder, a category, a meeting room or
    /// host, a shared mailbox, a certificate trusted and an address).
    pub(super) fn described_deleted(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let named = |k: &str| text(k).map(whole).unwrap_or_default();
        let mut out = match command {
            // Named with its time below, as every event's command is; a series said whole.
            "event.delete" => {
                let event = text("uid").and_then(|uid| s.find_event_in(text("account"), uid));
                let series = event.is_some_and(|(_, e)| e.event.repeats());
                (series && params.get("occurrence").and_then(Value::as_i64).is_none())
                    .then(|| tl!("The whole series, every occurrence").to_string())
                    .into_iter()
                    .collect()
            }
            "quickStep.delete" => vec![tf!("Quick Step: “{name}”", name = named("name"))],
            "searchFolder.delete" => vec![tf!("Search Folder: “{name}”", name = named("name"))],
            "category.delete" => vec![tf!("Category: “{name}”", name = named("name"))],
            "meetings.removeRoom" => {
                text("room").and_then(|r| s.meeting_room_link(r)).map(|u| tf!("Meeting room link: {link}", link = whole(&u))).into_iter().collect()
            }
            "meetings.removeHost" => vec![tf!("Meeting host: {host}", host = named("host"))],
            "account.removeSharedMailbox" => vec![tf!("Shared mailbox: {address}", address = named("address"))],
            "account.forgetCertificate" => vec![tf!("Certificate trusted: {fingerprint}", fingerprint = named("fingerprint"))],
            "account.removeAddress" => {
                let address = text("address").unwrap_or_default().trim();
                let mut out = vec![tf!("Address: {address}", address = whole(address))];
                let own = text("account").and_then(|a| s.account(a)).map(|a| a.config.email.clone()).unwrap_or_default();
                let from_it =
                    s.all_composes().any(|c| !c.sending && Some(c.account.as_str()) == text("account") && c.from.eq_ignore_ascii_case(address));
                if from_it && !address.is_empty() {
                    out.push(tf!("Messages being written from it go from {address} instead", address = whole(&own)));
                }
                out
            }
            "contact.delete" => text("uid")
                .and_then(|uid| s.find_person(uid))
                .map(|p| {
                    let emails: Vec<String> = p.card.emails.iter().map(|e| whole(&e.value)).collect();
                    if emails.is_empty() {
                        tf!("Contact: “{name}”", name = whole(&p.card.display()))
                    } else {
                        tf!("Contact: “{name}”, {emails}", name = whole(&p.card.display()), emails = emails.join(", "))
                    }
                })
                .into_iter()
                .collect(),
            "note.delete" => {
                let uid = text("uid").unwrap_or_default();
                s.notes("").iter().find(|n| n.note.uid == uid).map(|n| tf!("Note: “{text}”", text = whole(&n.note.text))).into_iter().collect()
            }
            "templates.remove" => text("title")
                .and_then(|t| s.template(t))
                .map(|t| vec![tf!("Template: “{title}”", title = whole(&t.title)), tf!("Text: {text}", text = whole(&t.text))])
                .unwrap_or_default(),
            "account.removeSignature" => {
                let sig = text("account").and_then(|a| s.account(a)).and_then(|a| {
                    let name = text("name")?;
                    a.config.signatures.iter().find(|x| x.name.eq_ignore_ascii_case(name.trim())).cloned()
                });
                sig.map(|x| Self::described_signature(&serde_json::json!({"name": x.name, "signature": x.text, "html": x.html, "code": x.code})))
                    .unwrap_or_default()
            }
            // Its title is said with the task.
            _ => Vec::new(),
        };
        out.push(tl!("Deleted for good: it can't be undone").to_string());
        out
    }

    /// Automatic replies as `account.setVacation` sets them: on or off, and what they say and to
    /// whom, whole (found in the fifteenth review: unsaid, the reply to people outside past the
    /// JSON's cut).
    pub(super) fn described_vacation(params: &Value) -> Vec<String> {
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let mut out = Vec::new();
        match params.get("enabled").and_then(Value::as_bool) {
            Some(true) => out.push(tl!("Automatic replies turned on").to_string()),
            Some(false) => out.push(tl!("Automatic replies turned off").to_string()),
            None => {}
        }
        if let Some(s) = text("subject") {
            out.push(tf!("Subject: “{subject}”", subject = whole(s)));
        }
        if let Some(t) = text("text") {
            out.push(tf!("Reply: {text}", text = whole(t)));
        }
        if let Some(t) = text("external") {
            out.push(tf!("Reply to people outside the organization: {text}", text = whole(t)));
        }
        match text("outside") {
            Some("all") => out.push(tl!("Everyone outside the organization gets one").to_string()),
            Some("known") => out.push(tl!("Only your contacts outside the organization get one").to_string()),
            Some("none") => out.push(tl!("No one outside the organization gets one").to_string()),
            _ => {}
        }
        out
    }

    /// A signature as `account.setSignature` keeps it, whole, its hidden characters marked: what
    /// every message it's added to carries (found in the fourteenth review: never asked about).
    pub(super) fn described_signature(params: &Value) -> Vec<String> {
        let text = |k: &str| params.get(k).and_then(Value::as_str);
        let mut out = Vec::new();
        if let Some(n) = text("name") {
            out.push(tf!("Signature: {name}", name = whole(n)));
        }
        if let Some(t) = text("signature") {
            out.push(tf!("Text: {text}", text = whole(t)));
        }
        for code in [text("html"), text("code")].into_iter().flatten() {
            out.push(tf!("HTML: {code}", code = whole(code)));
        }
        out
    }
}

impl MailApp {
    /// What a rule command would do, rule by rule, in the Rules dialog's words: whose mail each
    /// acts on, and whether it's off (found in review: asked about by its name alone, a rule
    /// moves, deletes and files mail).
    pub(super) fn described_rules(&self, command: &str, params: &Value) -> Vec<String> {
        use mailcraft_engine::model::organize::Rule;
        let s = &self.session;
        let email = |a: &str| s.account(a).map_or_else(|| a.to_string(), |x| x.config.email.clone());
        let line = |r: &Rule| {
            let whose = r.account.as_deref().map_or_else(|| tl!("every account").to_string(), email);
            let what = crate::dialogs::describe(s, r);
            let mut l = tf!("Rule “{name}”, for {whose}: {what}", name = shown(&r.name), whose = shown(&whose), what = whole(&what));
            // Rules after it then left out (found in the sixteenth review: unsaid).
            if r.stop {
                l = tf!("{rule}; then stop processing more rules", rule = l);
            }
            if !r.enabled {
                l = tf!("{rule} (turned off)", rule = l);
            }
            l
        };
        let index = params.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
        let given = |k: &str| params.get(k).cloned().and_then(|v| serde_json::from_value::<Rule>(v).ok());
        let mut rules: Vec<Rule> = Vec::new();
        let mut out = Vec::new();
        // Said against the rules here, in place of them: what's new, changed and gone.
        let mut replacing = false;
        if let Some(a) = params.get("account").and_then(Value::as_str) {
            out.push(tf!("Account: {email}", email = shown(&email(a))));
        }
        match command {
            "rules.add" => rules.extend(given("rule")),
            // A rule on the server changed: what it was, then what it's to be (found in review:
            // it read as a new one).
            "rules.serverSave" => {
                let account = params.get("account").and_then(Value::as_str).unwrap_or_default();
                let id = params.get("id").and_then(Value::as_str).filter(|i| !i.is_empty());
                let old = id.and_then(|id| match s.server_rules(account) {
                    mailcraft_engine::ServerRulesState::Loaded { rules: kept, .. } => kept.rules.iter().find(|r| r.id == id).cloned(),
                    _ => None,
                });
                match (id, old) {
                    (Some(_), Some(o)) => {
                        out.push(tf!("Was: {rule}", rule = o.rule.as_ref().map_or_else(|| tf!("Rule “{name}”", name = shown(&o.name)), line)));
                        out.extend(given("rule").iter().map(|r| tf!("Changed: {rule}", rule = line(r))));
                    }
                    (Some(_), None) => out.extend(given("rule").iter().map(|r| tf!("Changed: {rule}", rule = line(r)))),
                    (None, _) => out.extend(given("rule").iter().map(|r| tf!("New: {rule}", rule = line(r)))),
                }
            }
            "rules.set" => {
                replacing = true;
                out.push(tl!("In place of every rule here:").to_string());
                rules = params.get("rules").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            }
            "rules.import" => {
                let path = params.get("path").and_then(Value::as_str).unwrap_or_default();
                out.push(tf!("Rules from {path}", path = whole(path)));
                if params.get("replace").and_then(Value::as_bool) == Some(true) {
                    replacing = true;
                    out.push(tl!("In place of every rule here:").to_string());
                }
                match s.agent_rules_in(params) {
                    Ok(r) => rules = r,
                    Err(e) => out.push(shown(&e.to_string())),
                }
            }
            "rules.delete" => rules.extend(index.and_then(|i| s.rules.get(i)).cloned()),
            // Every rule it writes, and where (found in the seventh review: neither was said).
            "rules.export" => {
                out.push(tf!("File: {path}", path = whole(params.get("path").and_then(Value::as_str).unwrap_or_default())));
                rules = s.agent_rules_exported().into_iter().cloned().collect();
            }
            "rules.run" => {
                rules = match index {
                    Some(i) => s.rules.get(i).cloned().into_iter().map(|r| Rule { enabled: true, ..r }).collect(),
                    // Those an agent's run takes (found in the eleventh review: every one was listed).
                    None => s.rules.iter().filter(|r| r.enabled && s.agent_sees_rule(r)).cloned().collect(),
                };
                out.push(if params.get("inbox").and_then(Value::as_bool) == Some(true) {
                    tl!("On the mail in the Inbox, and in Sent for rules for mail you send").to_string()
                } else {
                    tl!("On the messages in the list").to_string()
                });
            }
            "rules.serverSwitch" | "rules.serverMove" | "rules.serverDelete" => {
                let account = params.get("account").and_then(Value::as_str).unwrap_or_default();
                let id = params.get("id").and_then(Value::as_str).unwrap_or_default();
                if let mailcraft_engine::ServerRulesState::Loaded { rules: kept, .. } = s.server_rules(account)
                    && let Some(r) = kept.rules.iter().find(|r| r.id == id)
                {
                    out.push(tf!("Rule “{name}”", name = shown(&r.name)));
                }
                let on = params.get("on").and_then(Value::as_bool);
                let up = params.get("up").and_then(Value::as_bool);
                out.push(
                    match (command, on, up) {
                        ("rules.serverSwitch", Some(true), _) => tl!("Turned on"),
                        ("rules.serverSwitch", _, _) => tl!("Turned off"),
                        ("rules.serverMove", _, Some(true)) => tl!("Moved up"),
                        ("rules.serverMove", _, _) => tl!("Moved down"),
                        _ => tl!("Deleted"),
                    }
                    .to_string(),
                );
            }
            _ => {}
        }
        // Outlook's own copy of the server's rules taken away with it (found in review: not said).
        if command.starts_with("rules.server") && params.get("dropOutlookList").and_then(Value::as_bool) == Some(true) {
            out.push(tl!("Outlook's own copy of these rules is removed, with its rules that are turned off or run only on its computer").to_string());
        }
        // Every one, uncut (found in review: past 20, "and 2 more rules" hid what they did).
        if !replacing {
            out.extend(rules.iter().map(line));
            return out;
        }
        // The rules here an agent's command replaces: those of accounts kept from agents stay.
        let here: Vec<&Rule> = s.rules.iter().filter(|r| r.account.as_deref().is_none_or(|a| s.agent_sees(a))).collect();
        let mut same = 0;
        for r in &rules {
            if here.contains(&r) {
                same += 1;
            } else if here.iter().any(|h| h.name == r.name) {
                out.push(tf!("Changed: {rule}", rule = line(r)));
            } else {
                out.push(tf!("New: {rule}", rule = line(r)));
            }
        }
        for h in here.iter().filter(|h| !rules.iter().any(|r| r == **h || r.name == h.name)) {
            out.push(tf!("Removed: {rule}", rule = line(h)));
        }
        // Run in another order: said (found in review: rules as they are, reordered, said nothing).
        let kept_order: Vec<&Rule> = here.iter().copied().filter(|h| rules.contains(h)).collect();
        let new_order: Vec<&Rule> = rules.iter().filter(|r| here.contains(r)).collect();
        if kept_order != new_order {
            out.push(tl!("The order of the rules changes").to_string());
        }
        if same > 0 {
            out.push(tf!("Rules as they are: {n}", n = same));
        }
        out
    }
}

/// Whether a message goes encrypted and signed, in words.
fn protection(encrypt: bool, sign: bool) -> String {
    match (encrypt, sign) {
        (true, true) => tl!("Encrypted and signed"),
        (true, false) => tl!("Encrypted, not signed"),
        (false, true) => tl!("Not encrypted, signed"),
        (false, false) => tl!("Not encrypted or signed"),
    }
    .to_string()
}

impl MailApp {
    /// Where a command puts or takes what it acts on, in words (found in review: only in the
    /// params, folded away under Details once the question said anything): the invitation it
    /// answers, the attachment it saves, the file or folder on this computer it writes, the
    /// mail folder it empties or deletes, and whether that's for good.
    pub(crate) fn described_targets(&self, command: &str, params: &Value) -> Vec<String> {
        let s = &self.session;
        // As given, as the run reads them (found in the thirteenth review: a folder trimmed here
        // alone; [`Session::agent_may_run`] refuses one with spaces around it).
        let text = |k: &str| params.get(k).and_then(Value::as_str).filter(|v| !v.trim().is_empty());
        let mut out = Vec::new();
        // The invitation open, for a command on it that names no meeting of its own.
        if command.starts_with("invite.")
            && text("uid").is_none()
            && let Some(i) = s.invite()
        {
            // As it's sent, for a meeting passed on: the calendar's version may be newer.
            let event = s.meeting_passed_on(command, params).map_or(i.event, |p| p.meeting);
            let when = crate::i18n::date(&mailcraft_engine::model::dates::full_time(event.start, &s.clock));
            let organizer = event
                .organizer
                .as_ref()
                .map_or_else(String::new, |o| if o.name.is_empty() { o.email.clone() } else { format!("{} <{}>", o.name, o.email) });
            out.push(tf!("Invitation: “{name}”, {when}, from {organizer}", name = shown(&event.summary), when = when, organizer = shown(&organizer)));
        }
        // The open message's attachments it saves, by their names.
        if command.starts_with("attachment.") || command == "pgp.importAttached" {
            let files = s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.attachments.as_slice()).unwrap_or_default();
            let name = |i: u64| files.iter().find(|a| a.index as u64 == i).map(|a| tf!("Attachment: {name}", name = shown(&a.name)));
            match (params.get("index").and_then(Value::as_u64), params.get("indices").and_then(Value::as_array)) {
                (Some(i), _) => out.extend(name(i)),
                (None, Some(list)) => out.extend(list.iter().filter_map(Value::as_u64).filter_map(name)),
                (None, None) if command == "attachment.saveAll" => out.push(tl!("Every attachment").to_string()),
                _ => {}
            }
        }
        // A key imported: whose it says it is (found in the seventh review: not said).
        if command == "pgp.importAttached"
            && let Some(data) = params.get("index").and_then(Value::as_u64).and_then(|i| s.attachment_bytes(usize::try_from(i).ok()?).ok())
        {
            let keys = mailcraft_engine::pgp::public_keys(&data).unwrap_or_default();
            for info in keys.iter().take(4).filter_map(|k| mailcraft_engine::pgp::info(k).ok()) {
                out.push(tf!("OpenPGP key for {addresses}", addresses = shown(&info.emails.join(", "))));
            }
            if keys.len() > 4 {
                out.push(tf!("And {count} more", count = keys.len() - 4));
            }
        }
        if let Some(path) = text("path") {
            out.push(tf!("File: {path}", path = whole(path)));
        }
        // Each file Add to folder takes, as it takes them (found in the ninth review: none said).
        if command == "file.addToFolder" {
            let paths = params.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::trim);
            for p in paths.filter(|p| !p.is_empty()).take(mailcraft_engine::model::job::MESSAGE_FILES_MAX) {
                out.push(tf!("File: {path}", path = whole(p)));
            }
        }
        if let Some(dir) = text("dir") {
            out.push(tf!("Folder on this computer: {dir}", dir = whole(dir)));
        }
        if command.starts_with("folder.") {
            let account = text("account").map(str::to_string).or_else(|| s.account_for(command).map(|a| a.config.id.clone())).unwrap_or_default();
            let role = text("role").and_then(mailcraft_engine::model::FolderRole::from_code);
            let folder = text("folder").map(str::to_string).or_else(|| role.and_then(|r| s.account(&account)?.folder(r)).map(|f| f.path.clone()));
            if let Some(f) = &folder {
                out.push(tf!("Folder: {folder}", folder = whole(f)));
            }
            let emptied_for_good = command == "folder.empty"
                && folder
                    .as_deref()
                    .and_then(|f| s.account(&account)?.folders.iter().find(|x| x.path == f))
                    .is_some_and(|f| matches!(f.look(), mailcraft_engine::model::FolderRole::Trash | mailcraft_engine::model::FolderRole::Junk));
            if emptied_for_good || params.get("permanent").and_then(Value::as_bool) == Some(true) {
                out.push(tl!("For good, not to Deleted Items").to_string());
            }
        }
        out
    }
}
