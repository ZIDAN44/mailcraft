//! A contact's picture (issue #307): added from a file in the contact form, changed and taken
//! away, as Outlook's contact window does.

use super::*;
use crate::Action;

/// Services whose picture picker hands over one file.
struct PicksPicture(std::path::PathBuf);

impl crate::Services for PicksPicture {
    stub_services!(clock, save_path, open_path);
    fn pick_files(&mut self) -> Vec<std::path::PathBuf> {
        vec![self.0.clone()]
    }
}

/// The text a frame draws (after one more: a dialog just opened is measured first).
fn drawn(ctx: &egui::Context, a: &mut MailApp) -> Vec<String> {
    frame(ctx, a, vec![]);
    drawn_strings(ctx, a, egui::vec2(1280.0, 900.0))
}

/// A picture `w` × `h`, saved as PNG at `path`: see-through (half its pixels) or not.
fn picture_file(path: &std::path::Path, w: u32, h: u32, see_through: bool) {
    let img = image::RgbaImage::from_fn(w, h, |x, _| image::Rgba([200, 80, 40, if see_through && x % 2 == 0 { 0 } else { 255 }]));
    img.save(path).unwrap();
}

/// Issue #307: a large photo chosen for a contact is shrunk to what a card keeps (256 pixels
/// across at most, a JPEG), shown in the form's header and saved in the card, so the person's
/// photo is shown wherever they are; Remove picture takes it away again. One with see-through
/// parts stays a PNG; a file that isn't a picture is refused with why, the form as it was. None
/// is offered for a Microsoft 365 account's contacts, which don't keep one.
#[test]
fn a_contacts_picture_is_chosen_shrunk_and_taken_away() {
    let dir = scratch("contact-picture");
    std::fs::create_dir_all(&dir).unwrap();
    let store = scratch_store(Store::open(dir.join("cache")).unwrap());
    sample::seed_if_empty(&store, NOW).unwrap();
    let s = Session::open(Some(store), Clock::new(NOW, 0));
    let photo = dir.join("photo.png");
    picture_file(&photo, 1200, 600, false);
    let mut a = MailApp::new(s, Box::new(NullBackend), Box::new(PicksPicture(photo.clone())));
    let ctx = egui::Context::default();

    let mut f = crate::pim_dialogs::ContactForm { name: "Mira Chen".into(), ..Default::default() };
    f.emails[0] = "mira@colour.example".into();
    a.ui.dialog = Some(Dialog::Contact(Box::new(f)));
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Picture") && has(&texts, "Add picture…") && !has(&texts, "Remove picture"), "{texts:?}");
    a.act(Action::ContactPicture);
    let Some(Dialog::Contact(f)) = a.ui.dialog.as_ref() else { panic!("the form stays open") };
    let kept = f.photo.clone().expect("the picture chosen");
    assert!(kept.starts_with(&[0xff, 0xd8]), "written again as a JPEG");
    let size = image::load_from_memory(&kept).unwrap();
    assert_eq!((size.width(), size.height()), (256, 128), "shrunk to 256 across, its shape kept");
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Change picture…") && has(&texts, "Remove picture"), "{texts:?}");
    let Some(Dialog::Contact(f)) = a.ui.dialog.clone() else { panic!() };
    a.act(Action::Submit("contact.create", f.params()));
    assert!(a.ui.dialog.is_none(), "saved: {:?}", a.session.notices);
    a.session.want_photos(&[]);
    assert_eq!(a.session.photo("mira@colour.example").as_deref(), Some(&*kept), "the person's photo, wherever they're shown");

    // Edited, the form has it, and saving the form unchanged keeps the card's own.
    let uid = a.ui.person.clone().unwrap();
    let card = a.session.find_person(&uid).unwrap().card;
    let f = crate::pim_dialogs::ContactForm::edit(card);
    assert_eq!(f.photo.as_deref(), Some(&*kept));
    assert!(f.params().get("photo").is_none(), "not sent when it isn't changed");
    // Taken away.
    a.ui.dialog = Some(Dialog::Contact(Box::new(f)));
    if let Some(Dialog::Contact(f)) = a.ui.dialog.as_mut() {
        f.photo = None;
        f.photo_changed = true;
    }
    let Some(Dialog::Contact(f)) = a.ui.dialog.clone() else { panic!() };
    a.act(Action::Submit("contact.update", f.params()));
    a.session.pim_revision += 1;
    a.session.want_photos(&[]);
    assert!(a.session.photo("mira@colour.example").is_none(), "taken away");
    // In a Microsoft 365 account's contacts, which don't keep one, none is offered.
    let account = a.session.find_person(&uid).unwrap().account.to_string();
    let p = a.session.pim_mut(&account);
    p.carddav_home = Some("graph".into());
    if let Some(c) = p.cards.iter_mut().find(|c| c.card.uid == uid) {
        c.book = "contacts".into();
    }
    let f = crate::pim_dialogs::ContactForm::edit(a.session.find_person(&uid).unwrap().card);
    a.ui.dialog = Some(Dialog::Contact(Box::new(f)));
    let texts = drawn(&ctx, &mut a);
    assert!(has(&texts, "Full name") && !has(&texts, "Add picture…"), "{texts:?}");

    // See-through parts: kept as a PNG.
    picture_file(&photo, 40, 40, true);
    a.ui.dialog = Some(Dialog::new_contact());
    a.act(Action::ContactPicture);
    assert!(matches!(a.ui.dialog.as_ref(), Some(Dialog::Contact(f)) if f.photo.as_ref().is_some_and(|p| p.starts_with(b"\x89PNG"))));
    // Not a picture: refused, with why.
    std::fs::write(&photo, b"not a picture at all").unwrap();
    a.ui.dialog = Some(Dialog::new_contact());
    a.act(Action::ContactPicture);
    assert!(matches!(a.ui.dialog.as_ref(), Some(Dialog::Contact(f)) if f.photo.is_none()));
    assert!(a.session.notices.iter().any(|n| n.text.contains("photo.png") && n.text.contains("picture")), "{:?}", a.session.notices);
}
