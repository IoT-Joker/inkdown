//! Clipboard, drag-and-drop and the insert menu share one asset writer.
//! Clipboard handles are borrowed, including CF_HDROP. Close the clipboard
//! before decoding an image, showing a dialog or touching the file system.
use super::*;
use image::{ImageFormat, ImageReader};
use std::{
    fs,
    io::{self, Cursor, Write},
};
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

const LIMIT: usize = 12 * 1024 * 1024;
enum Payload {
    Files(Vec<PathBuf>),
    Bitmap(Vec<u8>, bool),
}

fn image_file(p: &Path) -> bool {
    p.extension().and_then(|v| v.to_str()).is_some_and(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "svg" | "ico"
        )
    })
}
fn read_data(fmt: u32) -> Option<Vec<u8>> {
    unsafe {
        let h = GetClipboardData(fmt);
        if h.is_null() {
            return None;
        }
        let size = GlobalSize(h);
        if size == 0 || size > 96 * 1024 * 1024 {
            return None;
        }
        let p = GlobalLock(h);
        if p.is_null() {
            return None;
        }
        let data = std::slice::from_raw_parts(p.cast::<u8>(), size).to_vec();
        GlobalUnlock(h);
        Some(data)
    }
}
fn get(owner: HWND) -> Option<Payload> {
    unsafe {
        let png = RegisterClipboardFormatW(wide("PNG").as_ptr());
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let data = (|| {
            if IsClipboardFormatAvailable(15) != 0 {
                let handle = GetClipboardData(15);
                if !handle.is_null() {
                    let files: Vec<_> = drop_paths(handle)
                        .into_iter()
                        .filter(|f| image_file(f))
                        .collect();
                    if !files.is_empty() {
                        return Some(Payload::Files(files));
                    }
                }
            }
            // Excel and rich editors publish a bitmap alongside their text.
            if IsClipboardFormatAvailable(13) != 0 {
                return None;
            }
            if png != 0
                && let Some(bytes) = read_data(png)
            {
                return Some(Payload::Bitmap(bytes, false));
            }
            read_data(8)
                .or_else(|| read_data(17))
                .map(|d| Payload::Bitmap(d, true))
        })();
        CloseClipboard();
        data
    }
}

fn dib_bmp(raw: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |n| Some(u32::from_le_bytes(raw.get(n..n + 4)?.try_into().ok()?));
    let size = u32_at(0)? as usize;
    if !matches!(size, 40 | 52 | 56 | 108 | 124) || raw.len() < size {
        return None;
    }
    let bpp = u16::from_le_bytes(raw[14..16].try_into().ok()?);
    let colors = match u32_at(32)? {
        0 if bpp <= 8 => 1usize << bpp,
        n => n as usize,
    };
    let extra = match (size, u32_at(16)?) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let offset = 14 + size + extra + colors.checked_mul(4)?;
    if offset >= raw.len() + 14 {
        return None;
    }
    let mut bytes = Vec::with_capacity(raw.len() + 14);
    bytes.extend_from_slice(b"BM");
    bytes.extend_from_slice(&((raw.len() + 14) as u32).to_le_bytes());
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&(offset as u32).to_le_bytes());
    bytes.extend_from_slice(raw);
    Some(bytes)
}
fn bitmap_png(data: Vec<u8>, dib: bool) -> Option<Vec<u8>> {
    let data = if dib { dib_bmp(&data)? } else { data };
    let mut r = ImageReader::with_format(
        Cursor::new(data),
        if dib {
            ImageFormat::Bmp
        } else {
            ImageFormat::Png
        },
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    r.limits(limits);
    let img = r.decode().ok()?;
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, ImageFormat::Png).ok()?;
    let bytes = png.into_inner();
    (bytes.len() <= LIMIT).then_some(bytes)
}
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if matches!(c, '[' | ']' | '\\' | '|' | '*' | '_' | '<' | '>') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}
fn image_tag(alt: &str, file: &str) -> String {
    let mut path = file
        .strip_prefix("\\\\?\\")
        .unwrap_or(file)
        .replace('\\', "/");
    for (c, escape) in [
        ('%', "%25"),
        (' ', "%20"),
        ('#', "%23"),
        ('(', "%28"),
        (')', "%29"),
        ('[', "%5B"),
        (']', "%5D"),
        ('&', "%26"),
        ('<', "%3C"),
        ('>', "%3E"),
        ('|', "%7C"),
    ] {
        path = path.replace(c, escape);
    }
    format!("![{}]({path})", clean(alt))
}
fn save_unique(parent: &Path, stem: &str, ext: &str, bytes: &[u8]) -> io::Result<String> {
    let dir = parent.join("assets");
    fs::create_dir_all(&dir)?;
    let stem = stem.chars().take(92).collect::<String>();
    for n in 0..10000 {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let path = dir.join(&name);
        match fs::File::create_new(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(bytes).and_then(|_| f.flush()) {
                    drop(f);
                    let _ = fs::remove_file(path);
                    return Err(e);
                }
                return Ok(format!("assets/{name}"));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "同名图片过多"))
}
fn store_file(p: &Path, parent: Option<&Path>) -> io::Result<String> {
    if !image_file(p) || art::load_file(p).is_none() {
        return Err(io::Error::other("无法读取图片或图片超过大小限制"));
    }
    let label = p.file_stem().unwrap_or_default().to_string_lossy();
    let path = if let Some(parent) = parent {
        if p.parent()
            .and_then(|v| v.canonicalize().ok())
            .is_some_and(|v| v == parent.join("assets"))
        {
            format!(
                "assets/{}",
                p.file_name().unwrap_or_default().to_string_lossy()
            )
        } else {
            let bytes = fs::read(p)?;
            if bytes.len() > LIMIT {
                return Err(io::Error::other("图片大于 12 MB"));
            }
            save_unique(
                parent,
                &label,
                &p.extension().unwrap_or_default().to_string_lossy(),
                &bytes,
            )?
        }
    } else {
        p.to_string_lossy().into_owned()
    };
    Ok(image_tag(&label, &path))
}
impl App {
    fn insert_payload(&mut self, data: Payload) {
        if !self.active().is_some_and(|t| t.mode != Mode::Read) {
            return;
        }
        if matches!(&data, Payload::Bitmap(..))
            && self.active().is_some_and(|t| t.doc.path.is_none())
            && (alert(
                self.hwnd,
                self.prefs.tr(
                    "需要先保存文档，才能把截图放到同目录下的 assets 文件夹。现在保存吗？",
                    "Save this document first to keep screenshots in its assets folder. Save now?",
                ),
                MB_OKCANCEL | MB_ICONINFORMATION,
            ) != IDOK
                || !self.save(true))
        {
            return;
        }
        let parent = self.active().and_then(|t| t.doc.path.as_deref()?.parent());
        let mut parts = Vec::new();
        let mut failures = Vec::new();
        match data {
            Payload::Bitmap(d, dib) => {
                if let Some(parent) = parent
                    && let Some(bytes) = bitmap_png(d, dib)
                {
                    match save_unique(parent, "image", "png", &bytes) {
                        Ok(name) => {
                            parts.push(image_tag(self.prefs.tr("截图", "Screenshot"), &name))
                        }
                        Err(e) => failures.push(e.to_string()),
                    }
                } else {
                    failures.push(
                        self.prefs
                            .tr(
                                "截图无法解码或超过 12 MB",
                                "Unreadable screenshot or image over 12 MB",
                            )
                            .into(),
                    );
                }
            }
            Payload::Files(paths) => {
                for p in paths {
                    match store_file(&p, parent) {
                        Ok(tag) => parts.push(tag),
                        Err(e) => failures.push(format!("{} · {e}", p.display())),
                    }
                }
            }
        }
        if !parts.is_empty()
            && let Some(t) = self.tab()
        {
            t.map_live_selection();
            t.flush();
            let mut r = editing::bytes(&t.doc.text, selection(t.edit));
            if t.mode == Mode::Live {
                let (a, b) = selection(t.view);
                if let Some(image) = t
                    .page
                    .elements
                    .iter()
                    .find(|span| span.kind == elements::Element::Image && span.view == (a..b))
                {
                    r = image.source.clone();
                }
            }
            let change = elements::image_change(&t.doc.text, r, &parts);
            t.apply_source_change(&change);
            self.title();
            self.redraw();
        }
        if let Some(msg) = failures.first() {
            self.notify(msg);
        }
    }
    pub fn pick_image(&mut self) {
        if let Some(p) = choose_file(
            self.hwnd,
            false,
            "",
            "Images\0*.png;*.jpg;*.jpeg;*.bmp;*.webp;*.gif;*.svg;*.ico\0",
            "",
        ) {
            self.insert_payload(Payload::Files(vec![p]));
        }
    }
    pub fn handle_drop(&mut self, paths: Vec<PathBuf>) {
        let (images, files): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| image_file(p) && !p.is_dir());
        if !images.is_empty() {
            if self.active().is_some_and(|t| t.mode != Mode::Read) {
                self.insert_payload(Payload::Files(images));
            } else {
                self.notify(self.prefs.tr(
                    "请切换到编辑模式后拖入图片",
                    "Switch to editing to insert images",
                ));
            }
        }
        for p in files {
            self.open(&p);
        }
    }
    pub fn paste_images(&mut self) -> bool {
        if let Some(data) = get(self.hwnd) {
            self.insert_payload(data);
            true
        } else {
            // This hook runs only for normal paste, never Paste as plain text.
            self.paste_table_range(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dib_asset_and_no_overwrite() {
        let mut bmp = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(4, 3)
            .write_to(&mut bmp, ImageFormat::Bmp)
            .unwrap();
        let png = bitmap_png(bmp.into_inner()[14..].to_vec(), true).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().width(), 4);
        assert!(bitmap_png(vec![1; 12], true).is_none());
        let parent = std::env::temp_dir().join(format!("inkdown-assets-{}", std::process::id()));
        fs::create_dir(&parent).unwrap();
        let parent = parent.canonicalize().unwrap();
        let name = save_unique(&parent, "图例 (1)#", "png", &png).unwrap();
        let name2 = save_unique(&parent, "图例 (1)#", "png", &png).unwrap();
        assert_ne!(name, name2);
        let tag = store_file(&parent.join(&name), Some(&parent)).unwrap();
        assert_eq!(tag, "![图例 (1)#](assets/图例%20%281%29%23.png)");
        let url = tag.split_once("](").unwrap().1.trim_end_matches(')');
        assert_eq!(
            markdown::image_path(Some(&parent.join("test.md")), url),
            Some(parent.join(&name).canonicalize().unwrap())
        );
        assert_eq!(fs::read(parent.join(&name)).unwrap(), png);
        fs::remove_file(parent.join(name)).unwrap();
        fs::remove_file(parent.join(name2)).unwrap();
        fs::remove_dir(parent.join("assets")).unwrap();
        fs::remove_dir(parent).unwrap();
    }
}
