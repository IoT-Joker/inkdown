//! Hand-drawn 24-unit strokes. Rasterize once per glyph, size and color.
//! No system symbol font or document font loading on the paint path.
use super::*;
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Glyph {
    Logo,
    Document,
    Folder,
    Open,
    Save,
    Add,
    Close,
    Search,
    Outline,
    Panel,
    Settings,
    Book,
    Pen,
    Split,
    Source,
    Spread,
    Sun,
    Moon,
    Down,
    Up,
    Right,
    Left,
    Check,
    Collapse,
    Expand,
    Refresh,
    Minus,
    Copy,
    Compare,
    Replace,
}
impl Glyph {
    fn svg(self, px: i32, color: u32) -> std::borrow::Cow<'static, str> {
        use Glyph::*;
        let path = match self {
            Logo => return include_str!("../../../build/icon.svg").into(),
            Document => {
                "M13.5 2.5H6A2 2 0 004 4.5v15a2 2 0 002 2h12a2 2 0 002-2v-11z M13.5 2.5V9H20 M8 13h8 M8 17h5"
            }
            Folder => "M2 6q0-2 2-2h5l3 3h8q2 0 2 2v9q0 2-2 2H4q-2 0-2-2z",
            Open => "M2 18V6q0-2 2-2h5l3 3h7q2 0 2 2M2 19l3-8h18l-3 8q-.4 1-2 1H4q-2 0-2-1",
            Save => "M3 5q0-2 2-2h11l5 5v11q0 2-2 2H5q-2 0-2-2zM8 3v6h7V3M7 21v-7h10v7",
            Add => "M12 4v16M4 12h16",
            Close => "M5 5l14 14M5 19L19 5",
            Search => "M18 10.5a7.5 7.5 0 11-15 0a7.5 7.5 0 1115 0M16 16l5 5",
            Outline => "M3 5h2m4 0h12M3 12h2m4 0h12M3 19h2m4 0h12",
            Panel => "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2M9 4v16M5 8h1M5 12h1",
            Settings => {
                "M3 7h9m6 0h3M3 17h3m6 0h9 M18 7a3 3 0 11-6 0a3 3 0 116 0M12 17a3 3 0 11-6 0a3 3 0 116 0"
            }
            Book => "M12 6Q8 3 2 4.5v15Q8 18 12 21q4-3 10-1.5v-15Q16 3 12 6v15",
            Pen => "M4 15L16 3q1.5-1.5 3 0l2 2q1.5 1.5 0 3L9 20l-6 1zM14 5l5 5",
            Split => {
                "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2M12 4v16M5 9h4M5 12h2M15 9h4M15 12h4M15 15h3"
            }
            Source => "M7 6l-5 6 5 6M17 6l5 6-5 6M14 3l-4 18",
            Spread => "M2 4h8v16H2zM14 4h8v16h-8z",
            Sun => {
                "M17 12a5 5 0 11-10 0a5 5 0 1110 0M12 1v2M12 21v2M1 12h2M21 12h2M4 4l1.5 1.5M18.5 18.5L20 20M4 20l1.5-1.5M18.5 5.5L20 4"
            }
            Moon => "M21.5 14A9.8 9.8 0 0110 2.5A9.6 9.6 0 1021.5 14z",
            Down => "M5 9l7 7 7-7",
            Up => "M5 15l7-7 7 7",
            Right => "M9 5l7 7-7 7",
            Left => "M15 5l-7 7 7 7",
            Check => "M4 12l5 5L20 6",
            Collapse => "M6 3l6 6 6-6M6 21l6-6 6 6",
            Expand => "M6 9l6-6 6 6M6 15l6 6 6-6",
            Refresh => "M21 9a9 9 0 10-.8 8M21 3v6h-6",
            Minus => "M4 12h16",
            Copy => "M9 9h12v12H9zM5 16H3V3h13v2",
            Compare => "M3 7h18l-4-4M21 17H3l4 4",
            Replace => "M2 7h14l-4-4M22 17H8l4 4M2 7v7M22 17v-7",
        };
        let width = if px < 16 { 2.2 } else { 1.85 };
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path fill="none" stroke="#{color:06x}" stroke-linecap="round" stroke-linejoin="round" stroke-width="{width}" d="{path}"/></svg>"##
        ).into()
    }
}

struct Sprite {
    dc: HDC,
    old: HGDIOBJ,
    bitmap: HBITMAP,
}
impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
impl Sprite {
    fn new(icon: Glyph, px: i32, color: u32) -> Option<Self> {
        let svg = icon.svg(px, color);
        let tree =
            usvg::Tree::from_data(svg.as_bytes(), &Default::default(), &Default::default()).ok()?;
        let side = px as u32;
        // The diagonal nib and its small cutout need subpixel coverage at
        // toolbar size. Render the original vector at 4x, then area-average
        // premultiplied pixels once per DPI. Never stretch an HICON.
        let factor = if icon == Glyph::Logo { 4 } else { 1 };
        let size = side * factor;
        let mut surface = tiny_skia::Pixmap::new(size, size)?;
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut surface.as_mut(),
        );
        let mut pixels = if factor > 1 {
            let large = image::RgbaImage::from_raw(size, size, surface.take())?;
            image::imageops::thumbnail(&large, side, side).into_raw()
        } else {
            surface.take()
        };
        // tiny-skia RGBA and GDI BGRA both use premultiplied alpha.
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut data = null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &print::info(side, side),
                DIB_RGB_COLORS,
                &mut data,
                null_mut(),
                0,
            );
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), data.cast(), pixels.len());
            let old = SelectObject(dc, bitmap);
            Some(Self { dc, old, bitmap })
        }
    }
}
thread_local! {
    static SPRITES: RefCell<HashMap<(Glyph,i32,u32),Sprite>>=RefCell::new(HashMap::new());
}
impl Canvas {
    pub(super) fn icon(&self, r: RECT, glyph: Glyph, size: i32, color: u32) {
        if unsafe { RectVisible(self.dc, &r) } == 0 {
            return;
        }
        let px = self.s(size);
        let x = (r.left + r.right - px) / 2;
        let y = (r.top + r.bottom - px) / 2;
        SPRITES.with_borrow_mut(|sprites| {
            let key = (glyph, px, color);
            if sprites.len() >= 128 && !sprites.contains_key(&key) {
                sprites.clear();
            }
            let sprite = match sprites.entry(key) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    let Some(img) = Sprite::new(glyph, px, color) else {
                        return;
                    };
                    v.insert(img)
                }
                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            };
            unsafe {
                GdiAlphaBlend(
                    self.dc,
                    x,
                    y,
                    px,
                    px,
                    sprite.dc,
                    0,
                    0,
                    px,
                    px,
                    BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as _,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as _,
                    },
                );
            }
        });
    }
}
