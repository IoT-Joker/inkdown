//! Cache screen-ready DIBs by size and theme without retaining the source.
//! GDI's default monochrome stretch mode combines pixels with a bitwise
//! AND when shrinking bitmaps. That can turn pale text on dark cards black.
use crate::art::Art;
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{Arc, Weak},
};
struct Entry {
    owner: Weak<Art>,
    bg: u32,
    size: (u32, u32),
    hex: String,
}
thread_local! {
    static CACHE:RefCell<VecDeque<Entry>>=const{RefCell::new(VecDeque::new())};
}
pub fn append(out: &mut String, asset: &Arc<Art>, background: u32, (w, h): (u32, u32)) {
    CACHE.with_borrow_mut(|cache| {
        let weak = Arc::downgrade(asset);
        if let Some(entry) = cache
            .iter()
            .find(|p| p.bg == background && p.size == (w, h) && p.owner.ptr_eq(&weak))
        {
            out.push_str(&entry.hex);
            return;
        }
        let img = &asset.image;
        let stride = (w * 3 + 3) & !3;
        let size = (stride * h) as usize;
        let mut dib = Vec::with_capacity(size + 40);
        for v in [40, w, h, 0x00180001, 0, size as u32, 0, 0, 0, 0] {
            dib.extend_from_slice(&v.to_le_bytes());
        }
        let mut rgba = img.to_rgba8();
        let bg = [
            background as u8,
            (background >> 8) as u8,
            (background >> 16) as u8,
        ];
        for px in rgba.pixels_mut() {
            let a = px[3] as u32;
            if a != 255 {
                for i in 0..3 {
                    px[i] = ((px[i] as u32 * a + bg[2 - i] as u32 * (255 - a) + 127) / 255) as u8;
                }
                px[3] = 255;
            }
        }
        let pixels = if rgba.dimensions() == (w, h) {
            rgba
        } else {
            image::imageops::thumbnail(&rgba, w, h)
        };
        for row in pixels.rows().rev() {
            for pixel in row {
                let [r, g, b, _] = pixel.0;
                dib.extend_from_slice(&[b, g, r]);
            }
            dib.resize(dib.len() + (stride - w * 3) as usize, 0);
        }
        const HEX: &[u8] = b"0123456789abcdef";
        let mut hex = String::with_capacity(dib.len() * 2);
        for b in dib {
            hex.push(HEX[(b >> 4) as usize] as char);
            hex.push(HEX[(b & 15) as usize] as char);
        }
        out.push_str(&hex);
        cache.retain(|p| p.owner.strong_count() > 0);
        let mut total = cache.iter().map(|e| e.hex.len()).sum::<usize>() + hex.len();
        while total > 24 * 1024 * 1024 || cache.len() >= 128 {
            let Some(entry) = cache.pop_front() else {
                return;
            };
            total -= entry.hex.len();
        }
        cache.push_back(Entry {
            owner: weak,
            bg: background,
            size: (w, h),
            hex,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_preserves_pale_lines_and_cache_separates_scale_and_background() {
        let asset = Arc::new(Art {
            image: image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(4, 2, |x, _| {
                if x % 2 == 0 {
                    image::Rgba([255, 255, 255, 255])
                } else {
                    image::Rgba([0, 0, 0, 0])
                }
            })),
            w: 2.,
            h: 1.,
        });
        let encode = |bg, size| {
            let mut out = String::new();
            append(&mut out, &asset, bg, size);
            out
        };
        let small = encode(0x12191e, (2, 1));
        let large = encode(0x12191e, (4, 2));
        assert_eq!(small.len(), (40 + 8) * 2);
        assert_eq!(large.len(), (40 + 12 * 2) * 2);
        let blue = u8::from_str_radix(&small[80..82], 16).unwrap();
        assert!(
            (140..=144).contains(&blue),
            "a fine white line should be visible on dark backgrounds: {blue}"
        );
        assert_eq!(&encode(0xffffff, (2, 1))[80..86], "ffffff");
        assert_eq!(small, encode(0x12191e, (2, 1)));
        assert_eq!(asset.image.width(), 4);
    }
}
