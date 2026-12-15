//! Offline diagram and equation rendering. One FIFO worker keeps font and
//! layout work off the window thread. Only the completed bitmap is cached.
use image::{DynamicImage, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, OnceLock, mpsc},
};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Key {
    kind: String,
    value: Arc<str>,
    dark: bool,
    image: Option<Picture>,
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum Picture {
    File(PathBuf, u64, std::time::SystemTime),
    Embedded(bool),
    Remote,
}
impl Key {
    pub fn new(kind: &str, source: &str, dark: bool) -> Self {
        Self {
            kind: kind.to_ascii_lowercase(),
            value: source.trim().into(),
            dark,
            image: None,
        }
    }
}
pub fn is_diagram(kind: &str) -> bool {
    matches!(
        kind,
        "flowchart"
            | "sequence"
            | "mermaid"
            | "plantuml"
            | "puml"
            | "vega"
            | "vega-lite"
            | "vegalite"
            | "math"
            | "latex"
    )
}
pub struct Art {
    pub image: DynamicImage,
    pub w: f64,
    pub h: f64,
}
pub type Rendered = Result<Arc<Art>, String>;
#[derive(Default)]
struct Cache {
    images: VecDeque<(Key, Rendered)>,
    remote: VecDeque<(Key, Rendered)>,
    bytes: usize,
    pending: HashSet<Key>,
}
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
static ONLINE: OnceLock<mpsc::Sender<Key>> = OnceLock::new();
static WORK: OnceLock<mpsc::Sender<Key>> = OnceLock::new();
static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    usvg::FontdbResolver::new(|| {
        let mut db = usvg::fontdb::Database::new();
        let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
            .join("Fonts");
        for file in [
            "segoeui.ttf",
            "segoeuib.ttf",
            "arial.ttf",
            "consola.ttf",
            "msyh.ttc",
            "msyhbd.ttc",
        ] {
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                db.load_font_data(bytes);
            }
        }
        db.set_sans_serif_family("Microsoft YaHei");
        db.set_serif_family("Microsoft YaHei");
        db.set_monospace_family("Consolas");
        db
    })
});
fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}
fn cost(k: &Key, v: &Rendered) -> usize {
    k.value.len() + v.as_ref().map_or(0, |art| art.image.as_bytes().len())
}
fn generate(k: &Key) -> Rendered {
    let rendered = std::panic::catch_unwind(|| make(k))
        .unwrap_or_else(|_| Err("渲染器无法处理这种语法".into()))
        .map(Arc::new);
    let mut c = cache();
    c.pending.remove(k);
    if k.image == Some(Picture::Remote) {
        c.remote.push_back((k.clone(), rendered.clone()));
        if c.remote.len() > 16 {
            c.remote.pop_front();
        }
        return rendered;
    }
    if !c.images.iter().any(|(key, _)| key == k) {
        c.bytes += cost(k, &rendered);
        c.images.push_back((k.clone(), rendered.clone()));
        while c.images.len() > 256 || c.bytes > 72 * 1024 * 1024 {
            if let Some((key, value)) = c.images.pop_front() {
                c.bytes = c.bytes.saturating_sub(cost(&key, &value));
            } else {
                break;
            }
        }
    }
    rendered
}
pub fn ready(waiting: &[Key]) -> bool {
    if waiting.is_empty() {
        return false;
    }
    let c = cache();
    // A remote completion must not force pending local diagrams onto
    // the window thread. Refresh those as a batch, then show online arrivals.
    let mut ready = false;
    for k in waiting {
        if !c.pending.contains(k) {
            ready = true;
        } else if k.image != Some(Picture::Remote) {
            return false;
        }
    }
    ready
}
pub fn get(key: Key, defer: bool, waiting: &mut Vec<Key>) -> Option<Rendered> {
    if key.image.is_none() && key.value.len() > 80 * 1024 {
        return Some(Err("图表源码过长".into()));
    }
    let mut c = cache();
    let remote = key.image == Some(Picture::Remote);
    let images = if remote { &c.remote } else { &c.images };
    if let Some((_, v)) = images.iter().find(|(k, _)| *k == key) {
        return Some(v.clone());
    }
    if !defer && !remote {
        drop(c);
        return Some(generate(&key));
    }
    if !c.pending.contains(&key) {
        if c.pending.len() >= 128 {
            return Some(Err("图表数量超过本次渲染上限".into()));
        }
        if remote
            && c.pending
                .iter()
                .filter(|k| k.image == Some(Picture::Remote))
                .count()
                >= 16
        {
            return Some(Err("在线图片请求过多".into()));
        }
        let worker = if remote { &ONLINE } else { &WORK };
        let tx = worker.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            let _ = std::thread::Builder::new()
                .name(if remote {
                    "inkdown-image".into()
                } else {
                    "inkdown-render".into()
                })
                .stack_size(8 * 1024 * 1024)
                .spawn(move || {
                    for k in rx {
                        let _ = generate(&k);
                    }
                });
            tx
        });
        if tx.send(key.clone()).is_err() {
            return Some(Err("渲染线程不可用".into()));
        }
        c.pending.insert(key.clone());
    }
    waiting.push(key);
    None
}
/// File identity includes the write time, so replacing a local figure
/// does not reuse pixels from an earlier revision in print or preview.
#[cfg(test)]
fn photo(base: Option<&Path>, src: &str, defer: bool, waiting: &mut Vec<Key>) -> Option<Rendered> {
    photo_with_policy(base, src, false, defer, waiting)
}
pub fn photo_with_policy(
    base: Option<&Path>,
    src: &str,
    online: bool,
    defer: bool,
    waiting: &mut Vec<Key>,
) -> Option<Rendered> {
    let issue = || Some(Err("图片无法读取".to_owned()));
    let key = if src.starts_with("https://") {
        if !online {
            return Some(Err("在线图片已关闭".into()));
        }
        if crate::network::image_source(src).is_none() {
            return Some(Err("图片来源不受支持".into()));
        }
        Key {
            kind: "image".into(),
            value: src.into(),
            dark: false,
            image: Some(Picture::Remote),
        }
    } else if let Some(uri) = src.strip_prefix("data:image/") {
        let Some((mime, data)) = uri.split_once(";base64,") else {
            return issue();
        };
        if data.len() > 16 * 1024 * 1024
            || !matches!(
                mime,
                "png" | "gif" | "jpeg" | "jpg" | "bmp" | "webp" | "svg+xml"
            )
        {
            return issue();
        }
        Key {
            kind: "image".into(),
            value: data.into(),
            dark: false,
            image: Some(Picture::Embedded(mime == "svg+xml")),
        }
    } else {
        let Some(path) = crate::markdown::image_path(base, src) else {
            return issue();
        };
        let Ok(meta) = path.metadata() else {
            return issue();
        };
        let Ok(changed) = meta.modified() else {
            return issue();
        };
        if !meta.is_file() || meta.len() > 12 * 1024 * 1024 {
            return issue();
        }
        Key {
            kind: "image".into(),
            value: "".into(),
            dark: false,
            image: Some(Picture::File(path, meta.len(), changed)),
        }
    };
    get(key, defer, waiting)
}

mod equation;
mod vega;

fn mermaid_svg(k: &Key) -> Result<String, String> {
    let s = k.value.trim_start_matches('\u{feff}').trim_start();
    let converted;
    let s = match k.kind.as_str() {
        "flowchart" => {
            converted = crate::legacy_diagrams::flowchart(s)?;
            converted.as_str()
        }
        "sequence" => {
            converted = crate::legacy_diagrams::sequence(s)?;
            converted.as_str()
        }
        _ => s,
    };
    if s.matches("--").count() > 450 || s.lines().count() > 600 {
        return Err("图表节点过多".into());
    }
    let mut options = mermaid_rs_renderer::RenderOptions::default();
    if k.dark {
        options.theme = mermaid_rs_renderer::Theme::dark();
    }
    options.theme.font_family = "Microsoft YaHei, Segoe UI, sans-serif".into();
    let parsed = mermaid_rs_renderer::parse_mermaid_strict(s).map_err(|e| e.to_string())?;
    if parsed.graph.nodes.len() > 450 || parsed.graph.edges.len() > 600 {
        return Err("图表节点或连线过多".into());
    }
    let mut layout =
        mermaid_rs_renderer::compute_layout(&parsed.graph, &options.theme, &options.layout);
    if layout.kind == mermaid_rs_renderer::ir::DiagramKind::State && layout.subgraphs.is_empty() {
        space_state_labels(&mut layout);
    }
    Ok(mermaid_rs_renderer::render_svg(
        &layout,
        &options.theme,
        &options.layout,
    ))
}
fn make(k: &Key) -> Result<Art, String> {
    let s = k.value.as_ref();
    if let Some(image) = &k.image {
        let asset = match image {
            Picture::File(path, ..) => load_file(path),
            Picture::Remote => {
                let bytes = crate::network::image(s).ok_or("在线图片下载失败")?;
                return decode_online(&bytes);
            }
            Picture::Embedded(svg) => {
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(s)
                    .map_err(|_| "图片数据无效")?;
                if *svg {
                    if bytes.len() > 2 * 1024 * 1024 {
                        return Err("SVG 过大".into());
                    }
                    return raster(std::str::from_utf8(&bytes).map_err(|_| "SVG 编码无效")?);
                }
                let reader = image::ImageReader::new(std::io::Cursor::new(bytes));
                reader.with_guessed_format().ok().and_then(decode_picture)
            }
        };
        return asset.ok_or_else(|| "图片过大或格式不受支持".into());
    }
    if s.is_empty() {
        return Err("内容为空".into());
    }
    if s.lines().take(601).count() > 600 {
        return Err("图表超过 600 行".into());
    }
    let svg = match k.kind.as_str() {
        "mermaid" | "sequence" | "flowchart" => mermaid_svg(k)?,
        "plantuml" | "puml" => {
            let s = s.trim_start_matches('\u{feff}').trim_start();
            if s.lines().any(|line| line.trim_start().starts_with('!')) {
                return Err("不执行外部引用或预处理指令".into());
            }
            pumlsvg::render_svg(s).map_err(|e| e.to_string())?
        }
        "math" | "latex" | "inline" => equation::svg(s, k.kind == "inline", k.dark)?,
        "vega" | "vega-lite" | "vegalite" => vega::svg(s, k.dark)?,
        _ => return Err("不支持的图形类型".into()),
    };
    let mut result = raster(&svg)?;
    if matches!(k.kind.as_str(), "plantuml" | "puml") {
        let mut px = result.image.into_rgba8();
        for p in px.pixels_mut() {
            if p[3] < 255 {
                for channel in 0..3 {
                    p[channel] = 255 - ((255 - p[channel] as u16) * p[3] as u16 / 255) as u8;
                }
                p[3] = 255;
            }
        }
        result.image = DynamicImage::ImageRgba8(px);
    }
    Ok(result)
}
fn decode_online(bytes: &[u8]) -> Result<Art, String> {
    if bytes.len() <= 2 * 1024 * 1024
        && let Ok(text) = std::str::from_utf8(bytes)
        && text.contains("<svg")
    {
        return raster(text);
    }
    let mut a = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(decode_picture)
        .ok_or("在线图片格式无效")?;
    if a.image.width() > 1024 || a.image.height() > 1024 {
        a.image = a.image.thumbnail(1024, 1024);
    }
    Ok(a)
}
pub fn raster(svg: &str) -> Result<Art, String> {
    if svg.len() > 4 * 1024 * 1024 {
        return Err("SVG 过大".into());
    }
    let options = usvg::Options {
        font_family: "Microsoft YaHei".into(),
        ..Default::default()
    };
    let resources = usvg::Resolvers {
        font: &*FONTS,
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree =
        usvg::Tree::from_data(svg.as_bytes(), &options, &resources).map_err(|e| e.to_string())?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    if !(1.0..=30000.).contains(&w) || !(1.0..=30000.).contains(&h) {
        return Err("SVG 尺寸无效".into());
    }
    let scale = 2.0_f32.min(1400. / w).min(1280. / h);
    let (pw, ph) = ((w * scale).ceil() as u32, (h * scale).ceil() as u32);
    let mut bitmap = tiny_skia::Pixmap::new(pw, ph).ok_or("无法创建图形")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut bitmap.as_mut(),
    );
    if !bitmap.pixels().iter().any(|p| p.alpha() > 0) {
        return Err("图形内容为空".into());
    }
    let mut raw = bitmap.take();
    for px in raw.as_chunks_mut::<4>().0 {
        if px[3] > 0 && px[3] < 255 {
            for i in 0..3 {
                px[i] = (px[i] as u16 * 255 / px[3] as u16).min(255) as u8;
            }
        }
    }
    Ok(Art {
        w: w as f64,
        h: h as f64,
        image: DynamicImage::ImageRgba8(RgbaImage::from_raw(pw, ph, raw).ok_or("无法读取像素")?),
    })
}
pub fn load_file(path: &Path) -> Option<Art> {
    let m = path.metadata().ok()?;
    if !m.is_file() || m.len() > 12 * 1024 * 1024 {
        return None;
    }
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("svg"))
    {
        if m.len() > 2 * 1024 * 1024 {
            return None;
        }
        return std::panic::catch_unwind(|| raster(&std::fs::read_to_string(path).ok()?).ok())
            .ok()
            .flatten();
    }
    decode_picture(
        image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?,
    )
}
fn decode_picture<R: std::io::BufRead + std::io::Seek>(
    mut reader: image::ImageReader<R>,
) -> Option<Art> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let img = if w > 1400 || h > 1280 {
        img.thumbnail(1400, 1280)
    } else {
        img
    };
    Some(Art {
        image: img,
        w: w as f64,
        h: h as f64,
    })
}

pub fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

// State layouts can put two long transition labels at the same midpoint.
// Expand the geometry, keeping font sizes and terminal nodes unchanged.
fn space_state_labels(layout: &mut mermaid_rs_renderer::Layout) {
    let mut scale = 1.0f32;
    let mut labels = vec![];
    for edge in &layout.edges {
        if let (Some((x, y)), Some(label)) = (edge.label_anchor, &edge.label) {
            let w = label.width + 22.;
            for &(x1, y1, w1) in &labels {
                let dx: f32 = x - x1;
                let dy: f32 = y - y1;
                if dy.abs() < 28. && dx.abs() > 2. {
                    scale = scale.max(0.5 * (w + w1) / dx.abs());
                }
            }
            labels.push((x, y, w));
        }
    }
    if labels.len() < 2 {
        return;
    }
    let (sx, sy) = (scale.clamp(1.55, 2.7), 1.32);
    for node in layout.nodes.values_mut() {
        node.x *= sx;
        node.y *= sy;
        node.width *= sx;
        node.height *= sy;
    }
    for edge in &mut layout.edges {
        for (x, y) in edge
            .points
            .iter_mut()
            .chain(&mut edge.label_anchor)
            .chain(&mut edge.start_label_anchor)
            .chain(&mut edge.end_label_anchor)
        {
            *x *= sx;
            *y *= sy;
        }
    }
    layout.width *= sx;
    layout.height *= sy;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_fences_render_original_examples_and_chinese() {
        for (kind, src) in [
            ("flowchart", "st=>start: Start\ne=>end: End\nst->e"),
            ("sequence", "Alice->Bob: Hello Bob\nBob-->Alice: Hi Alice"),
            (
                "flowchart",
                "a=>start: 打开\nb=>condition: 已修改？\nc=>operation: 保存\nd=>end: 完成\na->b\nb(yes)->c->d\nb(no)->d",
            ),
            (
                "sequence",
                "Title: 编辑\n用户->编辑器: 输入\nNote over 编辑器: 等待\n编辑器-->用户: 保存完成",
            ),
        ] {
            assert!(is_diagram(kind));
            for dark in [false, true] {
                let image = make(&Key::new(kind, src, dark)).unwrap();
                assert!(image.image.width() > 40 && image.image.height() > 40);
                assert!(mermaid_svg(&Key::new(kind, src, dark)).unwrap().contains(
                    if src.contains("Alice") {
                        "Alice"
                    } else if src.contains("用户") {
                        "用户"
                    } else if src.contains("打开") {
                        "打开"
                    } else {
                        "Start"
                    }
                ));
            }
        }
    }
    #[test]
    fn comprehensive_inline_and_dark_diagrams() {
        let sample = include_str!("../../examples/comprehensive-test.md");
        for formula in [r"E = mc^2", r"\omega_m = \frac{2\pi n}{60}", "n = 1500"] {
            assert!(sample.contains(&format!("${formula}$")));
            let art = make(&Key::new("inline", formula, true)).unwrap();
            assert!(art.w > 0. && art.h > 0.);
        }
        let mut count = 0;
        for block in sample.split("\u{60}\u{60}\u{60}") {
            let Some((kind, body)) = block.split_once('\n') else {
                continue;
            };
            let kind = kind.trim_end();
            if is_diagram(kind) {
                let art = make(&Key::new(kind, body, true)).unwrap();
                assert!(art.w.is_finite() && art.h.is_finite());
                count += 1;
            }
        }
        assert_eq!(count, 5);
    }
    #[test]
    fn offline_graphics() {
        let sample = include_str!("../../examples/comprehensive-test.md");
        let mut count = 0;
        let mut errors = vec![];
        let started = std::time::Instant::now();
        for (i, block) in sample.split("\u{60}\u{60}\u{60}").enumerate() {
            let Some((kind, value)) = block.split_once('\n') else {
                continue;
            };
            let kind = kind.trim_end();
            if !is_diagram(kind) {
                continue;
            }
            match generate(&Key::new(kind, value, false)) {
                Ok(img) => {
                    assert!(img.image.width() > 80 && img.image.height() > 50);
                    count += 1;
                    #[cfg(test)]
                    if let Ok(root) = std::env::var("INKDOWN_QA_PICTURES") {
                        img.image
                            .save(Path::new(&root).join(format!("graph-{i}-{kind}.png")))
                            .unwrap();
                    }
                }
                Err(e) => errors.push(format!("{kind}: {e}")),
            }
        }
        for (i, v) in sample.split("$$").enumerate().filter(|(i, _)| i % 2 != 0) {
            match generate(&Key::new("math", v, false)) {
                Ok(img) => {
                    count += 1;
                    if let Ok(root) = std::env::var("INKDOWN_QA_PICTURES") {
                        img.image
                            .save(Path::new(&root).join(format!("formula-{i}.png")))
                            .unwrap();
                    }
                }
                Err(e) => errors.push(format!("math {i}: {e}")),
            }
        }
        println!(
            "Generated {count} diagrams and equations in {:?}",
            started.elapsed()
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(count, 10);
        assert!(make(&Key::new("vega", "{}", false)).is_err());
        assert!(make(&Key::new("plantuml", "!include external", false)).is_err());
    }
}

#[cfg(test)]
mod photo_tests {
    use super::*;
    use base64::Engine;
    #[test]
    #[ignore = "optional live HTTPS image test"]
    fn github_online_picture() {
        let src = "https://raw.githubusercontent.com/IoT-Joker/inkdown/main/build/icon.png";
        let mut waiting = vec![];
        assert!(photo_with_policy(None, src, true, true, &mut waiting).is_none());
        let start = std::time::Instant::now();
        while !ready(&waiting) && start.elapsed().as_secs() < 25 {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        let result = photo_with_policy(None, src, true, true, &mut vec![])
            .unwrap()
            .unwrap();
        assert!(result.w > 0.0 && result.h > 0.0);
        let prefs = crate::preferences::Prefs {
            online_images: true,
            ..Default::default()
        };
        let md = format!("![app]({src})");
        let page = crate::markdown::render_with(&md, None, 6000, &prefs, true);
        assert!(page.rtf.contains("\\pict\\dibitmap0") && page.waiting.is_empty());
        let book = crate::book::Book::parse(&md, None, "image", &prefs);
        assert!(book.issues.is_empty());
    }
    #[test]
    fn deferred_photo_and_data_uris() {
        let mut blocked = vec![];
        assert!(
            photo_with_policy(
                None,
                "https://raw.githubusercontent.com/test/logo.png",
                false,
                true,
                &mut blocked
            )
            .unwrap()
            .is_err()
        );
        assert!(
            photo_with_policy(None, "https://127.0.0.1/img.png", true, true, &mut blocked)
                .unwrap()
                .is_err()
        );
        assert!(blocked.is_empty());
        assert!(decode_online(b"Not a valid image").is_err());
        let file = std::env::temp_dir().join(format!("inkdown-photo-{}.png", std::process::id()));
        let mut bytes = std::io::Cursor::new(Vec::new());
        DynamicImage::new_rgb8(37, 29)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        assert_eq!(decode_online(&bytes).unwrap().w, 37.0);
        let mut output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&file)
            .unwrap();
        std::io::Write::write_all(&mut output, &bytes).unwrap();
        drop(output);
        let src = file.to_str().unwrap();
        let mut waiting = vec![];
        assert!(photo(None, src, true, &mut waiting).is_none());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready(&waiting) && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(ready(&waiting));
        let a = photo(None, src, true, &mut vec![]).unwrap().unwrap();
        let b = photo(None, src, false, &mut vec![]).unwrap().unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        let mut first = String::new();
        let mut second = String::new();
        crate::dib::append(&mut first, &a, 0xffffff, (37, 29));
        crate::dib::append(&mut second, &b, 0xffffff, (37, 29));
        assert_eq!(first, second);
        assert_eq!(first.len(), (40 + 112 * 29) * 2);
        let uri = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bytes)
        );
        assert_eq!(
            photo(None, &uri, false, &mut vec![]).unwrap().unwrap().w,
            37.
        );
        let page = crate::markdown::render(
            &format!("![embedded]({uri})\n\n# 图片后"),
            None,
            false,
            5000,
        );
        assert!(page.rtf.contains("\\pict\\dibitmap0") && page.issues.is_empty());
        assert!(
            photo(
                None,
                "https://example.invalid/missing.png",
                true,
                &mut vec![]
            )
            .unwrap()
            .is_err()
        );
        std::fs::write(&file, b"unreadable").unwrap();
        assert!(photo(None, src, false, &mut vec![]).unwrap().is_err());
        std::fs::remove_file(file).unwrap();
    }
}
