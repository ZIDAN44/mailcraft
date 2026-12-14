//! The reading pane: how a message was protected (S/MIME), said above it in MailCraft's own
//! colours, outside anything the message itself draws, so a message can't pass for signed.

use crate::menus::Choices as _;
use mailcraft_engine::{Lock, Reach, RevocationCheck, Scheme, Seal, Security, smime};

use super::*;

/// An encrypted message not decrypted (yet, or at all): nothing of it is shown but the bar.
pub(super) fn still_locked(sec: &Security) -> bool {
    matches!(sec.lock, Some(Lock::Opening | Lock::Failed(_)))
}

fn when(s: &Session, at: i64) -> String {
    crate::i18n::date(&dates::day_text(at.saturating_add(i64::from(s.clock.offset)).div_euclid(86_400), &s.clock))
}

/// Why a certificate (or, `pgp`, an OpenPGP key) isn't trusted for a message, each reason in words.
fn problem(s: &Session, p: &smime::Problem, pgp: bool) -> String {
    if pgp {
        match p {
            smime::Problem::Expired(at) => return tf!("its key ran out on {date}", date = when(s, *at)),
            smime::Problem::NotYetValid(at) => return tf!("its key isn't valid until {date}", date = when(s, *at)),
            smime::Problem::OtherAddress(emails) => {
                let addresses = if emails.is_empty() { "-".to_string() } else { emails.join(", ") };
                return tf!("its key is for {addresses}, not for the sender", addresses = addresses);
            }
            smime::Problem::Revoked(at) => return tf!("its owner withdrew the key on {date}", date = when(s, *at)),
            // A key that came with mail (attached, or in an Autocrypt header), not confirmed by
            // the user nor imported: anyone can make one for any address (GHSA-h8qq-2hj9-h9vg).
            smime::Problem::UnknownIssuer => return tl!("its key came with mail and isn't confirmed").to_string(),
            smime::Problem::NotForEmail => {}
        }
    }
    match p {
        smime::Problem::UnknownIssuer => tl!("its certificate isn't from an authority this computer trusts").to_string(),
        smime::Problem::Expired(at) => tf!("its certificate ran out on {date}", date = when(s, *at)),
        smime::Problem::NotYetValid(at) => tf!("its certificate isn't valid until {date}", date = when(s, *at)),
        smime::Problem::OtherAddress(emails) => {
            tf!(
                "its certificate is for {addresses}, not for the sender",
                addresses = if emails.is_empty() { "-".to_string() } else { emails.join(", ") }
            )
        }
        smime::Problem::NotForEmail => tl!("its certificate isn't for signing email").to_string(),
        smime::Problem::Revoked(at) => tf!("its authority withdrew its certificate on {date}", date = when(s, *at)),
    }
}

fn line(ui: &mut Ui, t: &Tokens, icon: Icon, color: Color32, text: String, note: Option<String>, hover: Option<String>) {
    egui::Frame::new().fill(color.gamma_multiply(0.12)).corner_radius(crate::sizes::SURFACE_RADIUS).inner_margin(Margin::symmetric(10, 7)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            let r = ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::paint(ui.painter(), r, icon, color);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(text).color(t.text)).wrap());
                    if let Some(n) = note {
                        ui.add(egui::Label::new(RichText::new(n).color(t.dim).small()).wrap());
                    }
                });
            });
            if let Some(h) = hover {
                r.response.on_hover_text(h);
            }
        },
    );
    ui.add_space(6.0);
}

/// Under the recipients of the message being written: whether it can go encrypted to everyone in
/// it, and who can't receive it encrypted (issue #6). Nothing while the account has no
/// certificate or key, or the message no recipient.
pub(super) fn encryption_line(ui: &mut Ui, t: &Tokens, reach: &Reach, encrypting: bool) {
    let (color, text, hover) = match reach {
        Reach::NotSetUp | Reach::NoOne => return,
        Reach::Everyone(Scheme::Smime) => (t.ok, tl!("Encryption available: every recipient can receive it (S/MIME)").to_string(), None),
        Reach::Everyone(Scheme::Pgp) => (t.ok, tl!("Encryption available: every recipient can receive it (OpenPGP)").to_string(), None),
        Reach::Missing { who, .. } => {
            let names = who.join(", ");
            let text = tf!("Encryption not available for {names}: there's no certificate or OpenPGP key for them", names = names);
            (if encrypting { t.danger } else { t.dim }, text.clone(), Some(text))
        }
    };
    let r = ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        icons::paint(ui.painter(), r, Icon::Lock, color);
        ui.add(egui::Label::new(RichText::new(text).color(color).small()).truncate());
    });
    if let Some(h) = hover {
        r.response.on_hover_text(h);
    }
}

/// The message being written: which protection it gets, when the account has both a certificate
/// and an OpenPGP key.
pub(super) fn scheme_menu(ui: &mut Ui, c: &mut mailcraft_engine::Compose) {
    let name = |s: Option<Scheme>| match s {
        None => tl!("Automatic"),
        Some(Scheme::Smime) => tl!("S/MIME"),
        Some(Scheme::Pgp) => tl!("OpenPGP"),
    };
    let r = egui::ComboBox::from_id_salt(("compose-scheme", c.id))
        .selected_text(RichText::new(name(c.scheme)).small())
        .width(96.0)
        .show_choices(ui, |ui| {
            for s in [None, Some(Scheme::Smime), Some(Scheme::Pgp)] {
                ui.selectable_value(&mut c.scheme, s, name(s));
            }
        })
        .response
        .accessible_name(tl!("Signing and encryption"))
        .on_hover_text(tl!("Sign and encrypt with S/MIME or OpenPGP; Automatic takes the one every recipient can receive"));
    crate::drop_down::keys(ui, &r, &mut c.scheme, &[None, Some(Scheme::Smime), Some(Scheme::Pgp)]);
}

/// Under an OpenPGP seal: `text`, and a button that confirms `fingerprint` as `email`'s key,
/// saying so, once the user compared it with the one its owner gives them (GHSA-h8qq-2hj9-h9vg);
/// while one confirmed is being checked, that it is.
fn confirm_row(ui: &mut Ui, t: &Tokens, text: String, confirm: (&str, &str, &str), checking: bool, acts: &mut Vec<Action>) {
    let (account, email, fingerprint) = confirm;
    ui.add(egui::Label::new(RichText::new(text).color(t.dim).small()).wrap());
    // Confirmed once every withdrawal is checked (found in the fifteenth review: at once, before).
    if checking {
        ui.add(egui::Label::new(RichText::new(tl!("Checking…")).color(t.dim).small()));
    // Whose key it's confirmed as, said on the button (found in the fifth review: not said).
    } else if ui.button(tf!("Confirm this as {address}'s key", address = email)).clicked() {
        acts.push(Action::Run("pgp.confirmKnown", serde_json::json!({"account": account, "email": email, "fingerprint": fingerprint})));
    }
    ui.add_space(6.0);
}

/// The bars for an encrypted and/or signed message (of `account`, from `sender` as the reading
/// pane shows it).
pub(super) fn security_bar(s: &Session, t: &Tokens, ui: &mut Ui, sec: &Security, (account, sender): (&str, &str), acts: &mut Vec<Action>) {
    match &sec.lock {
        Some(Lock::Opening) => line(ui, t, Icon::Lock, t.dim, tl!("Encrypted. Decrypting it…").to_string(), None, None),
        Some(Lock::Failed(why)) => {
            line(ui, t, Icon::Lock, t.danger, tf!("This message is encrypted, and it couldn't be decrypted: {error}", error = tl!(why)), None, None)
        }
        Some(Lock::Open { .. }) => {
            let note = sec
                .unauthenticated()
                .then(|| tl!("It isn't signed, so it could have been changed on the way: be careful with what it asks.").to_string());
            line(
                ui,
                t,
                Icon::Lock,
                if note.is_some() { t.warn } else { t.ok },
                tl!("Encrypted: only you and its other recipients can read it.").to_string(),
                note,
                None,
            );
        }
        None => {}
    }
    if sec.headers {
        ui.label(RichText::new(tl!("Its subject and addresses were protected inside it too.")).color(t.faint).small());
        ui.add_space(4.0);
    }
    // A sender named inside that no signature confirms (RFC 9788 §4.4.2): said as a warning, with
    // the address it named; the one shown is the address its mail server took it from.
    if let Some(claimed) = &sec.claimed_from {
        line(
            ui,
            t,
            Icon::Warning,
            t.danger,
            tf!("It says inside that it's from {claimed}, but no signature confirms that.", claimed = claimed),
            Some(tl!("It's shown as from the address its mail server took it from. Be careful with what it asks.").to_string()),
            None,
        );
    }
    let Some(signed) = &sec.signed else { return };
    let named = |name: &str, emails: &[String]| match emails.first() {
        Some(e) if !name.eq_ignore_ascii_case(e) && !name.is_empty() => format!("{name} <{e}>"),
        Some(e) => e.clone(),
        None => name.to_string(),
    };
    let signed_at = signed.at.map(|at| format!("\n{}", tf!("Signed {date}", date = crate::i18n::date(&dates::full_time(at, &s.clock)))));
    // An OpenPGP key's user ID for the address it was checked for, where it has one (found in
    // the fifth review: its first was shown, which may name someone else).
    let checked = sec.checked_for.as_ref().map(|(e, _)| e.trim().to_lowercase()).unwrap_or_default();
    // A key is offered to confirm only as the key of the sender shown, checked for them, and
    // made out to their address (found in the sixth review: one for another address, or checked
    // for another sender than the one shown, was offered as theirs).
    let for_sender = |k: &mailcraft_engine::pgp::KeyInfo| !checked.is_empty() && checked.eq_ignore_ascii_case(sender.trim()) && k.is_for(&checked);
    let key_who = |k: &mailcraft_engine::pgp::KeyInfo| {
        k.user_ids.iter().find(|u| u.to_lowercase().contains(&format!("<{checked}>")) || u.trim().eq_ignore_ascii_case(&checked)).cloned()
    };
    let who = signed
        .cert
        .as_ref()
        .map(|c| named(&c.name, &c.emails))
        .or_else(|| signed.key.as_ref().map(|k| key_who(k).unwrap_or_else(|| named(&k.name, &k.emails))));
    let hover = signed
        .cert
        .as_ref()
        .map(|c| {
            let mut h = tf!("Issued by {issuer}, valid until {date}", issuer = c.issuer, date = when(s, c.not_after));
            h.push_str(&format!("\n{}\n{}", c.key, c.fingerprint));
            h
        })
        .or_else(|| signed.key.as_ref().map(|k| format!("{}\n{}", tf!("OpenPGP key {fingerprint}", fingerprint = k.spaced()), k.algorithm)))
        .map(|h| h + signed_at.as_deref().unwrap_or_default());
    let checked = match &signed.revocation {
        Some(RevocationCheck::Asking) => Some(tl!("Asking its authority whether the certificate was withdrawn…").to_string()),
        Some(RevocationCheck::Good) => Some(tl!("Its authority says the certificate wasn't withdrawn.").to_string()),
        Some(RevocationCheck::Unknown(why)) => Some(tf!("Whether the certificate was withdrawn couldn't be checked: {why}.", why = tl!(why))),
        None => None,
    };
    let weak = signed.weak.then(|| tl!("Signed with SHA-1, which no longer proves much.").to_string());
    let weak = match (weak, checked) {
        (Some(w), Some(c)) => Some(format!("{w}\n{c}")),
        (w, c) => w.or(c),
    };
    match &signed.seal {
        Seal::Trusted => {
            let text = match &signed.key {
                Some(k) => tf!("Signed by {signer}: the signature holds (OpenPGP key {key}).", signer = who.unwrap_or_default(), key = k.key_id),
                None => {
                    let issuer = signed.cert.as_ref().map(|c| c.issuer.clone()).unwrap_or_default();
                    tf!("Signed by {signer}: the signature holds (certificate from {issuer}).", signer = who.unwrap_or_default(), issuer = issuer)
                }
            };
            line(ui, t, Icon::Seal, t.ok, text, weak, hover);
        }
        Seal::UnknownKey(key) => {
            line(
                ui,
                t,
                Icon::Seal,
                t.warn,
                tf!("Signed with the OpenPGP key {key}, which MailCraft doesn't have, so the signature can't be checked.", key = key),
                Some(tl!("Their key comes with their mail (Autocrypt), or can be imported in File › Info › Security.").to_string()),
                None,
            );
            // Another key than the one the user confirmed, or imported, came with their mail:
            // said, never used until it's confirmed in its turn.
            let email = sec.checked_for.as_ref().map(|(e, _)| e.trim().to_lowercase()).unwrap_or_default();
            let known = s.pgp_settings(account).known.get(&email).filter(|k| k.trusted());
            if let Some((k, o)) = known.and_then(|k| k.offered.as_ref().map(|o| (k, o))).filter(|(_, o)| for_sender(&o.info)) {
                let fingerprint = o.info.spaced();
                let text = if k.confirmed {
                    tf!(
                        "Their mail brought another key than the one you confirmed, {fingerprint}: it's used only once you confirm it.",
                        fingerprint = fingerprint
                    )
                } else {
                    tf!(
                        "Their mail brought another key than the one you imported, {fingerprint}: it's used only once you confirm it.",
                        fingerprint = fingerprint
                    )
                };
                let checking = s.pgp_confirming(account, &email);
                confirm_row(ui, t, text, (account, &email, &o.info.fingerprint), checking, acts);
            }
        }
        Seal::Untrusted(problems) => {
            let why: Vec<String> = problems.iter().map(|p| problem(s, p, signed.key.is_some())).collect();
            let revoked = problems.iter().any(|p| matches!(p, smime::Problem::Revoked(_)));
            line(
                ui,
                t,
                Icon::Seal,
                if revoked { t.danger } else { t.warn },
                tf!("Signed by {signer}, but {why}.", signer = who.unwrap_or_default(), why = why.join("; ")),
                weak,
                hover,
            );
            // Its key came with mail: its fingerprint, to compare with its owner's, and confirm.
            // Not for a key for other addresses than the one it was checked for (found in the
            // fifth review: confirmed as theirs, it would be trusted for them).
            let other = problems.iter().any(|p| matches!(p, smime::Problem::OtherAddress(_)));
            if let (Some(k), Some((email, _))) = (&signed.key, &sec.checked_for)
                && problems.contains(&smime::Problem::UnknownIssuer)
                && !other
                && for_sender(k)
            {
                let text = tf!(
                    "Its key's fingerprint is {fingerprint}: confirm it once you've compared it with the one its owner gives you.",
                    fingerprint = k.spaced()
                );
                let checking = s.pgp_confirming(account, email);
                confirm_row(ui, t, text, (account, email.trim(), &k.fingerprint), checking, acts);
            }
        }
        Seal::Broken(why) => line(ui, t, Icon::Seal, t.danger, tf!("The signature doesn't hold: {why}.", why = tl!(why)), None, hover),
    }
}
