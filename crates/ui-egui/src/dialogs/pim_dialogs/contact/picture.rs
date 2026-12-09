//! A contact's picture (issue #307): shown in the form's header in the initials' place, chosen
//! from a file, changed or taken away. A file chosen is shrunk to what a card keeps (at most 256
//! pixels across, as JPEG, or PNG when it has see-through parts), so a server takes it in the
//! card and every client shows it.

use std::sync::Arc;

use image::ImageEncoder as _;

use super::*;

/// The most pixels across a contact's picture is kept at: larger than it's ever shown, and small
/// enough for any server to keep in a card.
const SIDE: u32 = 256;
/// The largest picture a card is given (as `contact.update` takes one).
const MAX_BYTES: usize = 512 * 1024;

/// A picture file as a contact's picture: turned the way its camera says, shrunk and written
/// again; `None` when it isn't a picture MailCraft reads.
pub(crate) fn picture_for_contact(data: &[u8]) -> Option<Vec<u8>> {
    let (img, _) = crate::reading::decode_pixels(data, SIDE, SIDE)?;
    let [w, h] = img.size;
    let (w, h) = (u32::try_from(w).ok()?, u32::try_from(h).ok()?);
    let rgba: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let (pixels, _) = rgba.as_chunks::<4>();
    let see_through = pixels.iter().any(|[_, _, _, a]| *a < 255);
    let mut out = Vec::new();
    if see_through {
        image::codecs::png::PngEncoder::new(&mut out).write_image(&rgba, w, h, image::ExtendedColorType::Rgba8).ok()?;
    } else {
        let rgb: Vec<u8> = pixels.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).write_image(&rgb, w, h, image::ExtendedColorType::Rgb8).ok()?;
    }
    (!out.is_empty() && out.len() <= MAX_BYTES).then_some(out)
}

/// A picture as `contact.update` takes it: a `data:` URI of its kind.
pub(super) fn data_uri(data: &[u8]) -> String {
    let kind = if data.starts_with(b"\x89PNG") {
        "png"
    } else if data.starts_with(b"GIF8") {
        "gif"
    } else if data.get(8..12) == Some(b"WEBP") {
        "webp"
    } else {
        "jpeg"
    };
    format!("data:image/{kind};base64,{}", mailcraft_engine::model::base64::encode(data))
}

/// The picture as one to draw; `None` when there's none, or it can't be read.
pub(super) fn texture(ui: &Ui, photo: Option<&Arc<[u8]>>) -> Option<egui::TextureHandle> {
    crate::look::photos::texture_of(ui, "contact-form", photo?)
}

/// The row that adds the picture, or changes or takes away the one there is.
pub(super) fn row(ui: &mut Ui, t: &Tokens, f: &mut ContactForm, acts: &mut Vec<Action>) {
    form_row(ui, t, false, None, "Picture", |ui| {
        let had = f.photo.is_some();
        if widgets::secondary(ui, if had { "Change picture…" } else { "Add picture…" }).clicked() {
            acts.push(Action::ContactPicture);
        }
        if had && widgets::secondary(ui, "Remove picture").clicked() {
            f.photo = None;
            f.photo_changed = true;
        }
    });
}
