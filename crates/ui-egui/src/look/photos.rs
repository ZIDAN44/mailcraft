//! People's photos in their avatars' place (issue #223): the person's photo as the session knows
//! it (their contact's, or their organisation's), cropped to the circle; their initials while
//! there's none. Who was shown is noted, for the session to ask after their photos as the frame
//! ends ([`take_shown`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{Color32, Pos2, Rect, Ui, pos2, vec2};
use mailcraft_engine::Session;
use mailcraft_engine::model::vcard::Card;

use super::widgets;

/// The most photos kept as pictures for drawing, and people noted in a frame.
const MAX_TEXTURES: usize = 300;
const MAX_SHOWN: usize = 200;
/// The size photos are decoded at (they're drawn at most 72 points across).
const DECODED: u32 = 160;

/// The photos drawn, as pictures, by address (a contact's own by its uid): the photo each was made from (to tell when it
/// changes), and the picture (`None`: it couldn't be read).
#[derive(Default)]
struct Kept {
    textures: HashMap<String, (Arc<[u8]>, Option<egui::TextureHandle>)>,
    shown: Vec<String>,
    /// Contacts were drawn, with an address or without: their photos are to be read.
    contacts: bool,
}

type Shared = Arc<Mutex<Kept>>;

fn kept(ctx: &egui::Context) -> Shared {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Shared>(egui::Id::unique("people-photos")).clone())
}

/// A person's avatar: their photo where there's one, else `initials` on `color`.
pub fn avatar(ui: &Ui, s: &Session, center: Pos2, radius: f32, email: &str, initials: &str, color: Color32) {
    let photo = (!email.trim().is_empty()).then(|| s.photo(email)).flatten();
    draw(ui, center, radius, email, photo, &email.trim().to_lowercase(), initials, color);
}

/// A contact's avatar: the photo on their card, though it has no address (issue #421), else as
/// [`avatar`] by their first one.
pub fn contact(ui: &Ui, s: &Session, center: Pos2, radius: f32, card: &Card, initials: &str, color: Color32) {
    if let Ok(mut k) = kept(ui.ctx()).lock() {
        k.contacts = true;
    }
    let email = card.emails.first().map(|e| e.value.as_str()).unwrap_or_default();
    match s.contact_photo(&card.uid) {
        Some(photo) => draw(ui, center, radius, email, Some(photo), &format!("contact {}", card.uid), initials, color),
        None => avatar(ui, s, center, radius, email, initials, color),
    }
}

/// The photo in a circle, its picture kept under `key`, else the initials; who it is (`email`,
/// when known) noted.
#[allow(clippy::too_many_arguments)]
fn draw(ui: &Ui, center: Pos2, radius: f32, email: &str, photo: Option<Arc<[u8]>>, key: &str, initials: &str, color: Color32) {
    let shared = kept(ui.ctx());
    let texture = {
        let Ok(mut k) = shared.lock() else {
            return widgets::avatar(ui, center, radius, initials, color);
        };
        if k.shown.len() < MAX_SHOWN && !email.trim().is_empty() && !k.shown.iter().any(|e| e.eq_ignore_ascii_case(email)) {
            k.shown.push(email.trim().to_string());
        }
        match photo {
            None => None,
            Some(photo) => {
                let fresh = k.textures.get(key).is_some_and(|(made_of, _)| Arc::ptr_eq(made_of, &photo));
                if !fresh {
                    if k.textures.len() >= MAX_TEXTURES {
                        k.textures.clear();
                    }
                    let limit = ui.ctx().input(|i| i.max_texture_side).try_into().unwrap_or(u32::MAX);
                    let tex = crate::reading::decode_pixels(&photo, DECODED, limit).map(|(image, filter)| {
                        ui.ctx().load_texture(
                            format!("photo:{key}"),
                            image,
                            egui::TextureOptions { magnification: egui::TextureFilter::Linear, ..filter },
                        )
                    });
                    k.textures.insert(key.to_string(), (photo, tex));
                }
                k.textures.get(key).and_then(|(_, t)| t.clone())
            }
        }
    };
    match texture {
        Some(tex) => round(ui, &tex, center, radius),
        None => widgets::avatar(ui, center, radius, initials, color),
    }
}

/// A photo in a circle: the middle of one that isn't square, as much as fills it.
pub fn round(ui: &Ui, tex: &egui::TextureHandle, center: Pos2, radius: f32) {
    let rect = Rect::from_center_size(center, vec2(radius * 2.0, radius * 2.0));
    let [w, h] = tex.size().map(|v| v.max(1) as f32);
    let uv = if w > h {
        let cut = (1.0 - h / w) / 2.0;
        Rect::from_min_max(pos2(cut, 0.0), pos2(1.0 - cut, 1.0))
    } else {
        let cut = (1.0 - w / h) / 2.0;
        Rect::from_min_max(pos2(0.0, cut), pos2(1.0, 1.0 - cut))
    };
    egui::Image::new((tex.id(), rect.size())).uv(uv).corner_radius(radius).paint_at(ui, rect);
}

/// A photo as a picture to draw, made once for the bytes it's given (`name`: one of its own for
/// each place that draws one); `None` when it can't be read.
pub fn texture_of(ui: &Ui, name: &str, photo: &Arc<[u8]>) -> Option<egui::TextureHandle> {
    type One = Arc<Mutex<Option<(Arc<[u8]>, Option<egui::TextureHandle>)>>>;
    let one = ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<One>(egui::Id::unique("photo-texture").with(name)).clone());
    let mut k = one.lock().ok()?;
    if !k.as_ref().is_some_and(|(made_of, _)| Arc::ptr_eq(made_of, photo)) {
        let limit = ui.ctx().input(|i| i.max_texture_side).try_into().unwrap_or(u32::MAX);
        let tex = crate::reading::decode_pixels(photo, DECODED, limit).map(|(image, filter)| {
            ui.ctx().load_texture(format!("photo:{name}"), image, egui::TextureOptions { magnification: egui::TextureFilter::Linear, ..filter })
        });
        *k = Some((photo.clone(), tex));
    }
    k.as_ref().and_then(|(_, t)| t.clone())
}

/// Who was shown since this was last asked, when anyone was: the session asks after their photos.
pub fn take_shown(ctx: &egui::Context) -> Option<Vec<String>> {
    let shared = kept(ctx);
    let mut k = shared.lock().ok()?;
    let contacts = std::mem::take(&mut k.contacts);
    Some(std::mem::take(&mut k.shown)).filter(|shown| contacts || !shown.is_empty())
}
