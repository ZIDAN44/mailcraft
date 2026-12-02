//! A contact card (an attachment, a CardDAV contact) read, written back and read again.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mailcraft_model::vcard;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    for c in vcard::parse(&text).iter().take(16) {
        let _ = c.display();
        let _ = c.matches("a");
        let _ = vcard::parse(&vcard::write(c));
        // Its details read, and set again from the text (issue #324).
        let mut d = c.clone();
        let (m, p, s) = (d.middle(), d.prefix(), d.suffix());
        let _ = (d.nickname(), d.role(), d.anniversary(), d.categories(), d.urls(), d.ims());
        d.set_name_parts(&s, &m, &p);
        d.set_nickname(&text);
        d.set_role(&text);
        d.set_anniversary(&text);
        d.set_categories(&[text.to_string()]);
        d.set_urls(&[vcard::Typed { value: text.to_string(), kind: p.clone() }]);
        d.set_ims(&[]);
        let _ = vcard::parse(&vcard::write(&d));
    }
    let _ = vcard::birthday_of(&text);
    let _ = vcard::birthday_for_exchange(&text);
});
