use super::*;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::UI::Controls::Dialogs::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn rgb(c: u32) -> u32 {
    (c >> 16) | (c & 0xff00) | ((c & 255) << 16)
}
pub fn send(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(h, m, w, l) }
}
fn window_text(h: HWND) -> Vec<u16> {
    unsafe {
        let mut data = vec![0u16; GetWindowTextLengthW(h) as usize + 1];
        let n = GetWindowTextW(h, data.as_mut_ptr(), data.len() as i32);
        data.truncate(n.max(0) as usize);
        data
    }
}
pub fn text(h: HWND) -> String {
    String::from_utf16_lossy(&window_text(h))
}

// WM_GETTEXT expands paragraphs to CRLF. GT_RAWTEXT must keep one position
// per native code unit, even when a CR and an LF appear next to each other.
fn decode_editor_text(data: &[u16], out: &mut String, collapse_crlf: bool) {
    out.clear();
    // Expanded CRLF can exceed the existing UTF-8 capacity even when the
    // normalized document fits. Avoid doubling a warm buffer for those CRs.
    if out.capacity() == 0 {
        out.reserve(data.len());
    }
    let mut cr = false;
    for decoded in char::decode_utf16(data.iter().copied()) {
        let c = decoded.unwrap_or(char::REPLACEMENT_CHARACTER);
        if collapse_crlf && cr && c == '\n' {
            cr = false;
            continue;
        }
        cr = c == '\r';
        out.push(if cr { '\n' } else { c });
    }
}

pub(super) fn read_source(h: HWND, out: &mut String) {
    decode_editor_text(&window_text(h), out, true);
}
pub fn set_text(h: HWND, t: &str) {
    unsafe {
        SetWindowTextW(h, wide(t).as_ptr());
    }
}
pub fn focus(h: HWND) {
    unsafe {
        SetFocus(h);
    }
}
pub fn selection(h: HWND) -> (i32, i32) {
    let mut r = [0i32; 2];
    send(h, WM_USER + 52, 0, r.as_mut_ptr() as isize);
    (r[0], r[1])
}
pub fn select(h: HWND, a: i32, b: i32) {
    let range = [a, b];
    send(h, WM_USER + 55, 0, range.as_ptr() as isize);
}
pub fn selection_text(h: HWND, len: i32) -> String {
    // GETTEXTEX with GT_SELECTION explicitly bounds the native output.
    let mut data = vec![0u16; len.max(0) as usize * 2 + 2];
    let request = GetText {
        size: (data.len() * 2) as u32,
        flags: 2,
        codepage: 1200,
        default_char: 0,
        used: 0,
    };
    let n = send(
        h,
        WM_USER + 94,
        (&request as *const GetText) as usize,
        data.as_mut_ptr() as isize,
    );
    String::from_utf16_lossy(&data[..(n.max(0) as usize).min(data.len())])
}

pub fn selected_words(h: HWND, len: i32) -> usize {
    document::words(&selection_text(h, len))
}

#[repr(C, packed(4))]
struct GetText {
    size: u32,
    flags: u32,
    codepage: u32,
    default_char: usize,
    used: usize,
}
/// GT_RAWTEXT retains object/table positions. RichEdit uses a single CR for a
/// paragraph; replacing it with LF preserves native UTF-16 selection offsets.
pub fn raw_text(h: HWND) -> String {
    let opts = [10u32, 1200];
    let n = send(h, WM_USER + 95, opts.as_ptr() as usize, 0).max(0) as usize;
    let mut buf = vec![0u16; n + 2];
    let cfg = GetText {
        size: (buf.len() * 2) as u32,
        flags: 4,
        codepage: 1200,
        default_char: 0,
        used: 0,
    };
    let count = send(
        h,
        WM_USER + 94,
        (&cfg as *const GetText) as usize,
        buf.as_mut_ptr() as isize,
    )
    .max(0) as usize;
    let mut out = String::new();
    decode_editor_text(&buf[..count.min(buf.len())], &mut out, false);
    out
}

pub fn dialog(h: HWND, save: bool, default: &str, english: bool) -> Option<PathBuf> {
    let filter = if english {
        "Markdown documents\0*.md;*.markdown;*.mdown;*.mkd;*.mkdn;*.mdx;*.txt\0All files\0*.*\0"
    } else {
        "Markdown 文档\0*.md;*.markdown;*.mdown;*.mkd;*.mkdn;*.mdx;*.txt\0所有文件\0*.*\0"
    };
    choose_file(h, save, default, filter, "md")
}
pub fn choose_file(
    h: HWND,
    save: bool,
    default: &str,
    filters: &str,
    extension: &str,
) -> Option<PathBuf> {
    let mut buf = wide(default);
    buf.resize(32768, 0);
    let filter = wide(filters);
    let ext = wide(extension);
    let mut cfg = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrDefExt: ext.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut cfg)
        } else {
            GetOpenFileNameW(&mut cfg)
        }
    };
    if ok == 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|&c| c == 0)?]).into())
}
pub fn alert(h: HWND, t: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(h, wide(t).as_ptr(), wide("Inkdown").as_ptr(), flags) }
}
pub fn control(parent: HWND, class: &str, style: u32) -> HWND {
    unsafe {
        let h = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            null(),
            WS_CHILD | style,
            0,
            0,
            600,
            500,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!h.is_null(), "创建控件失败 {class}");
        h
    }
}
pub fn position(h: HWND, x: i32, y: i32, w: i32, t: i32) {
    unsafe {
        SetWindowPos(
            h,
            null_mut(),
            x,
            y,
            w.max(1),
            t.max(1),
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
    }
}
pub fn hide(h: HWND) {
    unsafe {
        ShowWindow(h, SW_HIDE);
    }
}

// MSFTEDIT uses the SDK's 4-byte-packed EDITSTREAM even on x64.
#[repr(C, packed(4))]
struct Stream {
    cookie: usize,
    error: u32,
    read: unsafe extern "system" fn(usize, *mut u8, i32, *mut i32) -> u32,
}
unsafe extern "system" fn stream_read(
    cookie: usize,
    out: *mut u8,
    size: i32,
    read: *mut i32,
) -> u32 {
    unsafe {
        let slice = &mut *(cookie as *mut &[u8]);
        let n = slice.len().min(size as usize);
        std::ptr::copy_nonoverlapping(slice.as_ptr(), out, n);
        *slice = &slice[n..];
        *read = n as i32;
    }
    0
}
pub fn stream(h: HWND, rtf: &str) -> bool {
    stream_bytes(h, rtf.as_bytes(), 2)
}
pub fn stream_source(h: HWND, source: &str) -> bool {
    let data: Vec<_> = source
        .encode_utf16()
        .map(|c| if c == 10 { 13 } else { c })
        .collect();
    // SF_TEXT | SF_UNICODE. The synchronous stream borrows this little-endian
    // UTF-16 buffer and preserves literal text even if it looks like RTF.
    let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
    if !stream_bytes(h, bytes, 0x11) {
        return false;
    }
    // Reuse the encoded length instead of encoding the entire source again.
    let opts = [10u32, 1200];
    send(h, WM_USER + 95, opts.as_ptr() as usize, 0) == data.len() as isize
}
fn stream_bytes(h: HWND, mut bytes: &[u8], format: usize) -> bool {
    let mut input = Stream {
        cookie: (&mut bytes as *mut &[u8]) as usize,
        error: 0,
        read: stream_read,
    };
    send(
        h,
        WM_USER + 73,
        format,
        (&mut input as *mut Stream) as isize,
    );
    input.error == 0
}
pub fn top(h: HWND) -> i32 {
    let line = send(h, EM_GETFIRSTVISIBLELINE, 0, 0);
    send(h, EM_LINEINDEX, line as usize, 0).max(0) as i32
}
pub fn center(h: HWND, cp: i32) {
    jump(h, cp);
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(h, &mut rect);
    }
    let mut p = POINT {
        x: 3,
        y: rect.bottom / 2,
    };
    let mid = send(h, WM_USER + 39, 0, (&mut p as *mut POINT) as isize);
    let first = send(h, EM_GETFIRSTVISIBLELINE, 0, 0);
    let target = send(h, WM_USER + 54, 0, cp.max(0) as isize);
    let diff = send(h, WM_USER + 54, 0, mid) - first;
    send(h, EM_LINESCROLL, 0, target - first - diff.max(0));
    place_at_y(h, cp, rect.bottom / 2);
}
pub fn char_y(h: HWND, cp: i32) -> Option<i32> {
    let mut at = POINT::default();
    (send(
        h,
        WM_USER + 38,
        (&mut at as *mut POINT) as usize,
        cp as isize,
    ) >= 0)
        .then_some(at.y)
}
pub fn scroll_position(h: HWND) -> POINT {
    let mut p = POINT::default();
    send(h, WM_USER + 221, 0, (&mut p as *mut POINT) as isize);
    p
}
pub fn scroll_by_pixels(h: HWND, delta: i32) {
    let mut pos = scroll_position(h);
    pos.y = pos.y.saturating_add(delta).max(0);
    send(h, WM_USER + 222, 0, (&pos as *const POINT) as isize);
}
pub fn place_at_y(h: HWND, cp: i32, desired: i32) {
    // RichEdit lines do not share a uniform height: a single table row or
    // diagram can be much taller than the surrounding text. Correct in pixels.
    for _ in 0..2 {
        let Some(at) = char_y(h, cp) else {
            break;
        };
        let delta = at.saturating_sub(desired);
        if delta.unsigned_abs() <= 3 {
            break;
        }
        scroll_by_pixels(h, delta);
    }
}
pub fn jump(h: HWND, cp: i32) {
    let target = send(h, WM_USER + 54, 0, cp.max(0) as isize);
    let current = send(h, EM_GETFIRSTVISIBLELINE, 0, 0);
    if target >= 0 && target != current {
        send(h, EM_LINESCROLL, 0, target - current);
    }
}
pub fn hit(h: HWND, mut point: POINT) -> i32 {
    unsafe {
        ScreenToClient(h, &mut point);
    }
    send(h, WM_USER + 39, 0, (&point as *const POINT) as isize) as i32
}
pub fn zoom(h: HWND, pct: i32, margin_px: i32) {
    send(h, WM_USER + 225, pct as usize, 100);
    // RichEdit scales both margins with the text. Set them in unzoomed
    // pixels after changing the scale so the visible column stays put.
    let margin = (margin_px * 100 + pct / 2) / pct;
    send(h, EM_SETMARGINS, 3, (margin | (margin << 16)) as isize);
}

// IME begin/end can arrive via SendMessage, bypassing the message loop.
// Only one control composes per GUI thread. This also works without comctl32 v6.
thread_local! {static IME:std::cell::Cell<HWND>=const{std::cell::Cell::new(null_mut())};}
unsafe extern "system" fn ime_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    unsafe {
        if m == WM_MOUSEWHEEL && wheel::sent_zoom(h, w, l) {
            return 0;
        }
        if m == WM_PAINT && search::should_paint(h) {
            // Keep the clip from before RichEdit's BeginPaint. A partially
            // invalidated line must not tint the rest of the page twice.
            let rgn = CreateRectRgn(0, 0, 0, 0);
            let dirty = !rgn.is_null() && GetUpdateRgn(h, rgn, 0) > 1;
            let result = DefSubclassProc(h, m, w, l);
            if dirty {
                let dc = GetDC(h);
                if !dc.is_null() {
                    let state = SaveDC(dc);
                    if state != 0 {
                        if SelectClipRgn(dc, rgn) > 1 {
                            search::paint(h, dc);
                        }
                        RestoreDC(dc, state);
                    }
                    ReleaseDC(h, dc);
                }
            }
            if !rgn.is_null() {
                DeleteObject(rgn);
            }
            return result;
        }
        match m {
            WM_IME_STARTCOMPOSITION => IME.set(h),
            WM_IME_ENDCOMPOSITION | WM_KILLFOCUS | WM_NCDESTROY => {
                if IME.get() == h {
                    IME.set(null_mut());
                }
                if m == WM_NCDESTROY {
                    RemoveWindowSubclass(h, Some(ime_proc), id);
                }
            }
            _ => (),
        }
        DefSubclassProc(h, m, w, l)
    }
}
pub fn composing(h: HWND) -> bool {
    !h.is_null() && IME.get() == h
}
pub fn rich(parent: HWND, edit: bool) -> HWND {
    let style = ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL | ES_WANTRETURN;
    let h = control(
        parent,
        "RICHEDIT50W",
        WS_CLIPSIBLINGS | WS_VSCROLL | style as u32,
    );
    unsafe {
        SetWindowSubclass(h, Some(ime_proc), 1, 0);
    }
    send(h, WM_USER + 53, 0, 64 * 1024 * 1024);
    if edit {
        send(h, WM_USER + 89, 1, 0);
    } else {
        pictures::install(h);
        send(h, EM_SETREADONLY, 1, 0);
    }
    h
}

#[repr(C)]
#[derive(Default)]
struct Format {
    size: u32,
    mask: u32,
    effect: u32,
    height: i32,
    offset: i32,
    color: u32,
    charset: u8,
    family: u8,
    face: [u16; 32],
}
pub fn source_style(h: HWND, prefs: &preferences::Prefs) {
    let mut fmt = Format {
        size: size_of::<Format>() as u32,
        mask: 0xe0000000,
        color: rgb(ui::foreground(prefs.theme)),
        height: prefs.code_size * 15,
        ..Default::default()
    };
    let face = wide(&prefs.code_face);
    fmt.face[..face.len()].copy_from_slice(&face);
    send(h, WM_USER + 68, 4, (&fmt as *const Format) as isize);
}

#[cfg(test)]
#[repr(C)]
struct Find {
    range: [i32; 2],
    needle: *const u16,
    result: [i32; 2],
}
pub fn dropped(drop: HDROP) -> Vec<PathBuf> {
    let paths = drop_paths(drop);
    unsafe {
        DragFinish(drop);
    }
    paths
}
pub fn drop_paths(drop: HDROP) -> Vec<PathBuf> {
    let mut paths = vec![];
    unsafe {
        let n = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        for i in 0..n.min(128) {
            let mut buf = vec![0; 32768];
            let len = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
            if len > 0 {
                paths.push(OsString::from_wide(&buf[..len as usize]).into());
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_decoding_preserves_offsets_and_reuses_source_storage() {
        let mut out = String::with_capacity(256);
        let original = out.as_ptr();
        decode_editor_text(&[13, 10].repeat(200), &mut out, true);
        assert_eq!(out.len(), 200);
        assert_eq!(out.as_ptr(), original);
        for sample in ["中🙂\r\n\r\r\n\n尾\r", "a\nb", "", "\r\n\r\n"] {
            let mut data: Vec<_> = sample.encode_utf16().collect();
            for _ in 0..2 {
                let decoded = String::from_utf16_lossy(&data);
                decode_editor_text(&data, &mut out, true);
                assert_eq!(out, decoded.replace("\r\n", "\n").replace('\r', "\n"));
                decode_editor_text(&data, &mut out, false);
                assert_eq!(out, decoded.replace('\r', "\n"));
                assert_eq!(out.encode_utf16().count(), data.len());
                assert_eq!(out.as_ptr(), original);
                data.extend([0xd800, 13, 10, 0xdc00]);
            }
        }
    }

    #[test]
    #[ignore = "opt-in native source synchronization benchmark"]
    fn long_document_sync_benchmark() {
        with_hidden_parent(|parent| {
            let h = rich(parent, true);
            let sample = "## 测试🙂\n\nMarkdown **text** 123 中文\n".repeat(24000);
            let start = Instant::now();
            assert!(stream_source(h, &sample));
            let load = start.elapsed();
            let mut out = String::new();
            read_source(h, &mut out);
            assert_eq!(out, sample);
            let start = Instant::now();
            for _ in 0..8 {
                std::hint::black_box(text(h).replace("\r\n", "\n").replace('\r', "\n"));
            }
            let old = start.elapsed();
            let start = Instant::now();
            for _ in 0..8 {
                read_source(h, &mut out);
                std::hint::black_box(&out);
            }
            let new = start.elapsed();
            assert_eq!(out, sample);
            eprintln!(
                "PERF bytes={} load={load:?} sync8_old={old:?} sync8_new={new:?}",
                sample.len()
            );
        });
    }

    #[test]
    fn native_rich_edit_roundtrip() {
        let _guard = rich_edit_test_guard();
        unsafe {
            OleInitialize(null());
            assert!(!LoadLibraryW(wide("Msftedit.dll").as_ptr()).is_null());
            let parent = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                1100,
                730,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            let path =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/comprehensive-test.md");
            let doc = document::Doc::open(&path).unwrap();
            let mut tab = Tab::create(parent, doc, Mode::Split);
            tab.layout(
                RECT {
                    left: 0,
                    top: 0,
                    right: 1100,
                    bottom: 660,
                },
                96,
                100,
                false,
            );
            assert!(
                document::lf(&text(tab.edit)) == tab.doc.text,
                "source changed on load"
            );
            assert!(!tab.dirty());
            assert!(raw_text(tab.edit) == tab.doc.text);
            let raw = text(tab.view);
            assert!(raw.contains("以下图片引用") && !raw.contains("图片 · Inkdown 本地图标"));
            send(tab.view, WM_CHAR, 65, 0);
            assert!(text(tab.view) == raw, "read-only view modified");
            assert_eq!(tab.page.outline.len(), 54);
            assert_eq!(tab.page.toggles.len(), 1);
            let id = tab.page.toggles[0].2;
            assert!(!raw.contains("折叠内容第一项"));
            assert!(!raw.contains("<img"));
            assert!(!raw.contains("<kbd>"));
            assert!(tab.page.issues.is_empty(), "{:?}", tab.page.issues);
            assert!(
                tab.page
                    .destinations
                    .iter()
                    .any(|(name, _)| name == "fn-first")
            );
            tab.toggle_details(id);
            assert!(text(tab.view).contains("折叠内容第一项"));
            tab.toggle_details(id);
            let view_text = raw_text(tab.view);
            for h in &tab.page.outline {
                let pos = editing::byte_index(&view_text, h.view);
                assert!(
                    view_text[pos..].starts_with(&h.title),
                    "raw text offset {}",
                    h.title
                );
                let needle = wide(&h.title);
                let mut f = Find {
                    range: [h.view - 1, -1],
                    needle: needle.as_ptr(),
                    result: [0; 2],
                };
                f.range[0] = f.range[0].max(0);
                let actual =
                    send(tab.view, WM_USER + 124, 1, (&mut f as *mut Find) as isize) as i32;
                assert_eq!(actual, h.view, "offset for {}", h.title);
            }
            let index = tab
                .page
                .outline
                .iter()
                .position(|h| h.title == "代码块")
                .unwrap();
            tab.goto(index);
            let before = (top(tab.edit), top(tab.view));
            assert!(
                before.0 > 0 && before.1 > 0,
                "scroll positions {before:?}, target {:?} lines {:?}, lines at cp {:?}, error={}",
                tab.page.outline[index],
                [
                    send(tab.edit, EM_GETLINECOUNT, 0, 0),
                    send(tab.view, EM_GETLINECOUNT, 0, 0)
                ],
                [
                    send(
                        tab.edit,
                        WM_USER + 54,
                        0,
                        tab.page.outline[index].source as isize
                    ),
                    send(
                        tab.view,
                        WM_USER + 54,
                        0,
                        tab.page.outline[index].view as isize
                    )
                ],
                GetLastError()
            );
            tab.layout(
                RECT {
                    left: 0,
                    top: 0,
                    right: 1100,
                    bottom: 660,
                },
                96,
                100,
                true,
            );
            assert_eq!(
                before,
                (top(tab.edit), top(tab.view)),
                "theme must preserve position"
            );
            let previous = tab.history.pop().unwrap();
            tab.visit(previous);
            assert_eq!(top(tab.edit), 0);
            send(tab.edit, WM_CHAR, 0x6587, 0);
            tab.flush();
            assert!(tab.doc.text.starts_with('文') && tab.dirty());
            let before = tab.doc.text.clone();
            let all = before.replace("Markdown", "文档🙂");
            editing::Change::insert(&before, 0..before.len(), all.clone()).apply(tab.edit);
            assert!(raw_text(tab.edit) == all);
            assert_ne!(send(tab.edit, WM_UNDO, 0, 0), 0);
            assert!(raw_text(tab.edit) == before, "single undo failed");
            drop(tab);
            DestroyWindow(parent);
            OleUninitialize();
        }
    }
}

// The test runner can create dozens of unrelated RichEdit hosts on the same
// desktop at once. Isolate window fixtures so transient native layout/focus
// changes don't leak into assertions about scrolling and text selection.
// The window-transfer test still runs its two hosts on separate UI threads.
#[cfg(test)]
pub fn rich_edit_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());
    GUARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
pub fn with_hidden_parent(f: impl FnOnce(HWND)) {
    let _guard = rich_edit_test_guard();
    with_peer_window(f);
}

#[cfg(test)]
pub fn with_peer_window(f: impl FnOnce(HWND)) {
    unsafe {
        OleInitialize(null());
        assert!(!LoadLibraryW(wide("Msftedit.dll").as_ptr()).is_null());
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide("STATIC").as_ptr(),
            null(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            0,
            0,
            1200,
            790,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!h.is_null());
        f(h);
        DestroyWindow(h);
        OleUninitialize();
    }
}

#[cfg(test)]
mod graphics_tests {
    use super::*;
    #[test]
    fn delayed_figure_and_scroll_anchor() {
        with_hidden_parent(|parent| {
            let mut doc = document::Doc::default();
            doc.text = format!(
                "## 图\n\n\u{60}\u{60}\u{60}mermaid\nflowchart LR\n测试A --> 测试B\n\u{60}\u{60}\u{60}\n\n{}",
                (1..160)
                    .map(|n| format!("## 第{n}章\n\n正文\n\n"))
                    .collect::<String>()
            );
            let mut t = Tab::create(parent, doc, Mode::Read);
            t.defer_art = true;
            t.layout(
                RECT {
                    left: 0,
                    right: 1100,
                    top: 0,
                    bottom: 690,
                },
                96,
                100,
                false,
            );
            t.goto(86);
            let before = t.chapter;
            let deadline = Instant::now() + std::time::Duration::from_secs(8);
            while !t.page.waiting.is_empty() && Instant::now() < deadline {
                t.tick();
                std::thread::yield_now();
            }
            assert_eq!(t.page.figures.len(), 1, "{:?}", t.page.issues);
            assert_eq!(t.chapter, before);
            assert_eq!(t.chapter, Some(86));
            assert!(raw_text(t.view).contains("第159章"));
        });
    }
}
