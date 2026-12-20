//! The contact form: a person's name and its parts, emails, phones by kind, web pages and IM
//! addresses, business, home and other address, birthday, anniversary, organisation and notes,
//! as Outlook's contact window has them, and the person's picture.

use mailcraft_engine::model::vcard::Typed;

use super::*;

mod picture;
pub(crate) use picture::picture_for_contact;

/// A group's heading in the form: what the rows under it are about.
fn group_head(ui: &mut Ui, t: &Tokens, name: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(tl!(name)).font(theme::semibold(crate::sizes::BODY)).color(t.text));
    ui.add_space(2.0);
}

/// "+ Add …" under a group, lined up with its fields: whether it was clicked.
fn add_link(ui: &mut Ui, t: &Tokens, what: &str) -> bool {
    let mut clicked = false;
    form_row(ui, t, false, None, "", |ui| {
        clicked = ui.link(RichText::new(format!("+ {}", tl!(what))).color(t.accent)).clicked();
    });
    clicked
}

/// Outlook's phone fields, and the kind each keeps.
const PHONES: [(&str, &str); 5] = [("Business", "work"), ("Home", "home"), ("Mobile", "cell"), ("Fax", "fax"), ("Other", "")];
/// A web page's kinds, as an address's.
const PAGE_KINDS: [(&str, &str); 3] = [("Business", "work"), ("Home", "home"), ("Other", "")];
/// Outlook's addresses, and the kind each keeps.
const ADDRESSES: [(&str, &str); 3] = [("Business", "work"), ("Home", "home"), ("Other", "")];

/// A person being added or edited: Outlook's contact form (its emails, phones by kind, business,
/// home and other address, birthday).
#[derive(Clone, Debug, Default)]
pub struct ContactForm {
    pub uid: Option<String>,
    /// The full name, as shown.
    pub name: String,
    /// Its parts (issue #324): the title before it, first, middle and last names, the suffix.
    pub prefix: String,
    pub given: String,
    pub middle: String,
    pub family: String,
    pub suffix: String,
    pub nickname: String,
    /// The middle name, prefix, suffix and nickname shown though empty ("+ Add name details").
    pub details_shown: bool,
    /// The name the parts made when last drawn: the full name follows them while it's this.
    pub made: String,
    pub department: String,
    pub profession: String,
    /// Web pages, each with its kind (work, home, or none).
    pub pages: Vec<Typed>,
    /// IM addresses (`xmpp:…`), each keeping its kind.
    pub ims: Vec<String>,
    /// Email, Email 2 and Email 3.
    pub emails: [String; 3],
    /// More than three, kept as they were.
    pub more_emails: Vec<String>,
    /// Business, home, mobile, fax and other (as [`PHONES`]).
    pub phones: [String; 5],
    /// Numbers beyond one of each kind, kept as they were.
    pub more_phones: Vec<mailcraft_engine::model::vcard::Typed>,
    /// The kind of the number in the Other place, when it's one the form has no place for
    /// (`pager`): kept as it was.
    pub other_phone_kind: String,
    /// Business, home and other (as [`ADDRESSES`]).
    pub addresses: [mailcraft_engine::model::vcard::PostalAddress; 3],
    /// Addresses beyond one of each kind, kept as they were.
    pub more_addresses: Vec<mailcraft_engine::model::vcard::PostalAddress>,
    /// The kind of the address in the Other place, when it's one the form has no place for
    /// (`postal`): kept as it was.
    pub other_address_kind: String,
    /// The address shown in the form.
    pub address_shown: usize,
    /// Rows asked for with "+ Add email" and "+ Add phone": the empty ones past the first
    /// (three emails and five phones were all shown, always).
    pub emails_added: usize,
    pub phones_added: usize,
    /// `YYYY-MM-DD`.
    pub birthday: String,
    pub anniversary: String,
    pub org: String,
    pub title: String,
    pub note: String,
    /// The person's picture (issue #307), as the card has it or as chosen here, and whether it
    /// was changed here: sent only then, so a card's own stays as it was written.
    pub photo: Option<std::sync::Arc<[u8]>>,
    pub photo_changed: bool,
    pub error: Option<String>,
}

impl ContactForm {
    /// A new contact with a name and address filled in (Add to contacts on someone in a message).
    pub fn from_address(a: &mailcraft_engine::model::EmailAddress) -> ContactForm {
        let mut f = ContactForm { uid: None, name: a.name.trim().to_string(), ..Default::default() };
        f.emails[0] = a.email.trim().to_string();
        f
    }

    pub fn edit(c: &mailcraft_engine::model::vcard::Card) -> ContactForm {
        let mut f = ContactForm {
            uid: Some(c.uid.clone()),
            name: c.display(),
            prefix: c.prefix(),
            given: c.given.trim().to_string(),
            middle: c.middle(),
            family: c.family.trim().to_string(),
            suffix: c.suffix(),
            nickname: c.nickname(),
            org: c.org.clone(),
            department: c.department.clone(),
            title: c.title.clone(),
            profession: c.role(),
            pages: c.urls(),
            ims: c.ims().into_iter().map(|i| i.value).collect(),
            note: c.note.clone(),
            birthday: c.birthday.clone(),
            anniversary: c.anniversary(),
            photo: mailcraft_engine::card_photo(c).map(Into::into),
            ..Default::default()
        };
        f.made = f.composed();
        for (i, e) in c.emails.iter().enumerate() {
            match f.emails.get_mut(i) {
                Some(slot) => *slot = e.value.clone(),
                None => f.more_emails.push(e.value.clone()),
            }
        }
        for ph in &c.phones {
            let kind = match ph.kind.as_str() {
                "mobile" => "cell",
                k if PHONES.iter().any(|(_, x)| *x == k) => k,
                _ => "",
            };
            let slot = PHONES.iter().position(|(_, k)| *k == kind).and_then(|i| f.phones.get_mut(i)).filter(|s| s.is_empty());
            match slot {
                Some(slot) => {
                    *slot = ph.value.clone();
                    if kind.is_empty() {
                        f.other_phone_kind.clone_from(&ph.kind);
                    }
                }
                None => f.more_phones.push(ph.clone()),
            }
        }
        for a in &c.addresses {
            let known = ADDRESSES.iter().position(|(_, k)| *k == a.kind);
            let i = known.unwrap_or(2);
            match f.addresses.get_mut(i).filter(|s| s.is_empty()) {
                Some(slot) => {
                    *slot = a.clone();
                    if known.is_none() {
                        f.other_address_kind.clone_from(&a.kind);
                    }
                }
                None => f.more_addresses.push(a.clone()),
            }
        }
        f.address_shown = f.addresses.iter().position(|a| !a.is_empty()).unwrap_or(0);
        f
    }

    pub(crate) fn params(&self) -> Value {
        let emails: Vec<&str> =
            self.emails.iter().map(|e| e.trim()).chain(self.more_emails.iter().map(String::as_str)).filter(|e| !e.is_empty()).collect();
        let mut phones: Vec<Value> = PHONES
            .iter()
            .zip(&self.phones)
            .filter(|(_, v)| !v.trim().is_empty())
            .map(|((_, kind), v)| json!({"value": v.trim(), "kind": if kind.is_empty() { self.other_phone_kind.as_str() } else { kind }}))
            .collect();
        phones.extend(self.more_phones.iter().map(|x| json!({"value": x.value, "kind": x.kind})));
        let address = |kind: &str, a: &mailcraft_engine::model::vcard::PostalAddress| json!({"kind": kind, "street": a.street, "city": a.city, "region": a.region, "postcode": a.postcode, "country": a.country});
        let mut addresses: Vec<Value> = ADDRESSES
            .iter()
            .zip(&self.addresses)
            .filter(|(_, a)| !a.is_empty())
            .map(|((_, kind), a)| address(if kind.is_empty() { self.other_address_kind.as_str() } else { kind }, a))
            .collect();
        addresses.extend(self.more_addresses.iter().map(|a| address(&a.kind, a)));
        let pages: Vec<Value> =
            self.pages.iter().filter(|x| !x.value.trim().is_empty()).map(|x| json!({"value": x.value.trim(), "kind": x.kind})).collect();
        let ims: Vec<&str> = self.ims.iter().map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
        let mut p = json!({
            "name": self.name.trim(),
            "prefix": self.prefix.trim(),
            "given": self.given.trim(),
            "middle": self.middle.trim(),
            "family": self.family.trim(),
            "suffix": self.suffix.trim(),
            "nickname": self.nickname.trim(),
            "emails": emails,
            "phones": phones,
            "webPages": pages,
            "ims": ims,
            "addresses": addresses,
            "birthday": self.birthday.trim(),
            "anniversary": self.anniversary.trim(),
            "org": self.org.trim(),
            "department": self.department.trim(),
            "title": self.title.trim(),
            "profession": self.profession.trim(),
            "note": self.note,
        });
        if let Some(u) = &self.uid {
            p["uid"] = json!(u);
        }
        if self.photo_changed {
            p["photo"] = json!(self.photo.as_deref().map_or_else(String::new, picture::data_uri));
        }
        p
    }

    /// The full name typed (it was `was`): its first and last names from it, while the parts
    /// were none or those of the name before, as Outlook fills them in from Full Name ("Ann
    /// Lee", or "Lee, Ann").
    pub(crate) fn name_typed(&mut self, was: &str) {
        let others = [&self.middle, &self.prefix, &self.suffix].iter().any(|x| !x.trim().is_empty());
        let now = (self.given.trim(), self.family.trim());
        if others || !(now == ("", "") || now == first_and_last(was)) {
            return;
        }
        let (given, family) = first_and_last(&self.name);
        (self.given, self.family) = (given.to_string(), family.to_string());
        self.made = self.composed();
    }

    /// The name its parts make, as Outlook's Full Name: prefix, first, middle and last names,
    /// suffix.
    fn composed(&self) -> String {
        [&self.prefix, &self.given, &self.middle, &self.family, &self.suffix]
            .into_iter()
            .map(|x| x.trim())
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A full name's first and last names: the last word is the last name, or what's before a comma.
fn first_and_last(name: &str) -> (&str, &str) {
    let name = name.trim();
    match name.split_once(',') {
        Some((family, given)) => (given.trim(), family.trim()),
        None => name.rsplit_once(char::is_whitespace).map_or((name, ""), |(g, f)| (g.trim(), f.trim())),
    }
}

/// The parts of the name: first and last, and the middle name, the title before it and the
/// suffix and nickname once there's one or they're asked for. The full name follows them while
/// it's empty or what they made (as Outlook fills Full Name in).
fn name_rows(ui: &mut Ui, t: &Tokens, f: &mut ContactForm) {
    let more = f.details_shown || [&f.middle, &f.prefix, &f.suffix, &f.nickname].iter().any(|x| !x.trim().is_empty());
    // A title or degree is as wide as one, as Outlook's Title and Suffix.
    if more {
        form_row(ui, t, false, None, "Prefix", |ui| {
            field(ui, &mut f.prefix, "", 140.0);
        });
    }
    form_row(ui, t, false, None, "First name", |ui| {
        field(ui, &mut f.given, "", f32::INFINITY);
    });
    if more {
        form_row(ui, t, false, None, "Middle name", |ui| {
            field(ui, &mut f.middle, "", f32::INFINITY);
        });
    }
    form_row(ui, t, false, None, "Last name", |ui| {
        field(ui, &mut f.family, "", f32::INFINITY);
    });
    if more {
        form_row(ui, t, false, None, "Suffix", |ui| {
            field(ui, &mut f.suffix, "", 140.0);
        });
        form_row(ui, t, false, None, "Nickname", |ui| {
            field(ui, &mut f.nickname, "", f32::INFINITY);
        });
    } else if add_link(ui, t, "Add name details") {
        f.details_shown = true;
    }
    let now = f.composed();
    if now != f.made && (f.name.trim().is_empty() || f.name.trim() == f.made) {
        f.name.clone_from(&now);
    }
    f.made = now;
}

/// The web pages, each with its kind, and the IM addresses; an empty row more once asked for.
fn web_rows(ui: &mut Ui, t: &Tokens, f: &mut ContactForm) {
    for (i, page) in f.pages.iter_mut().enumerate() {
        form_row(ui, t, false, None, "Web page", |ui| {
            field(ui, &mut page.value, "", (ui.available_width() - 128.0).max(120.0));
            let shown = PAGE_KINDS.iter().position(|(_, k)| *k == page.kind).unwrap_or(2);
            let name = |i: usize| tl!(PAGE_KINDS.get(i).map_or("Other", |(n, _)| *n));
            let r = egui::ComboBox::from_id_salt(("contact-page-kind", i))
                .width(120.0)
                .selected_text(name(shown))
                .show_choices(ui, |ui| {
                    for (j, (_, kind)) in PAGE_KINDS.iter().enumerate() {
                        if ui.selectable_label(shown == j, name(j)).clicked() {
                            page.kind = (*kind).to_string();
                        }
                    }
                })
                .response
                .accessible_name(tl!("Web page"));
            let mut at = shown;
            crate::drop_down::keys(ui, &r, &mut at, &[0, 1, 2]);
            if at != shown
                && let Some((_, kind)) = PAGE_KINDS.get(at)
            {
                page.kind = (*kind).to_string();
            }
        });
    }
    if f.pages.iter().all(|p| !p.value.trim().is_empty()) && add_link(ui, t, "Add web page") {
        f.pages.push(Typed::default());
    }
    for im in &mut f.ims {
        form_row(ui, t, false, None, "IM address", |ui| {
            field(ui, im, "", f32::INFINITY);
        });
    }
    if f.ims.iter().all(|x| !x.trim().is_empty()) && add_link(ui, t, "Add IM address") {
        f.ims.push(String::new());
    }
}

/// `pictures`: the contact keeps a picture where it's saved (not in a Microsoft 365 account's
/// contacts), so one can be added.
pub fn contact(ui: &mut Ui, f: &mut ContactForm, pictures: bool, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::dialogs::form_width(ui, crate::sizes::DIALOG_L));
    // The person's initials once a name is typed, as the people list shows them.
    let initials: String = f.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
    let badge = if initials.is_empty() { Ok(Icon::Person) } else { Err(initials) };
    let title = if f.uid.is_some() { "Edit contact" } else { "New contact" };
    match picture::texture(ui, f.photo.as_ref()) {
        Some(photo) => form_header_photo(ui, t, &photo, title),
        None => form_header(ui, t, badge, title),
    }
    let mut fields = |ui: &mut Ui| {
        // In groups under headings (fifteen rows, one after another, it was).
        group_head(ui, t, "Name and work");
        if pictures {
            picture::row(ui, t, f, acts);
        }
        let was = f.name.clone();
        form_row(ui, t, false, None, "Full name", |ui| {
            field(ui, &mut f.name, "", f32::INFINITY);
        });
        if f.name != was {
            f.name_typed(&was);
        }
        name_rows(ui, t, f);
        form_row(ui, t, false, None, "Company", |ui| {
            field(ui, &mut f.org, "", f32::INFINITY);
        });
        form_row(ui, t, false, None, "Department", |ui| {
            field(ui, &mut f.department, "", f32::INFINITY);
        });
        form_row(ui, t, false, None, "Job title", |ui| {
            field(ui, &mut f.title, "", f32::INFINITY);
        });
        form_row(ui, t, false, None, "Profession", |ui| {
            field(ui, &mut f.profession, "", f32::INFINITY);
        });
        // The first email and phone, those filled in, and the empty ones asked for.
        group_head(ui, t, "Email");
        let email_filled = |f: &ContactForm, i: usize| f.emails.get(i).is_some_and(|v| !v.trim().is_empty());
        let mut added = 0;
        for (i, label) in ["Email", "Email 2", "Email 3"].into_iter().enumerate() {
            if i > 0 && !email_filled(f, i) {
                if added >= f.emails_added {
                    continue;
                }
                added += 1;
            }
            if let Some(v) = f.emails.get_mut(i) {
                form_row(ui, t, false, None, label, |ui| {
                    field(ui, v, "", f32::INFINITY);
                });
            }
        }
        let emails_hidden = (1..f.emails.len()).filter(|i| !email_filled(f, *i)).count();
        if f.emails_added < emails_hidden && add_link(ui, t, "Add email") {
            f.emails_added += 1;
        }
        group_head(ui, t, "Phone");
        let none = !f.phones.iter().any(|p| !p.trim().is_empty());
        // Shown: those filled in, and the mobile when none is (the one most give).
        let phone_shown = |f: &ContactForm, i: usize| f.phones.get(i).is_some_and(|v| !v.trim().is_empty()) || (none && i == 2);
        let mut added = 0;
        for (i, (label, _)) in PHONES.iter().enumerate() {
            if !phone_shown(f, i) {
                if added >= f.phones_added {
                    continue;
                }
                added += 1;
            }
            if let Some(v) = f.phones.get_mut(i) {
                let label = match *label {
                    "Business" => "Business phone",
                    "Home" => "Home phone",
                    "Mobile" => "Mobile phone",
                    "Fax" => "Business fax",
                    _ => "Other phone",
                };
                // A phone number's width, not the form's.
                form_row(ui, t, false, None, label, |ui| {
                    field(ui, v, "", 220.0);
                });
            }
        }
        let phones_hidden = (0..f.phones.len()).filter(|i| !phone_shown(f, *i)).count();
        if f.phones_added < phones_hidden && add_link(ui, t, "Add phone") {
            f.phones_added += 1;
        }
        group_head(ui, t, "Web and IM");
        web_rows(ui, t, f);
        group_head(ui, t, "Address");
        // One address at a time, as Outlook's form: choose which.
        form_row(ui, t, false, None, "Address", |ui| {
            let shown = f.address_shown.min(2);
            let name = |i: usize| match i {
                0 => tl!("Business"),
                1 => tl!("Home"),
                _ => tl!("Other"),
            };
            let r = egui::ComboBox::from_id_salt("contact-address")
                .selected_text(name(shown))
                .show_choices(ui, |ui| {
                    for i in 0..3 {
                        let filled = f.addresses.get(i).is_some_and(|a| !a.is_empty());
                        let label = if filled { format!("{} ✓", name(i)) } else { name(i).to_string() };
                        if ui.selectable_label(shown == i, label).clicked() {
                            f.address_shown = i;
                        }
                    }
                })
                .response
                // The row's name is painted, not a widget: the box carries it.
                .accessible_name(tl!("Address"));
            let mut at = shown;
            crate::drop_down::keys(ui, &r, &mut at, &[0, 1, 2]);
            if at != shown {
                f.address_shown = at;
            }
        });
        let shown = f.address_shown.min(2);
        if let Some(a) = f.addresses.get_mut(shown) {
            form_row(ui, t, false, None, "Street", |ui| {
                area(ui, &mut a.street, "", 2);
            });
            form_row(ui, t, false, None, "Postal code", |ui| {
                field(ui, &mut a.postcode, "", 110.0);
                ui.label(RichText::new(tl!("City")).color(t.dim));
                field(ui, &mut a.city, "", f32::INFINITY);
            });
            form_row(ui, t, false, None, "State/Province", |ui| {
                field(ui, &mut a.region, "", f32::INFINITY);
            });
            form_row(ui, t, false, None, "Country/Region", |ui| {
                field(ui, &mut a.country, "", f32::INFINITY);
            });
        }
        group_head(ui, t, "More");
        form_row(ui, t, false, None, "Birthday", |ui| {
            field(ui, &mut f.birthday, tl!("YYYY-MM-DD"), 140.0);
        });
        form_row(ui, t, false, None, "Anniversary", |ui| {
            field(ui, &mut f.anniversary, tl!("YYYY-MM-DD"), 140.0);
        });
        form_row(ui, t, false, None, "Notes", |ui| {
            area(ui, &mut f.note, "", 3);
        });
    };
    if crate::dialogs::in_a_window(ui) {
        // In a window of its own, the dialog's own part scrolls the fields, as tall as the
        // window (a second scroll bar inside it stopped short of the window's bottom).
        fields(ui);
    } else {
        let tall = (ui.ctx().content_rect().height() * 0.62).max(260.0);
        egui::ScrollArea::vertical().max_height(tall).auto_shrink([false, true]).show(ui, |ui| {
            // Room on the right for the scroll bar, so it doesn't run over the fields.
            ui.set_max_width((ui.available_width() - 14.0).max(120.0));
            fields(ui);
        });
    }
    if let Some(e) = &f.error {
        crate::dialogs::field_error(ui, t, e);
    }
    footer_rule(ui, t);
    let mut keep = true;
    let any_email = f.emails.iter().any(|e| !e.trim().is_empty());
    // A row of its own height, as Follow Up's (issue #220).
    let mut print = false;
    crate::dialogs::button_row_from(
        ui,
        |ui| print = widgets::secondary(ui, "Print").clicked(),
        |ui| {
            if widgets::secondary(ui, "Cancel").clicked() {
                keep = false;
            }
            if widgets::primary_button(ui, "Save", t, !f.name.trim().is_empty() || any_email).clicked() {
                f.error = None;
                acts.push(Action::Submit(if f.uid.is_some() { "contact.update" } else { "contact.create" }, f.params()));
            }
        },
    );
    // As the form has it, saved or not, as Outlook prints an open contact (issue #329).
    if print {
        acts.push(Action::PrintItem(crate::PrintWhat::Contact(f.params())));
    }
    keep
}
