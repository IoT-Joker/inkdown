//! Native vector PDF output. Glyph IDs are remapped into small embedded
//! TrueType subsets. Explicit ToUnicode maps keep CJK text searchable.
use crate::paper::{self, Bookmark, Layout, Paint};
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::{
    Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr,
    types::{
        ActionType, AnnotationType, CidFontType, FontFlags, PageMode, SystemInfo, UnicodeCmap,
    },
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use subsetter::{GlyphRemapper, subset};
use ttf_parser::GlyphId;

struct UsedFont {
    resource: String,
    id: Ref,
    mapper: GlyphRemapper,
    chars: BTreeMap<u16, (u16, char)>,
}
impl UsedFont {
    fn encode(&mut self, idx: usize, value: &str) -> Result<Vec<u8>, String> {
        let face = paper::font(idx).ok_or("找不到字体")?;
        let mut bytes = Vec::with_capacity(value.len() * 2);
        for c in value.chars() {
            let gid = face
                .glyph_index(c)
                .ok_or_else(|| format!("缺少字形 {c}"))?
                .0;
            let cid = self.mapper.remap(gid);
            self.chars.entry(cid).or_insert((gid, c));
            bytes.extend_from_slice(&cid.to_be_bytes());
        }
        Ok(bytes)
    }
    fn finish(self, idx: usize, pdf: &mut Pdf, next: &mut Ref) -> Result<(), String> {
        let (cid, desc, file, unicode) = (next.bump(), next.bump(), next.bump(), next.bump());
        let family = [
            "MicrosoftYaHei",
            "MicrosoftYaHei-Bold",
            "Consolas",
            "Consolas-Bold",
            "SegoeUI",
            "SegoeUI-Bold",
            "SegoeUISymbol",
            "SegoeUIEmoji",
            "SimSun",
        ][idx];
        let name = format!("INKDW{}+{family}", (b'A' + idx as u8) as char);
        let name = Name(name.as_bytes());
        let info = SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        };
        let mut map = UnicodeCmap::<u16>::new(
            Name(b"Inkdown-UTF16"),
            SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"UCS"),
                supplement: 0,
            },
        );
        let face = paper::font(idx).ok_or("字体不可用")?;
        let mut widths = vec![0.; self.chars.len() + 1];
        for (cid, (gid, c)) in &self.chars {
            map.pair(*cid, *c);
            widths[*cid as usize] = paper::advance(face, GlyphId(*gid), 1000.);
        }
        pdf.type0_font(self.id)
            .base_font(name)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid)
            .to_unicode(unicode);
        let mut f = pdf.cid_font(cid);
        f.subtype(CidFontType::Type2)
            .base_font(name)
            .system_info(info)
            .font_descriptor(desc)
            .cid_to_gid_map_predefined(Name(b"Identity"));
        f.widths().consecutive(0, widths);
        f.finish();
        let k = 1000. / face.units_per_em() as f32;
        let rect = face.global_bounding_box();
        pdf.font_descriptor(desc)
            .name(name)
            .flags(FontFlags::SYMBOLIC)
            .bbox(Rect::new(
                rect.x_min as f32 * k,
                rect.y_min as f32 * k,
                rect.x_max as f32 * k,
                rect.y_max as f32 * k,
            ))
            .italic_angle(0.)
            .ascent(face.ascender() as f32 * k)
            .descent(face.descender() as f32 * k)
            .cap_height(face.capital_height().unwrap_or(face.ascender()) as f32 * k)
            .stem_v(if face.is_bold() { 125. } else { 78. })
            .font_file2(file);
        let data = subset(&paper::FONT_BYTES[idx], 0, &self.mapper)
            .map_err(|e| format!("字体子集 {family} · {e:?}"))?;
        let packed = compress_to_vec_zlib(&data, 5);
        let mut stream = pdf.stream(file, &packed);
        stream.filter(Filter::FlateDecode);
        stream.pair(Name(b"Length1"), data.len() as i32);
        stream.finish();
        pdf.stream(unicode, &map.finish());
        Ok(())
    }
}
#[derive(Default)]
struct Node {
    children: Vec<usize>,
    parent: usize,
    total: i32,
}
fn outlines(pdf: &mut Pdf, next: &mut Ref, marks: &[&Bookmark], pages: &[Ref], height: f32) -> Ref {
    let ids: Vec<_> = (0..=marks.len()).map(|_| next.bump()).collect();
    let mut nodes = vec![Node::default()];
    let mut stack = vec![0];
    for (i, mark) in marks.iter().enumerate() {
        while let Some(&j) = stack.last()
            && j != 0
            && marks[j - 1].level >= mark.level
        {
            stack.pop();
        }
        let parent = *stack.last().unwrap();
        nodes.push(Node {
            parent,
            ..Default::default()
        });
        nodes[parent].children.push(i + 1);
        for &j in &stack {
            nodes[j].total += 1;
        }
        stack.push(i + 1);
    }
    pdf.outline(ids[0])
        .first(ids[nodes[0].children[0]])
        .last(ids[*nodes[0].children.last().unwrap()])
        .count(marks.len() as i32);
    for parent in &nodes {
        for (n, &i) in parent.children.iter().enumerate() {
            let node = &nodes[i];
            let mark = marks[i - 1];
            let mut item = pdf.outline_item(ids[i]);
            item.title(TextStr(&mark.title)).parent(ids[node.parent]);
            if n > 0 {
                item.prev(ids[parent.children[n - 1]]);
            }
            if let Some(&j) = parent.children.get(n + 1) {
                item.next(ids[j]);
            }
            if !node.children.is_empty() {
                item.first(ids[node.children[0]])
                    .last(ids[*node.children.last().unwrap()])
                    .count(node.total);
            }
            item.dest()
                .page(pages[mark.page])
                .xyz(0., (height - mark.y + 12.).min(height), None);
        }
    }
    ids[0]
}
fn fill(c: &mut Content, rgb: u32) {
    c.set_fill_rgb(
        (rgb >> 16) as f32 / 255.,
        ((rgb >> 8) & 255) as f32 / 255.,
        (rgb & 255) as f32 / 255.,
    );
}
pub fn write(layout: &Layout, title: &str) -> Result<Vec<u8>, String> {
    let mut pdf = Pdf::new();
    let mut next = Ref::new(1);
    let (catalog, tree, info) = (next.bump(), next.bump(), next.bump());
    let pages: Vec<_> = layout.pages.iter().map(|_| next.bump()).collect();
    let (w, h) = layout.paper.dimensions();
    let headings: Vec<_> = layout.marks.iter().filter(|m| m.level > 0).collect();
    let anchors: HashMap<_, _> = layout
        .marks
        .iter()
        .map(|m| (m.anchor.as_str(), m))
        .collect();
    pdf.document_info(info)
        .title(TextStr(title))
        .creator(TextStr("Inkdown Rust"));
    if headings.is_empty() {
        pdf.catalog(catalog).pages(tree);
    } else {
        let root = outlines(&mut pdf, &mut next, &headings, &pages, h);
        pdf.catalog(catalog)
            .pages(tree)
            .outlines(root)
            .page_mode(PageMode::UseOutlines);
    }
    pdf.pages(tree)
        .kids(pages.iter().copied())
        .count(pages.len() as i32);
    let mut fonts: BTreeMap<usize, UsedFont> = BTreeMap::new();
    let mut images: HashMap<usize, (String, Ref)> = HashMap::new();
    for (i, items) in layout.pages.iter().enumerate() {
        let mut c = Content::new();
        let mut annotations = vec![];
        let mut page_images = BTreeMap::new();
        let stream = next.bump();
        for p in items {
            match &p.paint {
                Paint::Fill(color) => {
                    fill(&mut c, *color);
                    c.rect(p.x, h - p.y - p.h, p.w, p.h).fill_nonzero();
                }
                Paint::Label(t) => {
                    let f = fonts.entry(t.font).or_insert_with(|| UsedFont {
                        resource: format!("F{}", t.font),
                        id: next.bump(),
                        mapper: GlyphRemapper::new(),
                        chars: BTreeMap::new(),
                    });
                    let encoded = f.encode(t.font, &t.value)?;
                    fill(&mut c, t.color());
                    c.begin_text()
                        .set_font(Name(f.resource.as_bytes()), t.size)
                        .set_text_matrix([
                            1.,
                            0.,
                            if t.face.italic { 0.18 } else { 0. },
                            1.,
                            p.x,
                            h - p.y,
                        ])
                        .show(Str(&encoded))
                        .end_text();
                    if let Some(url) = t.face.href.as_deref().filter(|s| crate::book::safe_link(s))
                    {
                        let target = url.strip_prefix('#').and_then(|s| anchors.get(s).copied());
                        if url.starts_with('#') && target.is_none() {
                            continue;
                        }
                        let id = next.bump();
                        let mut a = pdf.annotation(id);
                        a.subtype(AnnotationType::Link)
                            .rect(Rect::new(
                                p.x,
                                h - p.y - p.h * 0.3,
                                p.x + p.w,
                                h - p.y + p.h,
                            ))
                            .border(0., 0., 0., None);
                        if let Some(dest) = target {
                            a.action()
                                .action_type(ActionType::GoTo)
                                .destination()
                                .page(pages[dest.page])
                                .xyz(0., (h - dest.y + 12.).min(h), None);
                        } else {
                            a.action()
                                .action_type(ActionType::Uri)
                                .uri(Str(url.as_bytes()));
                        }
                        annotations.push(id);
                    }
                }
                Paint::Image(img) => {
                    let index = Arc::as_ptr(img) as usize;
                    let count = images.len();
                    let (name, id) = images.entry(index).or_insert_with(|| {
                        let id = next.bump();
                        let rgba = img.image.to_rgba8();
                        let mut pixels =
                            Vec::with_capacity(rgba.width() as usize * rgba.height() as usize * 3);
                        for px in rgba.pixels() {
                            for c in &px.0[..3] {
                                pixels.push(255 - ((255 - *c as u16) * px.0[3] as u16 / 255) as u8);
                            }
                        }
                        let data = compress_to_vec_zlib(&pixels, 4);
                        let mut pic = pdf.image_xobject(id, &data);
                        pic.filter(Filter::FlateDecode);
                        pic.width(rgba.width() as i32)
                            .height(rgba.height() as i32)
                            .bits_per_component(8)
                            .color_space()
                            .device_rgb();
                        (format!("Im{count}"), id)
                    });
                    c.save_state()
                        .transform([p.w, 0., 0., p.h, p.x, h - p.y - p.h])
                        .x_object(Name(name.as_bytes()))
                        .restore_state();
                    page_images.insert(name.clone(), *id);
                }
            }
        }
        pdf.stream(stream, &compress_to_vec_zlib(&c.finish(), 4))
            .filter(Filter::FlateDecode);
        let mut page = pdf.page(pages[i]);
        page.media_box(Rect::new(0., 0., w, h))
            .parent(tree)
            .contents(stream);
        if !annotations.is_empty() {
            page.annotations(annotations);
        }
        let mut resources = page.resources();
        let mut used = resources.fonts();
        for f in fonts.values() {
            used.pair(Name(f.resource.as_bytes()), f.id);
        }
        used.finish();
        if !page_images.is_empty() {
            let mut used = resources.x_objects();
            for (name, id) in &page_images {
                used.pair(Name(name.as_bytes()), *id);
            }
        }
    }
    for (idx, used) in fonts {
        used.finish(idx, &mut pdf, &mut next)?;
    }
    Ok(pdf.finish().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::{Book, Paper};
    #[test]
    fn comprehensive_export() {
        let clock = std::time::Instant::now();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/comprehensive-test.md");
        let source = std::fs::read_to_string(&path).unwrap();
        let book = Book::parse(&source, Some(&path), "综合测试", &Default::default());
        assert!(book.issues.is_empty(), "{:?}", book.issues);
        let paper = Paper {
            numbers: true,
            ..Default::default()
        };
        let layout = Layout::build(&book, paper).unwrap();
        assert_eq!(layout.marks.iter().filter(|m| m.level > 0).count(), 54);
        let pdf = write(&layout, &book.title).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let word = crate::word::write(&book, paper).unwrap();
        assert!(word.starts_with(b"PK"));
        let html = crate::book::html(&book, paper).unwrap();
        println!(
            "Pages: {}, PDF {} bytes, HTML {} bytes, elapsed {:?}",
            layout.pages.len(),
            pdf.len(),
            html.len(),
            clock.elapsed()
        );
        if let Ok(root) = std::env::var("INKDOWN_QA_EXPORT") {
            let root = std::path::Path::new(&root);
            std::fs::create_dir_all(root).unwrap();
            let preview = std::time::Instant::now();
            for i in 0..layout.pages.len() {
                let pixmap = crate::raster::page(&layout, i, 420, 534).unwrap();
                if matches!(i, 0 | 6 | 8) {
                    image::save_buffer(
                        root.join(format!("preview-{}.png", i + 1)),
                        pixmap.data(),
                        pixmap.width(),
                        pixmap.height(),
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
            }
            println!(
                "Raster {} pages in {:?}",
                layout.pages.len(),
                preview.elapsed()
            );
            std::fs::write(root.join("comprehensive.pdf"), pdf).unwrap();
            std::fs::write(root.join("comprehensive.html"), html).unwrap();
            std::fs::write(root.join("comprehensive.docx"), word).unwrap();
        }
    }
}
