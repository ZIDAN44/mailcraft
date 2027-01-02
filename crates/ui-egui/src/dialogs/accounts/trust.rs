//! A mail server's certificate no authority vouches for, asked about (issues #77 and #105).
//! MailCraft refuses it, says which certificate it was, and asks here whether to trust that one
//! for the account. On this computer a bridge to a mail service makes its own; elsewhere a
//! company's or a home server may, and so could someone in between: what the certificate says
//! of itself is shown, and only whoever runs the server can confirm its fingerprint.
//!
//! One made out to other names than the server's (a domain's own name for its mail service's
//! server, issue #402) is said to be so. Where the mail service's own servers are for its names
//! (the ISP database says which), using them is offered instead, checked as usual, and nothing is
//! trusted; only where there are none is trusting it offered.

use super::*;
use mailcraft_engine::model::UntrustedCertificate;

/// A fingerprint as it's read out and compared: in fours, on two lines.
pub(crate) fn in_fours(fingerprint: &str) -> String {
    let upper = fingerprint.to_ascii_uppercase();
    let groups: Vec<&str> = upper.as_bytes().chunks(4).filter_map(|c| std::str::from_utf8(c).ok()).collect();
    let half = groups.len().div_ceil(2);
    groups.chunks(half.max(1)).map(|line| line.join(" ")).collect::<Vec<_>>().join("\n")
}

/// The day of `at`, as the interface writes dates.
fn day(s: &Session, at: i64) -> String {
    crate::i18n::date(&mailcraft_engine::model::dates::day_text(at.saturating_add(i64::from(s.clock.offset)).div_euclid(86_400), &s.clock))
}

/// What a certificate elsewhere says of itself: for whom (and which servers), by whom, when.
fn what_it_says(ui: &mut Ui, s: &Session, t: &Tokens, shown: &UntrustedCertificate) {
    // A row it has nothing for (a certificate that couldn't be read) is left out.
    let row = |g: &mut crate::widgets::Rows<'_>, label: String, value: String| {
        if value.trim().is_empty() {
            return;
        }
        g.cell(|ui| ui.label(RichText::new(label).color(t.faint).small()));
        g.cell(|ui| ui.add(egui::Label::new(RichText::new(value).color(t.text)).wrap()));
        g.end_row();
    };
    crate::widgets::Grid::new("untrusted-certificate").num_columns(2).spacing([12.0, 4.0]).show(ui, |g| {
        let names = if shown.names.is_empty() { shown.subject.clone() } else { shown.names.join(", ") };
        row(g, tl!("Issued to").to_string(), names);
        row(g, tl!("Issued by").to_string(), shown.issuer.clone());
        if shown.not_after > 0 {
            row(g, tl!("Valid").to_string(), tf!("{from} to {until}", from = day(s, shown.not_before), until = day(s, shown.not_after)));
        }
    });
}

/// Why it's asked about, in a sentence: the server elsewhere's, the one on this computer's, or
/// one made out to other names (issue #402).
pub(super) fn why(shown: &UntrustedCertificate) -> String {
    if shown.dav {
        if shown.remote && !shown.issuer.is_empty() && shown.issuer == shown.subject {
            return tf!(
                "No authority this computer trusts vouches for {host}'s calendar or address book certificate. Trust it only if you control this server and have confirmed its SHA-256 fingerprint.",
                host = shown.host
            );
        }
        return tl!("Certificate not trusted yet").to_string();
    }
    if shown.other_names && !shown.dav {
        let names = if shown.names.is_empty() { shown.subject.clone() } else { shown.names.join(", ") };
        return tf!(
            "The certificate {host} shows is made out to {names}, not to {host}. A mail service may run your domain's mail on servers of its own names, but someone between you and the server could show such a certificate too.",
            host = shown.host,
            names = names
        );
    }
    if shown.remote {
        tf!(
            "No authority this computer trusts vouches for the certificate {host} shows. A company's or a home mail server may make its own, but someone between you and the server could show one too. Trust it only if whoever runs the server confirms this fingerprint.",
            host = shown.host
        )
    } else {
        tf!(
            "{host} is on this computer and shows a certificate it made itself, which no authority vouches for. A program that connects a mail service to mail apps does this. Trust it only if you set that program up.",
            host = shown.host
        )
    }
}

fn text_job(ui: &Ui, text: RichText) -> egui::text::LayoutJob {
    let mut job = egui::WidgetText::from(text).into_layout_job(ui.style(), egui::FontSelection::Default, ui.text_valign()).as_ref().clone();
    job.wrap.break_anywhere = true;
    job
}

pub(super) fn why_job(ui: &Ui, shown: &UntrustedCertificate, t: &Tokens) -> egui::text::LayoutJob {
    text_job(ui, RichText::new(why(shown)).color(t.dim))
}

/// The certificate a check of an account's settings was refused for, in its window: what it is
/// asked about as, why, what it says of itself and its fingerprint.
pub(super) fn about(ui: &mut Ui, s: &Session, t: &Tokens, shown: &UntrustedCertificate) {
    let asked = if shown.dav && shown.other_names {
        tl!("Trust a certificate made out to other names?")
    } else if shown.dav {
        tl!("Trust this calendar or address book server's certificate?")
    } else if shown.other_names {
        tl!("Trust a certificate made out to other names?")
    } else if shown.remote {
        tl!("Trust this mail server's certificate?")
    } else {
        tl!("Trust this computer's mail server?")
    };
    ui.label(RichText::new(asked).strong());
    if shown.dav {
        ui.label(RichText::new(shown.host.as_str()).color(t.faint).small());
    }
    ui.add_space(4.0);
    ui.add(egui::Label::new(why_job(ui, shown, t)).wrap());
    ui.add_space(8.0);
    if shown.remote {
        what_it_says(ui, s, t, shown);
        ui.add_space(8.0);
    }
    ui.label(RichText::new(tl!("Certificate fingerprint (SHA-256)")).color(t.faint).small());
    ui.add(egui::Label::new(RichText::new(in_fours(&shown.fingerprint)).monospace().color(t.text)).selectable(true));
    if shown.unsupported_version {
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                RichText::new(tl!("This certificate uses a version this TLS client cannot verify. Trust it only after confirming its fingerprint with the server operator."))
                    .color(t.warn)
                    .small(),
            )
            .wrap(),
        );
    }
    if shown.other_names && !shown.dav {
        ui.add_space(8.0);
        let only_if = tl!(
            "Trust it only if your mail service confirms its servers go by these names, or putting the name it gives in Server settings doesn't work."
        );
        ui.add(egui::Label::new(RichText::new(only_if).color(t.faint).small()).wrap());
    }
}

/// Whether the dialog stays open.
pub(crate) fn draw(ui: &mut Ui, d: &Dialog, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    let Dialog::TrustCertificate { account, shown } = d else { return false };
    ui.set_width(crate::sizes::DIALOG_M);
    if shown.dav && shown.other_names {
        title(ui, t, "Trust a certificate made out to other names?");
    } else if shown.dav {
        title(ui, t, "Trust this calendar or address book server's certificate?");
    } else if shown.other_names {
        return other_names(ui, s, t, account, shown, acts);
    } else if shown.remote {
        title(ui, t, "Trust this mail server's certificate?");
    } else {
        title(ui, t, "Trust this computer's mail server?");
    }
    if let Some(a) = s.account(account) {
        ui.add(egui::Label::new(text_job(ui, RichText::new(a.config.email.as_str()).strong())).wrap());
        ui.add_space(4.0);
    }
    if shown.dav {
        ui.label(RichText::new(shown.host.as_str()).color(t.faint).small());
    }
    ui.add(egui::Label::new(why_job(ui, shown, t)).wrap());
    ui.add_space(10.0);
    if shown.remote {
        what_it_says(ui, s, t, shown);
        ui.add_space(8.0);
    }
    ui.label(RichText::new(tl!("Certificate fingerprint (SHA-256)")).color(t.faint).small());
    ui.add(egui::Label::new(RichText::new(in_fours(&shown.fingerprint)).monospace().color(t.text)).selectable(true));
    if shown.unsupported_version {
        ui.add_space(8.0);
        ui.add(
            egui::Label::new(
                RichText::new(tl!("This certificate uses a version this TLS client cannot verify. Trust it only after confirming its fingerprint with the server operator."))
                    .color(t.warn)
                    .small(),
            )
            .wrap(),
        );
    }
    ui.add_space(8.0);
    ui.add(egui::Label::new(RichText::new(tl!("MailCraft asks again if the server shows another certificate.")).color(t.faint).small()).wrap());
    if shown.remote && !shown.dav {
        let file = tl!("Whoever runs it may give you its certificate as a file instead: Server settings › Trust a certificate file…");
        ui.add(egui::Label::new(RichText::new(file).color(t.faint).small()).wrap());
    }
    // Not where the organisation doesn't allow trusting a certificate by hand (issue #245).
    let allowed = !s.org.no_certificate_exceptions;
    if !allowed {
        ui.add(egui::Label::new(RichText::new(tl!("Your organisation doesn't allow trusting a certificate by hand.")).color(t.warn).small()).wrap());
    }
    let (ok, cancel) = buttons(ui, t, "Trust this certificate", allowed);
    if ok {
        acts.push(Action::Run(
            "account.trustCertificate",
            json!({"account": account, "fingerprint": shown.fingerprint, "dav": shown.dav, "host": shown.host}),
        ));
        return false;
    }
    !cancel
}

/// A certificate made out to other names than the server's (issue #402): the mail service's own
/// servers offered where its certificate is for them, else trusting it. Whether the dialog stays
/// open.
fn other_names(ui: &mut Ui, s: &Session, t: &Tokens, account: &str, shown: &UntrustedCertificate, acts: &mut Vec<Action>) -> bool {
    let config = s.account(account).map(|a| a.config.clone());
    let instead = config.as_ref().and_then(|c| s.provider_servers(account, &shown.host).and_then(|p| p.applied(c, &shown.host)));
    let looking = s.looking_for_provider_servers(account, &shown.host);
    if instead.is_some() {
        title(ui, t, "Use your mail service's server?");
    } else {
        title(ui, t, "Trust a certificate made out to other names?");
    }
    if let Some(c) = &config {
        ui.add(egui::Label::new(text_job(ui, RichText::new(c.email.as_str()).strong())).wrap());
        ui.add_space(4.0);
    }
    ui.add(egui::Label::new(why_job(ui, shown, t)).wrap());
    ui.add_space(10.0);
    if let Some(changed) = instead {
        // The servers it would use, each once.
        let mut servers: Vec<String> = Vec::new();
        for s in [Some(&changed.imap), changed.pop.as_ref(), Some(&changed.smtp)].into_iter().flatten() {
            if !s.host.eq_ignore_ascii_case(&shown.host) && !servers.contains(&s.host) {
                servers.push(s.host.clone());
            }
        }
        let use_them = tf!(
            "Your mail service gives {servers} for this, which the certificate is made out to. MailCraft can use that instead, checked as usual: nothing needs trusting.",
            servers = servers.join(", ")
        );
        ui.add(egui::Label::new(RichText::new(use_them).color(t.text)).wrap());
        let (ok, cancel) = buttons(ui, t, "Use your mail service's server", true);
        if ok {
            acts.push(Action::Run("account.useProviderServers", json!({"account": account, "host": shown.host})));
            return false;
        }
        return !cancel;
    }
    if looking {
        ui.add(egui::Label::new(RichText::new(tl!("Looking for your mail service's own servers…")).color(t.faint).small()).wrap());
        ui.add_space(8.0);
    }
    what_it_says(ui, s, t, shown);
    ui.add_space(8.0);
    ui.label(RichText::new(tl!("Certificate fingerprint (SHA-256)")).color(t.faint).small());
    ui.add(egui::Label::new(RichText::new(in_fours(&shown.fingerprint)).monospace().color(t.text)).selectable(true));
    ui.add_space(8.0);
    let only_if = tl!(
        "Trust it only if your mail service confirms its servers go by these names, or putting the name it gives in Server settings doesn't work."
    );
    ui.add(egui::Label::new(RichText::new(only_if).color(t.faint).small()).wrap());
    ui.add(egui::Label::new(RichText::new(tl!("MailCraft asks again if the server shows another certificate.")).color(t.faint).small()).wrap());
    // Not where the organisation doesn't allow trusting a certificate by hand (issue #245), nor
    // while the mail service's own servers are still looked for.
    let allowed = !s.org.no_certificate_exceptions;
    if !allowed {
        ui.add(egui::Label::new(RichText::new(tl!("Your organisation doesn't allow trusting a certificate by hand.")).color(t.warn).small()).wrap());
    }
    let (ok, cancel) = buttons(ui, t, "Trust this certificate", allowed && !looking);
    if ok {
        acts.push(Action::Run("account.trustCertificate", json!({"account": account, "fingerprint": shown.fingerprint})));
        return false;
    }
    !cancel
}

/// The certificates an account trusts besides the usual authorities, each with Stop trusting,
/// and Trust a certificate file… (issue #105): in Server settings, for an account with mail
/// servers of its own.
pub(crate) fn trusted_rows(ui: &mut Ui, s: &Session, t: &Tokens, account: &str, acts: &mut Vec<Action>) {
    let certificates = s.trusted_certificates(account);
    let mail_server =
        s.account(account).is_some_and(|a| a.config.jmap.is_none() && a.config.graph.is_none() && a.config.ews.is_none() && a.config.has_server());
    if certificates.is_empty() && !mail_server {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new(tl!("Certificates")).color(t.dim));
    for c in certificates {
        // Each told apart by whom it's for, or one trusted when asked by its fingerprint's start;
        // the whole fingerprint on hover. Kept to one short line, as the dialog is narrow.
        let short: String = in_fours(&c.fingerprint).split_whitespace().take(4).collect::<Vec<_>>().join(" ");
        let (what, by) = if let Some(host) = &c.dav_host {
            (host.clone(), None)
        } else {
            match &c.name {
                // An authority issues its own certificate: said once.
                Some((whom, issuer)) if !whom.is_empty() && whom == issuer => (whom.clone(), None),
                Some((whom, issuer)) if !whom.is_empty() => (whom.clone(), Some(tf!("Issued by {issuer}", issuer = issuer))),
                Some((_, issuer)) => (tf!("Issued by {issuer}", issuer = issuer), None),
                None => (tl!("Trusted when asked").to_string(), Some(format!("{short} …"))),
            }
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(what).color(t.text)).on_hover_text(in_fours(&c.fingerprint));
            if let Some(by) = by {
                ui.label(RichText::new(by).color(t.faint).small());
            }
            if ui.small_button(tl!("Stop trusting")).clicked() {
                acts.push(Action::Run(
                    "account.forgetCertificate",
                    json!({"account": account, "fingerprint": c.fingerprint, "dav": c.dav_host.is_some(), "host": c.dav_host}),
                ));
            }
        });
    }
    let hint = tl!("An authority your organisation runs, or your mail server's own certificate (.pem, .crt, .cer)");
    // Not where the organisation doesn't allow it (issue #245).
    if mail_server {
        let allowed = !s.org.no_certificate_exceptions;
        if ui.add_enabled(allowed, egui::Button::new(tl!("Trust a certificate file…"))).on_hover_text(hint).clicked() {
            acts.push(Action::TrustCertificateFile(account.to_string()));
        }
    }
}

#[cfg(test)]
#[test]
fn a_fingerprint_reads_in_fours() {
    let shown = in_fours(&"0a1b2c3d".repeat(8));
    assert_eq!(shown, "0A1B 2C3D 0A1B 2C3D 0A1B 2C3D 0A1B 2C3D\n0A1B 2C3D 0A1B 2C3D 0A1B 2C3D 0A1B 2C3D");
    assert_eq!(in_fours(""), "");
    assert_eq!(in_fours("abc"), "ABC");
}
