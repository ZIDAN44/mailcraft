//! A message's light colours in the dark theme (#419): mail is written for a white page, and its
//! pale boxes, kept as they were sent, glared on the dark one.

use super::{Tokens, greyish, luminance, rgb};

/// The least a pale colour's darkest channel is: what's under it is a colour the sender meant to
/// be seen (a brand's band, a button, a yellow highlight) and stays as it is.
const PALE: u8 = 150;

/// A pale tint as a dark shade of the same hue, the more coloured the more it was: a form's pale
/// blue bands, a notice's yellow. `None` for a grey, or a colour that isn't pale.
pub(super) fn shade(c: [u8; 3]) -> Option<[u8; 3]> {
    let (hi, lo) = (c.iter().max().copied()?, c.iter().min().copied()?);
    if lo < PALE || greyish(c) {
        return None;
    }
    let chroma = f32::from(hi - lo);
    // Its channels spread over this much, about the same lightness whatever the hue.
    let spread = 26.0 + chroma * 0.45;
    let least = 58.0 - spread * 0.42;
    Some(c.map(|v| (least + f32::from(v - lo) / chroma * spread) as u8))
}

/// A light grey or white box on `page`: white is the reading pane's own colour again (a card on a
/// tinted page), a grey as much lighter than the pane as it was darker than white.
pub(super) fn grey_box(c: [u8; 3], t: &Tokens) -> Option<[u8; 3]> {
    if !greyish(c) || luminance(c) <= 0.35 {
        return None;
    }
    let pane = rgb(t.surface);
    let under = 255.0 - c.iter().map(|v| f32::from(*v)).sum::<f32>() / 3.0;
    let lift = if under < 6.0 { 0.0 } else { 6.0 + under * 0.6 };
    Some(pane.map(|v| (f32::from(v) + lift).min(255.0) as u8))
}
