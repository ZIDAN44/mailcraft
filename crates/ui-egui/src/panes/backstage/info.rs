//! File › Info: the account picker, then the account's cards: its settings, security, automatic
//! replies, its mailbox and data file, and its rules.

use mailcraft_engine::{AccountState, ServerRulesState};

use super::*;

/// `has_files`: files can be saved and opened here; `agents`: what AI agents asked lately.
pub(super) fn info(
    s: &Session,
    t: &Tokens,
    (has_files, agents): (bool, &crate::app::Agents),
    ui: &mut Ui,
    b: &mut Backstage,
    acts: &mut Vec<Action>,
) {
    heading(ui, t, "Account information");
    ui.set_max_width(ui.available_width().min(760.0));
    let Some(a) = b.account.as_deref().and_then(|id| s.account(id)).filter(|a| !a.is_feeds()).or_else(|| s.mail_accounts().next()) else {
        ui.label(RichText::new(tl!("Add an email account")).color(t.dim));
        if ui.button(tl!("Add account…")).clicked() {
            acts.push(Action::Dialog(Dialog::add_account()));
        }
        return;
    };
    account_picker(s, t, ui, a, b, acts);
    ui.add_space(16.0);
    let id = &a.config.id;
    if !a.is_local() && b.asked.insert(id.clone()) {
        acts.push(Action::Run("account.vacation", json!({"account": id})));
    }
    // What's used every day first; S/MIME and OpenPGP after, in one part that opens (they came
    // first, putting automatic replies and rules two screens down).
    account_settings(s, t, ui, a, acts);
    automatic_replies(t, ui, a, &s.clock, acts);
    rules(s, t, ui, a, acts);
    data_file::mailbox(s, t, has_files, ui, a, b, acts);
    if !a.is_data_file() {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
        crate::widgets::named(ui, &resp, tl!("Security"), true, Some(b.security_open));
        if resp.hovered() {
            ui.painter().rect_filled(rect, crate::sizes::CONTROL_RADIUS, t.hover_row);
        }
        let m = crate::bidi::Mirror::new(rect);
        let chevron = if b.security_open { crate::icons::Icon::ChevronDown } else { m.closed() };
        let icon = m.rect(egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), egui::vec2(14.0, 14.0)));
        crate::icons::paint(ui.painter(), icon, chevron, t.dim);
        let name = crate::widgets::one_line(ui, tl!("Security"), crate::theme::semibold(crate::sizes::SUBTITLE), t.text, rect.width() - 40.0);
        let at = m.rect(egui::Rect::from_min_size(egui::pos2(rect.left() + 28.0, rect.center().y - name.size().y / 2.0), name.size()));
        ui.painter().galley(at.min, name, t.text);
        if resp.clicked() {
            b.security_open = !b.security_open;
        }
        if b.security_open {
            ui.add_space(6.0);
            security::security(s, t, ui, a, acts);
            pgp::pgp(s, t, ui, a, acts);
            security::defaults(s, t, ui, a, acts);
        } else {
            ui.label(RichText::new(tl!("Signing and encrypting mail: S/MIME certificates and OpenPGP keys")).color(t.dim).small());
            ui.add_space(14.0);
        }
    }
    // The organisation's profile, and the details its signature takes (issue #245).
    super::organisation::show(s, t, a, ui, acts);
    // What AI agents asked lately, whichever account (issue #255).
    super::options::agents_log(s, t, agents, ui);
}

/// The account picker. In a narrow window the list is as wide as the page and the button goes
/// under it (the two in a row pushed the page, and every card on it, past the window's edge).
fn account_picker(s: &Session, t: &Tokens, ui: &mut Ui, a: &AccountState, b: &mut Backstage, acts: &mut Vec<Action>) {
    let id = &a.config.id;
    ui.horizontal_wrapped(|ui| {
        let current = account_label(a);
        let width = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).min(420.0);
        let r = egui::ComboBox::from_id_salt("backstage-account")
            .width(width)
            .selected_text(current)
            .truncate()
            .show_choices(ui, |ui| {
                for x in s.mail_accounts() {
                    if ui.selectable_label(&x.config.id == id, account_label(x)).clicked() {
                        b.account = Some(x.config.id.clone());
                    }
                }
            })
            .response
            .accessible_name(tl!("Account"));
        let ids: Vec<&String> = s.mail_accounts().map(|x| &x.config.id).collect();
        let mut at = id;
        crate::drop_down::keys(ui, &r, &mut at, &ids);
        if at != id {
            b.account = Some(at.clone());
        }
        if widgets::pill_button(ui, Icon::Plus, "Add account…", t).clicked() {
            acts.push(Action::Dialog(Dialog::add_account()));
        }
    });
}

/// Where the account connects, in a line.
fn servers(a: &AccountState) -> String {
    if a.is_data_file() {
        tl!("Opened from an Outlook data file, kept on this computer only").to_string()
    } else if let Some(d) = a.config.dav.as_ref().filter(|_| a.config.is_calendar_only()) {
        let at = if d.caldav.is_empty() { &d.carddav } else { &d.caldav };
        tf!("Server: {url} (CalDAV and CardDAV)", url = readable_url(at))
    } else if a.is_local() {
        tl!("Sample mailbox, kept on this computer only").to_string()
    } else if let Some(u) = &a.config.graph {
        tf!("Server: {url} (Microsoft Graph)", url = u)
    } else if let Some(u) = &a.config.jmap {
        tf!("Server: {url} (JMAP)", url = u)
    } else if let Some(u) = &a.config.ews {
        tf!("Server: {url} (EWS)", url = u)
    } else if let Some(p) = &a.config.pop {
        tf!(
            "Servers: {pop} (POP {pop_port}), {smtp} (SMTP {smtp_port})",
            pop = p.host,
            pop_port = p.port,
            smtp = a.config.smtp.host,
            smtp_port = a.config.smtp.port
        )
    } else {
        tf!(
            "Servers: {imap} (IMAP {imap_port}), {smtp} (SMTP {smtp_port})",
            imap = a.config.imap.host,
            imap_port = a.config.imap.port,
            smtp = a.config.smtp.host,
            smtp_port = a.config.smtp.port
        )
    }
}

/// Account settings: where it connects, and every change to it, each with its own button.
fn account_settings(s: &Session, t: &Tokens, ui: &mut Ui, a: &AccountState, acts: &mut Vec<Action>) {
    let id = &a.config.id;
    let servers = servers(a);
    card(ui, t, tl!("Account settings"), Some(tl!("Change this account's name, servers and sign-in, or its signature.")), |ui| {
        setting_row(ui, t, true, name(t, &a.config.email), Some(note(t, &servers)), |ui| {
            if a.config.has_server() && ui.button(tl!(if a.config.oauth.is_some() { "Sign in again…" } else { "Password…" })).clicked() {
                acts.push(Action::SignInAgain(id.clone()));
            }
            if !a.is_local() && a.config.graph.is_none() && ui.button(tl!("Server settings…")).clicked() {
                acts.push(Action::Dialog(Dialog::edit_account(&a.config)));
            }
        });
        // What the folder pane shows it by (issue #450).
        let shown = match a.config.account_name.trim() {
            "" => tl!("The folder pane shows its address.").to_string(),
            named => tf!("The folder pane shows it as {name}.", name = named),
        };
        setting_row(ui, t, false, name(t, tl!("Account name")), Some(note(t, &shown)), |ui| {
            if ui.button(tl!("Rename…")).clicked() {
                acts.push(Action::Dialog(Dialog::rename_account(&a.config)));
            }
        });
        // Its other addresses (issue #81): the same mailbox's, to send from. Not a data file's,
        // which sends nothing.
        if !a.is_data_file() {
            other_addresses(t, ui, a, acts);
        }
        // Exchange (EWS, Microsoft 365): its shared mailboxes, opened by themselves.
        let exchange = a.config.ews.is_some() || a.config.graph.is_some();
        if exchange {
            shared_mailboxes(t, ui, a, acts);
        }
        // Calendars and contacts: where they were found, or the addresses given by hand (the
        // desktop app's: the browser doesn't sync calendars).
        if !cfg!(target_arch = "wasm32") && a.config.has_server() && a.config.graph.is_none() && a.config.ews.is_none() {
            calendars(s, t, ui, a, acts);
        }
        // Which of its calendars Calendar lists (issue #496), Exchange's too.
        if crate::dialogs::can_choose(s, id) {
            setting_row(ui, t, false, name(t, tl!("Calendars shown")), None, |ui| {
                if ui.button(tl!("Choose calendars…")).clicked() {
                    acts.push(Action::Dialog(Dialog::ChooseCalendars { account: id.clone() }));
                }
            });
        }
        setting_row(ui, t, false, name(t, tl!("Signature")), None, |ui| {
            if ui.button(tl!("Signature…")).clicked() {
                acts.push(Action::EditSignature { account: id.clone(), insert: false });
            }
        });
        // The pages of help its mail service gives for it (issue #486), its own words in the
        // window's language where it gave them, and where each goes.
        for h in &a.config.provider_help {
            let about = match h.about_in(crate::i18n::current().code()) {
                Some(text) => format!("{text} · {}", h.host()),
                None => h.host().to_string(),
            };
            setting_row(ui, t, false, name(t, tl!("Help from your mail service")), Some(note(t, &about)), |ui| {
                if ui.button(tl!("Open")).on_hover_text(&h.url).clicked() {
                    acts.push(Action::OpenUrl(h.url.clone()));
                }
            });
        }
        setting_row(ui, t, false, name(t, tl!("Remove account")), None, |ui| {
            if ui.button(RichText::new(tl!("Remove account…")).color(t.danger)).clicked() {
                acts.push(Action::Dialog(Dialog::RemoveAccount { account: id.clone(), email: a.config.email.clone() }));
            }
        });
    });
}

/// The same mailbox's other addresses, to send from: found on a JMAP server, added, edited,
/// removed.
fn other_addresses(t: &Tokens, ui: &mut Ui, a: &AccountState, acts: &mut Vec<Action>) {
    let id = &a.config.id;
    let others = &a.config.identities;
    let about = if others.is_empty() {
        tl!("Addresses of this same mailbox that you also send from.").to_string()
    } else {
        // The one new mail is written from says so (issue #88).
        let named = |i: &mailcraft_engine::model::Identity| if i.new_mail { tf!("{address} (new mail)", address = i.email) } else { i.email.clone() };
        others.iter().map(named).collect::<Vec<_>>().join(", ")
    };
    setting_row(ui, t, false, name(t, tl!("Other addresses")), Some(note(t, &about)), |ui| {
        // A JMAP server keeps them: asked for, they're added.
        if a.config.jmap.is_some() && ui.button(tl!("Find on the server")).clicked() {
            acts.push(Action::Run("account.findAddresses", json!({"account": id})));
        }
        if ui.button(tl!("Add…")).clicked() {
            acts.push(Action::Dialog(Dialog::Address(crate::dialogs::AddressForm::new(id))));
        }
        if !others.is_empty() {
            crate::menus::submenu(ui, tl!("Edit"), |ui| {
                for i in others {
                    if ui.button(i.email.as_str()).clicked() {
                        acts.push(Action::Dialog(Dialog::Address(crate::dialogs::AddressForm::of(id, i))));
                        ui.close();
                    }
                }
            });
            crate::menus::submenu(ui, tl!("Remove"), |ui| {
                for i in others {
                    if ui.button(i.email.as_str()).clicked() {
                        acts.push(Action::Run("account.removeAddress", json!({"account": id, "address": i.email})));
                        ui.close();
                    }
                }
            });
        }
    });
}

/// An Exchange account's (EWS, Microsoft 365) shared mailboxes, opened by themselves: added, removed.
fn shared_mailboxes(t: &Tokens, ui: &mut Ui, a: &AccountState, acts: &mut Vec<Action>) {
    let id = &a.config.id;
    let added = &a.config.shared_mailboxes;
    let about = if added.is_empty() { tl!("Mailboxes you have full access to open by themselves.").to_string() } else { added.join(", ") };
    // One the last listing couldn't open, and why (no Full Access, or a sign-in to approve
    // them): said here, or it just never came.
    let refused: Vec<String> = a
        .shared_refused
        .iter()
        .filter(|(who, _)| added.iter().any(|m| m.eq_ignore_ascii_case(who)))
        .map(|(who, why)| tf!("{address} couldn't be opened: {error}", address = who, error = crate::i18n::error(why)))
        .collect();
    // The mailboxes in the note's colour, and only what went wrong in the warning's.
    let about: egui::WidgetText = if refused.is_empty() {
        note(t, &about).into()
    } else {
        let mut job = egui::text::LayoutJob::default();
        let font = theme::regular(crate::sizes::CAPTION);
        job.append(&about, 0.0, egui::TextFormat { font_id: font.clone(), color: t.faint, ..Default::default() });
        job.append(&format!("\n{}", refused.join("\n")), 0.0, egui::TextFormat { font_id: font, color: t.warn, ..Default::default() });
        job.into()
    };
    setting_row_at(ui, t, false, name(t, tl!("Shared mailboxes")), Some(about), |ui| {
        if ui.button(tl!("Add…")).clicked() {
            acts.push(Action::Dialog(Dialog::AddSharedMailbox { account: id.clone(), address: String::new(), error: None }));
        }
        if !added.is_empty() {
            crate::menus::submenu(ui, tl!("Remove"), |ui| {
                for m in added {
                    if ui.button(m).clicked() {
                        acts.push(Action::Run("account.removeSharedMailbox", json!({"account": id, "address": m})));
                        ui.close();
                    }
                }
            });
        }
    });
}

/// Where the account's calendars and contacts were found, or that they weren't; the calendar
/// server's address given by hand.
fn calendars(s: &Session, t: &Tokens, ui: &mut Ui, a: &AccountState, acts: &mut Vec<Action>) {
    let pim = s.pim.get(&a.config.id);
    let found = pim.and_then(|p| p.caldav_home.clone());
    let about = match found {
        Some(h) if !h.is_empty() => tf!("Calendars at {url}", url = readable_url(&h)),
        Some(_) if a.config.dav.as_ref().is_some_and(|d| !d.caldav.is_empty()) => {
            tl!("No calendars were found at the address given: check it, and its sign-in").to_string()
        }
        Some(_) => tl!("Your provider's calendar server wasn't found: give its address").to_string(),
        None if a.config.oauth.is_some() && a.config.dav.is_none() => {
            tl!("Calendars come from a server of their own: give its address and sign-in").to_string()
        }
        None => tl!("Looked for when the account syncs").to_string(),
    };
    setting_row(ui, t, false, name(t, tl!("Calendars and contacts")), Some(note(t, &about)), |ui| {
        if ui.button(tl!("Calendar server…")).clicked() {
            let found = pim.map_or((None, None), |p| (p.caldav_home.clone(), p.carddav_home.clone()));
            acts.push(Action::Dialog(Dialog::Dav(crate::dialogs::DavForm::of(&a.config, found))));
        }
    });
}

/// Automatic replies: on or off, and a button to change them where the server has them.
fn automatic_replies(t: &Tokens, ui: &mut Ui, a: &AccountState, clock: &mailcraft_engine::model::dates::Clock, acts: &mut Vec<Action>) {
    let (color, status) = match &a.vacation {
        _ if a.is_data_file() => (t.faint, tl!("Not available: a data file has no server.").to_string()),
        _ if a.config.is_calendar_only() => (t.faint, tl!("Not available: this account has no mail server.").to_string()),
        _ if a.is_local() => (t.faint, tl!("Not available: this mailbox has no server.").to_string()),
        VacationState::Unknown | VacationState::Loading => (t.faint, tl!("Checking with the server…").to_string()),
        // Another program's filters on the server (issue #243): their replies, or theirs running
        // in place of MailCraft's.
        VacationState::Loaded(v) if v.enabled && v.sent_by.is_some() => {
            (t.ok, tf!("On, sent by your other filters on the server (“{name}”)", name = v.sent_by.as_deref().unwrap_or_default()))
        }
        VacationState::Loaded(v) if v.enabled && v.also.is_some() => (
            t.warn,
            tf!(
                "On, and your other filters on the server (“{name}”) send one too: turn one of them off",
                name = v.also.as_deref().unwrap_or_default()
            ),
        ),
        // Past their last day (issue #330): the server sends no more, though they're still on.
        VacationState::Loaded(v) if v.enabled && crate::dialogs::mailbox::replies_ended(v, clock) => {
            (t.dim, tf!("Ended {when}", when = crate::dialogs::mailbox::shown_when(v, clock).1.unwrap_or_default()))
        }
        VacationState::Loaded(v) if v.instead.is_some() => {
            (t.warn, tf!("Off: another program's filters (“{name}”) run in place of MailCraft's", name = v.instead.as_deref().unwrap_or_default()))
        }
        VacationState::Loaded(v) if v.enabled => (
            t.ok,
            match crate::dialogs::mailbox::shown_when(v, clock) {
                (Some(f), Some(u)) => tf!("On from {from} until {until}", from = f, until = u),
                (Some(f), None) => tf!("On from {from}", from = f),
                (None, Some(u)) => tf!("On until {until}", until = u),
                (None, None) => tl!("On").to_string(),
            },
        ),
        VacationState::Loaded(_) => (t.dim, tl!("Off").to_string()),
        VacationState::Failed(e) => (t.warn, tf!("Not available: {error}", error = tl!(e))),
    };
    let can_change = !a.is_local() && !matches!(a.vacation, VacationState::Failed(_));
    card(
        ui,
        t,
        tl!("Automatic replies"),
        Some(tl!("Tell people you're away: each sender gets one reply while they're on, even when this computer is off.")),
        |ui| {
            setting_row(ui, t, true, RichText::new(&status).color(color), None, |ui| {
                if ui.add_enabled(can_change, egui::Button::new(tl!("Change…"))).clicked() {
                    let current = match &a.vacation {
                        VacationState::Loaded(v) => (**v).clone(),
                        _ => Default::default(),
                    };
                    // Exchange keeps one reply for inside the organisation and one for outside.
                    let exchange = a.config.ews.is_some() || a.config.graph.is_some();
                    let mut d = Dialog::vacation(&a.config.id, &current, exchange, clock);
                    // IMAP: MailCraft's own Sieve script sends them.
                    if let Dialog::Vacation(f) = &mut d {
                        f.sieve = !exchange && a.config.jmap.is_none() && a.config.pop.is_none();
                    }
                    acts.push(Action::Dialog(d));
                }
                if matches!(a.vacation, VacationState::Loading) {
                    ui.spinner();
                }
            });
        },
    );
}

/// The rules (issue #243: they were hard to find): MailCraft's, each by name and whether it's on,
/// then those the account's server runs, and Manage rules.
fn rules(s: &Session, t: &Tokens, ui: &mut Ui, a: &AccountState, acts: &mut Vec<Action>) {
    let n = s.rules.len();
    card(ui, t, tl!("Rules"), Some(tl!("Sort mail as it arrives, or as you send it: move it, flag it, categorize it.")), |ui| {
        let count = if n == 0 { tl!("No rules yet.").to_string() } else { tf!("Rules: {n}", n = n) };
        setting_row(ui, t, true, name(t, &count), None, |ui| {
            if ui.button(tl!("Manage rules")).clicked() {
                acts.push(Action::Dialog(Dialog::Rules));
            }
        });
        for r in s.rules.iter().take(SHOWN_RULES) {
            listed_rule(ui, t, &r.name, r.enabled);
        }
        if n > SHOWN_RULES {
            ui.label(note(t, &tf!("and {n} more", n = n - SHOWN_RULES)));
        }
        let id = &a.config.id;
        if !s.server_rule_accounts().contains(id) {
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tf!("On the server: {account}", account = a.config.email)).color(t.text).strong());
        match s.server_rules(id) {
            ServerRulesState::Unknown => acts.push(Action::Run("rules.server", json!({"account": id}))),
            ServerRulesState::Loading => {
                ui.label(note(t, tl!("Reading the rules on the server…")));
            }
            ServerRulesState::Failed(e) => {
                ui.label(RichText::new(tf!("Not available: {error}", error = tl!(e))).color(t.warn).small());
            }
            ServerRulesState::NotOffered => {}
            ServerRulesState::Loaded { rules, .. } => {
                if rules.not_running {
                    ui.label(RichText::new(tl!("These rules aren't running: another program made its own filters the ones that run. Run them again here, with that program's.")).color(t.warn).small());
                    if ui.button(tl!("Run my rules again")).clicked() {
                        acts.push(Action::Run("rules.serverResume", json!({"account": id})));
                    }
                }
                if rules.rules.is_empty() {
                    ui.label(note(t, tl!("No rules yet.")));
                }
                for r in rules.rules.iter().take(SHOWN_RULES) {
                    listed_rule(ui, t, &r.name, r.enabled);
                }
                if rules.rules.len() > SHOWN_RULES {
                    ui.label(note(t, &tf!("and {n} more", n = rules.rules.len() - SHOWN_RULES)));
                }
            }
        }
    });
}

/// The most rules named in a list here: Manage rules has them all.
const SHOWN_RULES: usize = 8;

/// A rule by name, and whether it's on.
fn listed_rule(ui: &mut Ui, t: &Tokens, rule: &str, on: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(rule).color(if on { t.text } else { t.dim }));
        ui.label(note(t, tl!(if on { "On" } else { "Off" })));
    });
}
