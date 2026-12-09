//! HEIF photos (an iPhone's or a Mac's `.heic`), which `image` doesn't read: shown as a file's
//! icon, never previewed, though iPhones send their photos so. craft-libs' `craft-heif` decodes
//! them (heic-rs, pure Rust, its panics caught), as FigCraft takes them (9c73a6bf), with the
//! rotation, mirror and crop the file records applied: a photo shows upright.

/// The most pixels decoded whole: a 24-megapixel camera's photo (an iPhone's, 5712 × 4284), 16 bits
/// a sample being 150 MB on its way. A larger one shows the preview picture the file carries.
const MOST_PIXELS: u64 = 25_000_000;

/// Up to this many pixels on a side, the file's own preview picture is enough (a card's
/// thumbnail), when it carries one that large: much quicker than the whole photo.
const PREVIEW_ENOUGH: u32 = 320;

/// Whether `data` is a HEIF file (its first box `ftyp`, of a HEIF brand).
pub(super) fn is_heif(data: &[u8]) -> bool {
    let Some(brand) = data.get(8..12).filter(|_| data.get(4..8) == Some(b"ftyp")) else { return false };
    matches!(brand, b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" | b"heif")
}

/// A HEIF photo's pixels, upright: the whole photo, else (larger than [`MOST_PIXELS`], or for a
/// picture no more than [`PREVIEW_ENOUGH`] on a side) the preview picture it carries at least
/// `max` on a side, if it carries one. `None` for what can't be decoded.
pub(super) fn pixels(data: &[u8], max: u32) -> Option<image::DynamicImage> {
    let options = craft_heif::Options { max_pixels: MOST_PIXELS, ..Default::default() };
    let info = craft_heif::probe(data).ok()?;
    let whole_fits = u64::from(info.width).saturating_mul(u64::from(info.height)) <= MOST_PIXELS;
    let preview = || craft_heif::decode_thumbnail(data, max.min(PREVIEW_ENOUGH), &options).ok().flatten();
    let decoded = if max <= PREVIEW_ENOUGH || !whole_fits { preview() } else { None };
    let decoded = match decoded {
        Some(d) => d,
        None if whole_fits => craft_heif::decode(data, &options).ok()?,
        None => return None,
    };
    let (w, h) = (decoded.width, decoded.height);
    if decoded.has_alpha {
        image::ImageBuffer::<image::Rgba<u16>, _>::from_raw(w, h, decoded.data).map(image::DynamicImage::ImageRgba16)
    } else {
        image::ImageBuffer::<image::Rgb<u16>, _>::from_raw(w, h, decoded.data).map(image::DynamicImage::ImageRgb16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A HEIF photo stored on its side (a quarter turn, as a phone held upright stores it) and
    /// light on the left as stored: shown upright, as tall as it's wide and light at the top.
    fn sideways(width: u32, height: u32, thumbnail: bool) -> Vec<u8> {
        let light_left = |x: u32, _y: u32| -> [u16; 3] { if x < width / 2 { [235, 128, 128] } else { [16, 128, 128] } };
        let small = |x: u32, y: u32| light_left(x * 2, y * 2);
        craft_heif::testdata::build(&craft_heif::testdata::Spec {
            width,
            height,
            bit_depth: 8,
            sample: &light_left,
            // A quarter turn the other way round (anticlockwise): what was on the left is at the bottom.
            props: vec![craft_heif::testdata::Prop::Irot(3)],
            exif: None,
            alpha: None,
            thumbnail: thumbnail.then_some(&small as craft_heif::testdata::Sampler<'_>),
            ignored_aux: Vec::new(),
            stereo: false,
            alpha_tile_repeats: 0,
            thumbnail_tile_repeats: 0,
        })
    }

    #[test]
    fn a_heif_photo_shows_upright() {
        let file = sideways(64, 32, false);
        assert!(is_heif(&file));
        assert!(!is_heif(b"\x89PNG\r\n\x1a\n") && !is_heif(&[0; 12]) && !is_heif(b""));
        let (image, _) = super::super::decode_pixels(&file, 1024, 4096).expect("decoded");
        assert_eq!(image.size, [32, 64], "upright: as tall as it's wide");
        let at = |x: usize, y: usize| image.pixels[y * 32 + x];
        assert!(at(16, 4).r() > 200 && at(16, 60).r() < 40, "light at the top: {:?} {:?}", at(16, 4), at(16, 60));
    }

    /// A card's thumbnail is the preview picture the file carries, when it carries one.
    #[test]
    fn a_thumbnail_is_the_photos_own_preview() {
        let file = sideways(64, 64, true);
        let whole = pixels(&file, 1024).expect("the whole photo");
        assert_eq!((whole.width(), whole.height()), (64, 64));
        let small = pixels(&file, 16).expect("its preview");
        assert_eq!((small.width(), small.height()), (32, 32), "the half-size preview it carries");
    }

    /// What isn't a HEIF photo, or is a broken one, is no picture (never a panic).
    #[test]
    fn a_broken_heif_is_no_picture() {
        let mut file = sideways(64, 32, false);
        assert!(pixels(&file[..file.len() / 2], 1024).is_none());
        for b in file.iter_mut().skip(40).step_by(7) {
            *b = b.wrapping_mul(31).wrapping_add(7);
        }
        let _ = pixels(&file, 1024);
        assert!(super::super::decode_pixels(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic", 1024, 4096).is_none());
    }
}
