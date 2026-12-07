//! An account's other addresses (issue #81): another address of the same mailbox to send from,
//! with the name shown on mail from it, where replies to it go and the signature it gets.

use super::*;

/// What the dialog holds while it's open.
#[derive(Clone, Debug, Default)]
pub struct AddressForm {
    pub account: String,
    pub address: String,
    /// One the account has already, being changed: its address stays.
    pub changing: bool,
    pub name: String,
    pub reply_to: String,
    /// One of the account's signatures; `None`: the account's own for new mail and replies.
    pub signature: Option<String>,
    /// New mail is written from it (issue #88), not from the account's own address.
    pub new_mail: bool,
    pub error: Option<String>,
}

impl AddressForm {
    /// For a new address of `account`.
    pub fn new(account: &str) -> AddressForm {
        AddressForm { account: account.to_string(), ..Default::default() }
    }

    /// For one of the account's addresses, as it is.
    pub fn of(account: &str, i: &mailcraft_engine::model::Identity) -> AddressForm {
        AddressForm {
            account: account.to_string(),
            address: i.email.clone(),
            changing: true,
            name: i.name.clone(),
            reply_to: i.reply_to.clone(),
            signature: i.signature.clone(),
            new_mail: i.new_mail,
            error: None,
        }
    }

    fn params(&self) -> serde_json::Value {
        json!({
            "account": self.account,
            "address": self.address.trim(),
            "name": self.name.trim(),
            "replyTo": self.reply_to.trim(),
            "signature": self.signature,
            "newMail": self.new_mail,
        })
    }
}

pub(crate) fn draw(ui: &mut Ui, f: &mut AddressForm, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    title(ui, t, if f.changing { "Change an address" } else { "Add an address" });
    let about = tl!(
        "Another address of this same mailbox, such as an alias, that mail can be sent from. Pick it in From when you write a message. Your mail server has to allow sending from it."
    );
    ui.add(egui::Label::new(RichText::new(about).color(t.dim)).wrap());
    ui.add_space(10.0);
    let config = s.account(&f.account).map(|a| &a.config);
    let mut first = None;
    crate::widgets::Grid::new("account-address").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |g| {
        g.cell(|ui| ui.label(tl!("Email address")));
        g.cell(|ui| {
            if f.changing {
                ui.label(RichText::new(f.address.as_str()).color(t.dim));
            } else {
                first = Some(ui.add(crate::widgets::line_edit(&mut f.address).hint_text(tl!("you@example.com")).desired_width(ui.available_width())));
            }
        });
        g.end_row();
        g.cell(|ui| ui.label(tl!("Name on mail from it")));
        let own = config.map(|c| c.name.clone()).unwrap_or_default();
        g.cell(|ui| ui.add(crate::widgets::line_edit(&mut f.name).hint_text(own).desired_width(ui.available_width())));
        g.end_row();
        g.cell(|ui| ui.label(tl!("Replies go to")));
        let hint = f.address.trim().to_string();
        g.cell(|ui| ui.add(crate::widgets::line_edit(&mut f.reply_to).hint_text(hint).desired_width(ui.available_width())));
        g.end_row();
        let l = g.cell(|ui| ui.label(tl!("Signature")));
        let own = tl!("(the account's own)").to_string();
        let names: Vec<String> = config.map(|c| c.signatures.iter().map(|x| x.name.clone()).collect()).unwrap_or_default();
        g.cell(|ui| {
            let r = egui::ComboBox::from_id_salt("account-address-signature")
                .width(ui.available_width())
                .selected_text(f.signature.clone().unwrap_or_else(|| own.clone()))
                .show_choices(ui, |ui| {
                    ui.selectable_value(&mut f.signature, None, own.as_str());
                    for n in &names {
                        ui.selectable_value(&mut f.signature, Some(n.clone()), n.as_str());
                    }
                })
                .response
                .labelled_by(l.id);
            let choices: Vec<Option<String>> = std::iter::once(None).chain(names.iter().cloned().map(Some)).collect();
            crate::drop_down::keys(ui, &r, &mut f.signature, &choices);
        });
        g.end_row();
    });
    ui.add_space(6.0);
    // As the reporter of issue #88 asked: the address a new message starts from.
    let own = config.map(|c| c.email.clone()).unwrap_or_default();
    ui.checkbox(&mut f.new_mail, tl!("Write new mail from this address"))
        .on_hover_text(tf!("A new message starts from this address, not from {email}. Pick another in From as ever.", email = own));
    if let Some(r) = first
        && ui.memory(|m| m.focused().is_none())
    {
        r.request_focus();
    }
    if let Some(e) = &f.error {
        ui.add_space(6.0);
        crate::dialogs::field_error(ui, t, e);
    }
    let ready = f.address.contains('@');
    let (ok, cancel) = buttons(ui, t, if f.changing { "Save" } else { "Add" }, ready);
    if ok && ready {
        f.error = None;
        acts.push(Action::Submit("account.setAddress", f.params()));
    }
    !cancel
}
