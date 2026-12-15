//! A single export workflow. Debounce fields, skip stale requests and never
//! let an old preview overwrite a newer setting. The last good page stays on
//! screen while the worker lays out the next one.
use super::*;
use crate::{
    book::{Book, Paper},
    form::{Event, Form},
    paper::Layout,
    raster,
};
use resvg::tiny_skia::Pixmap;
use std::sync::{Arc, mpsc};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Pdf,
    Word,
    Html,
    Printer,
}
#[derive(Clone, Copy)]
struct Request {
    serial: u64,
    paper: Paper,
    page: usize,
    w: u32,
    h: u32,
}
struct Drawn {
    serial: u64,
    book: Arc<Book>,
    layout: Arc<Layout>,
    page: usize,
    image: Pixmap,
}
struct Renderer {
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<(u64, Result<Drawn, String>)>,
}
impl Renderer {
    fn start(
        source: String,
        path: Option<PathBuf>,
        title: String,
        prefs: preferences::Prefs,
    ) -> Self {
        let (tx, commands) = mpsc::channel::<Request>();
        let (output, rx) = mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("inkdown-print-preview".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let book = Arc::new(Book::parse(&source, path.as_deref(), &title, &prefs));
                let mut last = None::<Arc<Layout>>;
                while let Ok(mut request) = commands.recv() {
                    while let Ok(newest) = commands.try_recv() {
                        request = newest;
                    }
                    let result = (|| {
                        let layout = if let Some(l) = &last
                            && request.paper == l.paper
                        {
                            l.clone()
                        } else {
                            let l = Arc::new(Layout::build(&book, request.paper)?);
                            last = Some(l.clone());
                            l
                        };
                        let page = request.page.min(layout.pages.len() - 1);
                        let image = raster::page(&layout, page, request.w, request.h)?;
                        Ok(Drawn {
                            serial: request.serial,
                            book: book.clone(),
                            layout,
                            page,
                            image,
                        })
                    })();
                    if output.send((request.serial, result)).is_err() {
                        break;
                    }
                }
            });
        Self { tx, rx }
    }
    fn poll(&self, serial: u64) -> Result<Result<Drawn, String>, mpsc::TryRecvError> {
        loop {
            let (id, result) = self.rx.try_recv()?;
            if id == serial {
                return Ok(result);
            }
        }
    }
}
fn issue_label(book: &Book, en: bool) -> String {
    let Some(first) = book.issues.first() else {
        return String::new();
    };
    let label = if en {
        "fallback(s)"
    } else {
        "项使用占位或源码"
    };
    format!(
        "{} {label}  ·  {}",
        book.issues.len(),
        first.chars().take(54).collect::<String>()
    )
}
struct Bitmap(HWND, HBITMAP);
impl Bitmap {
    fn show(&mut self, pix: &mut Pixmap) {
        raster::bgra(pix);
        unsafe {
            let mut pixels = null_mut();
            let info = print::info(pix.width(), pix.height());
            let dib = CreateDIBSection(
                null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            );
            if dib.is_null() {
                return;
            }
            std::ptr::copy_nonoverlapping(pix.data().as_ptr(), pixels.cast(), pix.data().len());
            let old = send(self.0, STM_SETIMAGE, IMAGE_BITMAP as usize, dib as isize) as HBITMAP;
            if !old.is_null() && old != self.1 {
                DeleteObject(old);
            }
            if !self.1.is_null() {
                DeleteObject(self.1);
            }
            self.1 = dib;
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let old = send(self.0, STM_SETIMAGE, IMAGE_BITMAP as usize, 0) as HBITMAP;
            if !old.is_null() && old != self.1 {
                DeleteObject(old);
            }
            if !self.1.is_null() {
                DeleteObject(self.1);
            }
        }
    }
}
fn params(f: &Form) -> Option<Paper> {
    let mut p = Paper {
        size: f.choice(11),
        landscape: f.choice(13) == 1,
        font: f.text(15).trim().parse().ok()?,
        numbers: f.checked(16),
        ..Default::default()
    };
    if !(6.0..=72.0).contains(&p.font) {
        return None;
    }
    for (i, v) in p.margins.iter_mut().enumerate() {
        *v = f.text(21 + 2 * i as i32).trim().parse().ok()?;
        if !(0.0..=50.0).contains(v) {
            return None;
        }
    }
    Some(p)
}
fn update_params(f: &Form, p: Paper) {
    send(f.get(11), CB_SETCURSEL, p.size, 0);
    send(f.get(13), CB_SETCURSEL, p.landscape as usize, 0);
    send(f.get(16), BM_SETCHECK, p.numbers as usize, 0);
    f.set(15, &p.font.to_string());
    for (i, v) in p.margins.iter().enumerate() {
        f.set(21 + 2 * i as i32, &v.to_string());
    }
}

impl App {
    pub fn export(&mut self, target: Target) {
        let Some(t) = self.tab() else {
            return;
        };
        t.flush();
        let title = t.doc.display_name(t.prefs.english);
        let worker = Renderer::start(
            t.doc.text.clone(),
            t.doc.path.clone(),
            title.clone(),
            t.prefs.clone(),
        );
        let en = self.prefs.english;
        let tr = |a, b| if en { b } else { a };
        let (kind, ext) = match target {
            Target::Pdf => ("PDF", "pdf"),
            Target::Html => ("HTML", "html"),
            Target::Word => ("Word", "docx"),
            Target::Printer => (tr("打印", "Print"), ""),
        };
        let f = Form::new(
            self.hwnd,
            &format!("{}   ·   {kind}    /    {title}", tr("预览", "Preview")),
            810,
            608,
        );
        let h = f.child(5, "STATIC", "", 0x0e | 0x200, [14, 13, 482, 531]); // SS_BITMAP | SS_CENTERIMAGE
        let mut bitmap = Bitmap(h, null_mut());
        let mut r = RECT::default();
        unsafe {
            GetClientRect(h, &mut r);
        }
        let mut req = Request {
            paper: self.paper,
            serial: 1,
            page: 0,
            w: r.right as u32,
            h: r.bottom as u32,
        };
        let _ = worker.tx.send(req);
        f.button(6, tr("上一页", "Previous"), [76, 555, 99, 34]);
        f.label(7, tr("排版中…", "Preparing…"), [212, 561, 110, 27]);
        f.button(8, tr("下一页", "Next"), [334, 555, 99, 34]);
        f.label(10, tr("纸张", "Paper"), [517, 25, 108, 24]);
        f.combo(
            11,
            &["A4", "A5", "Letter"],
            self.paper.size,
            [638, 20, 150, 162],
        );
        f.label(12, tr("方向", "Orientation"), [517, 70, 112, 24]);
        f.combo(
            13,
            &[tr("纵向", "Portrait"), tr("横向", "Landscape")],
            self.paper.landscape as usize,
            [638, 65, 150, 120],
        );
        f.label(14, tr("字号 (pt)", "Font (pt)"), [517, 115, 106, 22]);
        f.field(15, &self.paper.font.to_string(), [638, 109, 150, 29]);
        f.check(
            16,
            tr("在页脚显示页码", "Page numbers"),
            self.paper.numbers,
            [517, 155, 260, 27],
        );
        f.label(17, tr("页边距 (mm)", "Margins (mm)"), [517, 206, 268, 24]);
        for (i, side) in [
            tr("上", "Top"),
            tr("右", "Right"),
            tr("下", "Bottom"),
            tr("左", "Left"),
        ]
        .iter()
        .enumerate()
        {
            let x = 517 + (i % 2) as i32 * 142;
            let y = 242 + (i / 2) as i32 * 42;
            f.label(20 + 2 * i as i32, side, [x, y + 5, 64, 24]);
            f.field(
                21 + 2 * i as i32,
                &self.paper.margins[i].to_string(),
                [x + 64, y, 64, 28],
            );
        }
        f.button(31, tr("标准", "Default"), [517, 333, 83, 31]);
        f.button(32, tr("紧凑", "Compact"), [610, 333, 85, 31]);
        f.button(33, tr("宽松", "Wide"), [705, 333, 83, 31]);
        f.label(
            34,
            match target {
                Target::Word => tr(
                    "标题和表格可编辑，公式和图表以图片嵌入。Word 会根据本机字体重新分页。",
                    "Text and tables are editable. Word may repaginate based on local fonts.",
                ),
                Target::Html => tr(
                    "图片嵌入 HTML 文件，网页内容随浏览器宽度重新排版。",
                    "Images are embedded. Browser width determines wrapping.",
                ),
                Target::Pdf => tr(
                    "保留可搜索文字和章节书签。",
                    "Searchable text and chapter bookmarks.",
                ),
                Target::Printer => tr(
                    "下一步选择打印机和打印范围。",
                    "Select printer and page range next.",
                ),
            },
            [517, 389, 271, 74],
        );
        f.label(35, "", [517, 469, 271, 70]);
        f.button(IDCANCEL, tr("取消", "Cancel"), [517, 552, 106, 36]);
        f.button(
            IDOK,
            if target == Target::Printer {
                tr("选择打印机…", "Print…")
            } else {
                tr("导出…", "Export…")
            },
            [638, 552, 150, 36],
        );
        for i in [IDOK, 6, 8] {
            f.enable(i, false);
        }
        let mut ready: Option<Drawn> = None;
        let mut request_at = None::<Instant>;
        let mut confirmed = false;
        let mut failed = false;
        f.run(11, |event| {
            let mut step = 0;
            match event {
                Event::Key(k, _) if matches!(k, VK_NEXT | VK_PRIOR) => {
                    step = if k == VK_NEXT { 1 } else { -1 }
                }
                Event::Wheel(d) => step = -d.signum(),
                Event::Command(id @ (6 | 8), _) => step = if id == 6 { -1 } else { 1 },
                Event::Command(id @ 31..=33, _) => {
                    let p = match id {
                        32 => Paper {
                            margins: [9.; 4],
                            font: 10.5,
                            ..req.paper
                        },
                        33 => Paper {
                            margins: [23.; 4],
                            font: 13.,
                            ..req.paper
                        },
                        _ => Paper::default(),
                    };
                    update_params(&f, p);
                    request_at = Some(Instant::now());
                    f.enable(IDOK, false);
                }
                Event::Command(11 | 13, CBN_SELCHANGE)
                | Event::Command(16, BN_CLICKED)
                | Event::Command(15 | 21 | 23 | 25 | 27, EN_CHANGE) => {
                    request_at = Some(Instant::now());
                    f.enable(IDOK, false);
                }
                Event::Tick => {
                    if request_at.is_some_and(|d| d.elapsed().as_millis() >= 115) {
                        request_at = None;
                        let Some(paper) = params(&f) else {
                            f.set(
                                35,
                                tr(
                                    "字号范围为 6 到 72 磅，边距为 0 到 50 毫米。",
                                    "Use 6 to 72 pt and margins from 0 to 50 mm.",
                                ),
                            );
                            return false;
                        };
                        if paper != req.paper {
                            req.serial += 1;
                            req.paper = paper;
                            let _ = worker.tx.send(req);
                        } else if let Some(done) = ready.as_ref().filter(|v| v.serial == req.serial)
                        {
                            f.enable(IDOK, true);
                            f.set(35, &issue_label(&done.book, en));
                        }
                    }
                    loop {
                        match worker.poll(req.serial) {
                            Ok(Ok(mut done)) => {
                                req.page = done.page;
                                bitmap.show(&mut done.image);
                                f.set(
                                    7,
                                    &format!(
                                        "{}    /    {}",
                                        req.page + 1,
                                        done.layout.pages.len()
                                    ),
                                );
                                f.enable(6, req.page > 0);
                                f.enable(8, req.page + 1 < done.layout.pages.len());
                                let valid = request_at.is_none() && params(&f) == Some(req.paper);
                                f.enable(IDOK, valid);
                                if valid {
                                    f.set(35, &issue_label(&done.book, en));
                                }
                                ready = Some(done);
                            }
                            Ok(Err(e)) => {
                                if request_at.is_none() && params(&f) == Some(req.paper) {
                                    f.set(35, &e);
                                }
                                f.enable(IDOK, false);
                            }
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(_) => {
                                if !failed {
                                    f.set(
                                        35,
                                        tr("排版失败，请关闭重试。", "Preview worker stopped."),
                                    );
                                    failed = true;
                                    f.enable(IDOK, false);
                                }
                                break;
                            }
                        }
                    }
                }
                Event::Command(IDOK, _) => {
                    if request_at.is_none()
                        && params(&f) == Some(req.paper)
                        && ready.as_ref().is_some_and(|d| d.serial == req.serial)
                    {
                        confirmed = true;
                        return true;
                    }
                }
                _ => return false,
            }
            if step != 0 {
                if let Some(draw) = &ready {
                    let page = (req.page as i32 + step).clamp(0, draw.layout.pages.len() as i32 - 1)
                        as usize;
                    if req.page != page {
                        req.page = page;
                        req.serial += 1;
                        let _ = worker.tx.send(req);
                        f.enable(IDOK, false);
                    }
                }
                return matches!(event, Event::Wheel(_) | Event::Key(_, _));
            }
            false
        });
        drop(bitmap);
        drop(f);
        if !confirmed {
            return;
        }
        let Some(d) = ready else {
            return;
        };
        self.paper = d.layout.paper;
        self.persist();
        if target == Target::Printer {
            match print::send_to_printer(self.hwnd, &title, &d.layout) {
                Ok(true) => self.notify(tr("打印作业已提交", "Print job submitted")),
                Ok(false) => (),
                Err(e) => {
                    alert(self.hwnd, &e, MB_ICONWARNING);
                }
            }
            return;
        }
        let name = Path::new(&title).with_extension(ext);
        let filter = format!("{kind}\0*.{ext}\0");
        let Some(destination) = choose_file(self.hwnd, true, &name.to_string_lossy(), &filter, ext)
        else {
            return;
        };
        if destination
            .extension()
            .is_none_or(|s| !s.eq_ignore_ascii_case(ext))
        {
            alert(
                self.hwnd,
                &format!("{} .{ext}", tr("请使用正确的扩展名", "Expected extension")),
                MB_ICONWARNING,
            );
            return;
        }
        if let Ok(real) = destination.canonicalize()
            && self.tabs.iter().any(|t| t.doc.path.as_ref() == Some(&real))
        {
            alert(
                self.hwnd,
                tr("目标文件正在编辑。", "This file is open."),
                MB_ICONWARNING,
            );
            return;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match target {
            Target::Pdf => pdf::write(&d.layout, &title),
            Target::Word => word::write(&d.book, self.paper),
            Target::Html => book::html(&d.book, self.paper),
            Target::Printer => unreachable!(),
        }))
        .unwrap_or_else(|_| Err("导出失败，未覆盖目标文件。".into()))
        .and_then(|data| document::atomic_write(&destination, &data).map_err(|e| e.to_string()));
        match result {
            Ok(()) => self.notify(format!(
                "{}  ·  {}",
                tr("已导出", "Exported"),
                workspace::display(&destination)
            )),
            Err(e) => {
                alert(self.hwnd, &e, MB_ICONERROR);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn preview_only_accepts_current_results_including_errors() {
        let (tx, _) = mpsc::channel();
        let (output, rx) = mpsc::channel();
        let worker = Renderer { tx, rx };
        output.send((1, Err("old".to_owned()))).unwrap();
        assert!(matches!(worker.poll(2), Err(mpsc::TryRecvError::Empty)));
        output.send((2, Err("new".to_owned()))).unwrap();
        assert!(matches!(worker.poll(2),Ok(Err(e)) if e=="new"));
    }

    #[test]
    fn rapid_preview_edits_keep_the_latest_layout_and_reuse_pages() {
        let md = format!(
            "# 标题\n\n![丢失](not-available-for-preview-test.png)\n\n{}",
            "中文段落 123  abc\n\n".repeat(120)
        );
        let worker = Renderer::start(md, None, "预览".into(), Default::default());
        let wait = |id: u64| {
            let start = Instant::now();
            loop {
                match worker.poll(id) {
                    Ok(result) => break result.unwrap(),
                    Err(mpsc::TryRecvError::Empty) if start.elapsed() < Duration::from_secs(20) => {
                        std::thread::sleep(Duration::from_millis(2))
                    }
                    _ => panic!("no preview for {id}"),
                }
            }
        };
        let mut req = Request {
            serial: 1,
            paper: Paper::default(),
            page: 0,
            w: 400,
            h: 480,
        };
        worker.tx.send(req).unwrap();
        let first = wait(1);
        assert!(first.layout.pages.len() > 1);
        assert_eq!(first.book.issues.len(), 1);
        assert!(issue_label(&first.book, false).contains("占位"));
        for i in 2..=28 {
            req.serial = i;
            req.paper.font = 10. + (i % 13) as f32;
            req.paper.numbers = i % 2 == 0;
            req.paper.margins = [(i % 19) as f32; 4];
            req.paper.landscape = i % 4 == 0;
            req.page = usize::MAX;
            worker.tx.send(req).unwrap();
        }
        let last = wait(28);
        assert_eq!(last.layout.paper, req.paper);
        assert_eq!(last.page + 1, last.layout.pages.len());
        assert!(last.image.width() > last.image.height());
        assert!(Arc::ptr_eq(&first.book, &last.book));
        assert!(!Arc::ptr_eq(&first.layout, &last.layout));
        req.page = 0;
        req.serial += 1;
        worker.tx.send(req).unwrap();
        let back = wait(29);
        assert_eq!(back.page, 0);
        assert!(Arc::ptr_eq(&back.layout, &last.layout));
        assert!(
            back.image
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] < 200)
        );
    }
}
