//! Paint a single page without opening a hidden browser or temporary PDF.
use crate::paper::{self, Layout, Paint};
use resvg::tiny_skia::{self as sk, PathBuilder, Pixmap, Transform};
use ttf_parser::OutlineBuilder;
struct Path(PathBuilder);
impl OutlineBuilder for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x: f32, y: f32, a: f32, b: f32) {
        self.0.quad_to(x, y, a, b);
    }
    fn curve_to(&mut self, x: f32, y: f32, a: f32, b: f32, u: f32, v: f32) {
        self.0.cubic_to(x, y, a, b, u, v);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
fn ink(color: u32) -> sk::Paint<'static> {
    let mut p = sk::Paint::default();
    p.set_color_rgba8((color >> 16) as u8, (color >> 8) as u8, color as u8, 255);
    p
}
pub fn page(layout: &Layout, i: usize, w: u32, h: u32) -> Result<Pixmap, String> {
    let page = layout.pages.get(i).ok_or("页码无效")?;
    let (pw, ph) = layout.paper.dimensions();
    let scale = (w as f32 / pw).min(h as f32 / ph);
    let mut bitmap = Pixmap::new(
        (pw * scale).round().max(1.) as u32,
        (ph * scale).round().max(1.) as u32,
    )
    .ok_or("无法绘制页面")?;
    bitmap.fill(sk::Color::WHITE);
    for item in page {
        match &item.paint {
            Paint::Fill(rgb) => {
                if let Some(r) = sk::Rect::from_xywh(item.x, item.y, item.w, item.h) {
                    bitmap.fill_rect(r, &ink(*rgb), Transform::from_scale(scale, scale), None);
                }
            }
            Paint::Label(t) => {
                let Some(font) = paper::font(t.font) else {
                    continue;
                };
                let s = t.size * scale / font.units_per_em() as f32;
                let mut x = item.x * scale;
                let y = item.y * scale;
                let fill = ink(t.color());
                for c in t.value.chars() {
                    let Some(g) = font.glyph_index(c) else {
                        continue;
                    };
                    let mut path = Path(PathBuilder::new());
                    font.outline_glyph(g, &mut path);
                    if let Some(path) = path.0.finish() {
                        let skew = if t.face.italic { 0.18 * s } else { 0. };
                        let trans = Transform::from_row(s, 0., skew, -s, x, y);
                        bitmap.fill_path(&path, &fill, sk::FillRule::Winding, trans, None);
                    }
                    x += paper::advance(font, g, t.size) * scale;
                }
            }
            Paint::Image(img) => {
                let w = (item.w * scale).round().max(1.) as u32;
                let h = (item.h * scale).round().max(1.) as u32;
                let raw = img
                    .image
                    .resize_exact(w, h, image::imageops::FilterType::Triangle)
                    .into_rgba8();
                let (ox, oy) = (
                    (item.x * scale).round().max(0.) as u32,
                    (item.y * scale).round().max(0.) as u32,
                );
                let stride = bitmap.width();
                for y in 0..h.min(bitmap.height().saturating_sub(oy)) {
                    for x in 0..w.min(stride.saturating_sub(ox)) {
                        let pixel = raw.get_pixel(x, y).0;
                        let start = (((oy + y) * stride + ox + x) * 4) as usize;
                        let dest = &mut bitmap.data_mut()[start..start + 4];
                        for i in 0..3 {
                            dest[i] = ((pixel[i] as u32 * pixel[3] as u32
                                + dest[i] as u32 * (255 - pixel[3] as u32)
                                + 127)
                                / 255) as u8;
                        }
                    }
                }
            }
        }
    }
    Ok(bitmap)
}
pub fn bgra(bitmap: &mut Pixmap) {
    for px in bitmap.data_mut().as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 0;
    }
}
