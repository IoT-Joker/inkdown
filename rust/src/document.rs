use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
const ASK_FILE_BYTES: u64 = 20 * 1024 * 1024;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub fn words(text: &str) -> usize {
    let mut total = 0;
    let mut inside = false;
    for c in text.chars() {
        let latin = c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '\'');
        if ('一'..='\u{9fa5}').contains(&c) || (latin && !inside) {
            total += 1;
        }
        inside = latin;
    }
    total
}

pub fn lf(mut text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    while let Some((line, rest)) = text.split_once('\r') {
        out.push_str(line);
        out.push('\n');
        text = rest.strip_prefix('\n').unwrap_or(rest);
    }
    out.push_str(text);
    out
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Gbk,
}
impl Encoding {
    fn decode(bytes: &[u8]) -> io::Result<(Self, String)> {
        use encoding_rs::{GBK, UTF_16BE, UTF_16LE};
        let error = || io::Error::other("编码无效，或文件并非文本。原文件未更改。");
        let (enc, text) = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
            let le = bytes[0] == 255;
            let codec = if le { UTF_16LE } else { UTF_16BE };
            let text = codec
                .decode_without_bom_handling_and_without_replacement(&bytes[2..])
                .ok_or_else(error)?;
            (
                if le { Self::Utf16Le } else { Self::Utf16Be },
                text.into_owned(),
            )
        } else if let Ok(s) = std::str::from_utf8(bytes) {
            if let Some(s) = s.strip_prefix('\u{feff}') {
                (Self::Utf8Bom, s.to_owned())
            } else {
                (Self::Utf8, s.to_owned())
            }
        } else {
            let text = GBK
                .decode_without_bom_handling_and_without_replacement(bytes)
                .ok_or_else(error)?;
            if !text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
                || GBK.encode(&text).0.as_ref() != bytes
            {
                return Err(error());
            }
            (Self::Gbk, text.into_owned())
        };
        if text.contains('\0') {
            return Err(error());
        }
        Ok((enc, text))
    }
    fn encode(self, text: &str) -> io::Result<Vec<u8>> {
        match self {
            Self::Utf8 => Ok(text.as_bytes().to_vec()),
            Self::Utf8Bom => Ok([b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat()),
            Self::Utf16Le | Self::Utf16Be => {
                let le = self == Self::Utf16Le;
                Ok(std::iter::once(0xfeff)
                    .chain(text.encode_utf16())
                    .flat_map(|v| if le { v.to_le_bytes() } else { v.to_be_bytes() })
                    .collect())
            }
            Self::Gbk => {
                let (bytes, _, loss) = encoding_rs::GBK.encode(text);
                if loss {
                    return Err(io::Error::other(
                        "原文件是 GBK，新增字符无法无损保存。请另存为 UTF-8 副本。",
                    ));
                }
                Ok(bytes.into_owned())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp(u64, std::time::SystemTime);
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = path.metadata().ok()?;
    Some(Stamp(meta.len(), meta.modified().ok()?))
}

// Compare the exact bytes, including EOF. A growing file must not cause an
// unbounded allocation or be accepted just because its prefix still matches.
fn matches_disk_bytes(mut reader: impl Read, expected: &[u8]) -> bool {
    const CHUNK: usize = 64 * 1024;
    let mut buffer = vec![0; expected.len().min(CHUNK)];
    for block in expected.chunks(CHUNK) {
        let buf = &mut buffer[..block.len()];
        if reader.read_exact(buf).is_err() || buf != block {
            return false;
        }
    }
    matches!(reader.read(&mut [0; 1]), Ok(0))
}

#[derive(Default, Clone)]
pub struct Doc {
    pub path: Option<PathBuf>,
    pub text: String,
    // None means original is already the exact LF/UTF-8 undo baseline.
    saved: Option<String>,
    original: Vec<u8>,
    encoding: Encoding,
    stamp: Option<Stamp>,
    pub recovered: Option<String>,
    pub crlf: bool,
    stored_crlf: bool,
}

impl Doc {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_checked(path, |_| true)?.ok_or_else(|| io::ErrorKind::Interrupted.into())
    }
    pub fn open_checked(
        path: &Path,
        confirm: impl FnOnce(u64) -> bool,
    ) -> io::Result<Option<Self>> {
        let path = fs::canonicalize(path)?;
        let file = fs::File::open(&path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES as u64 {
            return Err(io::Error::other(
                "请选择不超过 32 MiB 的 Markdown 或文本文件。",
            ));
        }
        if meta.len() > ASK_FILE_BYTES && !confirm(meta.len()) {
            return Ok(None);
        }
        // A concurrent append must not bypass the limit or the confirmation.
        let mut original = Vec::with_capacity(meta.len() as usize + 1);
        file.take(meta.len() + 1).read_to_end(&mut original)?;
        if original.len() as u64 != meta.len() {
            return Err(io::Error::other("读取期间文件大小已变化，请重新打开。"));
        }
        let (encoding, raw) = Encoding::decode(&original)?;
        let normalize = raw.contains('\r');
        let crlf = normalize && raw.contains("\r\n");
        let text = if normalize { lf(&raw) } else { raw };
        let stamp = meta.modified().ok().map(|m| Stamp(meta.len(), m));
        Ok(Some(Self {
            path: Some(path),
            saved: (normalize || encoding != Encoding::Utf8).then(|| text.clone()),
            text,
            original,
            encoding,
            stamp,
            recovered: None,
            crlf,
            stored_crlf: crlf,
        }))
    }
    pub fn untitled(crlf: bool) -> Self {
        Self {
            crlf,
            stored_crlf: crlf,
            ..Self::default()
        }
    }
    pub fn encoding(&self) -> &'static str {
        match self.encoding {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Gbk => "GBK",
        }
    }
    pub fn disk_stamp(&self) -> Option<Stamp> {
        self.stamp
    }
    pub fn externally_changed(&self) -> bool {
        self.path.as_deref().is_some_and(|p| self.stamp != stamp(p))
    }
    pub fn verify_disk(&mut self) -> bool {
        let Some(p) = self.path.as_deref() else {
            return true;
        };
        let fresh = stamp(p);
        if fresh
            .as_ref()
            .is_none_or(|s| s.0 != self.original.len() as u64)
            || !fs::File::open(p).is_ok_and(|file| matches_disk_bytes(file, &self.original))
        {
            return false;
        }
        self.stamp = fresh;
        true
    }
    pub fn display_name(&self, english: bool) -> String {
        if english && self.path.is_none() && self.recovered.is_none() {
            "Untitled.md".to_owned()
        } else {
            self.name()
        }
    }
    pub fn name(&self) -> String {
        if let Some(title) = &self.recovered {
            return title.clone();
        }
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名.md".into())
    }
    pub fn dirty(&self) -> bool {
        let baseline = self
            .saved
            .as_ref()
            .map_or(self.original.as_slice(), |s| s.as_bytes());
        self.recovered.is_some()
            || self.stored_crlf != self.crlf
            || baseline != self.text.as_bytes()
    }

    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        let same_input = self.path.as_deref() == Some(path);
        let path = if path.exists() {
            fs::canonicalize(path)?
        } else {
            path.to_owned()
        };
        let same = self.path.as_deref() == Some(&path);
        if same_input && !same || same && !self.verify_disk() {
            return Err(io::Error::other(
                "磁盘上的文件已被修改或移走。请另存为其他文件，再核对两份内容。",
            ));
        }
        if same && !self.dirty() {
            return Ok(());
        }
        let formatted = if self.crlf {
            std::borrow::Cow::Owned(self.text.replace('\n', "\r\n"))
        } else {
            std::borrow::Cow::Borrowed(self.text.as_str())
        };
        let encoding = if !same && self.encoding == Encoding::Gbk {
            Encoding::Utf8
        } else {
            self.encoding
        };
        let data = encoding.encode(formatted.as_ref())?;
        if data.len() > MAX_FILE_BYTES {
            return Err(io::Error::other(
                "文档超过 32 MiB，已取消保存以避免生成无法重新打开的文件。",
            ));
        }
        atomic_replace(&path, &data, || {
            if same
                && (self.externally_changed() || path.canonicalize().ok().as_ref() != Some(&path))
            {
                return Err(io::Error::other(
                    "保存期间检测到其他程序修改了文件，已停止替换。",
                ));
            }
            Ok(())
        })?;
        self.encoding = encoding;
        self.recovered = None;
        self.stamp = stamp(&path);
        self.path = Some(fs::canonicalize(&path).unwrap_or(path));
        if encoding == Encoding::Utf8 && !self.crlf {
            self.saved = None;
        } else {
            self.saved
                .get_or_insert_with(String::new)
                .clone_from(&self.text);
        }
        self.original = data;
        self.stored_crlf = self.crlf;
        Ok(())
    }
}

static ID: AtomicU64 = AtomicU64::new(0);

pub fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    atomic_replace(path, data, || Ok(()))
}
fn atomic_replace(
    path: &Path,
    data: &[u8],
    verify: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let tmp = path.with_file_name(format!(
        ".inkdown-{}-{}.tmp",
        std::process::id(),
        ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| io::Error::new(e.kind(), format!("无法在同一目录创建临时文件。{e}")))?;
    let result = (|| {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        verify()?;
        fs::rename(&tmp, path).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("无法替换目标文件，请检查文件权限和占用情况。{e}"),
            )
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_comparison_checks_boundaries_length_and_late_changes() {
        let mut data = vec![b'x'; 2 * 65536 + 1];
        for n in [0, 1, 65535, 65536, 65537, 131072] {
            assert!(matches_disk_bytes(&data[..n], &data[..n]));
            assert!(!matches_disk_bytes(&data[..n], &data[..=n]));
            assert!(!matches_disk_bytes(&data[..=n], &data[..n]));
        }
        let original = data.clone();
        data[131072] = b'y';
        assert!(!matches_disk_bytes(data.as_slice(), &original));
    }

    #[test]
    fn normalized_baseline_survives_save_and_undo() {
        let path = std::env::temp_dir().join(format!("inkdown-baseline-{}.md", std::process::id()));
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        file.write_all("甲🙂\r\r\n\n中\r".as_bytes()).unwrap();
        drop(file);
        let mut doc = Doc::open(&path).unwrap();
        assert_eq!(doc.text, "甲🙂\n\n\n中\n");
        assert!(doc.saved.is_some() && !doc.dirty());
        doc.crlf = false;
        assert!(doc.dirty());
        doc.save(&path).unwrap();
        assert!(doc.saved.is_none() && !doc.dirty());
        let mut doc = Doc::open(&path).unwrap();
        assert!(doc.saved.is_none() && !doc.dirty());
        doc.text.replace_range(..3, "乙");
        assert!(doc.dirty());
        doc.text.replace_range(..3, "甲");
        assert!(!doc.dirty());
        doc.crlf = true;
        doc.save(&path).unwrap();
        assert!(doc.saved.is_some() && !doc.dirty());
        assert_eq!(Doc::open(&path).unwrap().text, doc.text);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn large_document_checks_before_read_and_roundtrips_without_truncation() {
        let path = std::env::temp_dir().join(format!("inkdown-large-{}.md", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let block = vec![b'a'; 1024 * 1024];
        for _ in 0..20 {
            file.write_all(&block).unwrap();
        }
        drop(file);
        assert_eq!(
            Doc::open_checked(&path, |_| panic!("unexpected prompt"))
                .unwrap()
                .unwrap()
                .text
                .len(),
            ASK_FILE_BYTES as usize
        );
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"\n").unwrap();
        drop(file);
        assert!(
            Doc::open_checked(&path, |n| {
                assert_eq!(n, ASK_FILE_BYTES + 1);
                false
            })
            .unwrap()
            .is_none()
        );
        let mut doc = Doc::open_checked(&path, |_| true).unwrap().unwrap();
        doc.text.push_str("结束");
        doc.save(&path).unwrap();
        assert_eq!(Doc::open(&path).unwrap().text, doc.text);
        drop(doc);
        let f = OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(MAX_FILE_BYTES as u64 + 1).unwrap();
        drop(f);
        assert!(Doc::open_checked(&path, |_| panic!("over limit")).is_err());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn unicode_and_gbk_roundtrip() {
        for e in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
            Encoding::Gbk,
        ] {
            let s = "墨水 文档\r\n- 测试";
            let bytes = e.encode(s).unwrap();
            let (found, value) = Encoding::decode(&bytes).unwrap();
            assert_eq!(found, e);
            assert_eq!(value, s);
        }
        assert!(Encoding::Gbk.encode("🙂").is_err());
        assert!(Encoding::decode(b"x\0x").is_err());
    }
    #[test]
    fn word_count_like_editor_host() {
        assert_eq!(words("一二 mixed 中文 123 test-a don't _a 😀"), 9);
        assert_eq!(words(""), 0);
    }

    #[test]
    fn round_trip_conflict_and_invalid_utf8() {
        let path = std::env::temp_dir().join(format!("inkdown-{}-中文.md", std::process::id()));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .unwrap();
        f.write_all("\u{feff}中文\r\n🙂\r\n".as_bytes()).unwrap();
        drop(f);
        let mut doc = Doc::open(&path).unwrap();
        assert_eq!(doc.text, "中文\n🙂\n");
        doc.text.push_str("修改\n");
        doc.save(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "\u{feff}中文\r\n🙂\r\n修改\r\n"
        );
        fs::write(&path, b"\xff").unwrap();
        assert!(!doc.dirty());
        assert!(
            doc.save(&path).is_err(),
            "unchanged buffer must not dismiss a conflict"
        );
        doc.text.push('A');
        assert!(doc.save(&path).is_err());
        assert!(doc.dirty());
        assert!(Doc::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), vec![255]);
        let cancelled = atomic_replace(&path, b"not written", || {
            Err(io::Error::other("disk changed"))
        });
        assert!(cancelled.is_err());
        assert_eq!(fs::read(&path).unwrap(), vec![255]);
        fs::remove_file(path).unwrap();
    }
}
